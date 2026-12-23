package com.popmusic.app.ui.screens.lyrics

import com.popmusic.app.ui.components.swipeDownHandle
import com.popmusic.app.ui.components.swipeDownSurface
import com.popmusic.app.ui.components.rememberSwipeDown
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.expandVertically
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.background
import com.popmusic.app.ui.screens.player.rememberCoverAccent
import com.popmusic.app.ui.screens.player.PlayerPaletteWash
import com.popmusic.app.ui.components.panel
import com.popmusic.app.ui.components.SongTimeline
import com.popmusic.app.ui.components.GlassButton
import com.popmusic.app.ui.components.Artwork
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Subtitles
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.popmusic.app.domain.indexAt
import com.popmusic.app.domain.LyricLine
import com.popmusic.app.ui.components.MusicLoader
import com.popmusic.app.ui.glass.backdrop.backdrops.LayerBackdrop
import com.popmusic.app.ui.glass.backdrop.backdrops.layerBackdrop
import com.popmusic.app.ui.theme.Faint
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.LiquidGlass
import kotlin.math.abs
import kotlinx.coroutines.delay

/** Estilos de letra disponibles (equivalente a "Lyrics styles" de Echo). */
private val lyricsStyles = listOf(
    "clasico" to "Clásico",
    "grande" to "Grande",
    "serif" to "Editorial",
    "mono" to "Máquina de escribir",
)

