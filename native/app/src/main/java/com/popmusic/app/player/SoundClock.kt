@file:Suppress("UnsafeOptInUsageError")

package com.popmusic.app.player

import android.content.Context
import android.media.AudioTimestamp
import android.util.Log
import androidx.media3.exoplayer.audio.AudioOutput
import androidx.media3.exoplayer.audio.AudioOutputProvider
import androidx.media3.exoplayer.audio.AudioTrackAudioOutput
import androidx.media3.exoplayer.audio.AudioTrackAudioOutputProvider
import androidx.media3.exoplayer.audio.ForwardingAudioOutput
import androidx.media3.exoplayer.audio.ForwardingAudioOutputProvider

/** Cuándo miró Media3 por dónde va el sonido. */
object SoundClock {
    @Volatile
    private var readAt = 0L

    fun mark(nanos: Long) {
        readAt = nanos
    }

    /**
     * Antigüedad del dato: hay celulares donde Media3 solo lo refresca cada 230 ms,
     * y sin sumarla dos salas sincronizadas parecen ir y venir.
     */
    fun ageMs(): Long = ((System.nanoTime() - readAt) / 1_000_000L).takeIf { it in 0..1_000L } ?: 0L
}

/**
 * Posición exacta del sonido para las salas: sale de las marcas de tiempo del
 * altavoz (mediana de las últimas), porque la de Media3 tarda un par de segundos
 * en asentarse tras cada salto. Sin sala no cambia nada.
 */
class SoundClockProvider(context: Context, private val active: () -> Boolean) :
    ForwardingAudioOutputProvider(AudioTrackAudioOutputProvider.Builder(context).build()) {
    override fun getAudioOutput(config: AudioOutputProvider.OutputConfig): AudioOutput {
        val output = super.getAudioOutput(config)
        return if (output is AudioTrackAudioOutput) SoundClockOutput(output, active) else output
    }
}

private class SoundClockOutput(
    private val output: AudioTrackAudioOutput,
    private val active: () -> Boolean,
) : ForwardingAudioOutput(output) {
    private val median = OffsetMedian()
    private val stamp = AudioTimestamp()
    private var playing = false
    private var playedAt = 0L
    private var askedAt = 0L
    private var goodAt = 0L
    private var loggedAt = 0L

    private fun restart() {
        median.clear()
        playedAt = System.nanoTime()
        askedAt = 0L
    }

    override fun play() {
        restart()
        playing = true
        super.play()
    }

    override fun pause() {
        playing = false
        restart()
        super.pause()
    }

    override fun flush() {
        playing = false
        restart()
        super.flush()
    }

    override fun stop() {
        playing = false
        super.stop()
    }

    override fun getPositionUs(): Long {
        val reported = super.getPositionUs()
        if (!playing || !active() || output.isOffloadedPlayback) return reported
        val now = System.nanoTime()
        SoundClock.mark(now)
        // Al arrancar, a menudo; luego, de vez en cuando.
        if (now - askedAt >= if (median.full) 200_000_000L else 40_000_000L) {
            askedAt = now
            if (output.audioTrack.getTimestamp(stamp) && stamp.framePosition > 0L &&
                stamp.nanoTime > playedAt && now - stamp.nanoTime in -500_000_000L..1_000_000_000L
            ) {
                goodAt = now
                median.add(stamp.framePosition * 1_000_000L / sampleRate - stamp.nanoTime / 1_000L)
            }
        }
        val offset = median.value
        if (offset == null || now - goodAt > 2_000_000_000L) return reported
        val exact = (now / 1_000L + offset).coerceAtLeast(0L)
        if (now - loggedAt > 1_000_000_000L && Log.isLoggable("Sala", Log.DEBUG)) {
            loggedAt = now
            Log.d("Sala", "altavoz: media3 ${(reported - exact) / 1_000} ms, marcas ±${median.spread / 1_000} ms")
        }
        return exact
    }
}

/** Mediana de las últimas medidas: una marca mala suelta no la mueve. */
class OffsetMedian(private val size: Int = 9) {
    private val last = ArrayDeque<Long>()
    val full: Boolean get() = last.size >= size
    var value: Long? = null
        private set
    var spread = 0L
        private set

    fun clear() {
        last.clear()
        value = null
    }

    fun add(offset: Long) {
        if (full) last.removeFirst()
        last.addLast(offset)
        val sorted = last.sorted()
        spread = sorted.last() - sorted.first()
        if (last.size >= 3) value = sorted[last.size / 2]
    }
}
