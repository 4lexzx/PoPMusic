package com.popmusic.app.ui.screens.player

import com.popmusic.app.ui.components.swipeDown
import com.popmusic.app.ui.components.rememberSwipeDown
import com.popmusic.app.ui.components.DownloadButton
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.ui.graphics.lerp
import com.popmusic.app.ui.components.panel
import com.popmusic.app.ui.components.SongTimeline
import com.popmusic.app.ui.components.DockButton
import com.popmusic.app.ui.components.GlassButton
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.Subtitles
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QueueMusic
import androidx.compose.material.icons.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Subtitles
import androidx.compose.material.icons.rounded.Timer
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import androidx.media3.common.Player
import androidx.lifecycle.viewmodel.compose.viewModel
import com.popmusic.app.domain.indexAt
import com.popmusic.app.domain.Lyrics
import com.popmusic.app.player.PlayerUiState
import com.popmusic.app.ui.components.AnimatedFavoriteHeart
import com.popmusic.app.ui.components.Artwork
import com.popmusic.app.ui.components.WavyDisc
import com.popmusic.app.ui.components.MusicLoader
import com.popmusic.app.ui.components.PopIconButton
import com.popmusic.app.ui.components.PopLogo
import com.popmusic.app.ui.glass.backdrop.backdrops.LayerBackdrop
import com.popmusic.app.ui.glass.backdrop.backdrops.layerBackdrop
import com.popmusic.app.ui.screens.lyrics.LyricsViewModel
import com.popmusic.app.ui.theme.Ambient
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.Muted
import com.popmusic.app.ui.theme.OnInk
import com.popmusic.app.ui.theme.WavyShape
import com.popmusic.app.ui.theme.pressScale
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * Reproductor a pantalla completa con la estética de Echo Music ("Apple style"):
 * carátula nítida sobre fondo desenfocado, metadatos abajo a la izquierda con
 * píldora "Ver artista", fila de acciones y línea de progreso fina al pie.
 */
