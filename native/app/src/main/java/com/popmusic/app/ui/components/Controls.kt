package com.popmusic.app.ui.components

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.Download
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.LinearEasing
import com.popmusic.app.ui.theme.rememberTouched
import com.popmusic.app.ui.theme.LocalLiquidGlassEnabled
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.LocalReduceMotion
import com.popmusic.app.ui.theme.OnInk
import com.popmusic.app.ui.theme.Surface3
import kotlinx.coroutines.delay
import kotlin.math.sin

/**
 * Superficie de botones y tarjetas: plana por defecto. Solo con el ajuste
 * "Cristal líquido" toma luz arriba y borde de vidrio.
 */
@Composable
fun Modifier.panel(shape: Shape, strength: Float = 1f): Modifier {
    val ink = Ink
    if (!LocalLiquidGlassEnabled.current) return background(ink.copy(alpha = 0.10f * strength), shape)
    return this
        .background(
            Brush.verticalGradient(
                listOf(ink.copy(alpha = 0.17f * strength), ink.copy(alpha = 0.07f * strength)),
            ),
            shape,
        )
        .border(
            1.dp,
            Brush.verticalGradient(
                listOf(ink.copy(alpha = 0.30f * strength), ink.copy(alpha = 0.05f * strength)),
            ),
            shape,
        )
}

/** Igual que [panel] pero opaca: para lo que flota encima de listas. */
fun Modifier.solidPanel(shape: Shape): Modifier = background(Surface3, shape)

/**
 * Botón redondo. Al pulsarlo vibra apenas, se ilumina, se encoge y sus esquinas se cierran un poco;
 * [active] lo rellena con [accent].
 */
@Composable
fun GlassButton(
    icon: ImageVector,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 46.dp,
    iconSize: Dp = 22.dp,
    active: Boolean = false,
    accent: Color = Ink,
    /** Sin relleno mientras no esté activo. */
    bare: Boolean = false,
    enabled: Boolean = true,
    content: (@Composable () -> Unit)? = null,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by rememberTouched(interaction)
    val still = LocalReduceMotion.current
    val scale by animateFloatAsState(
        if (pressed && !still) 0.88f else 1f,
        spring(dampingRatio = 0.5f, stiffness = 700f),
        label = "press",
    )
    val corner by animateFloatAsState(if (pressed && !still) 0.32f else 0.5f, spring(stiffness = 700f), label = "corner")
    val fill by animateColorAsState(
        when {
            active -> accent
            pressed -> Ink.copy(alpha = 0.22f)
            else -> accent.copy(alpha = 0f)
        },
        tween(if (pressed) 40 else 220),
        label = "fill",
    )
    val tint by animateColorAsState(if (active) OnInk else Ink, tween(220), label = "tint")
    val shape = RoundedCornerShape((corner * 100).toInt())
    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .size(size)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .clip(shape)
            .then(if (bare) Modifier else Modifier.panel(shape))
            .background(fill, shape)
            .clickable(interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick),
    ) {
        if (content != null) {
            content()
        } else {
            Icon(icon, contentDescription, Modifier.size(iconSize), tint = tint)
        }
    }
}

/**
 * Línea de tiempo: lo que ya sonó es una onda del color de la carátula que
 * avanza mientras hay música y se aplana en pausa; lo que falta, una línea fina.
 */
