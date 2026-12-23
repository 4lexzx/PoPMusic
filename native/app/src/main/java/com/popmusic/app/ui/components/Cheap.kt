package com.popmusic.app.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import com.popmusic.app.ui.theme.LocalReduceMotion
import com.popmusic.app.ui.theme.WavyShape
import kotlinx.coroutines.delay

/**
 * Dibuja el contenido [times] veces más pequeño y lo amplía: para fondos de
 * manchas difuminadas se ve igual y cuesta una fracción.
 */
fun Modifier.lowRes(times: Int): Modifier = layout { measurable, constraints ->
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val small = measurable.measure(
        Constraints.fixed((width / times).coerceAtLeast(1), (height / times).coerceAtLeast(1)),
    )
    layout(width, height) {
        small.placeWithLayer(0, 0) {
            scaleX = width.toFloat() / small.width
            scaleY = height.toFloat() / small.height
            transformOrigin = TransformOrigin(0f, 0f)
            compositingStrategy = CompositingStrategy.Offscreen
        }
    }
}

/**
 * Fondo "galleta" del botón de play: gira mientras suena y es un círculo en
 * pausa. La forma se calcula una vez y solo se rota la capa, a ~30 fps.
 */
@Composable
fun WavyDisc(isPlaying: Boolean, color: Color, modifier: Modifier = Modifier) {
    val indent by animateFloatAsState(
        targetValue = if (isPlaying) 0.08f else 0f,
        animationSpec = tween(durationMillis = 300, easing = LinearEasing),
        label = "wavyIndent",
    )
    val angle = remember { mutableFloatStateOf(0f) }
    val still = LocalReduceMotion.current || !isPlaying
    LaunchedEffect(still) {
        if (still) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) {
            delay(28)
            withFrameNanos { now ->
                angle.floatValue = (angle.floatValue + (now - last) / 1e9f * 45f) % 360f
                last = now
            }
        }
    }
    Box(
        modifier
            .graphicsLayer {
                rotationZ = angle.floatValue
                shape = WavyShape(lobes = 9, indent = indent)
                clip = true
            }
            .background(color),
    )
}
