package com.popmusic.app.ui.screens.party

import android.app.Application
import android.content.Context
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.Player
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.data.party.PartySession
import com.popmusic.app.data.party.PartyUiState
import com.popmusic.app.data.party.songsFromJson
import com.popmusic.app.data.party.songsToJson
import com.popmusic.app.data.recent.RecentStore
import com.popmusic.app.data.recommendations.RecommendationsRepository
import com.popmusic.app.data.youtube.YouTubeRepository
import com.popmusic.app.domain.Song
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import org.json.JSONArray
import java.text.Normalizer

/**
 * ViewModel de la sala: la conexión y la cola viven en [PartySession]
 * (a nivel de aplicación, la sala no se cierra al salir de la pantalla);
 * aquí solo se añade el estado de búsqueda para añadir canciones.
 */
class PartyViewModel(application: Application) : AndroidViewModel(application) {

    private val app = application as PoPMusicApplication
    val session: PartySession = app.partySession
    private val youtube = YouTubeRepository()

    private data class SearchState(
        val query: String = "",
        val searching: Boolean = false,
        val results: List<Song> = emptyList(),
        val completions: List<String> = emptyList(),
    )

    private val _search = MutableStateFlow(SearchState())

    private val _state = MutableStateFlow(PartyUiState())

    /** Estado combinado (sesión + búsqueda) para la UI. */
    val state: StateFlow<PartyUiState> = _state.asStateFlow()

    private var searchJob: Job? = null

    // ————————————————— Pestaña "Mi música" —————————————————

    private val recommendations = RecommendationsRepository()

    /** Playlists locales de la sala (compartidas con la sesión). */
    val library = app.libraryRepository.state

    private val _recommended = MutableStateFlow<List<Song>>(emptyList())
    val recommended: StateFlow<List<Song>> = _recommended.asStateFlow()

    private val _recLoading = MutableStateFlow(false)
    val recLoading: StateFlow<Boolean> = _recLoading.asStateFlow()

    private var recJob: Job? = null

    // ————————————————— Sugerencias por gustos (Buscar) —————————————————

    /** Las de la última vez (o de lo ya oído): hay sugerencias desde el primer momento. */
    private val _tasteSuggestions = MutableStateFlow(savedSuggestions())
    val tasteSuggestions: StateFlow<List<Song>> = _tasteSuggestions.asStateFlow()

    private val _tasteLoading = MutableStateFlow(false)
    val tasteLoading: StateFlow<Boolean> = _tasteLoading.asStateFlow()

    private var tasteJob: Job? = null
    private var tasteKey: Any? = null

    /** Mis gustos (los de este móvil): cada persona de la sala ve los suyos. */
    val taste = app.preferences.taste

    private fun queueIds(): Set<String> =
        session.state.value.snapshot?.queue?.mapTo(HashSet()) { it.id }.orEmpty()

    private val store get() = app.getSharedPreferences("party", Context.MODE_PRIVATE)

    private fun savedSuggestions(): List<Song> {
        val saved = runCatching { songsFromJson(JSONArray(store.getString("suggestions", "[]"))) }
            .getOrDefault(emptyList())
        if (saved.isNotEmpty()) return saved
        val library = app.libraryRepository.state.value
        return (RecentStore.recent(app) + library.favorites + library.playlists.flatMap { it.songs })
            .filter { it.streamUrl == null }
            .distinctBy { it.id }
            .take(60).shuffled().take(20)
    }

    /** Al abrir Salas: renueva las sugerencias, a menos que ya sean de estos gustos. */
    fun loadTasteSuggestions() {
        if (tasteJob?.isActive == true || tasteKey == taste.value) return
        fetchSuggestions(append = false)
    }

    /** Otras canciones distintas, según los gustos de quien pulsa. */
    fun refreshSuggestions() = fetchSuggestions(append = false)

    /** Añade más al final de la lista. */
    fun moreSuggestions() = fetchSuggestions(append = true)

    private fun fetchSuggestions(append: Boolean) {
        if (tasteJob?.isActive == true) return
        tasteJob = viewModelScope.launch {
            _tasteLoading.value = true
            val mine = taste.value
            val shown = _tasteSuggestions.value
            val kept = if (append) shown else emptyList()
            val first = shown.isEmpty()
            val fresh = runCatching {
                recommendations.tasteMix(
                    library = app.libraryRepository.state.value,
                    tasteGenres = mine.genres,
                    tasteArtists = mine.artists,
                    excludeIds = queueIds() + shown.map { it.id },
                    // Sin nada en pantalla se enseña lo que vaya llegando.
                    onPartial = { if (first) _tasteSuggestions.value = it },
                )
            }.onFailure { if (it is CancellationException) throw it }.getOrDefault(emptyList())
            if (fresh.isNotEmpty()) {
                tasteKey = mine
                _tasteSuggestions.value = (kept + fresh).distinctBy { it.id }
                store.edit().putString("suggestions", songsToJson(fresh).toString()).apply()
            }
            _tasteLoading.value = false
        }
    }