@Composable
fun SongTimeline(
    durationMs: Long,
    positionProvider: () -> Long,
    isPlaying: Boolean,
    accent: Color,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
    /** Más baja y sin los tiempos. */
    compact: Boolean = false,
) {
    val position by rememberUpdatedState(positionProvider)
    val seek by rememberUpdatedState(onSeek)
    val duration by rememberUpdatedState(durationMs)
    val progress = remember { mutableFloatStateOf(0f) }
    val phase = remember { mutableFloatStateOf(0f) }
    val shownSecond = remember { mutableLongStateOf(0L) }
    var dragging by remember { mutableStateOf(false) }
    // Tras soltar, el reproductor tarda un instante en confirmar el salto.
    var holdUntil by remember { mutableLongStateOf(0L) }
    val still = LocalReduceMotion.current

    fun show(fraction: Float) {
        progress.floatValue = fraction.coerceIn(0f, 1f)
        shownSecond.longValue = (progress.floatValue * duration / 1000f).toLong()
    }
    LaunchedEffect(durationMs, isPlaying, still) {
        var last = withFrameNanos { it }
        while (true) {
            if (!dragging && System.currentTimeMillis() > holdUntil) {
                show(if (duration > 0L) position().toFloat() / duration else 0f)
            }
            delay(if (isPlaying) 28L else 250L)
            withFrameNanos { now ->
                if (isPlaying && !still) phase.floatValue += ((now - last) / 1e9f).coerceAtMost(0.1f) * 4.2f
                last = now
            }
        }
    }
    val swell by animateFloatAsState(
        if (isPlaying && !dragging && !still) 1f else 0f,
        tween(420),
        label = "swell",
    )
    val grip by animateFloatAsState(if (dragging) 1f else 0f, spring(dampingRatio = 0.6f, stiffness = 600f), label = "grip")

    fun release() {
        dragging = false
        holdUntil = System.currentTimeMillis() + 450L
        if (duration > 0L) seek((progress.floatValue * duration).toLong())
    }

    Column(modifier) {
        val path = remember { Path() }
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(if (compact) 30.dp else 38.dp)
                .semantics {
                    contentDescription = "Línea de tiempo"
                    progressBarRangeInfo = ProgressBarRangeInfo(progress.floatValue, 0f..1f)
                    setProgress { target ->
                        show(target)
                        release()
                        true
                    }
                }
                .pointerInput(Unit) {
                    detectTapGestures { at ->
                        show(at.x / size.width)
                        release()
                    }
                }
                .pointerInput(Unit) {
                    detectHorizontalDragGestures(
                        onDragStart = { at ->
                            dragging = true
                            show(at.x / size.width)
                        },
                        onDragEnd = ::release,
                        onDragCancel = { dragging = false },
                        onHorizontalDrag = { change, _ ->
                            change.consume()
                            show(change.position.x / size.width)
                        },
                    )
                },
        ) {
            val y = size.height / 2f
            val thick = ((if (compact) 3.5f else 4.5f) + 2f * grip).dp.toPx()
            val half = thick / 2f
            val x = half + (size.width - thick) * progress.floatValue
            val gap = 7.dp.toPx()
            // Lo que falta.
            if (x + gap < size.width - half) {
                drawLine(
                    Color.White.copy(alpha = 0.22f),
                    Offset(x + gap, y),
                    Offset(size.width - half, y),
                    thick,
                    StrokeCap.Round,
                )
            }
            // Lo que ya sonó.
            val end = x - gap
            if (end > half) {
                val height = (if (compact) 3.dp else 4.2.dp).toPx() * swell
                val wave = 6.2832f / 30.dp.toPx()
                val calm = 26.dp.toPx()
                val step = 3.dp.toPx()
                path.rewind()
                var px = half
                path.moveTo(px, y + height * edge(px, end, calm) * sin(px * wave - phase.floatValue))
                while (px < end) {
                    px = minOf(px + step, end)
                    path.lineTo(px, y + height * edge(px, end, calm) * sin(px * wave - phase.floatValue))
                }
                drawPath(
                    path,
                    Brush.horizontalGradient(
                        listOf(accent.copy(alpha = 0.55f), accent),
                        startX = 0f,
                        endX = x.coerceAtLeast(1f),
                    ),
                    style = Stroke(thick, cap = StrokeCap.Round),
                )
            }
            // Marcador vertical.
            val w = (5f + grip).dp.toPx()
            val h = ((if (compact) 14f else 20f) + 10f * grip).dp.toPx()
            drawRoundRect(
                Color.White,
                Offset((x - w / 2f).coerceIn(0f, size.width - w), y - h / 2f),
                Size(w, h),
                CornerRadius(w / 2f),
            )
        }
        if (!compact) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(
                clock(shownSecond.longValue),
                style = MaterialTheme.typography.labelMedium,
                color = if (dragging) accent else Color.White.copy(alpha = 0.75f),
            )
            Text(
                clock(durationMs / 1000L),
                style = MaterialTheme.typography.labelMedium,
                color = Color.White.copy(alpha = 0.55f),
            )
        }
    }
}

/** La onda nace y muere plana en sus dos extremos. */
private fun edge(x: Float, end: Float, calm: Float): Float =
    (minOf(x, end - x) / calm).coerceIn(0f, 1f)

private fun clock(seconds: Long): String {
    val s = seconds.coerceAtLeast(0L)
    return "%d:%02d".format(s / 60, s % 60)
}

/**
 * Descargar: responde en el acto (gira en cuanto se toca), enseña el avance y
 * termina en un visto.
 */
