package com.popmusic.app.data.party

import com.popmusic.app.domain.Song
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID
import kotlin.math.abs

/** Lo que la sala necesita del reproductor de este celular. */
interface RoomPlayer {
    fun queueIds(): List<String>
    fun index(): Int
    fun positionMs(): Long

    /** Por dónde va el sonido, medido en el propio reproductor (no estimado). */
    fun soundMs(): Long = positionMs()
    fun durationMs(): Long

    /** Está saliendo audio ahora mismo. */
    fun sounding(): Boolean

    /** La canción actual está cargada y puede sonar al instante. */
    fun ready(): Boolean

    /** Tiene orden de sonar (aunque esté cargando). */
    fun wantsPlay(): Boolean

    /** Pone esta cola sin arrancar; si la canción actual es la misma, no la corta. */
    fun setQueue(songs: List<Song>, index: Int, positionMs: Long)
    fun clear()
    fun seek(index: Int, positionMs: Long)
    fun setPlaying(playing: Boolean)
    fun setSpeed(speed: Float)
    fun setRepeat(mode: Int)
}

/**
 * Motor de la sala: una línea de tiempo común ("la canción N estaba en el
 * segundo X a tal hora") que cada celular persigue por su cuenta.
 *
 * - Los relojes de los celulares no coinciden: se mide la diferencia con
 *   mensajes de ida y vuelta (ping/pong), como hace NTP.
 * - Play, salto y avance se anuncian con un instante de salida un poco en el
 *   futuro, para que todos empiecen a la vez.
 * - El desfase pequeño se corrige con la velocidad (no se oye) y el grande
 *   con un salto.
 *
 * Todo corre en el hilo de [scope].
 */
