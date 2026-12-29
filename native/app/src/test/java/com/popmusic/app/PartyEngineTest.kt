package com.popmusic.app

import com.popmusic.app.data.party.PartyClient
import com.popmusic.app.data.party.PartyEngine
import com.popmusic.app.data.party.PartyStatus
import com.popmusic.app.data.party.RoomPlayer
import com.popmusic.app.domain.Song
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.Job
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.random.Random

/** Varios celulares simulados (relojes distintos, red con retraso, cargas lentas). */
class PartyEngineTest {

    /** Reloj simulado: el resultado no depende de lo cargado que esté el PC. */
    private var virtual: (() -> Long)? = null
    private var random = Random(1)
    private fun ms() = virtual?.invoke() ?: (System.nanoTime() / 1_000_000L)
    private fun song(id: String, seconds: Long = 200) = Song(id, "t$id", "a", seconds)

    /** Reproductor de mentira: tarda en cargar y en saltar, como uno real. */
    private inner class FakePlayer(val load: Long, val seekLag: Long) : RoomPlayer {
        var songs = listOf<Song>()
        var idx = 0
        var base = 0L
        var since = 0L
        var play = false
        var readyAt = 0L
        var rate = 1f
        var seeks = 0
        var startDelay = 0L
        var starts = ArrayList<Long>()
        lateinit var engine: PartyEngine

        private fun run() = play && ms() >= readyAt && songs.isNotEmpty() && !ended
        var ended = false
        fun pos(): Long {
            if (!play || ended) return base
            val from = maxOf(since, readyAt)
            return base + ((ms() - from).coerceAtLeast(0) * rate).toLong()
        }
        private fun freeze() { val p = pos(); val t = ms(); base = p; since = t; if (readyAt <= t) readyAt = 0 }
        fun stall(t: Long) { freeze(); readyAt = ms() + t }
        fun step() {
            while (rates.isNotEmpty() && rates.first().first <= ms()) { freeze(); rate = rates.removeFirst().second }
            val s = songs.getOrNull(idx) ?: return
            if (run() && pos() >= (s.durationSeconds.takeIf { it > 0 } ?: 9_999) * 1000) {
                if (idx < songs.lastIndex) { idx++; base = 0; since = ms(); engine.onAutoNext(idx) }
                else { base = s.durationSeconds * 1000; ended = true; engine.onEnded() }
            }
        }
        override fun queueIds() = songs.map { it.id }
        override fun index() = if (songs.isEmpty()) -1 else idx
        // Recién arrancado informa hasta 200 ms de más; luego, algo de ruido.
        override fun positionMs(): Long {
            if (!run()) return pos()
            val early = ms() - maxOf(since0, readyAt) < 900
            return pos() + if (early) random.nextLong(0, 200) else random.nextLong(-12, 12)
        }
        private var since0 = 0L
        override fun durationMs() = if (ms() >= readyAt) (songs.getOrNull(idx)?.durationSeconds ?: 0) * 1000 else 0
        override fun sounding() = run()
        override fun ready() = songs.isNotEmpty() && ms() >= readyAt && !ended
        override fun wantsPlay() = play
        override fun setQueue(songs: List<Song>, index: Int, positionMs: Long) {
            val same = this.songs.getOrNull(idx)?.id == songs[index].id
            this.songs = songs; idx = index
            if (!same) { play = false; base = positionMs; since = ms(); readyAt = ms() + load; ended = false }
        }
        override fun clear() { songs = emptyList(); play = false; base = 0; ended = false }
        override fun seek(index: Int, positionMs: Long) {
            seeks++
            readyAt = ms() + if (index != idx) load else seekLag
            idx = index; base = positionMs; since = ms(); ended = false
        }
        override fun setPlaying(playing: Boolean) {
            if (playing == play) return
            if (playing) { if (startDelay > 0) readyAt = maxOf(readyAt, ms() + startDelay); since = ms(); since0 = ms(); play = true; starts.add(ms()) } else { base = pos(); play = false }
        }
        // Como el de verdad: la velocidad se nota 300 ms después.
        private val rates = ArrayDeque<Pair<Long, Float>>()
        override fun setSpeed(speed: Float) { rates.addLast(ms() + 300 to speed) }
        override fun setRepeat(mode: Int) = Unit
    }