@Composable
fun NowPlayingScreen(
    state: PlayerUiState,
    isFavorite: Boolean,
    onToggleFavorite: () -> Unit,
    onBack: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onSeek: (Long) -> Unit,
    onToggleShuffle: () -> Unit,
    onCycleRepeat: () -> Unit,
    onOpenLyrics: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onOpenInfo: () -> Unit,
    /** Momento (epoch ms) en que se detiene la música; 0 = sin temporizador. */
    sleepAtMs: Long = 0L,
    onSetSleepMinutes: (Int?) -> Unit = {},
    onAddToQueue: () -> Unit = {},
    isDownloaded: Boolean = false,
    downloadProgress: Float? = null,
    onDownload: () -> Unit = {},
    onShare: () -> Unit = {},
    onViewOnYouTube: () -> Unit = {},
    onSetRingtone: () -> Unit = {},
    positionProvider: () -> Long,
    ambientBackdrop: LayerBackdrop? = null,
    /** Oculta la carátula y deja un botón play/pause compacto (Echo). */
    hideArtwork: Boolean = false,
    /** Fondo animado con zoom lento (Canvas/Ambient). */
    ambientMotion: Boolean = false,
    modifier: Modifier = Modifier,
) {

    // Letras (carga compartida con LyricsScreen vía el mismo ViewModel).
    val lyricsViewModel: LyricsViewModel = viewModel()
    LaunchedEffect(state.mediaId, state.title, state.artist, state.durationMs) {
        if (state.mediaId.isNotBlank() && state.title.isNotBlank()) {
            lyricsViewModel.load(state.mediaId, state.title, state.artist, state.durationMs)
        }
    }
    val lyrics = lyricsViewModel.lyrics
    val smoothPosition = rememberSmoothPosition(positionProvider)
    val accent by rememberCoverAccent(state.artworkUrl)

    val favoriteScale = remember { Animatable(1f) }
    LaunchedEffect(isFavorite) {
        if (isFavorite) {
            favoriteScale.animateTo(1.3f, spring(stiffness = Spring.StiffnessHigh))
            favoriteScale.animateTo(1f, spring(dampingRatio = Spring.DampingRatioMediumBouncy))
        }
    }

    // Bajar cierra; subir abre la letra.
    val swipe = rememberSwipeDown(onClose = onBack, onSwipeUp = onOpenLyrics)

    Box(
        modifier = modifier
            .fillMaxSize()
            .swipeDown(swipe),
    ) {
        // Fondo con los colores de la carátula moviéndose despacio. Vive en su
        // propio Box para que el cristal muestre exactamente lo que se ve.
        Box(
            modifier = Modifier
                .fillMaxSize()
                .then(
                    if (ambientBackdrop != null) {
                        Modifier.layerBackdrop(ambientBackdrop)
                    } else {
                        Modifier
                    },
                ),
        ) {
            PlayerPaletteWash(
                motion = ambientMotion,
                artworkUrl = state.artworkUrl,
                modifier = Modifier.fillMaxSize(),
            )
        }

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            PlayerChrome(
                onBack = onBack,
                onOpenInfo = onOpenInfo,
                onShare = onShare,
                onViewOnYouTube = onViewOnYouTube,
                onSetRingtone = onSetRingtone,
                onAddToQueue = onAddToQueue,
            )

            // Carátula GRANDE (Echo): ancho de pantalla - 2·32, centrada
            // verticalmente en el espacio libre (el sobrante se reparte
            // arriba/abajo en vez de acumularse entre foto y título) y con
            // la letra sincronizada debajo en un bloque de altura FIJA:
            // pasar de 1 a 2 líneas no mueve la imagen (queda estática).
            BoxWithConstraints(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(start = 26.dp, end = 26.dp, top = 8.dp),
                contentAlignment = if (hideArtwork) {
                    Alignment.Center
                } else {
                    Alignment.Center
                },
            ) {
                if (hideArtwork) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        CompactPlayerControl(
                            isPlaying = state.isPlaying,
                            isBuffering = state.isBuffering,
                            onTogglePlayPause = onTogglePlayPause,
                            onToggleFavorite = onToggleFavorite,
                        )
                        Spacer(Modifier.height(16.dp))
                        PlayerSyncedLine(
                            lyrics = lyrics,
                            smoothPosition = smoothPosition,
                            offsetMs = lyricsViewModel.offsetMs,
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(54.dp),
                        )
                    }
                } else {
                    // Reserva 72 dp bajo el ancho disponible para la letra
                    // (54) + hueco (18): el tamaño de la imagen no depende
                    // del texto, solo del espacio físico.
                    val artSize = minOf(maxWidth, maxHeight - 72.dp)
                        .coerceAtLeast(140.dp)
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        ArtworkCarousel(
                            mediaId = state.mediaId,
                            previousArtwork = state.previousArtworkUrl,
                            nextArtwork = state.nextArtworkUrl,
                            hasPrevious = state.hasPrevious,
                            hasNext = state.hasNext,
                            onPrevious = onPrevious,
                            onNext = onNext,
                            size = artSize,
                        ) { override ->
                            PlayerArtwork(
                                artworkUrl = override ?: state.artworkUrl,
                                isPlaying = state.isPlaying,
                                isBuffering = state.isBuffering,
                                onTogglePlayPause = onTogglePlayPause,
                                onToggleFavorite = onToggleFavorite,
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                        Spacer(Modifier.height(18.dp))
                        PlayerSyncedLine(
                            lyrics = lyrics,
                            smoothPosition = smoothPosition,
                            offsetMs = lyricsViewModel.offsetMs,
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(54.dp),
                        )
                    }
                }
            }

            Column(modifier = Modifier.padding(horizontal = 26.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = state.title.ifBlank { "Sin reproducción" },
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.ExtraBold,
                            color = Ink,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.basicMarquee(
                                iterations = 2,
                                repeatDelayMillis = 1100,
                            ),
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = state.artist.ifBlank { "Busca una canción para empezar" },
                            style = MaterialTheme.typography.titleMedium,
                            color = Ink.copy(alpha = 0.65f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Spacer(Modifier.width(12.dp))
                    DownloadButton(
                        downloaded = isDownloaded,
                        progress = downloadProgress,
                        accent = accent,
                        onClick = onDownload,
                        size = 42.dp,
                        iconSize = 21.dp,
                    )
                    Spacer(Modifier.width(10.dp))
                    GlassButton(
                        icon = Icons.Rounded.Favorite,
                        contentDescription = null,
                        onClick = onToggleFavorite,
                        size = 42.dp,
                        modifier = Modifier.graphicsLayer {
                            scaleX = favoriteScale.value
                            scaleY = favoriteScale.value
                        },
                    ) {
                        AnimatedFavoriteHeart(
                            active = isFavorite,
                            iconSize = 23.dp,
                            trigger = if (isFavorite) 1 else 0,
                            inactiveTint = Ink,
                            popOnActivate = false,
                            contentDescription = if (isFavorite) {
                                "Quitar de favoritos"
                            } else {
                                "Añadir a favoritos"
                            },
                        )
                    }
                }

                Spacer(Modifier.height(14.dp))
                SongTimeline(
                    durationMs = state.durationMs,
                    positionProvider = positionProvider,
                    isPlaying = state.isPlaying,
                    accent = accent,
                    onSeek = onSeek,
                )
                Spacer(Modifier.height(16.dp))

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ModeButton(Icons.Rounded.Shuffle, "Aleatorio", state.shuffle, accent, onToggleShuffle)
                    GlassButton(
                        icon = Icons.Rounded.SkipPrevious,
                        contentDescription = "Anterior",
                        onClick = onPrevious,
                        size = 60.dp,
                        iconSize = 32.dp,
                    )
                    PlayerWavyPlayButton(
                        isPlaying = state.isPlaying,
                        isBuffering = state.isBuffering,
                        color = lerp(Color.White, accent, 0.45f),
                        onClick = onTogglePlayPause,
                    )
                    GlassButton(
                        icon = Icons.Rounded.SkipNext,
                        contentDescription = "Siguiente",
                        onClick = onNext,
                        size = 60.dp,
                        iconSize = 32.dp,
                    )
                    ModeButton(
                        if (state.repeatMode == Player.REPEAT_MODE_ONE) {
                            Icons.Rounded.RepeatOne
                        } else {
                            Icons.Rounded.Repeat
                        },
                        "Repetir",
                        state.repeatMode != Player.REPEAT_MODE_OFF,
                        accent,
                        onCycleRepeat,
                    )
                }

                Spacer(Modifier.height(22.dp))

                // Barra compacta con lo demás.
                Row(
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    modifier = Modifier
                        .align(Alignment.CenterHorizontally)
                        .panel(CircleShape, 0.8f)
                        .padding(3.dp),
                ) {
                    DockButton(Icons.Rounded.Lyrics, "Letra", onOpenLyrics)
                    PlayerSleepButton(sleepAtMs, onSetSleepMinutes, accent)
                    DockButton(Icons.Rounded.PlaylistAdd, "Añadir a playlist", onAddToPlaylist)
                    DockButton(Icons.Rounded.Info, "Información", onOpenInfo)
                }
            }

            Spacer(Modifier.height(10.dp))
        }
    }
}

