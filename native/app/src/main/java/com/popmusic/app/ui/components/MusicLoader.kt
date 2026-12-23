package com.popmusic.app.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.sin

/** Espera de toda la app: cuatro barras de ecualizador que suben en ola. */
@Composable
fun MusicLoader(
    modifier: Modifier = Modifier,
    size: Dp = 32.dp,
    color: Color = Color.White,
) {
    val time = rememberInfiniteTransition(label = "musicLoader").animateFloat(
        initialValue = 0f,
        targetValue = 6.2832f,
        animationSpec = infiniteRepeatable(tween(1_000, easing = LinearEasing)),
        label = "wave",
    )
    // El tiempo se lee al dibujar: no recompone nada.
    Canvas(modifier.size(size)) {
        val w = this.size.width / 7f
        repeat(4) { i ->
            val level = 0.5f + 0.5f * sin(time.value - i * 0.9f)
            val h = this.size.height * (0.24f + 0.56f * level)
            drawRoundRect(
                color.copy(alpha = color.alpha * (0.55f + 0.45f * level)),
                Offset(i * w * 2f, (this.size.height - h) / 2f),
                Size(w, h),
                CornerRadius(w / 2f),
            )
        }
    }
}