    private class Phone(val id: String, val player: FakePlayer, val engine: PartyEngine, val clock: () -> Long)

    /** Red de mentira: cada mensaje llega a los demás con 40-160 ms de retraso. */
    private inner class Net(val scope: CoroutineScope) {
        val phones = LinkedHashMap<String, Phone>()
        val bytes = ArrayList<String>()
        fun phone(id: String, skew: Long, load: Long = 300, seek: Long = 120): Phone {
            val clock = { ms() + skew }
            val player = FakePlayer(load, seek)
            val engine = PartyEngine(id, player, scope, clock, { ev, body -> deliver(id, ev, body.toString()) }, {})
            engine.myName = id
            player.engine = engine
            return Phone(id, player, engine, clock)
        }
        fun deliver(from: String, ev: String, text: String) {
            bytes += ev
            if (from !in phones) return
            for (p in phones.values.filter { it.id != from }) scope.launch {
                delay(random.nextLong(40, 160))
                if (p.id in phones) p.engine.onMessage(ev, JSONObject(text), p.clock())
            }
        }
        fun join(p: Phone, create: Boolean) {
            p.engine.open(create)
            phones[p.id] = p
            phones.values.forEach { q -> q.engine.setOthers(phones.keys - q.id) }
            p.engine.onConnected()
        }
        fun leave(p: Phone) {
            phones.remove(p.id); p.engine.close()
            phones.values.forEach { q -> q.engine.setOthers(phones.keys - q.id) }
        }
        fun gap(): Long = phones.values.map { it.player.pos() }.let { it.max() - it.min() }
    }

    /** Con 60 redes distintas, cada una reproducible por su número. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun sim(block: suspend (Net) -> Unit) = repeat(60) { seed ->
        random = Random(seed)
        try {
            runTest {
                virtual = { testScheduler.currentTime + 1_000_000L }
                val net = Net(backgroundScope)
                backgroundScope.launch {
                    while (true) { delay(5); net.phones.values.toList().forEach { it.player.step() } }
                }
                block(net)
            }
        } catch (e: Throwable) {
            throw AssertionError("red $seed: ${e.message}", e)
        } finally {
            virtual = null
        }
    }

    private val worst = java.util.TreeMap<String, Long>()
    private fun note(what: String, value: Long) { worst[what] = maxOf(worst[what] ?: 0L, value) }

    @Test
    fun todosJuntosConRelojesDistintos() {
        try { juntos() } finally { println("PEOR DE 60: $worst") }
    }

    private fun juntos() = sim { net ->
        val a = net.phone("aaa", 0)
        val b = net.phone("bbb", 7_300_000, load = 900, seek = 250)
        val c = net.phone("ccc", -45_000, load = 150, seek = 60)
        net.join(a, true)
        net.join(b, false); net.join(c, false)
        delay(1_500)
        assertEquals(emptyList<Song>(), b.engine.snapshot!!.queue)

        b.engine.add(listOf(song("1"), song("2"), song("3")))
        delay(1_500)
        listOf(a, b, c).forEach { assertEquals(listOf("1", "2", "3"), it.player.queueIds()) }
        assertFalse("añadir no arranca la música", a.player.play || b.player.play || c.player.play)

        b.engine.toggle()
        delay(1_500)
        val starts = net.phones.values.map { it.player.starts.last() }
        note("1 salida", starts.max() - starts.min()); note("2 play", net.gap())
        assertTrue("salida ${starts.max() - starts.min()}", starts.max() - starts.min() < 70)
        assertTrue("desfase ${net.gap()}", net.gap() < 60)

        c.engine.pause()
        delay(400)
        assertTrue(net.phones.values.none { it.player.play })
        assertTrue("pausa en el mismo punto", net.gap() < 45)
        c.engine.play()
        delay(900)
        a.engine.next()
        delay(9_000)
        note("3 salto", net.gap())
        assertTrue(net.phones.values.all { it.player.idx == 1 })
        assertTrue("desfase ${net.gap()}", net.gap() < 80)

        // Un celular se queda sin datos 2 s: se reengancha sin molestar a los demás.
        val before = a.player.seeks
        b.player.stall(2_000)
        delay(9_000)
        note("4 tras corte", net.gap())
        assertTrue("desfase ${net.gap()}", net.gap() < 80)
        assertEquals(before, a.player.seeks)

        // Quien entra tarde se engancha por donde va.
        val d = net.phone("ddd", 999_999, load = 500, seek = 150)
        net.join(d, false)
        delay(9_000)
        note("5 entra tarde", net.gap())
        assertTrue("desfase ${net.gap()}", net.gap() < 80)

        a.engine.seekTo(60_000)
        delay(9_000)
        note("6 avance", net.gap())
        assertTrue(net.gap() < 80 && a.player.pos() > 66_000)
    }

    /** Un celular lento en arrancar lo aprende: la segunda vez ya sale a la par. */
    @Test
    fun aprendeLoQueTardaEnArrancar() = sim { net ->
        val a = net.phone("aaa", 0)
        val b = net.phone("bbb", 50_000)
        b.player.startDelay = 260
        net.join(a, true); net.join(b, false)
        delay(1_500)
        a.engine.add(listOf(song("1")))
        delay(1_000)
        val log = ArrayList<String>()
        b.engine.trace = { log += "b ${ms() % 1_000_000} pos ${b.player.pos()} $it" }
        a.engine.trace = { log += "a ${ms() % 1_000_000} pos ${a.player.pos()} $it" }
        repeat(3) { a.engine.toggle(); delay(8_000); a.engine.toggle(); delay(1_500) }
        a.engine.toggle()
        delay(1_300)
        assertTrue("aprendido ${b.engine.startLag}, desfase ${net.gap()} a=${a.engine.startLag}/${a.engine.seekLag} b=${b.engine.seekLag}\n${log.filterNot { "ahora" in it }.takeLast(16).plus(log.takeLast(12)).joinToString("\n")}", net.gap() < 70)
    }