    /** Carga recomendaciones para la pestaña "Mi música" (una vez). */
    fun loadMyMusic() {
        if (recJob?.isActive == true) return
        recJob = viewModelScope.launch {
            _recLoading.value = true
            val queueIds: Set<String> = session.state.value.snapshot?.queue
                ?.map { it.id }
                ?.toSet()
                ?: emptySet()
            val songs = runCatching {
                recommendations.radio(app.libraryRepository.state.value, excludeIds = queueIds)
            }.getOrDefault(emptyList())
            _recommended.value = songs
            _recLoading.value = false
        }
    }

    init {
        viewModelScope.launch {
            combine(session.state, _search) { s, q ->
                s.copy(
                    searchQuery = q.query,
                    searching = q.searching,
                    searchResults = q.results,
                    completions = q.completions,
                )
            }.collect { _state.value = it }
        }
    }

    // ————————————————— Acciones de sala (delegadas) —————————————————

    fun createRoom() = session.createRoom()

    fun joinRoom(code: String) = session.joinRoom(code)

    fun leave() {
        session.leave()
        clearSearch()
    }

    fun clearError() = session.clearError()

    fun onCodeChange(code: String) = session.onCodeChange(code)

    fun togglePlay() = session.togglePlay()

    fun next() = session.next()

    fun previous() = session.previous()

    fun jumpTo(index: Int) = session.jumpTo(index)

    fun addSongs(songs: List<Song>) = session.addSongs(songs)

    // ————————————————— Aleatorio / Repetir (reproductor de la sala) —————————————————

    /** Estado del reproductor local para los botones de la sala. */
    val playerState = app.playerConnection.state
    val positionMs = app.playerConnection.positionMs

    /** Mezcla lo que falta, igual para todos. */
    fun toggleShuffle() = session.toggleShuffle()

    /** Cicla repetir: apagado → toda la cola → una sola → apagado. */
    fun cycleRepeatMode() = session.setRepeat(
        when (state.value.snapshot?.repeatMode) {
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            Player.REPEAT_MODE_ONE -> Player.REPEAT_MODE_OFF
            else -> Player.REPEAT_MODE_ALL
        },
    )

    /** Solo el creador: reservarse los controles. */
    fun setHostOnly(on: Boolean) = session.setHostOnly(on)

    // ————————————————— Búsqueda para añadir —————————————————

    /** Búsquedas ya hechas: volver a una es inmediato. */
    private val found = LinkedHashMap<String, List<Song>>()

    fun onSearchQueryChange(query: String) {
        searchJob?.cancel()
        val term = query.trim()
        if (term.isEmpty()) {
            _search.value = SearchState(query = query)
            return
        }
        found[term.lowercase()]?.let {
            _search.value = SearchState(query = query, results = it)
            return
        }
        // Lo mío que coincide sale al instante, mientras llega lo demás.
        val mine = localMatches(term)
        _search.value = _search.value.copy(
            query = query,
            searching = true,
            results = mine.ifEmpty { _search.value.results },
        )
        searchJob = viewModelScope.launch {
            delay(120)
            launch {
                val texts = runCatching { youtube.completions(term) }.getOrDefault(emptyList())
                if (_search.value.query.trim() == term) {
                    _search.value = _search.value.copy(
                        completions = texts.filterNot { it.equals(term, ignoreCase = true) }.take(6),
                    )
                }
            }
            delay(130)
            val online = runCatching { youtube.search(term) }.getOrNull()
            // Descarta respuestas que ya no son de lo escrito.
            if (_search.value.query.trim() != term) return@launch
            val results = (mine.take(3) + online.orEmpty()).distinctBy { it.id }.take(28)
            if (!online.isNullOrEmpty()) {
                found[term.lowercase()] = results
                if (found.size > 30) found.remove(found.keys.first())
            }
            _search.value = _search.value.copy(results = results, searching = false)
        }
    }

    private fun localMatches(term: String): List<Song> {
        val library = app.libraryRepository.state.value
        val needle = plain(term)
        return (library.favorites + library.playlists.flatMap { it.songs } + recents + _tasteSuggestions.value)
            .asSequence()
            .distinctBy { it.id }
            .filter { it.streamUrl == null && (needle in plain(it.title) || needle in plain(it.artist)) }
            .take(8)
            .toList()
    }

    private val recents by lazy { RecentStore.recent(app) }

    private fun plain(text: String): String =
        Normalizer.normalize(text, Normalizer.Form.NFD).replace(MARKS, "").lowercase()

    fun clearSearch() {
        searchJob?.cancel()
        _search.value = SearchState()
    }

    private companion object {
        val MARKS = Regex("\\p{M}+")
    }
}
