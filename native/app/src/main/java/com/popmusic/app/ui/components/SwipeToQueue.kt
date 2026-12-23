package com.popmusic.app.ui.components

import android.widget.Toast
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.domain.Song
import com.popmusic.app.ui.theme.Ink
import kotlinx.coroutines.launch

/** Deslizar una canción a la derecha la añade a la cola. */
@Composable
fun SwipeToQueue(song: Song, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val offset = remember(song.id) { Animatable(0f) }
    var armed by remember(song.id) { mutableStateOf(false) }
    val limit = with(LocalDensity.current) { 76.dp.toPx() }
    Box(
        modifier.draggable(
            orientation = Orientation.Horizontal,
            state = rememberDraggableState { delta ->
                // Pasado el punto de soltar, cuesta más.
                val next = (offset.value + delta * if (offset.value > limit) 0.25f else 0.9f)
                    .coerceIn(0f, limit * 1.6f)
                if ((next >= limit) != armed) {
                    armed = !armed
                    if (armed) haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                }
                scope.launch { offset.snapTo(next) }
            },
            onDragStopped = {
                if (armed) {
                    armed = false
                    val app = context.applicationContext as? PoPMusicApplication
                    app?.playerConnection?.addToQueue(listOf(song))
                    Toast.makeText(context, "Añadida a la cola", Toast.LENGTH_SHORT).show()
                }
                scope.launch { offset.animateTo(0f, spring(0.75f, 420f)) }
            },
        ),
    ) {
        Icon(
            Icons.AutoMirrored.Rounded.PlaylistAdd,
            null,
            Modifier
                .align(Alignment.CenterStart)
                .padding(start = 22.dp)
                .size(24.dp)
                .graphicsLayer {
                    val t = (offset.value / limit).coerceIn(0f, 1f)
                    alpha = t
                    scaleX = if (armed) 1.25f else 0.6f + 0.4f * t
                    scaleY = scaleX
                },
            tint = Ink,
        )
        Box(Modifier.graphicsLayer { translationX = offset.value }) { content() }
    }
}