/** Barra superior: cerrar a la izquierda, marca al centro, menú "más" arriba a la derecha. */
@Composable
private fun PlayerChrome(
    onBack: () -> Unit,
    onOpenInfo: () -> Unit,
    onShare: () -> Unit,
    onViewOnYouTube: () -> Unit,
    onSetRingtone: () -> Unit,
    onAddToQueue: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlassButton(
            icon = Icons.Rounded.KeyboardArrowDown,
            contentDescription = "Cerrar",
            onClick = onBack,
            size = 42.dp,
            iconSize = 26.dp,
        )
        Column(
            modifier = Modifier.weight(1f),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                text = "REPRODUCIENDO",
                style = MaterialTheme.typography.labelSmall,
                color = Ink.copy(alpha = 0.6f),
                letterSpacing = 2.sp,
            )
            // Ítem 4: en vez de la palabra "PoP Music", el logo; PopLogo
            // dibuja con filtrado bicúbico (a 11 dp se veía pixelado).
            PopLogo(
                contentDescription = "PoP Music",
                modifier = Modifier.height(13.dp),
            )
        }
        PlayerTopMenu(
            onOpenInfo = onOpenInfo,
            onShare = onShare,
            onViewOnYouTube = onViewOnYouTube,
            onSetRingtone = onSetRingtone,
            onAddToQueue = onAddToQueue,
        )
    }
}

