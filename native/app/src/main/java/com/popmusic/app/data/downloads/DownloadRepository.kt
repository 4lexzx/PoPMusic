package com.popmusic.app.data.downloads

import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.update
import com.popmusic.app.player.YouTubeBusyException
import com.popmusic.app.player.SongUnavailableException
import com.popmusic.app.player.AudioUrlCache
import com.popmusic.app.core.PopCore
import android.widget.Toast
import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.util.Log
import com.popmusic.app.data.library.LibraryRepository
import com.popmusic.app.data.prefs.AppPreferences
import com.popmusic.app.domain.Song
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import java.io.File
import java.util.concurrent.ConcurrentHashMap

/**
 * Descarga el audio de una canción a almacenamiento privado de la app
 * y lo registra en la biblioteca como "Descargas".
 */
class DownloadRepository(
    context: Context,
    private val library: LibraryRepository,
    private val preferences: AppPreferences,
    /** Direcciones compartidas con el reproductor: lo que suena ya la tiene. */
    private val audioUrls: () -> AudioUrlCache,
) {

    private val appContext = context.applicationContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val active = ConcurrentHashMap.newKeySet<String>()
    private val queue = Semaphore(MAX_PARALLEL_DOWNLOADS)

    init {
        library.downloadsDir.listFiles()
            ?.filter { it.name.endsWith(".part") }
            ?.forEach { runCatching { it.delete() } }
    }

    private val _progress = MutableStateFlow<Map<String, Float>>(emptyMap())
    val progress: StateFlow<Map<String, Float>> = _progress.asStateFlow()

    fun isDownloading(songId: String): Boolean = songId in active

    fun isDownloaded(songId: String): Boolean = library.isDownloaded(songId)

    /** Comprueba si el dispositivo está en Wi-Fi (o Ethernet). */
    fun isOnWifi(): Boolean {
        val manager = appContext.getSystemService(Context.CONNECTIVITY_SERVICE)
            as? ConnectivityManager ?: return true
        val network = manager.activeNetwork ?: return false
        val caps = manager.getNetworkCapabilities(network) ?: return false
        return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
    }

    fun localFileFor(songId: String): File? =
        library.downloadsDir.listFiles()
            ?.firstOrNull { it.isFile && it.name.startsWith("$songId.") && !it.name.endsWith(".part") }

    /**
     * Encola la descarga. Devuelve false cuando está bloqueada por la
     * preferencia "solo Wi-Fi" o porque ya existe.
     */
    fun download(song: Song): Boolean {
        if (library.isDownloaded(song.id)) return true
        if (preferences.playback.value.downloadWifiOnly && !isOnWifi()) return false
        if (!active.add(song.id)) return true
        // Ya: el botón cambia en cuanto se toca, antes de saber la dirección.
        report(song.id, 0f)

        scope.launch {
            try {
                queue.withPermit {
                    var lastError: Throwable? = null
                    // Reintentos: las URLs de googlevideo caducan y la conexión
                    // puede resetearse a mitad de stream (SocketException).
                    for (attempt in 1..MAX_ATTEMPTS) {
                        try {
                            downloadNow(song)
                            lastError = null
                            break
                        } catch (t: Throwable) {
                            lastError = t
                            Log.w(TAG, "Intento $attempt/$MAX_ATTEMPTS fallido (${song.id})", t)
                            cleanPartFiles(song.id)
                            if (t is SongUnavailableException || t is YouTubeBusyException) break
                            if (attempt < MAX_ATTEMPTS) delay(RETRY_DELAY_MS)
                        }
                    }
                    lastError?.let {
                        Log.e(TAG, "Fallo al descargar ${song.id}", it)
                        warn("No se pudo descargar «${song.title}»")
                    }
                }
            } finally {
                active.remove(song.id)
                _progress.update { it - song.id }
            }
        }
        return true
    }

    private fun cleanPartFiles(songId: String) {
        library.downloadsDir.listFiles()
            ?.filter { it.name.startsWith("$songId.") && it.name.endsWith(".part") }
            ?.forEach { runCatching { it.delete() } }
    }

    private fun report(songId: String, value: Float) = _progress.update { it + (songId to value) }

    private suspend fun warn(message: String) = withContext(Dispatchers.Main) {
        Toast.makeText(appContext, message, Toast.LENGTH_SHORT).show()
    }

    /** Lo baja el motor en Rust con varias conexiones, aprovechando lo ya oído. */
    private suspend fun downloadNow(song: Song) {
        if (library.isDownloaded(song.id)) return
        val urls = audioUrls()
        val direct = song.streamUrl
        val key = if (direct != null) "pod-" + Integer.toHexString(direct.hashCode()) else urls.key(song.id)
        suspend fun address() = direct ?: urls.url(song.id)

        PopCore.download(key, if (PopCore.ready(key) == 2) "" else address())
        var renewed = false
        while (true) {
            val value = PopCore.progress(key)
            if (value >= 1f) break
            if (value == PopCore.NEED_URL.toFloat() && !renewed && direct == null) {
                // La dirección caducó: se pide otra y sigue donde iba.
                renewed = true
                urls.invalidate(song.id)
                PopCore.download(key, address())
            } else if (value < 0f) {
                PopCore.export(key, "")
                urls.invalidate(song.id)
                error("Descarga interrumpida")
            } else {
                report(song.id, value)
            }
            delay(60)
        }
        report(song.id, 1f)

        val extension = when {
            direct != null -> "mp3"
            PopCore.format(key) in WEBM -> "webm"
            else -> "m4a"
        }
        val partFile = File(library.downloadsDir, "${song.id}.$extension.part")
        val finalFile = File(library.downloadsDir, "${song.id}.$extension")
        if (!PopCore.export(key, partFile.path)) error("No se pudo guardar")
        if (finalFile.exists()) finalFile.delete()
        if (!partFile.renameTo(finalFile)) error("No se pudo guardar")
        library.addDownload(song)
        Log.d(TAG, "Descargada ${song.id} -> ${finalFile.name} (${finalFile.length()} bytes)")
    }

    private companion object {
        const val TAG = "Downloads"
        val WEBM = setOf("249", "250", "251", "171", "600")
        const val MAX_PARALLEL_DOWNLOADS = 3
        const val MAX_ATTEMPTS = 3
        const val RETRY_DELAY_MS = 2_000L
    }
}