    @Test
    fun mediana() {
        val m = com.popmusic.app.player.OffsetMedian()
        listOf(100L, 101L, 99L, 9_000L, 100L).forEach(m::add)
        assertEquals(100L, m.value)
    }

    @Test
    fun soloElCreadorControla() = sim { net ->
        val host = net.phone("zzz", 5_000)
        val guest = net.phone("bbb", 0)
        net.join(host, true); net.join(guest, false)
        delay(1_200)
        assertTrue(host.engine.isHost); assertFalse(guest.engine.isHost)
        guest.engine.setHostOnly(true)
        assertFalse(guest.engine.snapshot!!.hostOnly)
        host.engine.setHostOnly(true)
        delay(300)
        assertFalse(guest.engine.canControl)

        guest.engine.add(listOf(song("1"), song("2")))
        delay(600)
        assertEquals(listOf("1", "2"), host.player.queueIds())
        guest.engine.toggle(); guest.engine.next(); guest.engine.jumpTo(1); guest.engine.addAndPlay(song("3"))
        delay(700)
        assertFalse(host.player.play); assertFalse(guest.player.play)
        assertEquals(0, host.player.idx)
        assertEquals(3, host.player.songs.size)

        host.engine.toggle()
        delay(1_200)
        assertTrue(host.player.play && guest.player.play)
        // Notificación del invitado: siguiente no hace nada; pausa solo lo calla a él.
        guest.player.seek(1, 0); guest.engine.onUserSeek(1, 0)
        delay(1_500)
        assertEquals(0, guest.player.idx); assertEquals(0, host.player.idx)
        guest.engine.onUserPlay(false)
        delay(700)
        assertTrue(host.player.play); assertFalse(guest.player.play)
        guest.engine.onUserPlay(true)
        delay(6_000)
        assertTrue("reengancha, desfase ${net.gap()}", guest.player.play && net.gap() < 100)

        // Si el creador se va, la sala no se queda sin mando.
        net.leave(host)
        delay(300)
        assertTrue(guest.engine.canControl)
        guest.engine.toggle()
        assertFalse(guest.player.play)
    }