@Composable
fun LyricsScreen(
    songId: String,
    title: String,
    artist: String,
    artworkUrl: String?,
    positionMs: Long,
    durationMs: Long,
    isPlaying: Boolean,
    positionProvider: () -> Long,
    onBack: () -> Unit,
    ambientBackdrop: LayerBackdrop? = null,
    lyricsStyle: String = "clasico",
    onLyricsStyleChange: (String) -> Unit = {},
    lyricsEffect: String = LyricEffect.KARAOKE.key,
    onLyricsEffectChange: (String) -> Unit = {},
    onSeek: (Long) -> Unit = {},
    onTogglePlay: () -> Unit = {},
    /** El fondo se mueve despacio con los colores de la carátula. */
    ambientMotion: Boolean = true,
    modifier: Modifier = Modifier,
    viewModel: LyricsViewModel = viewModel(),
) {
    LaunchedEffect(songId, title, artist, durationMs) {
        viewModel.load(songId, title, artist, durationMs)
    }

    val lyrics = viewModel.lyrics
    val lines = lyrics?.lines.orEmpty()
    val plainText = lyrics?.plainText
    val offsetMs = viewModel.offsetMs
    val smoothPosition = rememberPlaybackPositionMs(positionProvider)
    val lyricPosition = remember(smoothPosition, offsetMs) {
        derivedStateOf { (smoothPosition.value - offsetMs).coerceAtLeast(0L) }
    }
    val currentIndex by remember(lines, lyricPosition) {
        derivedStateOf {
            val position = lyricPosition.value
            lines.indexAt(position)
        }
    }
    // Cada canción empieza arriba, no donde iba la anterior.
    val accent by rememberCoverAccent(artworkUrl)
    var picker by remember { mutableStateOf(Picker.NONE) }
    val listState = remember(songId) { LazyListState() }

    // Auto-scroll estilo Echo: mientras el usuario arrastra la lista se
    // suspende el seguimiento y se reanuda 4 s después de soltar.
    var isAutoScrollEnabled by remember { mutableStateOf(true) }
    LaunchedEffect(isAutoScrollEnabled) {
        if (!isAutoScrollEnabled) {
            delay(4_000)
            isAutoScrollEnabled = true
        }
    }
    LaunchedEffect(listState, lines, currentIndex, isAutoScrollEnabled) {
        if (isAutoScrollEnabled && currentIndex >= 0) {
            listState.centerOn(currentIndex, center = true)
        }
    }
    val lyricsScrollConnection = remember {
        object : NestedScrollConnection {
            override fun onPostScroll(
                consumed: Offset,
                available: Offset,
                source: NestedScrollSource,
            ): Offset {
                if (source == NestedScrollSource.UserInput) {
                    isAutoScrollEnabled = false
                }
                return super.onPostScroll(consumed, available, source)
            }

            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
                isAutoScrollEnabled = false
                return super.onPostFling(consumed, available)
            }
        }
    }

    val swipe = rememberSwipeDown(onClose = onBack)
    Box(modifier = modifier.fillMaxSize().swipeDownSurface(swipe)) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .then(if (ambientBackdrop != null) Modifier.layerBackdrop(ambientBackdrop) else Modifier),
        ) {
            PlayerPaletteWash(artworkUrl = artworkUrl, motion = ambientMotion)
            // Un velo para que la letra destaque sobre cualquier carátula.
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.30f)))
        }

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            // Solo se baja agarrando la cabecera: la letra se mueve libre.
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .swipeDownHandle(swipe)
                    .padding(horizontal = 20.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Artwork(
                    url = artworkUrl,
                    modifier = Modifier.size(44.dp),
                    cornerRadius = 12.dp,
                    iconSize = 22.dp,
                )
                Spacer(Modifier.size(12.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold,
                        color = Ink,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = artist,
                        style = MaterialTheme.typography.bodyMedium,
                        color = Ink.copy(alpha = 0.6f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (viewModel.canTranslate) {
                    Spacer(Modifier.size(8.dp))
                    GlassButton(
                        icon = Icons.Rounded.Translate,
                        contentDescription = if (viewModel.translationEnabled) {
                            "Traducción activada"
                        } else {
                            "Activar traducción"
                        },
                        active = viewModel.translationEnabled,
                        accent = accent,
                        onClick = viewModel::toggleTranslation,
                        size = 38.dp,
                        iconSize = 19.dp,
                    )
                }
                Spacer(Modifier.size(8.dp))
                GlassButton(
                    icon = Icons.Rounded.KeyboardArrowDown,
                    contentDescription = "Cerrar letra",
                    onClick = onBack,
                    size = 38.dp,
                    iconSize = 24.dp,
                )
            }

            when {
                viewModel.isLoading -> {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                        contentAlignment = Alignment.Center,
                    ) {
                        MusicLoader(
                            size = 30.dp,
                            color = Ink,
                        )
                    }
                }

                viewModel.error != null -> {
                    LyricsMessage(
                        text = viewModel.error ?: "",
                        modifier = Modifier.weight(1f),
                    )
                }

                lines.isEmpty() && !plainText.isNullOrBlank() -> {
                    Text(
                        text = "Letra no sincronizada",
                        style = MaterialTheme.typography.labelMedium,
                        color = Faint,
                        modifier = Modifier.padding(horizontal = 26.dp),
                    )
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .verticalScroll(rememberScrollState())
                            .padding(horizontal = 26.dp, vertical = 16.dp),
                    ) {
                        Text(
                            text = plainText,
                            style = MaterialTheme.typography.bodyLarge.copy(
                                fontFamily = lyricsTypography(lyricsStyle).fontFamily,
                            ),
                            color = Ink,
                            lineHeight = 28.sp,
                        )
                    }
                }

                lines.isEmpty() -> {
                    LyricsMessage(
                        text = "No encontramos la letra de esta canción",
                        modifier = Modifier.weight(1f),
                    )
                }

                else -> {
                    val wordTypography = lyricsTypography(lyricsStyle)
                    LazyColumn(
                        state = listState,
                        modifier = Modifier
                            .weight(1f)
                            .fadeEdges()
                            .nestedScroll(lyricsScrollConnection),
                        contentPadding = PaddingValues(horizontal = 26.dp, vertical = 150.dp),
                        verticalArrangement = Arrangement.spacedBy(26.dp),
                    ) {
                        itemsIndexed(
                            lines,
                            key = { index, line -> "$index-${line.timeMs}" },
                        ) { index, line ->
                            PopLyricLine(
                                line = line,
                                next = lines.getOrNull(index + 1),
                                isCurrent = index == currentIndex,
                                distance = abs(index - currentIndex),
                                position = lyricPosition,
                                typography = wordTypography,
                                effect = LyricEffect.of(lyricsEffect),
                                onClick = {
                                    isAutoScrollEnabled = true
                                    onSeek(line.timeMs + offsetMs)
                                },
                                translation = if (viewModel.translationEnabled) {
                                    viewModel.translations[index]
                                } else {
                                    null
                                },
                            )
                        }
                    }
                }
            }

            LyricsControls(
                durationMs = durationMs,
                positionProvider = positionProvider,
                isPlaying = isPlaying,
                accent = accent,
                picker = picker,
                onPicker = { picker = it },
                effect = LyricEffect.of(lyricsEffect),
                onEffect = { onLyricsEffectChange(it.key) },
                style = lyricsStyle,
                onStyle = onLyricsStyleChange,
                onSeek = onSeek,
                onTogglePlay = onTogglePlay,
            )
        }
    }
}

