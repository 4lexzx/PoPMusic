package com.popmusic.app.player

import android.content.Context
import android.os.SystemClock
import android.util.Log
import com.popmusic.app.core.PopCore
import com.popmusic.app.data.youtube.NewPipeDownloader
import com.popmusic.app.data.youtube.YouTubeRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject
import org.schabi.newpipe.extractor.exceptions.ContentNotAvailableException
import org.schabi.newpipe.extractor.exceptions.ReCaptchaException
import org.schabi.newpipe.extractor.exceptions.SignInConfirmNotBotException
import java.io.File
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap

/** El vídeo no existe, es privado o está restringido: reintentar no sirve. */
class SongUnavailableException(cause: Throwable) : IOException("Esta canción no está disponible", cause)

/** YouTube ha frenado las peticiones: ninguna canción nueva se podrá resolver. */
class YouTubeBusyException(cause: Throwable) :
    IOException("YouTube está limitando las peticiones. Prueba en unos minutos", cause)

/**
 * Único lugar donde se averigua la dirección de audio de una canción.
 *
 * Todos (reproductor, precarga y listas) comparten la misma petición en vuelo
 * por canción, y las direcciones se guardan en disco hasta que caducan.
 */
class AudioUrlCache(
    context: Context,
    /** Vídeo de una canción que llegó de la PC sin él. */
    private val videoFor: suspend (String) -> String?,
) {

    private val file = File(context.filesDir, "audio_urls.json")
    private val entries = ConcurrentHashMap<String, Entry>()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val youtube = YouTubeRepository()
    private val inFlight = ConcurrentHashMap<String, Deferred<String>>()
    private val prefs = context.getSharedPreferences("popmusic_prefs", Context.MODE_PRIVATE)
    private val wanted = ArrayDeque<String>()
    private var warmers = 0
    private val warmed = ArrayDeque<Long>()

    /** Última vez que apareció una canción: con la lista moviéndose no se pide nada. */
    @Volatile
    private var lastSeen = 0L
    private var touched: Job? = null
    private var persistJob: Job? = null

    /** Hasta cuándo no se precarga nada porque YouTube está frenando. */
    @Volatile
    private var quietUntil = 0L

    /** Desde cuándo espera el reproductor una dirección: lo demás se aparta. */
    @Volatile
    private var playerWaiting = 0L

    init {
        load()
        PopCore.init(File(context.cacheDir, "audio").path, CACHE_BYTES, NewPipeDownloader.USER_AGENT)
    }

    private fun quality() = prefs.getString("audio_quality", "alta") ?: "alta"

    /** Nombre de la canción en la caché de audio (cada calidad es otro archivo). */
    fun key(videoId: String): String = quality().let { if (it == "alta") videoId else "$videoId.$it" }

    fun isQuiet(): Boolean = SystemClock.elapsedRealtime() < quietUntil

    /** Dirección vigente ya conocida, sin usar la red. */
    fun get(videoId: String): String? {
        val key = key(videoId)
        val entry = entries[key] ?: return null
        if (System.currentTimeMillis() > entry.until) {
            entries.remove(key)
            return null
        }
        return entry.url
    }

    fun invalidate(videoId: String) {
        if (entries.remove(key(videoId)) != null) persist()
    }

    /** Dirección de audio; si ya se está pidiendo, espera a esa misma petición. */
    suspend fun url(videoId: String, forPlayer: Boolean = false): String {
        get(videoId)?.let { return it }
        if (forPlayer) playerWaiting = SystemClock.elapsedRealtime()
        val quality = quality()
        val key = key(videoId)
        val job = inFlight.computeIfAbsent(key) {
            scope.async {
                try {
                    val start = SystemClock.elapsedRealtime()
                    youtube.audioUrl(realId(videoId), quality).also {
                        Log.d("SkipPerf", "url $videoId ${SystemClock.elapsedRealtime() - start} ms")
                        entries[key] = Entry(it, expiry(it))
                        persist()
                    }
                } catch (e: ContentNotAvailableException) {
                    throw SongUnavailableException(e)
                } catch (e: SignInConfirmNotBotException) {
                    throw busy(e)
                } catch (e: ReCaptchaException) {
                    throw busy(e)
                }
            }
        }
        job.invokeOnCompletion { inFlight.remove(key, job) }
        try {
            return job.await()
        } finally {
            if (forPlayer) playerWaiting = 0L
        }
    }

    private suspend fun realId(id: String): String =
        if (VIDEO_ID.matches(id)) id
        else videoFor(id) ?: throw SongUnavailableException(IOException("Sin vídeo para $id"))

    private fun busy(cause: Exception): YouTubeBusyException {
        Log.w(TAG, "YouTube limita las peticiones: precargas en pausa")
        quietUntil = SystemClock.elapsedRealtime() + QUIET_MS
        return YouTubeBusyException(cause)
    }

    /**
     * Averigua por adelantado las canciones que se están viendo en pantalla.
     * De una en una, solo las últimas y con la lista quieta: pedir todo lo que
     * pasaba al bajar hacía que YouTube frenara también lo que se quería oír.
     */
    fun warm(ids: Collection<String>) {
        lastSeen = SystemClock.elapsedRealtime()
        synchronized(wanted) {
            ids.take(WARM_MAX).reversed().forEach { id ->
                if (VIDEO_ID.matches(id)) {
                    wanted.remove(id)
                    wanted.addFirst(id)
                }
            }
            while (wanted.size > WARM_MAX) wanted.removeLast()
            repeat(minOf(WARM_WORKERS - warmers, wanted.size)) {
                warmers++
                scope.launch { warmLoop() }
            }
        }
    }

    /** El dedo está sobre esta canción: se prepara ya, antes de que lo levante. */
    fun touch(videoId: String) {
        if (!VIDEO_ID.matches(videoId) || isQuiet() || PopCore.ready(key(videoId)) > 0) return
        touched?.cancel()
        touched = scope.launch { runCatching { fetchStart(videoId) } }
    }

    fun isLoading(videoId: String): Boolean = inFlight.containsKey(key(videoId))

    /** Dirección y primeros segundos: con eso suena nada más tocarla. */
    private suspend fun fetchStart(videoId: String) {
        val address = url(videoId)
        PopCore.prepare(key(videoId), address, 6_000L)
    }

    private suspend fun warmLoop() {
        while (true) {
            val still = SystemClock.elapsedRealtime() - lastSeen
            if (still < WARM_DELAY_MS) {
                delay(WARM_DELAY_MS - still)
                continue
            }
            if (SystemClock.elapsedRealtime() - playerWaiting < 10_000L) {
                delay(500)
                continue
            }
            val id = synchronized(wanted) {
                wanted.removeFirstOrNull().also { if (it == null) warmers-- }
            } ?: return
            if (isQuiet() || PopCore.ready(key(id)) > 0) continue
            if (get(id) == null) {
                val now = SystemClock.elapsedRealtime()
                while (warmed.isNotEmpty() && now - warmed.first() > BUDGET_MS) warmed.removeFirst()
                // Agotado el cupo solo se prepara lo que se toca.
                if (warmed.size >= BUDGET) continue
                warmed.addLast(now)
            }
            runCatching { fetchStart(id) }
        }
    }

    private fun persist() {
        synchronized(wanted) {
            if (persistJob?.isActive == true) return
            persistJob = scope.launch {
                delay(2_000)
                val now = System.currentTimeMillis()
                runCatching {
                    val json = JSONObject()
                    entries.forEach { (id, entry) ->
                        if (entry.until > now) {
                            json.put(id, JSONObject().put("url", entry.url).put("until", entry.until))
                        }
                    }
                    file.writeText(json.toString())
                }.onFailure { Log.w(TAG, "No se pudo guardar la caché de direcciones", it) }
            }
        }
    }

    private fun load() {
        if (!file.exists()) return
        val now = System.currentTimeMillis()
        runCatching {
            val json = JSONObject(file.readText())
            json.keys().forEach { id ->
                val item = json.optJSONObject(id) ?: return@forEach
                val url = item.optString("url")
                val until = item.optLong("until")
                if (url.isNotBlank() && until > now) entries[id] = Entry(url, until)
            }
        }.onFailure { Log.w(TAG, "No se pudo leer la caché de direcciones", it) }
    }

    /** Las direcciones dicen cuándo caducan; se dejan 10 min de margen. */
    private fun expiry(url: String): Long {
        val seconds = EXPIRE.find(url)?.groupValues?.get(1)?.toLongOrNull()
        return seconds?.let { it * 1000L - 600_000L } ?: (System.currentTimeMillis() + 4 * 3_600_000L)
    }

    private data class Entry(val url: String, val until: Long)

    private companion object {
        const val TAG = "AudioUrlCache"
        const val CACHE_BYTES = 400L * 1024L * 1024L
        const val QUIET_MS = 20L * 60L * 1000L
        const val WARM_MAX = 6
        const val WARM_WORKERS = 1
        const val WARM_DELAY_MS = 700L
        const val BUDGET = 14
        const val BUDGET_MS = 5L * 60L * 1000L
        val VIDEO_ID = Regex("[A-Za-z0-9_-]{11}")
        val EXPIRE = Regex("[?&]expire=(\\d+)")
    }
}