    @Test
    fun soloSuenaLoAnadidoYAlFinalPara() = sim { net ->
        val a = net.phone("aaa", 0)
        val b = net.phone("bbb", 4_000)
        // Quien entra traía su propia música.
        b.player.songs = listOf(song("mia"), song("otra")); b.player.play = true
        net.join(a, true); net.join(b, false)
        delay(1_000)
        assertTrue(a.player.songs.isEmpty()); assertTrue(b.player.songs.isEmpty())
        // Dos personas añaden a la vez: no se pierde ninguna.
        a.engine.add(listOf(song("1", 3))); b.engine.add(listOf(song("2", 3)))
        delay(900)
        assertEquals(setOf("1", "2"), a.player.queueIds().toSet())
        assertEquals(a.player.queueIds(), b.player.queueIds())
        b.engine.toggle()
        delay(4_800)
        assertEquals(1, a.player.idx); assertEquals(1, b.player.idx)
        assertTrue(net.gap() < 90)
        delay(3_500)
        assertFalse("se acabó y para", a.engine.snapshot!!.playing)
        assertEquals(2, b.player.songs.size)
        b.engine.add(listOf(song("3", 30)))
        delay(1_800)
        assertTrue("sigue con lo nuevo", a.player.play && b.player.play && a.player.idx == 2 && b.player.idx == 2)
        // Una canción que solo falla en un celular no se la quita a los demás.
        a.engine.add(listOf(song("4", 30))); delay(400)
        b.engine.onUnavailable("4"); delay(400)
        assertEquals(4, a.player.songs.size); assertEquals(3, b.player.songs.size)
        a.engine.toggleShuffle(); delay(400)
        assertTrue(a.engine.snapshot!!.queue.map { it.id } == b.engine.snapshot!!.queue.map { it.id })
    }

    @Test
    fun soloEnLaSalaNoEspera() = sim { net ->
        val a = net.phone("aaa", 0, load = 400)
        net.join(a, true)
        a.engine.add(listOf(song("1"), song("2"))); a.engine.toggle()
        delay(700)
        assertTrue(a.player.play && a.player.pos() in 100..700)
        a.player.stall(1_500); val p = a.player.pos(); delay(2_500)
        // Lo que suena de más durante el corte no puede pasar del segundo que quedaba.
        assertTrue("sigue donde se quedó: ${a.player.pos() - p}", a.player.pos() - p < 1_300)
        a.engine.onSystemPause(); a.player.setPlaying(false); delay(600)
        assertFalse(a.player.play)
        a.engine.toggle(); delay(300)
        assertTrue(a.player.play)
    }

    /** Dos participantes de verdad por el servidor real, en una sala de prueba. */
    @Test
    fun porElServidorReal() {
        assumeTrue(System.getenv("POP_RED") == "1")
        val code = PartyClient.randomCode()
        val exec = Executors.newSingleThreadExecutor()
        val scope = CoroutineScope(exec.asCoroutineDispatcher() + Job())
        runBlocking {
            class Real(id: String, skew: Long, load: Long) {
                val client = PartyClient(BuildConfig.SUPABASE_URL, BuildConfig.SUPABASE_ANON_KEY, id)
                val player = FakePlayer(load, 120)
                var joined = false
                val engine = PartyEngine(id, player, scope, { PartyClient.monotonicMs() + skew }, client::send, {}).also { player.engine = it }
                init {
                    client.onStatus = { st -> scope.launch { if (st == PartyStatus.JOINED) { joined = true; engine.onConnected() } } }
                    client.onMessage = { e, b, t -> scope.launch { engine.onMessage(e, b, t + skew) } }
                    client.onPresence = { l -> scope.launch { engine.setOthers(l.mapTo(HashSet()) { it.id }) } }
                }
            }
            withContext(scope.coroutineContext) {
                val a = Real("test-a", 0, 300)
                val b = Real("test-b", 86_400, 700)
                a.engine.open(true); a.client.connect(code, "A", true)
                var t = ms(); while (!a.joined && ms() - t < 10_000) delay(20)
                println("REAL entrar: ${ms() - t} ms")
                b.engine.open(false); b.client.connect(code, "B", false)
                t = ms(); while (b.engine.snapshot == null && ms() - t < 10_000) delay(20)
                println("REAL recibir la sala: ${ms() - t} ms")
                delay(1_500)
                b.engine.add(listOf(song("1"), song("2"))); delay(1_500)
                assertEquals(listOf("1", "2"), a.player.queueIds())
                a.engine.toggle(); delay(2_500)
                fun gap() = abs(a.player.pos() - b.player.pos())
                println("REAL play: salida ${abs(a.player.starts.last() - b.player.starts.last())} ms, desfase ${gap()} ms")
                assertTrue("desfase ${gap()}", gap() < 90)
                b.engine.next(); delay(4_000)
                println("REAL salto: desfase ${gap()} ms, índices ${a.player.idx}/${b.player.idx}")
                assertTrue(gap() < 90 && a.player.idx == 1 && b.player.idx == 1)
                a.engine.setHostOnly(true); delay(700); b.engine.toggle(); delay(500)
                assertTrue("el invitado no pausa a los demás", a.player.play)
                a.client.disconnect(); b.client.disconnect()
            }
        }
        scope.cancel(); exec.shutdownNow()
    }

