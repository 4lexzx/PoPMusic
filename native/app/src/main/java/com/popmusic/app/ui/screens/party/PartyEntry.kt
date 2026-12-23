package com.popmusic.app.ui.screens.party

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import com.popmusic.app.ui.components.MusicLoader
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.OnInk
import com.popmusic.app.ui.theme.Surface3
import kotlin.math.cos
import kotlin.math.sin

internal const val CODE_LENGTH = 7

/** Código dentro de un texto pegado: vale también la invitación entera. */
internal fun codeIn(text: String): String? =
    Regex("\\b[A-Za-z0-9]{$CODE_LENGTH}\\b").findAll(text).lastOrNull()?.value

/** Una casilla por letra del código. */
@Composable
internal fun CodeBoxes(code: String, onChange: (String) -> Unit, onDone: () -> Unit) {
    BasicTextField(
        value = code,
        onValueChange = { text -> onChange(text.filter { it.isLetterOrDigit() }.take(CODE_LENGTH)) },
        singleLine = true,
        cursorBrush = SolidColor(Color.Transparent),
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.Characters,
            autoCorrectEnabled = false,
            imeAction = ImeAction.Go,
        ),
        keyboardActions = KeyboardActions(onGo = { onDone() }),
        decorationBox = {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                repeat(CODE_LENGTH) { i ->
                    val shape = RoundedCornerShape(12.dp)
                    val here = i == code.length.coerceAtMost(CODE_LENGTH - 1)
                    Box(
                        Modifier
                            .weight(1f)
                            .height(52.dp)
                            .clip(shape)
                            .background(Surface3)
                            .border(1.5.dp, if (here) Ink.copy(alpha = 0.6f) else Color.Transparent, shape),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            code.getOrNull(i)?.uppercase().orEmpty(),
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.Bold,
                            color = Ink,
                        )
                    }
                }
            }
        },
    )
}

/** Tres oyentes girando alrededor de la misma música. */
@Composable
internal fun Listeners(active: Boolean) {
    val turn by rememberInfiniteTransition(label = "sala").animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(tween(if (active) 4_000 else 26_000, easing = LinearEasing)),
        label = "giro",
    )
    val ring = Ink.copy(alpha = 0.10f)
    Box(Modifier.size(200.dp), contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val stroke = Stroke(1.5.dp.toPx())
            drawCircle(ring, 48.dp.toPx(), style = stroke)
            drawCircle(ring, 76.dp.toPx(), style = stroke)
        }
        Box(Modifier.size(64.dp).clip(CircleShape).background(Ink), contentAlignment = Alignment.Center) {
            MusicLoader(size = 26.dp, color = OnInk)
        }
        repeat(3) { i ->
            Box(
                Modifier
                    .graphicsLayer {
                        val angle = Math.toRadians(turn + i * 120.0)
                        val radius = 76.dp.toPx()
                        translationX = (cos(angle) * radius).toFloat()
                        translationY = (sin(angle) * radius).toFloat()
                    }
                    .size(40.dp)
                    .clip(CircleShape)
                    .background(Surface3)
                    .border(1.dp, Ink.copy(alpha = 0.12f), CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Rounded.Headphones, null, Modifier.size(19.dp), tint = Ink)
            }
        }
    }
}
