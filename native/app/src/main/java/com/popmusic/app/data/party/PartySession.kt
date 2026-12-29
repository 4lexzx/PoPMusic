package com.popmusic.app.data.party

import android.content.Context
import android.util.Log
import com.popmusic.app.BuildConfig
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.domain.Song
import com.popmusic.app.player.PlayerConnection
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import java.util.UUID

/** Estado de la sala para la UI (conexión + cola + participantes + errores). */
data class PartyUiState(
    val status: PartyStatus = PartyStatus.IDLE,
    /** Código de la sala activa (en minúsculas para el topic, visible en mayúsculas). */
    val code: String = "",
    /** Participantes de la sala (yo incluido). */
    val participants: List<PartyParticipant> = emptyList(),
    val snapshot: PartySnapshot? = null,
    val error: String? = null,
    /** true cuando el código unido no corresponde a ninguna sala con gente. */
    val roomMissing: Boolean = false,
    /**
     * true mientras haya sala abierta (aunque esté reconectando): la UI
     * muestra la sala y solo el botón "Salir" la cierra.
     */
    val inRoom: Boolean = false,
    /** Lo que muestra el botón: la sala suena y este celular también. */
    val playing: Boolean = false,
    val isHost: Boolean = false,
    /** false = el creador se reservó los controles y no soy yo. */
    val canControl: Boolean = true,
    /** Ids recién añadidos a la cola (para el check temporizado). */
    val justAdded: Set<String> = emptySet(),
    // — Búsqueda para añadir (la rellena el ViewModel de la pantalla) —
    val searchQuery: String = "",
    val searching: Boolean = false,
    val searchResults: List<Song> = emptyList(),
    /** Textos para completar lo que se escribe. */
    val completions: List<String> = emptyList(),
)

/**
 * Sesión de sala a nivel de aplicación: salir de la pantalla NO la cierra,
 * solo el botón "Salir" o cerrar la app. Une la conexión ([PartyClient]), el
 * motor que mantiene a todos en el mismo segundo ([PartyEngine]) y el
 * reproductor ([PlayerConnection]).
 */
class PartySession(private val app: PoPMusicApplication) {

    private val connection: PlayerConnection = app.playerConnection

    /** Fijo por instalación: si el creador vuelve a entrar, sigue siendo el creador. */
    private val myId: String = app.getSharedPreferences("party", Context.MODE_PRIVATE).let { prefs ->
        prefs.getString("id", null) ?: UUID.randomUUID().toString().take(8)
            .also { prefs.edit().putString("id", it).apply() }
    }
    private val client = PartyClient(BuildConfig.SUPABASE_URL, BuildConfig.SUPABASE_ANON_KEY, myId)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val engine = PartyEngine(
        myId = myId,
        player = connection.room,
        scope = scope,
        clock = PartyClient::monotonicMs,
        send = client::send,
        onChange = ::publishRoom,
    )

    private val _state = MutableStateFlow(PartyUiState())
    val state: StateFlow<PartyUiState> = _state.asStateFlow()

    /** Sala abierta: el reproductor obedece a la sala. */
    val active: Boolean get() = _state.value.inRoom

    private var addClearJob: Job? = null
    private var missingJob: Job? = null

    /** Crece en cada entrada o salida: descarta avisos de la sala anterior. */
    private var visit = 0

    init {
        // adb shell setprop log.tag.Sala DEBUG
        if (Log.isLoggable("Sala", Log.DEBUG)) engine.trace = { Log.d("Sala", it) }
        val prefs = app.getSharedPreferences("party", Context.MODE_PRIVATE)
        engine.seekLag = prefs.getLong("seek_ms", engine.seekLag)
        engine.startLag = prefs.getLong("start_ms", engine.startLag)
        engine.onLags = {
            prefs.edit().putLong("seek_ms", engine.seekLag).putLong("start_ms", engine.startLag).apply()
        }
        client.onStatus = { status -> onMain { onStatus(status) } }
        client.onMessage = { event, body, at -> onMain { engine.onMessage(event, body, at) } }
        client.onPresence = { participants ->
            onMain {
                engine.setOthers(participants.mapTo(HashSet()) { it.id })
                publishParticipants(participants)
            }
        }
        client.onRoomMissing = { onMain { fail("No hay conexión con la sala. Inténtalo de nuevo.") } }
        client.onError = { message ->
            onMain { _state.value = _state.value.copy(error = message, status = PartyStatus.ERROR) }
        }
    }

    private fun onMain(block: () -> Unit) {
        val from = visit
        scope.launch { if (from == visit) block() }
    }

    private fun onStatus(status: PartyStatus) {
        val wasIn = _state.value.inRoom
        _state.value = _state.value.copy(
            status = status,
            error = if (status == PartyStatus.ERROR) _state.value.error else null,
            roomMissing = false,
            // La sala sigue abierta aunque la conexión parpadee: solo la
            // cierra el botón "Salir" (IDLE) o un rechazo al entrar (ERROR).
            inRoom = when (status) {
                PartyStatus.JOINED -> true
                PartyStatus.ERROR, PartyStatus.IDLE -> false
                else -> wasIn
            },
        )
        if (status == PartyStatus.JOINED) {
            if (!wasIn) connection.enterRoom(engine)
            engine.onConnected()
            publishParticipants(client.currentParticipants())
        } else if (wasIn && !_state.value.inRoom) {
            engine.close()
            connection.leaveRoom()
        }
    }