    /**
     * Entra en la sala POP_SALA de un celular real y escribe por dónde debería ir
     * la música según el reloj de ese celular. Órdenes: líneas en el archivo POP_ORDENES.
     */
    @Test
    fun participanteParaUnCelularReal() {
        val code = System.getenv("POP_SALA") ?: return assumeTrue(false)
        val orders = java.io.File(System.getenv("POP_ORDENES")!!)
        val out = java.io.File(orders.path + ".salida").apply { writeText("") }
        fun say(text: String) = out.appendText(text + "\n")
        val exec = Executors.newSingleThreadExecutor()
        val scope = CoroutineScope(exec.asCoroutineDispatcher() + Job())
        runBlocking {
            withContext(scope.coroutineContext) {
                val player = FakePlayer(300, 100)
                val client = PartyClient(BuildConfig.SUPABASE_URL, BuildConfig.SUPABASE_ANON_KEY, "prueba-pc")
                val engine = PartyEngine("prueba-pc", player, scope, PartyClient::monotonicMs, client::send, {})
                player.engine = engine
                var phone = ""
                val offsets = HashMap<String, Pair<Long, Long>>()
                client.onStatus = { st -> scope.launch { say("estado $st"); if (st == PartyStatus.JOINED) engine.onConnected() } }
                client.onMessage = { e, b, t ->
                    if (e == "pong" && b.optString("to") == "prueba-pc") {
                        val rtt = (t - b.getLong("t0")) - (b.getLong("t2") - b.getLong("t1"))
                        val off = ((b.getLong("t1") - b.getLong("t0")) + (b.getLong("t2") - t)) / 2
                        val old = offsets[b.getString("id")]
                        if (old == null || rtt < old.second) offsets[b.getString("id")] = off to rtt
                    }
                    scope.launch { engine.onMessage(e, b, t) }
                }
                client.onPresence = { l -> scope.launch { phone = l.firstOrNull()?.id.orEmpty(); engine.setOthers(l.mapTo(HashSet()) { it.id }) } }
                engine.open(false)
                client.connect(code, "Prueba PC", false)
                var read = 0
                val end = ms() + 600_000
                while (ms() < end) {
                    val lines = if (orders.exists()) orders.readLines() else emptyList()
                    for (o in lines.drop(read)) {
                        say("orden $o")
                        when (o.trim()) {
                            "alterna" -> engine.toggle()
                            "siguiente" -> engine.next()
                            "avanza" -> engine.seekTo(player.pos() + 40_000)
                            "fin" -> { client.disconnect(); scope.cancel(); exec.shutdownNow(); return@withContext }
                        }
                    }
                    read = lines.size
                    player.step()
                    val s = engine.snapshot
                    val o = offsets[phone]
                    if (s != null && o != null) {
                        val now = PartyClient.monotonicMs()
                        val base = if (s.from == "prueba-pc") now else now + o.first
                        val goal = if (s.playing && s.started) s.positionMs + base - s.at else s.positionMs
                        say("MIDE cel=${now + o.first} meta=$goal suena=${s.playing} i=${s.index} n=${s.queue.size} mio=${player.pos()} rtt=${o.second} solo=${s.hostOnly} rev=${s.rev}")
                    }
                    delay(250)
                }
            }
        }
    }
}
