package com.popmusic.app.ui.screens.lyrics

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import kotlin.math.abs
import kotlinx.coroutines.delay

/**
 * Posición de la canción para la letra: avanza al ritmo de la pantalla y se
 * corrige poco a poco. La del reproductor llega a saltitos de unos
 * milisegundos y se notaban en los efectos.
 */
@Composable
internal fun rememberLyricClock(provider: () -> Long): State<Long> {
    val shown = remember { mutableLongStateOf(provider().coerceAtLeast(0L)) }
    val read by rememberUpdatedState(provider)
    LaunchedEffect(Unit) {
        var at = shown.longValue.toDouble()
        var last = 0L
        var raw = -1L
        var movedAt = 0L
        while (true) {
            var quiet = false
            withFrameNanos { now ->
                val real = read().coerceAtLeast(0L)
                if (real != raw) {
                    raw = real
                    movedAt = now
                }
                val dt = if (last == 0L) 0.0 else ((now - last) / 1e6).coerceIn(0.0, 100.0)
                last = now
                quiet = now - movedAt > 250_000_000L
                if (quiet) {
                    at = real.toDouble()
                } else {
                    at += dt
                    val off = real - at
                    at = if (abs(off) > 150) real.toDouble() else at + off * (dt / 180.0).coerceAtMost(1.0)
                }
                val value = at.toLong()
                if (shown.longValue != value) shown.longValue = value
            }
            // En pausa no hace falta mirar en cada fotograma.
            if (quiet) delay(80)
        }
    }
    return shown
}