/** Temporizador de sueño: mismo botón pequeño que Aleatorio/Repetir; el menú crece hacia arriba. */
@Composable
private fun PlayerSleepButton(
    sleepAtMs: Long,
    onSelect: (Int?) -> Unit,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    var open by remember { mutableStateOf(false) }
    val active = sleepAtMs - System.currentTimeMillis() > 0L
    Box(modifier) {
        DockButton(
            icon = Icons.Rounded.Timer,
            label = "Temporizador",
            onClick = { open = true },
            active = active,
            accent = accent,
        )
        if (open) {
            val density = LocalDensity.current
            Popup(
                alignment = Alignment.BottomStart,
                offset = IntOffset(0, -with(density) { 50.dp.roundToPx() }),
                onDismissRequest = { open = false },
                properties = PopupProperties(focusable = true),
            ) {
                val shown = remember { Animatable(0f) }
                LaunchedEffect(Unit) { shown.animateTo(1f, tween(150)) }
                Column(
                    modifier = Modifier
                        .width(196.dp)
                        .graphicsLayer {
                            alpha = shown.value
                            val s = 0.95f + 0.05f * shown.value
                            scaleX = s
                            scaleY = s
                            transformOrigin = TransformOrigin(0f, 1f)
                        }
                        .shadow(14.dp, RoundedCornerShape(18.dp), clip = false)
                        .clip(RoundedCornerShape(18.dp))
                        .background(Ambient.solid(Color(0xFF151517)))
                        .border(
                            1.dp,
                            Color.White.copy(alpha = 0.08f),
                            RoundedCornerShape(18.dp),
                        )
                        .padding(vertical = 4.dp),
                ) {
                    listOf(15, 30, 45, 60, 90).forEach { mins ->
                        PlayerMenuRow(
                            icon = Icons.Rounded.Timer,
                            label = "$mins min",
                            onClick = {
                                open = false
                                onSelect(mins)
                            },
                        )
                    }
                    PlayerMenuRow(
                        icon = Icons.Rounded.Close,
                        label = "Desactivar",
                        onClick = {
                            open = false
                            onSelect(null)
                        },
                    )
                }
            }
        }
    }
}

/**
 * Menú de 3 puntos de la barra superior: se despliega HACIA ABAJO desde la
 * esquina (así se ve completo al abrirse) en una tarjeta sólida limpia,
 * sin liquid glass, con filas de icono + texto.
 */
@Composable
private fun PlayerTopMenu(
    onOpenInfo: () -> Unit,
    onShare: () -> Unit,
    onViewOnYouTube: () -> Unit,
    onSetRingtone: () -> Unit,
    onAddToQueue: () -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }
    Box {
        GlassButton(
            icon = Icons.Rounded.MoreVert,
            contentDescription = "Más opciones",
            onClick = { menuOpen = true },
            size = 42.dp,
        )
        if (menuOpen) {
            val localDensity = LocalDensity.current
            Popup(
                alignment = Alignment.TopEnd,
                offset = IntOffset(
                    -4,
                    with(localDensity) { 48.dp.roundToPx() },
                ),
                onDismissRequest = { menuOpen = false },
                properties = PopupProperties(focusable = true),
            ) {
                val menuShown = remember { Animatable(0f) }
                LaunchedEffect(Unit) {
                    menuShown.animateTo(1f, spring(dampingRatio = 0.72f, stiffness = 520f))
                }
                Column(
                    modifier = Modifier
                        .width(196.dp)
                        .graphicsLayer {
                            alpha = menuShown.value.coerceIn(0f, 1f)
                            val s = 0.72f + 0.28f * menuShown.value
                            scaleX = s
                            scaleY = s
                            // Crece desde la esquina superior derecha (hacia abajo).
                            transformOrigin = TransformOrigin(1f, 0f)
                        }
                        .shadow(14.dp, RoundedCornerShape(18.dp), clip = false)
                        .clip(RoundedCornerShape(18.dp))
                        .background(Ambient.solid(Color(0xFF151517)))
                        .border(1.dp, Color.White.copy(alpha = 0.08f), RoundedCornerShape(18.dp))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        )
                        .padding(vertical = 4.dp),
                ) {
                    PlayerMenuRow(
                        icon = Icons.Rounded.Info,
                        label = "Información",
                        onClick = {
                            menuOpen = false
                            onOpenInfo()
                        },
                    )
                    PlayerMenuRow(
                        icon = Icons.Rounded.Share,
                        label = "Compartir",
                        onClick = {
                            menuOpen = false
                            onShare()
                        },
                    )
                    PlayerMenuRow(
                        icon = Icons.Rounded.OpenInNew,
                        label = "Ver en YouTube",
                        onClick = {
                            menuOpen = false
                            onViewOnYouTube()
                        },
                    )
                    PlayerMenuRow(
                        icon = Icons.Rounded.Notifications,
                        label = "Establecer como tono",
                        onClick = {
                            menuOpen = false
                            onSetRingtone()
                        },
                    )
                    PlayerMenuRow(
                        icon = Icons.Rounded.QueueMusic,
                        label = "Añadir a la cola",
                        onClick = {
                            menuOpen = false
                            onAddToQueue()
                        },
                    )
                }
            }
        }
    }
}