    private fun publishRoom() {
        val snapshot = engine.snapshot
        _state.value = _state.value.copy(
            snapshot = snapshot,
            playing = snapshot?.playing == true && !engine.held,
            isHost = engine.isHost,
            canControl = engine.canControl,
        )
    }

    private fun fail(message: String) {
        close()
        _state.value = _state.value.copy(roomMissing = true, status = PartyStatus.ERROR, error = message)
    }

    private fun close() {
        missingJob?.cancel()
        client.disconnect()
        visit++
        engine.close()
        if (_state.value.inRoom) connection.leaveRoom()
        _state.value = _state.value.copy(
            status = PartyStatus.IDLE,
            participants = emptyList(),
            snapshot = null,
            justAdded = emptySet(),
            inRoom = false,
            playing = false,
        )
    }

    // ————————————————— Acciones de sala —————————————————

    fun createRoom() {
        close()
        val code = PartyClient.randomCode()
        _state.value = _state.value.copy(code = code, roomMissing = false, error = null)
        engine.myName = displayName()
        // Sala nueva = sin canciones: solo suena lo que se añada.
        engine.open(create = true)
        client.connect(code, displayName(), isCreate = true, avatarUrl = myAvatarUrl())
    }

    fun joinRoom(code: String) {
        val clean = code.trim()
        if (clean.length < 4) {
            _state.value = _state.value.copy(error = "El código debe tener al menos 4 caracteres.")
            return
        }
        close()
        _state.value = _state.value.copy(code = clean.lowercase(), roomMissing = false, error = null)
        engine.myName = displayName()
        engine.open(create = false)
        client.connect(clean, displayName(), isCreate = false, avatarUrl = myAvatarUrl())
        // Quien está dentro contesta enseguida; si no hay nadie, no hay sala.
        missingJob = scope.launch {
            _state.first { it.status == PartyStatus.JOINED }
            delay(6_000)
            if (engine.snapshot != null) return@launch
            if (client.currentParticipants().isEmpty()) fail("No se encontró esa sala. Revisa el código.")
            else engine.adoptEmpty()
        }
    }

    fun leave() {
        close()
        _state.value = _state.value.copy(code = "", error = null, roomMissing = false)
    }

    fun clearError() {
        _state.value = _state.value.copy(error = null, roomMissing = false)
        if (_state.value.code.isBlank()) {
            _state.value = _state.value.copy(status = PartyStatus.IDLE)
        }
    }

    /** Actualiza el código escrito sin intentar conectar todavía. */
    fun onCodeChange(code: String) {
        if (code.length > 8) return
        _state.value = _state.value.copy(code = code, error = null, roomMissing = false)
    }

    // ————————————————— Controles compartidos —————————————————

    fun togglePlay() = engine.toggle()

    fun setPlaying(playing: Boolean) = engine.onUserPlay(playing)

    fun next() = engine.next()

    fun previous() = engine.previous()

    fun seekTo(positionMs: Long) = engine.seekTo(positionMs)

    /** Salta a una canción de la cola compartida. */
    fun jumpTo(index: Int) = engine.jumpTo(index)

    fun toggleShuffle() = engine.toggleShuffle()

    fun setRepeat(mode: Int) = engine.setRepeat(mode)

    /** Solo el creador: reservarse play, pausa y saltos. */
    fun setHostOnly(on: Boolean) = engine.setHostOnly(on)

    /** Añade canciones (de la sala o de mi biblioteca) a la cola compartida. */
    fun addSongs(songs: List<Song>) {
        if (songs.isEmpty()) return
        engine.add(songs)
        markJustAdded(songs.map { it.id })
    }

    /** Se tocó una canción en otra pantalla: entra ella, no su lista. */
    fun addAndPlay(song: Song) {
        engine.addAndPlay(song)
        if (!engine.canControl) markJustAdded(listOf(song.id))
    }

    // ————————————————— Interno —————————————————

    /** Participantes (los demás + yo) para mostrar "N escuchando". */
    private fun publishParticipants(others: List<PartyParticipant>) {
        if (_state.value.status != PartyStatus.JOINED) return
        val me = PartyParticipant(id = MY_ID, name = displayName(), avatarUrl = myAvatarUrl())
        _state.value = _state.value.copy(participants = listOf(me) + others)
    }

    private fun markJustAdded(ids: List<String>) {
        addClearJob?.cancel()
        _state.value = _state.value.copy(justAdded = _state.value.justAdded + ids)
        addClearJob = scope.launch {
            delay(1_600)
            _state.value = _state.value.copy(justAdded = emptySet())
        }
    }

    fun displayName(): String {
        val email = app.authRepository.session.value?.email.orEmpty()
        val raw = app.preferences.nickname.value
            .ifBlank { email.substringBefore("@") }
            .ifBlank { "Invitado" }
        return raw.take(16)
    }

    /** Foto de la cuenta actual, para mostrarla en las burbujas de la sala. */
    private fun myAvatarUrl(): String? =
        app.authRepository.session.value?.avatarUrl?.takeIf { it.isNotBlank() }

    companion object {
        /** Id sintético de "yo" en la lista de participantes. */
        private const val MY_ID = "me"
    }
}
