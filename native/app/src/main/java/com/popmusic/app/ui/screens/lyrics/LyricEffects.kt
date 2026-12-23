package com.popmusic.app.ui.screens.lyrics

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import com.popmusic.app.domain.LyricLine
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.sin

/** Cómo se anima la línea que se está cantando. Todos siguen la voz palabra por palabra. */
enum class LyricEffect(val key: String, val label: String) {
    KARAOKE("karaoke", "Karaoke"),
    GLOW("brillo", "Brillo"),
    BOUNCE("rebote", "Rebote"),
    WAVE("ola", "Ola"),
    NEON("neon", "Neón"),
    ZOOM("zoom", "Zoom"),
    TYPE("escribir", "Escribir"),
    RAINBOW("arcoiris", "Arcoíris"),
    SPARKS("chispas", "Chispas"),
    FALL("caida", "Caída"),
    APPEAR("aparecer", "Aparecer"),
    LINE("linea", "Por línea"),
    ;

    companion object {
        fun of(key: String): LyricEffect = entries.firstOrNull { it.key == key } ?: KARAOKE
    }
}

private class PlacedWord(
    val layout: TextLayoutResult,
    val at: Offset,
    val start: Long,
    val end: Long,
    val seed: Int,
)

private class PlacedLine(val words: List<PlacedWord>, val height: Float)

/**
 * Línea que se canta. Las palabras se miden una sola vez y la animación solo
 * vuelve a DIBUJAR (la posición se lee dentro del Canvas): no hay
 * recomposición ni medidas por fotograma.
 */
@Composable
fun SungLine(
    line: LyricLine,
    next: LyricLine?,
    effect: LyricEffect,
    position: State<Long>,
    style: TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val measurer = rememberTextMeasurer(0)
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val width = constraints.maxWidth
        val placed = remember(line, next, style, width) {
            val whole = measurer.measure(line.text, style, constraints = Constraints(maxWidth = width))
            var from = 0
            val words = wordsFor(line, next).mapNotNull { word ->
                val text = word.text.trim()
                val i = line.text.indexOf(text, from)
                if (text.isEmpty() || i < 0) return@mapNotNull null
                from = i + text.length
                val row = whole.getLineForOffset(i)
                PlacedWord(
                    layout = measurer.measure(text, style, softWrap = false, maxLines = 1),
                    at = Offset(whole.getHorizontalPosition(i, true), whole.getLineTop(row)),
                    start = word.startMs,
                    end = word.endMs,
                    seed = i,
                )
            }
            PlacedLine(words, whole.size.height.toFloat())
        }
        val height = with(LocalDensity.current) { placed.height.toDp() }
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(height)
                .semantics { contentDescription = line.text },
        ) {
            val now = position.value
            placed.words.forEach { drawWord(it, effect, now, color) }
        }
    }
}

private const val DIM = 0.32f

/** Arranque rápido y final suave. */
private fun easeOut(x: Float) = 1f - (1f - x).pow(3)

private fun DrawScope.drawWord(w: PlacedWord, effect: LyricEffect, now: Long, color: Color) {
    val p = ((now - w.start).toFloat() / (w.end - w.start).coerceAtLeast(1L)).coerceIn(0f, 1f)
    // Entrada (se adelanta 60 ms para que el golpe coincida con la voz) y salida.
    val since = (now - w.start + 60L).toFloat()
    val enter = easeOut((since / 260f).coerceIn(0f, 1f))
    val leave = ((now - w.end).toFloat() / 420f).coerceIn(0f, 1f)
    val active = enter * (1f - leave)
    val height = w.layout.size.height.toFloat()
    val width = w.layout.size.width.toFloat()
    val held = ((w.end - w.start - 350L) / 900f).coerceIn(0f, 1f)

    when (effect) {
        LyricEffect.LINE -> drawText(w.layout, color, w.at)

        LyricEffect.KARAOKE -> sweep(w, p, color, color.copy(alpha = DIM))

        LyricEffect.GLOW -> {
            val glow = active * (0.45f + 0.55f * held * p)
            drawText(
                w.layout,
                color.copy(alpha = DIM + (1f - DIM) * enter),
                w.at,
                shadow = if (glow > 0.02f) Shadow(color.copy(alpha = glow), blurRadius = height * (0.25f + 0.35f * glow)) else null,
            )
        }

        LyricEffect.BOUNCE -> {
            val t = (since / 380f).coerceIn(0f, 1f)
            moved(w, dy = -sin(t * PI.toFloat()) * height * 0.2f, scale = 1f + 0.06f * active) {
                sweep(w, p, color, color.copy(alpha = DIM))
            }
        }

        LyricEffect.WAVE -> {
            val phase = now / 210f - w.at.x / (height * 1.3f)
            moved(w, dy = sin(phase) * height * 0.09f * (0.35f + 0.65f * active)) {
                sweep(w, p, color, color.copy(alpha = DIM))
            }
        }

        LyricEffect.NEON -> {
            val tint = if ((w.seed / 3) % 2 == 0) NEON_PINK else NEON_BLUE
            // Parpadeo de tubo al encenderse.
            val blink = if (since in 0f..180f && (since / 36f).toInt() % 2 == 1) 0.45f else 1f
            val on = enter * blink
            drawText(
                w.layout,
                lerp(color.copy(alpha = 0.22f), lerp(tint, Color.White, 0.62f), on),
                w.at,
                shadow = if (on > 0.05f) Shadow(tint.copy(alpha = on * (0.55f + 0.45f * active)), blurRadius = height * 0.42f) else null,
            )
        }

        LyricEffect.ZOOM -> moved(w, scale = 1f + (0.16f + 0.1f * held) * active) {
            drawText(w.layout, color.copy(alpha = DIM + (1f - DIM) * enter), w.at)
        }

        LyricEffect.TYPE -> if (now >= w.start) {
            // Se escribe letra a letra a lo largo de la palabra cantada.
            val letters = w.layout.layoutInput.text.length
            val shown = (p * letters + 1f).toInt().coerceAtMost(letters)
            val x = if (shown == letters) width else w.layout.getHorizontalPosition(shown, true)
            clipRect(w.at.x, w.at.y, w.at.x + x, w.at.y + height) { drawText(w.layout, color, w.at) }
            if (now < w.end) {
                drawRect(color, Offset(w.at.x + x + 3.dp.toPx(), w.at.y + height * 0.2f), Size(3.dp.toPx(), height * 0.62f))
            }
        }

        LyricEffect.RAINBOW -> {
            val hue = (w.at.x / size.width * 200f + w.at.y / height * 60f + now / 14f) % 360f
            sweep(w, p, Color.hsv(hue, 0.55f, 1f), color.copy(alpha = DIM))
        }

        LyricEffect.SPARKS -> {
            sweep(w, p, color, color.copy(alpha = DIM))
            sparks(w, now, width, height, color)
        }

        LyricEffect.FALL -> {
            val t = (since / 340f).coerceIn(0f, 1f)
            // Un pequeño rebote al llegar.
            val drop = if (t < 0.7f) (t / 0.7f).pow(2) else 1f - 0.14f * sin((t - 0.7f) / 0.3f * PI.toFloat())
            if (t > 0f) {
                moved(w, dy = -(1f - drop) * height * 0.9f) {
                    drawText(w.layout, color.copy(alpha = (t * 2f).coerceAtMost(1f)), w.at)
                }
            }
        }

        LyricEffect.APPEAR -> moved(w, dy = (1f - enter) * height * 0.12f, scale = 0.94f + 0.06f * enter) {
            drawText(w.layout, color.copy(alpha = 0.1f + 0.9f * enter), w.at)
        }
    }
}