/** Fila limpia del menú: icono 20 + texto, sin recuadros ni glass. */
@Composable
private fun PlayerMenuRow(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clickable(
                interactionSource = interaction,
                indication = ripple(bounded = true),
                onClick = onClick,
            )
            .pressScale(interaction, pressedScale = 0.98f)
            .padding(horizontal = 14.dp, vertical = 10.dp),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = Ink,
            modifier = Modifier.size(17.dp),
        )
        Spacer(Modifier.width(10.dp))
        Text(
            text = label,
            color = Ink,
            style = MaterialTheme.typography.labelLarge,
            maxLines = 1,
        )
    }
}

/**
 * Botón de play/pausa "galleta" de 72 dp (Echo): 9 lóbulos que aparecen y
 * giran lentamente mientras suena; círculo quieto en pausa. Único botón
 * con "contorno".
 */
@Composable
private fun PlayerWavyPlayButton(
    isPlaying: Boolean,
    isBuffering: Boolean,
    color: Color,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(84.dp)
            .clickable(
                interactionSource = interaction,
                indication = null,
                onClick = onClick,
            )
            .pressScale(interaction, pressedScale = 0.92f),
    ) {
        // El contorno gira; el icono no.
        WavyDisc(isPlaying, color, Modifier.matchParentSize())
        if (isBuffering && !isPlaying) {
            MusicLoader(
                size = 34.dp,
                color = Color.Black,
            )
        } else {
            Icon(
                imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription = if (isPlaying) "Pausar" else "Reproducir",
                tint = Color.Black,
                modifier = Modifier.size(38.dp),
            )
        }
    }
}

/**
 * Botón circular de play/pause para cuando la miniatura está oculta.
 * Toque = play/pausa, doble toque = favorito (igual que la carátula).
 */
@Composable
private fun CompactPlayerControl(
    isPlaying: Boolean,
    isBuffering: Boolean,
    onTogglePlayPause: () -> Unit,
    onToggleFavorite: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .size(128.dp)
            .clip(CircleShape)
            .background(Color.White.copy(alpha = 0.14f))
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { onTogglePlayPause() },
                    onDoubleTap = { onToggleFavorite() },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        if (isBuffering) {
            MusicLoader(
                size = 34.dp,
                color = Ink,
            )
        } else {
            Icon(
                imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription = if (isPlaying) "Pausar" else "Reproducir",
                tint = Ink.copy(alpha = 0.92f),
                modifier = Modifier.size(56.dp),
            )
        }
    }
}

/** Carátula nítida (cuadrada, 24 dp de esquinas) con glifo de play al pausar. */
@Composable
private fun PlayerArtwork(
    artworkUrl: String?,
    isPlaying: Boolean,
    isBuffering: Boolean,
    onTogglePlayPause: () -> Unit,
    onToggleFavorite: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val coverShape = RoundedCornerShape(28.dp)
    // Se encoge un poco en pausa y vuelve con un rebote al sonar.
    val zoom by animateFloatAsState(
        if (isPlaying || isBuffering) 1f else 0.9f,
        spring(dampingRatio = 0.62f, stiffness = 260f),
        label = "cover",
    )
    Box(
        modifier = modifier
            .aspectRatio(1f)
            .graphicsLayer {
                scaleX = zoom
                scaleY = zoom
                shadowElevation = 22.dp.toPx()
                shape = coverShape
                clip = true
            }
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { onTogglePlayPause() },
                    onDoubleTap = { onToggleFavorite() },
                )
            },
    ) {
        Artwork(
            url = artworkUrl,
            modifier = Modifier.fillMaxSize(),
            cornerRadius = 28.dp,
            iconSize = 84.dp,
        )
        if (!isPlaying && isBuffering) {
            Box(
                modifier = Modifier
                    .align(Alignment.Center)
                    .size(72.dp),
                contentAlignment = Alignment.Center,
            ) {
                MusicLoader(size = 32.dp, color = Color.White)
            }
        }
    }
}

/** Reloj suave de posición (~100 ms) para la letra sincronizada. */
@Composable
private fun rememberSmoothPosition(positionProvider: () -> Long): State<Long> {
    val position = remember { mutableLongStateOf(positionProvider()) }
    LaunchedEffect(Unit) {
        while (true) {
            position.longValue = positionProvider()
            delay(100)
        }
    }
    return position
}