class PartyEngine(
    private val myId: String,
    private val player: RoomPlayer,
    private val scope: CoroutineScope,
    private val clock: () -> Long,
    private val send: (event: String, body: JSONObject) -> Unit,
    private val onChange: () -> Unit,
) {
    var myName: String = ""
    var snapshot: PartySnapshot? = null
        private set

    /** Este celular está en pausa por su cuenta (llamada, auriculares o invitado). */
    var held = false
        private set

    val isHost: Boolean get() = snapshot?.hostId == myId
    val canControl: Boolean get() = snapshot?.let { !it.hostOnly || it.hostId == myId } ?: false

    private class Offset(val value: Long, val rtt: Long, val at: Long)

    private var others: Set<String> = emptySet()
    private val offsets = HashMap<String, Offset>()
    private val lags = HashMap<String, Long>()
    private val doneAdds = LinkedHashSet<String>()

    /** Canciones que este celular no puede reproducir (los demás quizá sí). */
    private val blocked = HashSet<String>()
    private var loop: Job? = null
    private var startJob: Job? = null
    private var readyJob: Job? = null
    private var heldByError = false
    private var speed = 1f
    private var fixJob: Job? = null

    /** Hasta entonces la posición que da el reproductor aún no es de fiar. */
    private var settleUntil = 0L
    private var lastSeekAt = 0L
    private var seekToCheck = false

    /** Lo que tarda este celular en saltar y en arrancar. Se aprende y se guarda. */
    var seekLag = 120L
    var startLag = 0L
    var onLags: () -> Unit = {}
    private var startToCheck = false
    /** Desde cuándo suena sin cortes: recién empezada, un salto casi no se nota. */
    private var soundingSince = 0L
    private var nextPendingUntil = 0L
    private var lastPingAt = 0L
    private var needAt = 0L
    private var drifts = ArrayDeque<Long>()

    var trace: ((String) -> Unit)? = null

    /** Último desfase medido (ms; + = adelantado). Solo para pruebas y registro. */
    var lastDrift = 0L
        private set

    // ————————————————— Abrir y cerrar —————————————————

    fun open(create: Boolean) {
        close()
        if (create) {
            snapshot = PartySnapshot(
                queue = emptyList(), index = 0, playing = false, positionMs = 0L,
                updatedAt = System.currentTimeMillis(), updatedBy = myName,
                rev = 1L, from = myId, at = clock(), hostId = myId, hostName = myName,
            )
        }
        loop = scope.launch {
            while (isActive) {
                delay(TICK_MS)
                tick()
            }
        }
        onChange()
    }

    fun close() {
        listOf(loop, startJob, readyJob, fixJob).forEach { it?.cancel() }
        loop = null
        snapshot = null
        others = emptySet()
        offsets.clear()
        doneAdds.clear()
        blocked.clear()
        held = false
        heldByError = false
        nextPendingUntil = 0L
        needAt = 0L
        drifts.clear()
        useSpeed(1f)
    }

    /** La conexión acaba de (re)abrirse: pide el estado y mide relojes. */
    fun onConnected() {
        if (heldByError) {
            held = false
            heldByError = false
        }
        askState()
        measureClocks()
    }

    fun askState() {
        needAt = clock()
        send("need", JSONObject().put("id", myId))
    }

    /** Nadie manda el estado pero hay gente (versiones antiguas): sala vacía. */
    fun adoptEmpty() {
        if (snapshot != null) return
        snapshot = PartySnapshot(
            queue = emptyList(), index = 0, playing = false, positionMs = 0L,
            updatedAt = 0L, updatedBy = "", rev = 0L, from = myId, at = clock(),
        )
        align()
        onChange()
    }

    fun setOthers(ids: Set<String>) {
        val fresh = ids - others
        others = ids
        offsets.keys.retainAll(ids)
        if (fresh.isNotEmpty()) measureClocks()
        val s = snapshot ?: return
        // Se fue el creador: la sala no puede quedarse sin mando.
        if (s.hostOnly && s.hostId != myId && s.hostId !in ids && authority()) {
            publish(rebased(s).copy(hostOnly = false))
        }
    }

    // ————————————————— Mandos —————————————————

    fun toggle() {
        val s = snapshot ?: return
        // Lo propio de este celular: se calla o vuelve a engancharse.
        if (held) {
            setHeld(false)
            if (s.playing) return
        }
        if (!canControl) {
            if (s.playing) setHeld(true)
            return
        }
        if (s.playing) pause() else play()
    }

    fun play() {
        val s = snapshot ?: return
        if (held) setHeld(false)
        if (!canControl || s.playing || s.queue.isEmpty()) return align()
        val end = lengthOf(s)
        val from = if (end > 0 && s.positionMs >= end - END_MS) 0L else s.positionMs
        start(s, s.index, from)
    }

    fun pause() {
        val s = snapshot ?: return
        if (!canControl) return setHeld(true)
        if (!s.playing) return
        val pos = if (player.sounding() && localIndex(s) == player.index()) player.soundMs() else expected(s)
        publish(s.copy(playing = false, started = true, positionMs = pos.coerceAtLeast(0L), at = clock()))
    }

    fun jumpTo(index: Int) {
        val s = snapshot ?: return
        if (!canControl || index !in s.queue.indices) return align()
        held = false
        start(s, index, 0L)
    }

    fun next() = step(1)

    fun previous() {
        val s = snapshot ?: return
        // Como en cualquier reproductor: con la canción avanzada, al principio.
        if (canControl && (s.index == 0 || expected(s) > 3_000L)) seekTo(0L) else step(-1)
    }

    private fun step(by: Int) {
        val s = snapshot ?: return
        if (!canControl || s.queue.isEmpty()) return align()
        var index = s.index + by
        if (index !in s.queue.indices) {
            if (s.repeatMode == REPEAT_OFF) return align()
            index = Math.floorMod(index, s.queue.size)
        }
        if (s.playing) start(s, index, 0L)
        else publish(s.copy(index = index, positionMs = 0L, at = clock(), started = true))
    }

    fun seekTo(positionMs: Long) {
        val s = snapshot ?: return
        if (!canControl) return align()
        val pos = positionMs.coerceAtLeast(0L)
        // Todos tienen que saltar además de arrancar: un poco más de margen.
        val wait = if (others.isEmpty()) 0L else lead() + 150L
        if (s.playing) publish(s.copy(positionMs = pos, started = true, at = clock() + wait))
        else publish(s.copy(positionMs = pos, at = clock()))
    }

    fun setRepeat(mode: Int) {
        val s = snapshot ?: return
        if (canControl) publish(rebased(s).copy(repeatMode = mode)) else align()
    }

    /** Mezcla UNA vez lo que falta: así todos tienen el mismo orden. */
    fun toggleShuffle() {
        val s = snapshot ?: return
        if (!canControl) return
        val queue = if (s.shuffle) s.queue else s.queue.take(s.index + 1) + s.queue.drop(s.index + 1).shuffled()
        publish(rebased(s).copy(queue = queue, shuffle = !s.shuffle))
    }

    fun setHostOnly(on: Boolean) {
        val s = snapshot ?: return
        if (isHost && s.hostOnly != on) publish(rebased(s).copy(hostOnly = on, hostName = myName))
    }

    fun add(songs: List<Song>) {
        if (songs.isEmpty() || snapshot == null) return
        val uid = UUID.randomUUID().toString().take(12)
        if (authority()) return applyAdd(uid, songs)
        val body = JSONObject().put("uid", uid).put("songs", songsToJson(songs.take(MAX_QUEUE)))
        val ids = songs.map { it.id }
        scope.launch {
            repeat(4) {
                send("add", body)
                delay(1_500)
                if (snapshot?.queue?.any { it.id in ids } != false) return@launch
                if (authority()) return@launch applyAdd(uid, songs)
            }
        }
    }

    /** Tocar una canción fuera de la pantalla de la sala: entra solo ella. */
    fun addAndPlay(song: Song) {
        val s = snapshot ?: return
        val there = s.queue.indexOfFirst { it.id == song.id }
        when {
            !canControl -> if (there < 0) add(listOf(song))
            there >= 0 -> jumpTo(there)
            else -> {
                held = false
                val at = if (s.queue.isEmpty()) 0 else s.index + 1
                start(s.copy(queue = s.queue.take(at) + song + s.queue.drop(at)), at, 0L)
            }
        }
    }

    private fun applyAdd(uid: String, songs: List<Song>) {
        val s = snapshot ?: return
        if (uid in doneAdds && songs.any { song -> s.queue.any { it.id == song.id } }) return
        doneAdds += uid
        if (doneAdds.size > 200) doneAdds.remove(doneAdds.first())
        val room = (MAX_QUEUE - s.queue.size).coerceAtLeast(0)
        val queue = s.queue + songs.take(room)
        val end = lengthOf(s)
        val finished = !s.playing && s.queue.isNotEmpty() && s.index == s.queue.lastIndex &&
            end > 0 && s.positionMs >= end - END_MS
        if (finished && queue.size > s.queue.size) {
            // La música se había acabado: sigue con lo nuevo.
            val next = s.copy(queue = queue)
            if (s.hostOnly) publish(next.copy(index = s.queue.size, positionMs = 0L, at = clock()))
            else start(next, s.queue.size, 0L)
        } else {
            publish(rebased(s).copy(queue = queue))
        }
    }

    private fun start(s: PartySnapshot, index: Int, positionMs: Long) {
        val loaded = s.queue.getOrNull(index)?.id == player.queueIds().getOrNull(player.index()) &&
            index == s.index && player.ready()
        publish(
            s.copy(
                index = index, positionMs = positionMs, playing = true,
                started = loaded, at = clock() + if (loaded) lead() else 0L,
            ),
        )
    }

    private fun setHeld(value: Boolean) {
        held = value
        heldByError = false
        align()
        onChange()
    }

    // ————————————————— Avisos del reproductor —————————————————

    /** Play/pausa pulsado fuera de la app (notificación, auriculares…). */
    fun onUserPlay(playing: Boolean) {
        val s = snapshot ?: return
        when {
            playing && held -> if (s.playing) setHeld(false) else play()
            !playing && !canControl -> setHeld(true)
            playing == s.playing -> align()
            playing -> play()
            else -> pause()
        }
    }

    /** Lo paró el sistema: los demás siguen escuchando. */
    fun onSystemPause(error: Boolean = false) {
        if (snapshot?.playing != true) return
        held = true
        heldByError = error
        useSpeed(1f)
        onChange()
    }

    fun onUserSeek(localIndex: Int, positionMs: Long) {
        val s = snapshot ?: return
        val index = roomIndex(s, localIndex)
        val goal = if (s.playing) expected(s) else s.positionMs
        if (index == s.index && abs(positionMs - goal) < 900L) return
        when {
            !canControl -> align()
            index != s.index -> if (s.playing) start(s, index, positionMs) else jumpPaused(s, index, positionMs)
            else -> seekTo(positionMs)
        }
    }

    private fun jumpPaused(s: PartySnapshot, index: Int, positionMs: Long) =
        publish(s.copy(index = index, positionMs = positionMs, at = clock()))

    /** La canción terminó sola y este celular ya va por la siguiente. */
    fun onAutoNext(localIndex: Int) {
        val s = snapshot ?: return
        if (!s.playing) return align()
        val index = roomIndex(s, localIndex)
        passEnd(s) {
            it.copy(index = index, positionMs = player.positionMs(), at = clock(), started = true, auto = true)
        }
    }

    /** Se acabó la última. */
    fun onEnded() {
        val s = snapshot ?: return
        if (!s.playing || s.index != s.queue.lastIndex) return
        val end = maxOf(player.durationMs(), player.positionMs(), 1L)
        passEnd(s) { it.copy(playing = false, positionMs = end, at = clock(), started = true, auto = true) }
    }

    /** Lo anuncia uno; si no lo hace en un momento, lo anuncia otro. */
    private fun passEnd(s: PartySnapshot, change: (PartySnapshot) -> PartySnapshot) {
        if (authority()) return publish(change(s), auto = true)
        nextPendingUntil = clock() + 2_500L
        scope.launch {
            delay(1_500L + abs(myId.hashCode() % 400))
            val now = snapshot ?: return@launch
            if (now.rev == s.rev && now.playing) publish(change(now), auto = true)
        }
    }

    /** Este celular no puede reproducir [id]. */
    fun onUnavailable(id: String) {
        val s = snapshot ?: return
        if (s.queue.none { it.id == id }) return
        if (!authority()) {
            blocked += id
            return align()
        }
        val current = s.queue.getOrNull(s.index)?.id == id
        val before = s.queue.take(s.index).count { it.id == id }
        val queue = s.queue.filter { it.id != id }
        val index = s.index - before
        when {
            !current -> publish(rebased(s).copy(queue = queue, index = index))
            index in queue.indices && s.playing -> start(s.copy(queue = queue, index = -1), index, 0L)
            else -> publish(
                s.copy(
                    queue = queue, index = index.coerceIn(0, queue.lastIndex.coerceAtLeast(0)),
                    positionMs = 0L, playing = false, started = true, at = clock(),
                ),
            )
        }
    }

    // ————————————————— Mensajes —————————————————

    fun onMessage(event: String, body: JSONObject, receivedAt: Long) {
        when (event) {
            "state" -> PartySnapshot.fromJson(body)?.let { onState(it, body.optLong("sent"), receivedAt) }

            "need" -> snapshot?.let { s ->
                // Contesta quien manda; los demás, solo si nadie lo hizo.
                val to = body.optString("id")
                if (authority()) broadcastState(s)
                else scope.launch {
                    delay(600L + abs(myId.hashCode() % 500))
                    if (to in others && clock() - lastStateSeenAt > 900L) snapshot?.let(::broadcastState)
                }
            }

            "add" -> if (authority()) {
                applyAdd(body.optString("uid"), songsFromJson(body.optJSONArray("songs") ?: JSONArray()))
            }

            "ping" -> {
                learnLag(body)
                send(
                    "pong",
                    JSONObject().put("id", myId).put("to", body.optString("id"))
                        .put("t0", body.optLong("t0")).put("t1", receivedAt).put("t2", clock()).put("lag", startLag),
                )
            }

            "pong" -> if (body.optString("to") == myId) {
                learnLag(body)
                val t0 = body.optLong("t0")
                val t1 = body.optLong("t1")
                val t2 = body.optLong("t2")
                val rtt = (receivedAt - t0) - (t2 - t1)
                if (rtt in 0..5_000L) {
                    learn(body.optString("id"), ((t1 - t0) + (t2 - receivedAt)) / 2, rtt)
                }
            }
        }
    }

    private var lastStateSeenAt = -10_000L

    private fun onState(incoming: PartySnapshot, sent: Long, receivedAt: Long) {
        lastStateSeenAt = clock()
        val cur = snapshot
        if (incoming.rev == 0L) return onOldState(incoming)
        if (incoming.from == myId && cur != null && incoming.rev <= cur.rev) return
        if (cur != null) {
            if (incoming.rev < cur.rev) return
            // El mismo cambio, repetido por otro para alguien que acaba de entrar.
            val same = incoming.rev == cur.rev && incoming.playing == cur.playing &&
                incoming.started == cur.started && incoming.index == cur.index && incoming.queue.size == cur.queue.size
            if (same) return
            if (incoming.rev == cur.rev && incoming.from >= cur.from) return
            val hostHere = cur.hostId == myId || cur.hostId in others
            if (cur.hostOnly && hostHere && incoming.from != cur.hostId && !incoming.auto) {
                // Alguien sin permiso: el creador vuelve a poner lo suyo.
                if (isHost) publish(rebased(cur).copy(rev = incoming.rev))
                return
            }
        }
        // Sin medida todavía, sirve la hora de envío más un viaje típico.
        if (incoming.from !in offsets && sent > 0L) {
            offsets[incoming.from] = Offset(sent + 90L - receivedAt, 5_000L, 0L)
        }
        take(incoming)
    }

    /** Estado de una versión antigua de la app (sin número de cambio). */
    private fun onOldState(old: PartySnapshot) {
        val cur = snapshot
        if (cur?.hostOnly == true) {
            if (isHost) broadcastState(cur)
            return
        }
        take(
            old.copy(
                rev = (cur?.rev ?: 0L) + 1L, from = myId, at = clock() - 100L, started = true,
                hostId = cur?.hostId.orEmpty(), hostName = cur?.hostName.orEmpty(),
                repeatMode = cur?.repeatMode ?: REPEAT_OFF,
            ),
        )
    }

    private fun take(s: PartySnapshot) {
        val before = snapshot
        snapshot = s
        nextPendingUntil = 0L
        val songBefore = before?.queue?.getOrNull(before.index)?.id
        if (songBefore != s.queue.getOrNull(s.index)?.id) drifts.clear()
        align()
        if (s.playing && !s.started && s.from == myId) waitReady(s.rev)
        onChange()
    }

    private fun publish(next: PartySnapshot, auto: Boolean = false) {
        val s = next.copy(
            rev = maxOf(next.rev, snapshot?.rev ?: 0L) + 1L,
            from = myId,
            auto = auto,
            updatedBy = myName,
            updatedAt = System.currentTimeMillis(),
        )
        broadcastState(s)
        take(s)
    }

    private fun broadcastState(s: PartySnapshot) {
        val mine = if (s.from == myId) s else rebased(s).copy(rev = s.rev, from = myId)
        send(
            "state",
            // "position"/"updatedAt" al día: los usan las versiones antiguas.
            mine.copy(updatedAt = System.currentTimeMillis() - (clock() - mine.at).coerceAtLeast(0L))
                .toJson().put("sent", clock()),
        )
    }

    // ————————————————— Relojes —————————————————

    private fun measureClocks() {
        lastPingAt = clock()
        scope.launch {
            repeat(8) {
                send("ping", JSONObject().put("id", myId).put("t0", clock()).put("lag", startLag))
                delay(170)
            }
        }
    }

    private fun learnLag(body: JSONObject) {
        lags[body.optString("id")] = body.optLong("lag").coerceIn(0L, 500L)
    }

    /** Se queda la medida del viaje más corto: es la más exacta. */
    private fun learn(id: String, value: Long, rtt: Long) {
        val old = offsets[id]
        if (old == null || rtt <= old.rtt + 8 || clock() - old.at > 90_000L) {
            offsets[id] = Offset(value, rtt, clock())
        }
    }

    private fun now(s: PartySnapshot): Long =
        clock() + if (s.from == myId) 0L else offsets[s.from]?.value ?: 0L

    /** Por dónde debería ir la canción ahora mismo. */
    private fun expected(s: PartySnapshot): Long =
        if (s.playing && s.started) s.positionMs + (now(s) - s.at) else s.positionMs

    /** El mismo estado medido con mi reloj. */
    private fun rebased(s: PartySnapshot): PartySnapshot =
        if (s.from == myId) s else s.copy(at = s.at - (now(s) - clock()), from = myId)

    /** Margen para que el aviso llegue a todos antes de la salida. */
    private fun lead(): Long {
        if (others.isEmpty()) return 0L
        val trip = offsets.values.filter { it.at > 0L }.maxOfOrNull { it.rtt / 2 } ?: 200L
        // Más lo que tarda en arrancar el celular más lento de la sala.
        val slowest = maxOf(startLag, others.maxOfOrNull { lags[it] ?: 0L } ?: 0L)
        return (trip + 160L).coerceIn(220L, 700L) + slowest
    }

    // ————————————————— Perseguir la línea de tiempo —————————————————

    private fun authority(): Boolean {
        val host = snapshot?.hostId.orEmpty()
        if (host == myId) return true
        if (host.isNotEmpty() && host in others) return false
        return others.none { it < myId }
    }

    private fun playable(s: PartySnapshot) = if (blocked.isEmpty()) s.queue else s.queue.filter { it.id !in blocked }

    private fun localIndex(s: PartySnapshot): Int =
        if (blocked.isEmpty()) s.index else s.queue.take(s.index).count { it.id !in blocked }

    private fun roomIndex(s: PartySnapshot, local: Int): Int =
        if (blocked.isEmpty()) local
        else s.queue.withIndex().filter { it.value.id !in blocked }.getOrNull(local)?.index ?: s.index

    private fun lengthOf(s: PartySnapshot): Long {
        val local = player.durationMs()
        if (local > 0 && player.index() == localIndex(s)) return local
        return (s.queue.getOrNull(s.index)?.durationSeconds ?: 0L) * 1000L
    }

    private fun waitReady(rev: Long) {
        readyJob?.cancel()
        readyJob = scope.launch {
            val limit = clock() + 12_000L
            while (clock() < limit) {
                val s = snapshot ?: return@launch
                if (s.rev != rev) return@launch
                val here = player.index() == localIndex(s)
                if (here && (if (others.isEmpty()) player.sounding() else player.ready())) break
                delay(15)
            }
            val s = snapshot ?: return@launch
            if (s.rev != rev) return@launch
            if (others.isEmpty()) {
                publish(s.copy(started = true, positionMs = player.positionMs(), at = clock()))
            } else {
                publish(s.copy(started = true, at = clock() + lead()))
            }
        }
    }

    private fun tick() {
        val t = clock()
        val s = snapshot
        if (s == null) {
            if (needAt > 0L && t - needAt > 1_500L) askState()
            return
        }
        if (others.isNotEmpty() && t - lastPingAt > 12_000L) {
            lastPingAt = t
            send("ping", JSONObject().put("id", myId).put("t0", t).put("lag", startLag))
        }
        // Quien dio la orden se fue antes de dar la salida.
        if (s.playing && !s.started && s.from !in others && s.from != myId && authority()) {
            publish(rebased(s).copy(started = true, at = clock() + lead()))
            return
        }
        align()
    }

    private fun useSpeed(value: Float) {
        if (value == 1f) fixJob?.cancel()
        if (value == speed) return
        speed = value
        player.setSpeed(value)
    }

    private fun jump(index: Int, positionMs: Long) {
        useSpeed(1f)
        drifts.clear()
        lastSeekAt = clock()
        soundingSince = 0L
        startToCheck = false
        player.seek(index, positionMs.coerceAtLeast(0L))
    }

    /** Lleva el reproductor adonde está la sala. Se puede llamar cuantas veces se quiera. */
    private fun align() {
        val s = snapshot ?: return
        startJob?.cancel()
        val songs = playable(s)
        if (songs.isEmpty()) {
            if (player.queueIds().isNotEmpty()) player.clear()
            return
        }
        player.setRepeat(s.repeatMode)
        if (s.queue.getOrNull(s.index)?.id in blocked) {
            if (player.wantsPlay()) player.setPlaying(false)
            return
        }
        val index = localIndex(s).coerceIn(0, songs.lastIndex)
        if (player.queueIds() != songs.map { it.id }) {
            player.setQueue(songs, index, expected(s).coerceAtLeast(0L))
            lastSeekAt = clock()
            drifts.clear()
        }

        if (!s.playing) {
            if (player.wantsPlay()) player.setPlaying(false)
            useSpeed(1f)
            val atEnd = lengthOf(s).let { it > 0 && s.positionMs >= it - END_MS }
            if (player.index() != index || (!atEnd && abs(player.positionMs() - s.positionMs) > 15L)) {
                jump(index, s.positionMs)
            }
            return
        }

        if (!s.started) {
            if (player.index() != index || abs(player.positionMs() - s.positionMs) > 1_500L) jump(index, s.positionMs)
            // Solo en la sala: suena en cuanto pueda, sin esperar a nadie.
            val go = others.isEmpty() && !held
            if (player.wantsPlay() != go) player.setPlaying(go)
            return
        }

        // Da la orden un poco antes: así el SONIDO sale en el instante acordado.
        val wait = s.at - now(s) - startLag
        if (wait > 0L) {
            if (player.wantsPlay()) player.setPlaying(false)
            if (player.index() != index || abs(player.positionMs() - s.positionMs) > 15L) jump(index, s.positionMs)
            startJob = scope.launch {
                delay(wait)
                align()
            }
            return
        }

        if (held) {
            if (player.wantsPlay()) player.setPlaying(false)
            return
        }
        follow(s, index)
    }

    private fun follow(s: PartySnapshot, index: Int) {
        val t = clock()
        val goal = expected(s)
        val end = lengthOf(s)
        if (player.index() != index) {
            // Ya pasó a la siguiente por su cuenta: el aviso está por llegar.
            if (t < nextPendingUntil || (end > 0L && goal > end - 600L)) return
            jump(index, goal + seekLag)
            seekToCheck = true
        }
        // Cerca del final manda la propia canción.
        if (end > 0L && goal > end - 600L) {
            useSpeed(1f)
            if (!player.wantsPlay() && goal < end) player.setPlaying(true)
            return
        }
        if (!player.wantsPlay()) {
            if (abs(player.positionMs() - goal - startLag) > 40L) {
                jump(index, goal + maxOf(seekLag, startLag))
                seekToCheck = true
            } else {
                startToCheck = true
            }
            player.setPlaying(true)
            return
        }
        if (!player.sounding()) {
            soundingSince = 0L
            return
        }
        if (soundingSince == 0L) {
            soundingSince = t
            settleUntil = t + SETTLE_MS
            drifts.clear()
        }
        if (t - lastSeekAt < 500L) return

        if (others.isEmpty()) {
            // Sin nadie más no hay a quién seguir: manda este reproductor.
            val real = player.soundMs()
            if (abs(real - goal) > 60L) {
                snapshot = rebased(s).copy(rev = s.rev, positionMs = real, at = t)
            }
            useSpeed(1f)
            return
        }

        val off = player.soundMs() - goal
        trace?.invoke("ahora $off ms")
        // Muy lejos (acaba de cargar o se cortó): directo al sitio.
        if (abs(off) > 450L && t - lastSeekAt > 1_500L) {
            trace?.invoke("lejos $off ms: salto (margen $seekLag)")
            jump(index, goal + seekLag)
            seekToCheck = true
            return
        }
        // El reproductor aplica tarde los cambios de velocidad y al arrancar
        // informa mal: se espera, se mide varias veces y se corrige UNA vez lo
        // justo. Corregir sin parar lo hacía ir y venir.
        if (t < settleUntil || fixJob?.isActive == true) return
        drifts.addLast(off)
        if (drifts.size < SAMPLES) return
        val drift = drifts.sorted()[SAMPLES / 2]
        drifts.clear()
        lastDrift = drift
        trace?.invoke("desfase $drift ms")
        if (seekToCheck) {
            // Lo que tarda ESTE celular en saltar, para acertar la próxima vez.
            seekToCheck = false
            seekLag = (seekLag - drift * 7 / 10).coerceIn(0L, 700L)
            onLags()
        } else if (startToCheck) {
            startLag = (startLag - drift * 7 / 10).coerceIn(0L, 500L)
            onLags()
        }
        startToCheck = false
        when {
            // Recién empezada, un salto casi no se nota; luego, mejor sin cortes.
            abs(drift) > (if (t - soundingSince < 5_000L) 130L else 320L) -> {
                jump(index, goal + seekLag)
                seekToCheck = true
            }

            abs(drift) > 22L -> {
                val step = if (abs(drift) > 60L) 0.04f else 0.02f
                val time = (abs(drift) / step).toLong()
                useSpeed(if (drift > 0) 1f - step else 1f + step)
                fixJob = scope.launch {
                    delay(time)
                    fixJob = null
                    useSpeed(1f)
                    settleUntil = clock() + SETTLE_MS
                }
            }
        }
    }

    companion object {
        const val REPEAT_OFF = 0
        private const val TICK_MS = 250L
        private const val SETTLE_MS = 1_100L
        private const val SAMPLES = 3
        private const val END_MS = 1_500L
        private const val MAX_QUEUE = 400
    }
}