/** Lo que se está eligiendo encima de los controles. */
private enum class Picker { NONE, EFFECT, STYLE }

/** La letra se desvanece al llegar arriba y abajo. */
private fun Modifier.fadeEdges(): Modifier = this
    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        drawRect(
            Brush.verticalGradient(
                0f to Color.Transparent,
                0.13f to Color.Black,
                0.86f to Color.Black,
                1f to Color.Transparent,
            ),
            blendMode = BlendMode.DstIn,
        )
    }

/** Bloque inferior: línea de tiempo, controles y los dos selectores de letra. */
@Composable
private fun LyricsControls(
    durationMs: Long,
    positionProvider: () -> Long,
    isPlaying: Boolean,
    accent: Color,
    picker: Picker,
    onPicker: (Picker) -> Unit,
    effect: LyricEffect,
    onEffect: (LyricEffect) -> Unit,
    style: String,
    onStyle: (String) -> Unit,
    onSeek: (Long) -> Unit,
    onTogglePlay: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
        AnimatedVisibility(
            visible = picker != Picker.NONE,
            enter = expandVertically(spring(dampingRatio = 0.8f, stiffness = 400f)) + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            // Mientras se cierra conserva lo que mostraba.
            var shown by remember { mutableStateOf(picker) }
            LaunchedEffect(picker) { if (picker != Picker.NONE) shown = picker }
            // Se abre mostrando la opción elegida.
            val strip = remember(shown) {
                val chosen = if (shown == Picker.EFFECT) effect.ordinal else lyricsStyles.indexOfFirst { it.first == style }
                LazyListState((chosen - 1).coerceAtLeast(0))
            }
            LazyRow(
                state = strip,
                modifier = Modifier.fillMaxWidth().padding(bottom = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (shown == Picker.EFFECT) {
                    items(LyricEffect.entries, key = { it.key }) { item ->
                        PickerChip(item == effect, accent, { onEffect(item) }) { color ->
                            // La elegida va fija: sobre el color no se leería el efecto.
                            if (item == effect) {
                                Text(
                                    item.label,
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.Bold,
                                    color = color,
                                )
                            } else {
                                EffectSample(item, color)
                            }
                        }
                    }
                } else {
                    items(lyricsStyles, key = { it.first }) { (key, label) ->
                        PickerChip(key == style, accent, { onStyle(key) }) { color ->
                            Text(
                                label,
                                style = lyricsTypography(key).copy(fontSize = 15.sp, lineHeight = 20.sp),
                                color = color,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
        }
        // Una sola fila baja: el espacio es para la letra.
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GlassButton(
                icon = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription = if (isPlaying) "Pausar" else "Reproducir",
                onClick = onTogglePlay,
                active = true,
                accent = lerp(Color.White, accent, 0.45f),
                size = 38.dp,
                iconSize = 22.dp,
            )
            SongTimeline(
                durationMs,
                positionProvider,
                isPlaying,
                accent,
                onSeek,
                Modifier.weight(1f).padding(horizontal = 6.dp),
                compact = true,
            )
            GlassButton(
                icon = Icons.Rounded.AutoAwesome,
                contentDescription = "Efecto de letra",
                active = picker == Picker.EFFECT,
                accent = accent,
                onClick = { onPicker(if (picker == Picker.EFFECT) Picker.NONE else Picker.EFFECT) },
                size = 38.dp,
                iconSize = 19.dp,
                bare = true,
            )
            GlassButton(
                icon = Icons.Rounded.TextFields,
                contentDescription = "Estilo de letra",
                active = picker == Picker.STYLE,
                accent = accent,
                onClick = { onPicker(if (picker == Picker.STYLE) Picker.NONE else Picker.STYLE) },
                size = 38.dp,
                iconSize = 19.dp,
                bare = true,
            )
        }
        Spacer(Modifier.height(6.dp))
    }
}

/** Opción de la tira de efectos o estilos. */
@Composable
private fun PickerChip(
    selected: Boolean,
    accent: Color,
    onClick: () -> Unit,
    content: @Composable (Color) -> Unit,
) {
    val shape = RoundedCornerShape(18.dp)
    val fill by animateColorAsState(if (selected) accent else accent.copy(alpha = 0f), label = "chip")
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .height(38.dp)
            .clip(shape)
            .panel(shape)
            .background(fill)
            .clickable(onClick = onClick)
            .padding(horizontal = 15.dp),
    ) { content(if (selected) Color.Black else Ink) }
}

/** El nombre del efecto, animado con el propio efecto. */
@Composable
private fun EffectSample(effect: LyricEffect, color: Color) {
    val clock = remember { mutableLongStateOf(0L) }
    LaunchedEffect(Unit) {
        while (true) withFrameNanos { clock.longValue = it / 1_000_000L % PREVIEW_LOOP_MS }
    }
    val sample = remember(effect) { LyricLine(300L, effect.label) }
    val after = remember { LyricLine(1_900L, "") }
    val style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.Bold)
    // El texto invisible da el ancho: la muestra ocupa lo que le den.
    Box {
        Text(effect.label, style = style, color = Color.Transparent, maxLines = 1)
        SungLine(
            line = sample,
            next = after,
            effect = effect,
            position = clock,
            style = style,
            color = color,
            modifier = Modifier.matchParentSize(),
        )
    }
}

private const val PREVIEW_LOOP_MS = 2_800L

/** Tipografía de las letras según el estilo elegido en Ajustes. */
@Composable
private fun lyricsTypography(style: String): TextStyle = when (style) {
    "grande" -> MaterialTheme.typography.displaySmall.copy(
        fontWeight = FontWeight.Bold,
        letterSpacing = (-0.5).sp,
    )

    "serif" -> MaterialTheme.typography.headlineMedium.copy(
        fontFamily = FontFamily.Serif,
        fontWeight = FontWeight.SemiBold,
    )

    "mono" -> MaterialTheme.typography.headlineMedium.copy(
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 1.5.sp,
    )

    else -> MaterialTheme.typography.headlineMedium.copy(fontWeight = FontWeight.SemiBold)
}

@Composable
private fun rememberPlaybackPositionMs(currentPositionMs: () -> Long): State<Long> {
    val smooth = remember { mutableLongStateOf(currentPositionMs()) }
    val currentPosition by rememberUpdatedState(currentPositionMs)

    LaunchedEffect(Unit) {
        while (true) {
            withFrameNanos {
                val value = currentPosition().coerceAtLeast(0L)
                if (smooth.longValue != value) smooth.longValue = value
            }
        }
    }

    return smooth
}

/**
 * Centra la línea [index] en el viewport con un spring muy lento
 * (`StiffnessVeryLow`), igual que `performSmoothPageScroll` de Echo.
 * Con [center] = false la línea queda anclada arriba del todo (modo
 * compacto del panel dentro del reproductor, tal como hace Echo).
 */
internal suspend fun LazyListState.centerOn(index: Int, center: Boolean = true) {
    var info = layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
    if (info == null) {
        // Fuera de pantalla: salta a ella y, si sigue visible, centra.
        animateScrollToItem(index)
        info = layoutInfo.visibleItemsInfo.firstOrNull { it.index == index }
        if (info == null) return
    }
    val layout = layoutInfo
    val viewportHeight = layout.viewportEndOffset - layout.viewportStartOffset
    val anchor = if (center) {
        layout.viewportStartOffset + viewportHeight / 2
    } else {
        layout.viewportStartOffset
    }
    val itemAnchor = if (center) info.offset + info.size / 2 else info.offset
    val offset = itemAnchor - anchor
    if (abs(offset) > 10) {
        animateScrollBy(
            value = offset.toFloat(),
            animationSpec = spring(
                dampingRatio = Spring.DampingRatioNoBouncy,
                stiffness = Spring.StiffnessVeryLow,
            ),
        )
    }
}

@Composable
private fun LyricsMessage(text: String, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 32.dp),
        contentAlignment = Alignment.Center,
    ) {
        LiquidGlass(
            shape = RoundedCornerShape(24.dp),
            elevation = 10.dp,
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 22.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Subtitles,
                    contentDescription = null,
                    tint = Faint,
                    modifier = Modifier.size(28.dp),
                )
                Spacer(Modifier.height(10.dp))
                Text(
                    text = text,
                    style = MaterialTheme.typography.bodyLarge,
                    color = Faint,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}
