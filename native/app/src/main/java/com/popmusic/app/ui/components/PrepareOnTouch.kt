package com.popmusic.app.ui.components

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import com.popmusic.app.PoPMusicApplication

/**
 * Empieza a preparar la canción al apoyar el dedo, sin esperar a que se
 * levante. Si el dedo se mueve es que se está bajando por la lista.
 */
@Composable
fun Modifier.prepareOnTouch(songId: String?): Modifier {
    if (songId == null) return this
    val app = LocalContext.current.applicationContext as? PoPMusicApplication ?: return this
    return pointerInput(songId) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            val moved = withTimeoutOrNull(HOLD_MS) {
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.first()
                    if (!change.pressed) return@withTimeoutOrNull false
                    if ((change.position - down.position).getDistance() > viewConfiguration.touchSlop) {
                        return@withTimeoutOrNull true
                    }
                }
                @Suppress("UNREACHABLE_CODE") false
            }
            if (moved != true) app.audioUrlCache.touch(songId)
        }
    }
}

private const val HOLD_MS = 45L
