package com.popmusic.app.ui.components

import com.popmusic.app.ui.components.MusicLoader
import com.popmusic.app.ui.screens.player.rememberCoverAccent
import androidx.compose.ui.graphics.Brush
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.animateFloat
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.popmusic.app.ui.theme.Faint
import com.popmusic.app.ui.theme.GlassSurface
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.LocalLiquidGlassEnabled
import com.popmusic.app.ui.theme.OnInk
import com.popmusic.app.ui.theme.Surface3
import com.popmusic.app.ui.theme.WavyShape
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Mini reproductor estilo Echo Music: píldora flotante centrada (máx. 340 dp)
 * con arte circular y anillo de progreso, título con marquee, artista y
 * controles anterior / play ondulado (gira mientras suena) / siguiente.
 * Deslizar horizontalmente la píldora cambia de canción; tocarla abre el
 * reproductor completo.
 *
 * [compact] = modo inline de la barra (56 dp): sin artista y solo el botón
 * ondulado, como el accessory de Echo Music cuando la barra está plegada.
 */
@Composable
fun MiniPlayer(
    title: String,
    artist: String,
    artworkUrl: String?,
    isPlaying: Boolean,
    isBuffering: Boolean = false,
    durationMs: Long,
    positionProvider: () -> Long,
    onTogglePlay: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onClick: () -> Unit,
    compact: Boolean = false,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val offsetX = remember { Animatable(0f) }
    val thresholdPx = with(androidx.compose.ui.platform.LocalDensity.current) { 72.dp.toPx() }
    val returnSpec = spring<Float>(dampingRatio = 0.85f, stiffness = 380f)
    var dragTarget by remember { mutableFloatStateOf(0f) }
    val currentNext by rememberUpdatedState(onNext)
    val currentPrevious by rememberUpdatedState(onPrevious)

    // Sólida con "Cristal líquido" APAGADO (como la nav: Surface3 + borde);
    // lente líquida solo al activar el ajuste (la mini forma parte de la
    // barra de navegación).
    val pillShape = RoundedCornerShape(50)
    val lift = remember { Animatable(0f) }
    val open by rememberUpdatedState(onClick)
    val pillModifier = Modifier
        // Subirlo con el dedo abre el reproductor.
        .graphicsLayer { translationY = lift.value }
        .draggable(
            orientation = Orientation.Vertical,
            state = rememberDraggableState { delta ->
                scope.launch { lift.snapTo((lift.value + delta * 0.6f).coerceIn(-thresholdPx, 0f)) }
            },
            onDragStopped = { velocity -> scope.launch {
                if (lift.value < -thresholdPx * 0.35f || (velocity < -700f && lift.value < 0f)) open()
                lift.animateTo(0f, returnSpec)
            } },
        )
        .widthIn(max = 340.dp)
        .height(if (compact) 56.dp else 64.dp)
        .draggable(
            orientation = Orientation.Horizontal,
            state = rememberDraggableState { delta ->
                dragTarget = (dragTarget + delta).coerceIn(-thresholdPx * 2.2f, thresholdPx * 2.2f)
                scope.launch { offsetX.snapTo(dragTarget) }
            },
            onDragStarted = { dragTarget = offsetX.value },
            onDragStopped = { velocity -> scope.launch {
                val next = dragTarget < -thresholdPx || (velocity < -900f && dragTarget < 0f)
                val previous = dragTarget > thresholdPx || (velocity > 900f && dragTarget > 0f)
                if (next || previous) {
                    val out = if (next) -thresholdPx * 5f else thresholdPx * 5f
                    offsetX.animateTo(out, tween(150))
                    if (next) currentNext() else currentPrevious()
                    offsetX.snapTo(-out)
                }
                offsetX.animateTo(0f, returnSpec)
                dragTarget = 0f
            } },
        )
    val accent by rememberCoverAccent(artworkUrl)
    val pillContent: @Composable BoxScope.() -> Unit = {
        LiquidProgress(durationMs, positionProvider, isPlaying, accent, Modifier.matchParentSize())
        Row(
            modifier = Modifier
                .fillMaxSize()
                .offset { IntOffset(offsetX.value.roundToInt(), 0) }
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = ripple(bounded = true),
                    onClick = onClick,
                )
                .padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
                Artwork(
                    url = artworkUrl,
                    modifier = Modifier.size(if (compact) 40.dp else 48.dp),
                    cornerRadius = 24.dp,
                    iconSize = 18.dp,
                )
                Spacer(Modifier.width(12.dp))
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.Center,
                ) {
                    Text(
                        text = title,
                        color = Ink,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.basicMarquee(
                            iterations = 1,
                            initialDelayMillis = 3000,
                            velocity = 30.dp,
                        ),
                    )
                    if (!compact) {
                        Text(
                            text = artist,
                            color = Ink.copy(alpha = 0.7f),
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Spacer(Modifier.width(4.dp))
                MiniPlayerControls(
                    isPlaying = isPlaying,
                    isBuffering = isBuffering,
                    onTogglePlay = onTogglePlay,
                    onPrevious = onPrevious,
                    onNext = onNext,
                    compact = compact,
                )
        }
    }

    Box(
        modifier = modifier.fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
        if (LocalLiquidGlassEnabled.current) {
            GlassSurface(
                modifier = pillModifier,
                shape = pillShape,
                liquid = true,
                shine = true,
            ) {
                pillContent()
            }
        } else {
            Box(
                modifier = pillModifier
                    .solidPanel(pillShape),
            ) {
                pillContent()
            }
        }
    }
}

@Composable
private fun MiniPlayerControls(
    isPlaying: Boolean,
    isBuffering: Boolean,
    onTogglePlay: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    compact: Boolean,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (!compact) {
            IconButton(
                onClick = onPrevious,
                modifier = Modifier.size(32.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.SkipPrevious,
                    contentDescription = "Anterior",
                    tint = Ink,
                    modifier = Modifier.size(20.dp),
                )
            }

            Spacer(Modifier.width(8.dp))
        }

        WavyMiniPlayButton(
            isPlaying = isPlaying,
            isBuffering = isBuffering,
            onTogglePlay = onTogglePlay,
            buttonSize = if (compact) 40.dp else 48.dp,
            iconSize = if (compact) 20.dp else 22.dp,
        )

        // En modo compacto también mostramos "Siguiente" (el anterior se
        // alcanza con el swipe); no queremos sólo play/pausa.
        Spacer(Modifier.width(if (compact) 4.dp else 8.dp))

        IconButton(
            onClick = onNext,
            modifier = Modifier.size(32.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.SkipNext,
                contentDescription = "Siguiente",
                tint = Ink,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

// Botón play/pausa "galleta": gira lentamente y muestra los lóbulos
// mientras la canción suena; círculo quieto en pausa.
@Composable
private fun WavyMiniPlayButton(
    isPlaying: Boolean,
    isBuffering: Boolean,
    onTogglePlay: () -> Unit,
    buttonSize: Dp,
    iconSize: Dp,
) {
    val interaction = remember { MutableInteractionSource() }

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(buttonSize)
            .clickable(
                interactionSource = interaction,
                indication = null,
                onClick = onTogglePlay,
            ),
    ) {
        // El contorno gira; el icono central queda quieto.
        WavyDisc(isPlaying, Ink, Modifier.matchParentSize())
        if (isBuffering && !isPlaying) {
            MusicLoader(size = 20.dp, color = OnInk)
        } else {
            Icon(
                imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription = if (isPlaying) "Pausar" else "Reproducir",
                tint = OnInk,
                modifier = Modifier.size(iconSize),
            )
        }
    }
}