@Composable
fun DownloadButton(
    downloaded: Boolean,
    /** Null si no se está descargando. */
    progress: Float?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 46.dp,
    iconSize: Dp = 22.dp,
    accent: Color = Ink,
    enabled: Boolean = true,
    label: String = "Descargar",
) {
    // El visto sale solo al llegar al 100 %: si baja en un instante, el avance
    // se ve igual recorriendo el anillo.
    var started by remember { mutableStateOf(false) }
    if (progress != null && !downloaded) started = true
    val shown by animateFloatAsState(
        if (downloaded) 1f else progress ?: 0f,
        tween(if (started) 420 else 0),
        label = "download",
    )
    val complete = downloaded && (!started || shown >= 0.999f)
    val busy = !complete && (progress != null || downloaded)
    val done by animateFloatAsState(
        if (complete) 1f else 0f,
        spring(dampingRatio = 0.45f, stiffness = 500f),
        label = "done",
    )
    GlassButton(
        icon = Icons.Rounded.Download,
        contentDescription = null,
        onClick = { if (!busy && !downloaded) onClick() },
        modifier = modifier,
        size = size,
        active = complete,
        accent = accent,
        enabled = enabled,
    ) {
        if (busy) {
            val turn = rememberInfiniteTransition(label = "wait")
            val spin = turn.animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing)), label = "spin")
            val drop = turn.animateFloat(-0.22f, 0.22f, infiniteRepeatable(tween(700)), label = "drop")
            Canvas(Modifier.size(size - 8.dp)) {
                val stroke = Stroke(2.5.dp.toPx(), cap = StrokeCap.Round)
                drawCircle(Ink.copy(alpha = 0.16f), style = stroke, radius = this.size.minDimension / 2f - stroke.width / 2f)
                val inset = stroke.width / 2f
                drawArc(
                    accent,
                    startAngle = if (shown < 0.01f) spin.value - 90f else -90f,
                    // Mientras se prepara, un arco corto que gira; luego, el avance.
                    sweepAngle = if (shown < 0.01f) 60f else 360f * shown,
                    useCenter = false,
                    topLeft = Offset(inset, inset),
                    size = Size(this.size.width - inset * 2f, this.size.height - inset * 2f),
                    style = stroke,
                )
            }
            if (shown < 0.01f) {
            Icon(
                Icons.Rounded.ArrowDownward,
                "Descargando",
                Modifier.size(iconSize * 0.8f).graphicsLayer {
                    translationY = this.size.height * drop.value
                    alpha = 1f - kotlin.math.abs(drop.value) * 2.6f
                },
                tint = Ink,
            )
            } else {
                Text(
                    "${(shown * 100).toInt()}%",
                    style = MaterialTheme.typography.labelSmall,
                    fontSize = 10.sp,
                    fontWeight = FontWeight.Bold,
                    color = Ink,
                    maxLines = 1,
                )
            }
        } else {
            Icon(
                if (complete) Icons.Rounded.Check else Icons.Rounded.Download,
                if (complete) "Descargada" else label,
                Modifier.size(iconSize).graphicsLayer {
                    if (complete) {
                        scaleX = 0.4f + 0.6f * done
                        scaleY = scaleX
                    }
                },
                tint = if (complete) OnInk else if (enabled) Ink else Ink.copy(alpha = 0.35f),
            )
        }
    }
}

/** Botón de una barra compacta: solo el icono. */
@Composable
fun DockButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    active: Boolean = false,
    accent: Color = Ink,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by rememberTouched(interaction)
    val scale by animateFloatAsState(
        if (pressed) 0.8f else 1f,
        spring(dampingRatio = 0.5f, stiffness = 700f),
        label = "dock",
    )
    val tint by animateColorAsState(if (active) accent else Ink.copy(alpha = 0.86f), tween(200), label = "dockTint")
    val fill by animateColorAsState(Ink.copy(alpha = if (pressed) 0.16f else 0f), tween(if (pressed) 40 else 220), label = "dockFill")
    Box(
        contentAlignment = Alignment.Center,
        modifier = modifier
            .size(width = 52.dp, height = 40.dp)
            .clip(CircleShape)
            .background(fill)
            .clickable(interaction, indication = null, role = Role.Button, onClick = onClick),
    ) {
        Icon(
            icon,
            label,
            Modifier.size(20.dp).graphicsLayer {
                scaleX = scale
                scaleY = scale
            },
            tint = tint,
        )
    }
}

/** Interruptor: el pulgar se desliza y muestra un visto al encenderse. */
@Composable
fun PopSwitch(checked: Boolean, onCheckedChange: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    val on by animateFloatAsState(
        if (checked) 1f else 0f,
        spring(dampingRatio = 0.7f, stiffness = 500f),
        label = "switch",
    )
    val track by animateColorAsState(if (checked) Ink else Ink.copy(alpha = 0.10f), tween(200), label = "track")
    val thumb by animateColorAsState(if (checked) OnInk else Ink.copy(alpha = 0.6f), tween(200), label = "thumb")
    Box(
        contentAlignment = Alignment.CenterStart,
        modifier = modifier
            .size(52.dp, 30.dp)
            .clip(CircleShape)
            .background(track)
            .border(1.dp, Ink.copy(alpha = 0.16f), CircleShape)
            .toggleable(checked, role = Role.Switch, onValueChange = onCheckedChange),
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .offset { androidx.compose.ui.unit.IntOffset((4.dp + 22.dp * on).roundToPx(), 0) }
                .size(22.dp)
                .graphicsLayer {
                    scaleX = 0.78f + 0.22f * on
                    scaleY = scaleX
                }
                .background(thumb, CircleShape),
        ) {
            Icon(
                Icons.Rounded.Check,
                null,
                Modifier.size(15.dp).graphicsLayer { alpha = on.coerceIn(0f, 1f) },
                tint = Ink,
            )
        }
    }
}
