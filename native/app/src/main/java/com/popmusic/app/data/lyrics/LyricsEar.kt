package com.popmusic.app.data.lyrics

import android.media.MediaCodec
import android.media.MediaDataSource
import android.media.MediaExtractor
import android.media.MediaFormat
import android.os.Process
import android.util.Log
import com.popmusic.app.core.PopCore
import java.io.File
import java.io.RandomAccessFile
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

/** Los primeros [limit] bytes de un archivo: lo que ya está bajado. */
class PartialFile(file: File, private val limit: Long) : MediaDataSource() {
    private val input = RandomAccessFile(file, "r")

    @Synchronized
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= limit) return -1
        input.seek(position)
        return input.read(buffer, offset, minOf(size.toLong(), limit - position).toInt())
    }

    override fun getSize(): Long = limit
    override fun close() = input.close()
}

/** Decodifica una canción con calma, sin que se oiga, para medir su letra. */
object LyricsEar {

    /** Con minuto y medio sobra para saberlo. */
    private const val ENOUGH_US = 150_000_000L

    /** Milisegundos que hay que correr [lines], o NaN si no está claro. */
    suspend fun offset(source: MediaDataSource, lines: String): Double = withContext(Dispatchers.IO) {
        val priority = Process.getThreadPriority(Process.myTid())
        Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND)
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        var ear = 0L
        try {
            extractor.setDataSource(source)
            val track = (0 until extractor.trackCount).first {
                extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME).orEmpty().startsWith("audio/")
            }
            extractor.selectTrack(track)
            val format = extractor.getTrackFormat(track)
            codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME)!!)
            codec.configure(format, null, null, 0)
            codec.start()
            val info = MediaCodec.BufferInfo()
            var fed = false
            var pcm = ShortArray(0)
            while (true) {
                coroutineContext.ensureActive()
                if (!fed) {
                    val i = codec.dequeueInputBuffer(5_000)
                    if (i >= 0) {
                        val n = extractor.readSampleData(codec.getInputBuffer(i)!!, 0)
                        if (n < 0 || extractor.sampleTime > ENOUGH_US) {
                            codec.queueInputBuffer(i, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                            fed = true
                        } else {
                            codec.queueInputBuffer(i, 0, n, extractor.sampleTime, 0)
                            extractor.advance()
                        }
                    }
                }
                val o = codec.dequeueOutputBuffer(info, 5_000)
                if (o < 0) continue
                if (info.size > 0) {
                    if (ear == 0L) {
                        val out = codec.outputFormat
                        val rate = out.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                        val channels = out.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                        ear = PopCore.earOpen(rate, channels)
                        // Lo que el decodificador se salta al empezar también cuenta.
                        val gap = (info.presentationTimeUs.coerceIn(0L, 1_000_000L) * rate / 1_000_000L).toInt() * channels
                        if (gap > 0) PopCore.earPush(ear, ShortArray(gap), gap)
                    }
                    val shorts = codec.getOutputBuffer(o)!!.apply {
                        position(info.offset)
                        limit(info.offset + info.size)
                    }.order(java.nio.ByteOrder.nativeOrder()).asShortBuffer()
                    val n = shorts.remaining()
                    if (pcm.size < n) pcm = ShortArray(n)
                    shorts.get(pcm, 0, n)
                    PopCore.earPush(ear, pcm, n)
                }
                codec.releaseOutputBuffer(o, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
            }
            PopCore.earClose(ear, lines).also { ear = 0L }
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w("LyricsEar", "No se pudo escuchar la canción", e)
            Double.NaN
        } finally {
            if (ear != 0L) PopCore.earClose(ear, "")
            runCatching { codec?.release() }
            runCatching { extractor.release() }
            runCatching { source.close() }
            Process.setThreadPriority(priority)
        }
    }
}
