package com.popmusic.app.data.cloud

import android.app.Activity
import android.app.Application
import android.os.Bundle
import android.util.Log
import com.popmusic.app.BuildConfig
import com.popmusic.app.core.PopCore
import com.popmusic.app.data.auth.AuthRepository
import com.popmusic.app.data.library.LibraryRepository
import com.popmusic.app.data.library.LibraryState
import com.popmusic.app.data.prefs.AppPreferences
import com.popmusic.app.data.prefs.TasteSettings
import com.popmusic.app.data.youtube.YouTubeRepository
import com.popmusic.app.domain.Playlist
import com.popmusic.app.domain.Song
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.abs

/**
 * La misma biblioteca en la PC y el celular al entrar con la misma cuenta.
 * Las reglas (qué gana, cómo se juntan las listas) están en Rust,
 * `pc/src/cloud.rs`, y son las mismas en los dos; aquí solo se traduce.
 */
class CloudSync(
    private val app: Application,
    private val library: LibraryRepository,
    private val auth: AuthRepository,
    private val preferences: AppPreferences,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val file = File(app.filesDir, "nube.json")
    private val videos = app.getSharedPreferences("cloud_videos", 0)
    private val youtube = YouTubeRepository()
    private val lock = Mutex()
    private val searching = Mutex()
    private val keys = ConcurrentHashMap<String, String>()
    private val missing = ConcurrentHashMap.newKeySet<String>()
    private var finder: Job? = null

    @Volatile
    private var visible = 0
    private var fullAt = 0L

    private val _status = MutableStateFlow("Se sincroniza con tu PC")
    val status: StateFlow<String> = _status.asStateFlow()

    @OptIn(FlowPreview::class)
    fun start() {
        if (!auth.configured) return
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) {
                // Al volver a la app, lo primero es lo que cambió en la PC.
                if (visible++ == 0 && auth.session.value != null) scope.launch { sync() }
            }

            override fun onActivityStopped(activity: Activity) {
                visible--
            }

            override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
            override fun onActivityResumed(activity: Activity) = Unit
            override fun onActivityPaused(activity: Activity) = Unit
            override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
            override fun onActivityDestroyed(activity: Activity) = Unit
        })
        scope.launch {
            // Lo de aquí sube enseguida.
            combine(
                auth.session.map { it?.userId }.distinctUntilChanged(),
                library.state.map { it.favorites to it.playlists }.distinctUntilChanged(),
                preferences.taste,
            ) { user, _, _ -> user }
                .debounce(500)
                .collect { user -> if (user != null) sync() }
        }
        scope.launch {
            // Lo de la PC se mira cada pocos segundos, con la app a la vista.
            while (true) {
                delay(PULL_MS)
                if (visible > 0 && auth.session.value != null) sync()
            }
        }
    }

    fun now() {
        fullAt = 0L
        scope.launch { sync() }
    }

    private suspend fun sync() = lock.withLock {
        try {
            repeat(3) { if (pass()) return@withLock }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(TAG, "No se pudo sincronizar", e)
            _status.value = "No se pudo sincronizar. Toca para reintentar"
        }
    }

    /** Una pasada; falso si la biblioteca cambió mientras tanto. */
    private suspend fun pass(): Boolean {
        val session = auth.freshSession()
        if (session == null) {
            _status.value = "Sin conexión con la nube. Toca para reintentar"
            return true
        }
        // Las pasadas rutinarias duran un instante: no se anuncian.
        if (_status.value != UP_TO_DATE) _status.value = "Sincronizando…"
        val from = library.state.value
        val taste = preferences.taste.value
        val full = System.currentTimeMillis() - fullAt > FULL_MS
        val state = runCatching { JSONObject(file.readText()) }.getOrDefault(JSONObject())
        val ask = JSONObject()
            .put("url", BuildConfig.SUPABASE_URL.trim())
            .put("key", BuildConfig.SUPABASE_ANON_KEY.trim())
            .put("token", session.accessToken)
            .put("user", session.userId)
            .put("state", state)
            .put("full", full)
            .put("items", items(from, taste))
        val out = JSONObject(PopCore.cloudSync(ask.toString()))
        out.optString("error").takeIf { it.isNotBlank() }?.let {
            Log.w(TAG, "La nube no respondió: $it")
            _status.value =
                if (it == "sesion") "Vuelve a iniciar sesión para sincronizar" else "$it. Toca para reintentar"
            return true
        }
        val switched = out.optBoolean("switched")
        if (switched) {
            // La música de la otra cuenta queda guardada aparte.
            library.exportJson()?.let { File(app.filesDir, "biblioteca-${state.optString("user")}.json").writeText(it) }
        }
        val changes = out.getJSONArray("changes")
        if (switched || changes.length() > 0) {
            if (preferences.taste.value != taste) return false
            val base = if (switched) from.copy(favorites = emptyList(), playlists = emptyList()) else from
            if (!library.applyCloud(from, merge(base, changes))) return false
            applyTaste(changes)
        }
        val part = File(file.path + ".part")
        part.writeText(out.getJSONObject("state").toString())
        part.renameTo(file)
        if (full) fullAt = System.currentTimeMillis()
        Log.d(TAG, "Al día: ${out.optInt("pushed")} subidos, ${changes.length()} recibidos")
        _status.value = UP_TO_DATE
        findVideos()
        return true
    }

    // ---------------------------------------------------------------- formato

    private fun key(song: Song): String = song.cloudKey
        ?: keys.getOrPut("${song.title}\n${song.artist}") { PopCore.cloudKey(song.title, song.artist) }

    private fun encode(song: Song): JSONObject = JSONObject()
        .put("key", key(song))
        .put("title", song.title)
        .put("artist", song.artist)
        .put("ms", song.durationSeconds * 1000L)
        .put("cover", song.thumbnailUrl.orEmpty())
        .apply { if (isVideo(song.id)) put("yt", song.id) else put("pc", song.id) }

    private fun encode(taste: TasteSettings): JSONObject = JSONObject()
        .put("genres", JSONArray(taste.genres.sorted()))
        .put("artists", JSONArray(taste.artists))
        .put("podcast", taste.podcast)
        .put("podcastTopics", JSONArray(taste.podcastTopics.sorted()))

    private fun applyTaste(changes: JSONArray) {
        val data = (0 until changes.length()).map(changes::getJSONObject)
            .lastOrNull { it.getString("kind") == "taste" }?.optJSONObject("data") ?: return
        fun list(name: String) = data.optJSONArray(name)
            ?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty()
        preferences.updateTaste {
            TasteSettings(
                genres = list("genres").toSet(),
                artists = list("artists"),
                podcast = data.optBoolean("podcast"),
                podcastTopics = list("podcastTopics").toSet(),
                completed = true,
            )
        }
    }

    private fun items(state: LibraryState, taste: TasteSettings): JSONArray {
        val items = JSONArray()
        fun add(kind: String, id: String, data: JSONObject) {
            items.put(JSONObject().put("kind", kind).put("id", id).put("data", data))
        }
        // `n`: 0 es la última que se añadió (aquí van al final; en la PC, al principio).
        state.favorites.forEachIndexed { i, song ->
            add("favorite", key(song), encode(song).put("n", state.favorites.lastIndex - i))
        }
        state.playlists.forEach { list ->
            val data = JSONObject()
                .put("name", list.name)
                .put("songs", JSONArray().apply { list.songs.forEach { put(encode(it)) } })
            if (list.external.isNotEmpty() || list.syncTarget != null) {
                data.put(
                    "extra",
                    JSONObject().put("external", JSONObject(list.external as Map<*, *>)).put("syncTarget", list.syncTarget),
                )
            }
            add("playlist", list.id, data)
        }
        if (taste.genres.isNotEmpty() || taste.artists.isNotEmpty() || taste.podcastTopics.isNotEmpty()) {
            add("taste", "gustos", encode(taste))
        }
        return items
    }

    private fun song(v: JSONObject, known: Map<String, Song>): Song {
        val key = v.optString("key")
        known[key]?.let { return it }
        val source = v.optString("pc")
        val video = v.optString("yt").ifBlank { videos.getString(source, null).orEmpty() }
        return Song(
            id = video.ifBlank { source.ifBlank { "nube:$key" } },
            title = v.optString("title"),
            artist = v.optString("artist"),
            durationSeconds = v.optLong("ms") / 1000L,
            thumbnailUrl = v.optString("cover").ifBlank { null }
                ?: video.ifBlank { null }?.let { "https://i.ytimg.com/vi/$it/hqdefault.jpg" },
            cloudKey = key,
        )
    }

    private fun merge(base: LibraryState, changes: JSONArray): LibraryState {
        val known = HashMap<String, Song>()
        (base.favorites + base.playlists.flatMap { it.songs }).forEach { known.putIfAbsent(key(it), it) }
        val favorites = LinkedHashMap<String, Song>()
        base.favorites.forEach { favorites[key(it)] = it }
        val lists = LinkedHashMap<String, Playlist>()
        base.playlists.forEach { lists[it.id] = it }

        (0 until changes.length()).map(changes::getJSONObject)
            // De la más antigua a la más nueva.
            .sortedByDescending { it.optJSONObject("data")?.optInt("n") ?: 0 }
            .forEach { change ->
                if (change.getString("kind") == "taste") return@forEach
                val id = change.getString("id")
                val data = change.optJSONObject("data")
                val map = if (change.getString("kind") == "favorite") favorites else lists
                when {
                    data == null -> map.remove(id)
                    map === favorites -> favorites[id] = song(data, known)
                    else -> {
                        val extra = data.optJSONObject("extra")
                        val songs = data.optJSONArray("songs") ?: JSONArray()
                        lists[id] = Playlist(
                            id = id,
                            name = data.optString("name"),
                            songs = (0 until songs.length()).map { song(songs.getJSONObject(it), known) }.distinctBy { it.id },
                            external = extra?.optJSONObject("external")
                                ?.let { e -> e.keys().asSequence().associateWith(e::getString) }.orEmpty(),
                            // Una lista de la PC no se publica sola en YouTube.
                            syncTarget = if (extra == null && id !in lists) "NONE"
                            else extra?.takeIf { !it.isNull("syncTarget") }?.optString("syncTarget")?.ifBlank { null },
                        )
                    }
                }
            }
        return base.copy(
            favorites = favorites.values.distinctBy { it.id },
            playlists = lists.values.toList(),
        )
    }

    // ---------------------------------------------------------------- vídeos

    /** Busca el vídeo de una canción guardada en la PC; null si no lo hay. */
    suspend fun videoFor(id: String): String? = searching.withLock {
        videos.getString(id, null)?.let { return@withLock it }
        val state = library.state.value
        val song = (state.favorites.asSequence() + state.playlists.asSequence().flatMap { it.songs })
            .firstOrNull { it.id == id } ?: return@withLock null
        val found = youtube.search("${song.artist} ${song.title}").take(8)
        val key = key(song)
        val near = found.filter { song.durationSeconds <= 0 || abs(it.durationSeconds - song.durationSeconds) <= 12 }
        val best = near.firstOrNull { key(it) == key } ?: near.firstOrNull() ?: found.firstOrNull { key(it) == key }
            ?: return@withLock null
        videos.edit().putString(id, best.id).apply()
        library.replaceSong(id, best.id)
        best.id
    }

    /** Las que aún no tienen vídeo se buscan despacio, para que YouTube no frene. */
    private fun findVideos() {
        if (finder?.isActive == true) return
        finder = scope.launch {
            while (true) {
                val state = library.state.value
                val next = (state.favorites + state.playlists.flatMap { it.songs })
                    .firstOrNull { !isVideo(it.id) && it.id !in missing } ?: return@launch
                val ok = runCatching { videoFor(next.id) }
                    .onFailure { if (it is CancellationException) throw it }
                    .getOrElse { return@launch }
                if (ok == null) missing += next.id
                delay(2_500)
            }
        }
    }

    companion object {
        private const val TAG = "CloudSync"
        private const val UP_TO_DATE = "Al día con tu PC"
        private const val PULL_MS = 8_000L
        private const val FULL_MS = 3_600_000L
        private val VIDEO = Regex("[A-Za-z0-9_-]{11}")

        /** Falso en lo que llegó de la PC y aún no tiene vídeo. */
        fun isVideo(id: String): Boolean = VIDEO.matches(id)
    }
}
