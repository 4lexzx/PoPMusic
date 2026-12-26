package com.popmusic.app.player

import java.util.concurrent.ConcurrentHashMap
import androidx.media3.datasource.HttpDataSource
import android.os.SystemClock
import android.net.Uri
import androidx.media3.common.C
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import com.popmusic.app.core.PopCore
import kotlinx.coroutines.runBlocking
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException

/**
 * Lee las canciones de YouTube desde el motor en Rust.
 *
 * El reproductor siempre recibe la misma dirección (la página de la canción) y
 * aquí se traduce a audio en el hilo de carga: si aún no está lista, ESPERA en
 * vez de fallar. Antes se le daba la página web como si fuera audio, fallaba y
 * el reproductor pasaba de canción en canción hasta dar con una ya resuelta.
 */
class SongDataSource(
    private val urls: AudioUrlCache,
    private val localFile: (String) -> File?,
    private val other: DataSource,
) : BaseDataSource(true) {

    private var uri: Uri? = null
    private var handle = 0L
    private var delegate: DataSource? = null
    private var remaining = 0L
    private var id = ""
    private var given = 0

    override fun open(dataSpec: DataSpec): Long {
        uri = dataSpec.uri
        id = songId(dataSpec.uri) ?: return delegateTo(dataSpec)
        localFile(id)?.let { return delegateTo(dataSpec.withUri(Uri.fromFile(it))) }

        // Con esta canción el motor no pudo: se baja como lo hace Android.
        if ((plain[id] ?: 0L) > SystemClock.elapsedRealtime()) {
            return try {
                delegateTo(dataSpec.withUri(Uri.parse(address())))
            } catch (e: HttpDataSource.InvalidResponseCodeException) {
                urls.invalidate(id)
                throw e
            }
        }

        transferInitializing(dataSpec)
        given = 0
        handle = PopCore.open(urls.key(id), dataSpec.position)
        if (handle == 0L) throw IOException("No se pudo abrir la caché de audio")
        remaining = await { PopCore.length(handle) } - dataSpec.position
        if (dataSpec.length != C.LENGTH_UNSET.toLong()) remaining = minOf(remaining, dataSpec.length)
        transferStarted(dataSpec)
        return remaining
    }

    private fun delegateTo(spec: DataSpec): Long {
        delegate = other
        return other.open(spec)
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        delegate?.let { return it.read(buffer, offset, length) }
        if (length == 0) return 0
        if (remaining <= 0L) return C.RESULT_END_OF_INPUT
        val max = minOf(length.toLong(), remaining).toInt()
        val count = await { PopCore.read(handle, buffer, offset, max).toLong() }.toInt()
        if (count < 0) return C.RESULT_END_OF_INPUT
        remaining -= count
        bytesTransferred(count)
        return count
    }

    /** Repite [ask] mientras el motor espera datos, dándole la dirección si la pide. */
    private inline fun await(ask: () -> Long): Long {
        while (true) {
            if (Thread.interrupted()) throw InterruptedIOException()
            when (val answer = ask()) {
                PopCore.WAIT -> Unit
                PopCore.FAILED -> giveUp("No llega el audio de YouTube")
                PopCore.NEED_URL -> giveUrl()
                else -> return answer
            }
        }
    }

    private fun giveUrl() {
        // Si ya se le dio una y la vuelve a pedir, es que caducó.
        if (given > 0) urls.invalidate(id)
        if (given++ > 2) giveUp("YouTube no entrega el audio")
        PopCore.setUrl(handle, address())
    }

    /** El próximo intento con esta canción va por el otro camino. */
    private fun giveUp(why: String): Nothing {
        plain[id] = SystemClock.elapsedRealtime() + PLAIN_MS
        throw IOException(why)
    }

    private fun address(): String {
        return try {
            urls.get(id) ?: run {
                // Al pasar varias seguidas solo se busca la última: las demás
                // se cancelan durante esta pausa.
                if (!urls.isLoading(id)) Thread.sleep(SKIP_SETTLE_MS)
                runBlocking { urls.url(id, forPlayer = true) }
            }
        } catch (e: InterruptedException) {
            throw InterruptedIOException()
        }
    }

    override fun getUri(): Uri? = uri

    override fun close() {
        uri = null
        delegate?.close()
        delegate = null
        if (handle != 0L) {
            PopCore.close(handle)
            handle = 0L
            transferEnded()
        }
    }

    class Factory(
        private val urls: AudioUrlCache,
        private val localFile: (String) -> File?,
        private val other: DataSource.Factory,
    ) : DataSource.Factory {
        override fun createDataSource(): DataSource =
            SongDataSource(urls, localFile, other.createDataSource())
    }

    /** Lo que no tiene arreglo falla ya; lo demás se reintenta sin cambiar de canción. */
    class RetryPolicy : DefaultLoadErrorHandlingPolicy(4) {
        override fun getRetryDelayMsFor(info: LoadErrorHandlingPolicy.LoadErrorInfo): Long =
            when (info.exception) {
                is SongUnavailableException, is YouTubeBusyException -> C.TIME_UNSET
                else -> super.getRetryDelayMsFor(info)
            }
    }

    companion object {
        private const val SKIP_SETTLE_MS = 120L
        private const val PLAIN_MS = 10L * 60_000L

        /** Canciones que se bajan sin el motor, y hasta cuándo. */
        private val plain = ConcurrentHashMap<String, Long>()

        /** Id del vídeo si la dirección es la de una canción de YouTube. */
        fun songId(uri: Uri): String? =
            if (uri.host?.endsWith("youtube.com") == true) uri.getQueryParameter("v") else null
    }
}
