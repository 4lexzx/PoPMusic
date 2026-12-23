package com.popmusic.app.ui.screens.lyrics

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.popmusic.app.domain.LyricLine
import com.popmusic.app.ui.theme.Ink

/**
 * Línea de letra: la que se canta se anima palabra por palabra con el efecto
 * elegido; las demás son texto fijo que se atenúa según la distancia.
 * Tocarla lleva la canción a ese punto.
 */
@Composable
fun PopLyricLine(
    line: LyricLine,
    next: LyricLine?,
    isCurrent: Boolean,
    distance: Int,
    position: State<Long>,
    typography: TextStyle,
    textColor: Color = Ink,
    translation: String? = null,
    effect: LyricEffect = LyricEffect.KARAOKE,
    onClick: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val targetAlpha = when {
        isCurrent -> 1f
        distance == 1 -> 0.50f
        distance == 2 -> 0.36f
        else -> 0.26f
    }
    val animatedAlpha by animateFloatAsState(
        targetValue = targetAlpha,
        animationSpec = tween(300),
        label = "lineAlpha",
    )
    val scale by animateFloatAsState(
        targetValue = if (isCurrent) 1f else 0.88f,
        animationSpec = spring(dampingRatio = 0.72f, stiffness = 180f),
        label = "lineScale",
    )

    Column(
        modifier = modifier
            .fillMaxWidth()
            .then(
                if (onClick != null) {
                    Modifier.clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        onClick = onClick,
                    )
                } else {
                    Modifier
                },
            )
            .graphicsLayer {
                transformOrigin = TransformOrigin(0f, 0.5f)
                alpha = animatedAlpha
                scaleX = scale
                scaleY = scale
            },
        horizontalAlignment = Alignment.Start,
    ) {
        if (line.isInstrumental || line.text.isBlank()) {
            PauseDots(
                start = line.timeMs,
                end = next?.timeMs ?: (line.timeMs + 8_000L),
                position = position,
                color = textColor,
            )
        } else if (isCurrent) {
            SungLine(
                line = line,
                next = next,
                effect = effect,
                position = position,
                style = typography.copy(fontWeight = FontWeight.ExtraBold),
                color = textColor,
            )
        } else {
            Text(
                text = line.text,
                style = typography,
                // Mismo grosor que al cantarse: así no salta de tamaño.
                fontWeight = FontWeight.ExtraBold,
                color = textColor,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        if (!translation.isNullOrBlank()) {
            Text(
                text = translation,
                style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                color = textColor.copy(alpha = 0.8f),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp),
            )
        }
    }
}