private inline fun DrawScope.moved(w: PlacedWord, dy: Float = 0f, scale: Float = 1f, crossinline draw: DrawScope.() -> Unit) {
    val center = Offset(w.at.x + w.layout.size.width / 2f, w.at.y + w.layout.size.height / 2f)
    withTransform({
        translate(0f, dy)
        scale(scale, scale, center)
    }) { draw() }
}

/** La palabra se llena de izquierda a derecha con el borde difuminado. */
private fun DrawScope.sweep(w: PlacedWord, p: Float, on: Color, off: Color) {
    when {
        p <= 0f -> drawText(w.layout, off, w.at)

        p >= 1f -> drawText(w.layout, on, w.at)

        else -> {
            val width = w.layout.size.width.toFloat()
            val soft = w.layout.size.height * 0.22f
            val x = p * (width + soft)
            drawText(
                w.layout,
                Brush.horizontalGradient(listOf(on, off), startX = x - soft, endX = x),
                w.at,
                alpha = 1f,
            )
        }
    }
}

private fun DrawScope.sparks(w: PlacedWord, now: Long, width: Float, height: Float, color: Color) {
    val life = 620f
    val step = 70L
    val last = minOf(now, w.end)
    var born = w.start
    var n = 0
    while (born <= last) {
        val age = (now - born) / life
        if (age in 0f..1f) {
            val r = abs(sin((w.seed * 31 + n) * 12.9898f) * 43758.547f) % 1f
            val r2 = abs(sin((w.seed * 17 + n) * 78.233f) * 12543.12f) % 1f
            val at = (born - w.start).toFloat() / (w.end - w.start).coerceAtLeast(1L)
            val x = w.at.x + width * at + (r - 0.5f) * height * 1.3f * age
            val y = w.at.y + height * 0.35f - height * (0.4f + 0.7f * r2) * age + height * 0.7f * age * age
            drawCircle(
                lerp(SPARK, color, r2 * 0.6f).copy(alpha = 1f - age),
                radius = (1f + 2f * r) * density * (1f - 0.5f * age),
                center = Offset(x, y),
            )
        }
        born += step
        n++
    }
}

/** Pausa instrumental: tres puntos que respiran y se encienden según avanza. */
@Composable
fun PauseDots(start: Long, end: Long, position: State<Long>, color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.fillMaxWidth().height(34.dp)) {
        val now = position.value
        val p = ((now - start).toFloat() / (end - start).coerceAtLeast(1L)).coerceIn(0f, 1f)
        val breath = 1f + 0.12f * sin(now / 520f)
        repeat(3) { i ->
            val on = (p * 3f - i).coerceIn(0f, 1f)
            drawCircle(
                color.copy(alpha = 0.28f + 0.72f * on),
                radius = 5.dp.toPx() * breath * (0.9f + 0.2f * on),
                center = Offset((8 + i * 20).dp.toPx(), size.height / 2f),
            )
        }
    }
}

private val NEON_PINK = Color(0xFFFF5FC4)
private val NEON_BLUE = Color(0xFF5CC8FF)
private val SPARK = Color(0xFFFFD27A)