/** Aleatorio y repetir: sin fondo; encendidos toman el color y un punto debajo. */
@Composable
private fun ModeButton(
    icon: ImageVector,
    label: String,
    active: Boolean,
    accent: Color,
    onClick: () -> Unit,
) {
    val tint by animateColorAsState(if (active) accent else Ink.copy(alpha = 0.7f), label = "mode")
    val dot by animateFloatAsState(if (active) 1f else 0f, spring(dampingRatio = 0.5f), label = "dot")
    GlassButton(icon = icon, contentDescription = null, onClick = onClick, size = 44.dp, bare = true) {
        Icon(icon, label, Modifier.size(24.dp), tint = tint)
        Box(
            Modifier
                .padding(top = 34.dp)
                .size(5.dp)
                .graphicsLayer {
                    scaleX = dot
                    scaleY = dot
                }
                .background(accent, CircleShape),
        )
    }
}

/**
 * Hueco entre líneas a partir del cual se asume que la voz ya paró (los LRC
 * sin marcador instrumental no traenen línea vacía): la mini-letra se oculta
 * a los [LYRIC_SING_HOLD_MS] de haber entrado la línea.
 */
private const val LYRIC_LONG_GAP_MS = 8_000L
private const val LYRIC_SING_HOLD_MS = 6_000L

/**
 * Letra sincronizada bajo la portada (Echo: PlayerSyncedLyricsView):
 * MISMA selección que la pantalla de Letras — se queda en la última línea
 * cuyo tiempo ya pasó, **con el mismo offsetMs** que usa LyricsScreen (sin
 * él la mini-letra iba por delante cuando el usuario ha ajustado la
 * sincronía). Antes de la primera línea no se muestra NADA (antes caía a la
 * línea 0 desde el segundo 0 y se adelantaba). Durante los tramos
 * instrumentales TAMPUCO se muestra nada: las líneas de marcador (timestamp
 * con texto vacío, p. ej. `[02:16.99]` → siguiente voz a `[03:06.69]`) se
 * mantienen en la lista y devuelven texto vacío; y si un hueco entre líneas
 * supera [LYRIC_LONG_GAP_MS] la línea visible se oculta a los
 * [LYRIC_SING_HOLD_MS] (los LRC sin marcador no traen línea instrumental).
 * Texto de 18 sp en negrita y la línea entra deslizándose desde abajo
 * saliendo hacia arriba, sin recorte (SizeTransform clip = false), igual que
 * Echo. Bloque de altura FIJA: cambiar de 0/1/2 líneas no mueve la portada.
 */
@Composable
private fun PlayerSyncedLine(
    lyrics: Lyrics?,
    smoothPosition: State<Long>,
    offsetMs: Int,
    modifier: Modifier = Modifier,
) {
    // Sin filtrar: las instrumentales (texto vacío) son las que marcan los
    // tramos de solo música.
    val lines = remember(lyrics) { lyrics?.lines.orEmpty() }
    Box(
        modifier = modifier,
        contentAlignment = Alignment.CenterStart,
    ) {
        if (lines.isNotEmpty()) {
            val currentLine = remember(smoothPosition, lines, offsetMs) {
                derivedStateOf {
                    val position = (smoothPosition.value - offsetMs).coerceAtLeast(0L)
                    val index = lines.indexAt(position)
                    val line = lines.getOrNull(index)
                    when {
                        // Antes de la primera línea o en marcador instrumental.
                        line == null -> ""
                        line.isInstrumental || line.text.isBlank() -> ""
                        else -> {
                            val windowMs = (lines.getOrNull(index + 1)?.timeMs ?: Long.MAX_VALUE) -
                                line.timeMs
                            val stillSinging = if (windowMs > LYRIC_LONG_GAP_MS) {
                                position < line.timeMs + LYRIC_SING_HOLD_MS
                            } else {
                                true
                            }
                            if (stillSinging) line.text else ""
                        }
                    }
                }
            }.value
            AnimatedContent(
                targetState = currentLine,
                transitionSpec = {
                    ContentTransform(
                        targetContentEnter = fadeIn() + slideInVertically { it / 3 },
                        initialContentExit = fadeOut() + slideOutVertically { -it / 3 },
                        sizeTransform = SizeTransform(clip = false),
                    )
                },
                label = "playerSyncedLyric",
            ) { text ->
                Text(
                    text = text,
                    style = MaterialTheme.typography.bodyLarge,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                    textAlign = TextAlign.Start,
                    color = Ink,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}
