package com.popmusic.app.ui.screens.home

import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyHorizontalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.data.recommendations.MOODS
import com.popmusic.app.data.recommendations.Mood
import com.popmusic.app.domain.Song
import com.popmusic.app.ui.components.prepareOnTouch
import com.popmusic.app.ui.components.Artwork
import com.popmusic.app.ui.components.FavoriteBadge
import com.popmusic.app.ui.components.GlassButton
import com.popmusic.app.ui.components.MusicLoader
import com.popmusic.app.ui.components.SectionHeader
import com.popmusic.app.ui.components.enterOnVisible
import com.popmusic.app.ui.screens.player.rememberCoverAccent
import com.popmusic.app.ui.theme.Faint
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.Surface3
import com.popmusic.app.ui.theme.pressScale

// Bloques del inicio: cada tipo de contenido con su propia forma.

private val Edge = 16.dp

@Composable
private fun Shelf(
    title: String,
    onSeeAll: (() -> Unit)? = null,
    onPlayAll: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeader(
            title = title,
            modifier = Modifier.padding(horizontal = Edge),
            action = onSeeAll?.let { "Ver todo" },
            onActionClick = onSeeAll,
            playAll = onPlayAll != null,
            onPlayAll = onPlayAll,
        )
        Spacer(Modifier.height(12.dp))
        content()
    }
}

/** Prepara el audio de lo que se ve para que suene al tocarlo. */
@Composable
private fun Warm(songs: List<Song>) {
    val context = LocalContext.current
    LaunchedEffect(songs.firstOrNull()?.id, songs.size) {
        (context.applicationContext as? PoPMusicApplication)?.audioUrlCache?.warm(songs.map { it.id })
    }
}

@Composable
private fun Modifier.tap(scale: Float = 0.96f, radius: Int = 16, bottom: Int = radius, onClick: () -> Unit): Modifier {
    val interaction = remember { MutableInteractionSource() }
    return pressScale(interaction, pressedScale = scale)
        .clip(RoundedCornerShape(radius.dp, radius.dp, bottom.dp, bottom.dp))
        .clickable(interaction, ripple(), onClick = onClick)
}

@Composable
private fun SongLine(song: Song, liked: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().prepareOnTouch(song.id).tap(0.97f, 14, onClick = onClick).padding(vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Artwork(url = song.thumbnailUrl, modifier = Modifier.size(54.dp), cornerRadius = 12.dp, iconSize = 20.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                song.title,
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = Ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                song.artist,
                style = MaterialTheme.typography.bodySmall,
                color = Faint,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (liked) FavoriteBadge(active = true)
        Spacer(Modifier.width(8.dp))
    }
}

/** Páginas de cuatro canciones que se pasan de lado. */
@Composable
internal fun PagedSongs(
    title: String,
    songs: List<Song>,
    favoriteIds: Set<String>,
    onPlay: (Song) -> Unit,
    onSeeAll: (() -> Unit)? = null,
) {
    Warm(songs)
    val pages = remember(songs) { songs.chunked(4) }
    val state = rememberLazyListState()
    val screen = LocalConfiguration.current.screenWidthDp.dp
    val width = if (pages.size > 1) screen - 60.dp else screen - Edge * 2
    Shelf(title, onSeeAll, onPlayAll = { onPlay(songs[0]) }) {
        LazyRow(
            state = state,
            flingBehavior = rememberSnapFlingBehavior(state),
            contentPadding = PaddingValues(horizontal = Edge),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            itemsIndexed(pages) { _, page ->
                Column(Modifier.width(width)) {
                    page.forEach { SongLine(it, it.id in favoriteIds) { onPlay(it) } }
                }
            }
        }
    }
}

/** Carátulas grandes en fila. */
@Composable
internal fun CoverSongs(title: String, songs: List<Song>, onPlay: (Song) -> Unit, onSeeAll: (() -> Unit)? = null) {
    Warm(songs)
    Shelf(title, onSeeAll, onPlayAll = { onPlay(songs[0]) }) {
        LazyRow(
            contentPadding = PaddingValues(horizontal = Edge),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            itemsIndexed(songs) { _, song -> Cover(song, 146) { onPlay(song) } }
        }
    }
}

@Composable
private fun Cover(song: Song, side: Int, onClick: () -> Unit) {
    Column(Modifier.width(side.dp).enterOnVisible().tap(0.95f, 20, 4, onClick)) {
        Artwork(url = song.thumbnailUrl, modifier = Modifier.size(side.dp), cornerRadius = 20.dp)
        Spacer(Modifier.height(8.dp))
        Text(
            song.title,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            color = Ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            song.artist,
            style = MaterialTheme.typography.bodySmall,
            color = Faint,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Lista de éxitos con el puesto en números enormes tras la carátula. */
@Composable
internal fun RankedSongs(title: String, songs: List<Song>, onPlay: (Song) -> Unit, onSeeAll: () -> Unit) {
    Warm(songs.take(10))
    Shelf(title, onSeeAll) {
        LazyRow(
            contentPadding = PaddingValues(horizontal = Edge),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            itemsIndexed(songs) { index, song ->
                val wide = if (index < 9) 40 else 74
                Box(Modifier.width((wide + 132).dp)) {
                    Text(
                        "${index + 1}",
                        letterSpacing = (-8).sp,
                        fontWeight = FontWeight.Black,
                        maxLines = 1,
                        softWrap = false,
                        style = MaterialTheme.typography.displayLarge.copy(
                            fontSize = 104.sp,
                            lineHeight = 104.sp,
                            brush = Brush.verticalGradient(listOf(Ink.copy(alpha = 0.85f), Ink.copy(alpha = 0.12f))),
                        ),
                        modifier = Modifier.offset(y = 34.dp),
                    )
                    Box(Modifier.padding(start = wide.dp)) { Cover(song, 132) { onPlay(song) } }
                }
            }
        }
    }
}

/** Una canción destacada con su color y las siguientes debajo. */
@Composable
internal fun SpotlightSongs(title: String, songs: List<Song>, favoriteIds: Set<String>, onPlay: (Song) -> Unit) {
    Warm(songs)
    val lead = songs[0]
    val tint = rememberCoverAccent(lead.thumbnailUrl)
    val card = Surface3
    Column(
        Modifier
            .padding(start = Edge, end = Edge, top = 28.dp)
            .fillMaxWidth()
            .enterOnVisible()
            .clip(RoundedCornerShape(26.dp))
            .drawBehind {
                drawRect(
                    Brush.verticalGradient(
                        listOf(lerp(card, tint.value, 0.42f).copy(alpha = 0.92f), card.copy(alpha = 0.72f)),
                    ),
                )
            }
            .padding(14.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().tap(0.98f, 18) { onPlay(lead) },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Artwork(url = lead.thumbnailUrl, modifier = Modifier.size(104.dp), cornerRadius = 18.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    title,
                    style = MaterialTheme.typography.labelMedium,
                    color = Ink.copy(alpha = 0.72f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    lead.title,
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.Bold,
                    color = Ink,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    lead.artist,
                    style = MaterialTheme.typography.bodyMedium,
                    color = Ink.copy(alpha = 0.72f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.width(8.dp))
            GlassButton(Icons.Rounded.PlayArrow, "Reproducir", { onPlay(lead) }, size = 40.dp, iconSize = 24.dp, active = true)
        }
        Spacer(Modifier.height(8.dp))
        songs.drop(1).take(4).forEach { SongLine(it, it.id in favoriteIds) { onPlay(it) } }
    }
}

/** Entrada a Music Flow con carátulas en abanico. */
@Composable
internal fun FlowCard(covers: List<Song>, tint: State<Color>, onClick: () -> Unit) {
    val card = Surface3
    Row(
        Modifier
            .padding(start = Edge, end = Edge, top = 28.dp)
            .fillMaxWidth()
            .height(92.dp)
            .enterOnVisible()
            .tap(0.97f, 26, onClick = onClick)
            .drawBehind {
                drawRect(Brush.horizontalGradient(listOf(lerp(card, tint.value, 0.5f), card.copy(alpha = 0.8f))))
            }
            .padding(start = 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Music Flow", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Ink)
            Text(
                "Desliza y descubre",
                style = MaterialTheme.typography.bodyMedium,
                color = Ink.copy(alpha = 0.7f),
                maxLines = 1,
            )
        }
        Box(Modifier.width(138.dp), contentAlignment = Alignment.Center) {
            covers.forEachIndexed { i, song ->
                Artwork(
                    url = song.thumbnailUrl,
                    cornerRadius = 12.dp,
                    modifier = Modifier
                        .offset(x = ((i - 1) * 30).dp, y = if (i == 1) 0.dp else 8.dp)
                        .graphicsLayer { rotationZ = (i - 1) * 12f }
                        .size(62.dp),
                )
            }
        }
    }
}

/** Dos tonos apagados por estado de ánimo. */
private val MoodColors = listOf(
    0xFF7A2E5D to 0xFF2C1230,
    0xFF9A4A22 to 0xFF35150F,
    0xFF1F6B63 to 0xFF0C2730,
    0xFF37548F to 0xFF131B3A,
    0xFF93364A to 0xFF330F1E,
    0xFF46517A to 0xFF161A2C,
    0xFF7A6227 to 0xFF2B1D0E,
    0xFF5A3B96 to 0xFF1D1240,
)

@Composable
internal fun MoodShelf(loading: String?, onPick: (Mood) -> Unit) {
    Shelf("Según tu ánimo") {
        LazyHorizontalGrid(
            rows = GridCells.Fixed(2),
            contentPadding = PaddingValues(horizontal = Edge),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            modifier = Modifier.fillMaxWidth().height(130.dp),
        ) {
            items(MOODS) { mood ->
                val (a, b) = MoodColors[MOODS.indexOf(mood) % MoodColors.size]
                Box(
                    Modifier
                        .width(158.dp)
                        .tap(0.95f, 18) { onPick(mood) }
                        .background(Brush.linearGradient(listOf(Color(a), Color(b))))
                        .padding(horizontal = 16.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (loading == mood.label) {
                        MusicLoader(size = 24.dp, color = Color.White)
                    } else {
                        Text(
                            mood.label,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            color = Color.White,
                            maxLines = 1,
                        )
                    }
                }
            }
        }
    }
}

/** Silueta del inicio mientras llega: late despacio. */
@Composable
internal fun HomeSkeleton() {
    val pulse = rememberInfiniteTransition(label = "skeleton").animateFloat(
        0.05f, 0.12f, infiniteRepeatable(tween(750), RepeatMode.Reverse), label = "pulse",
    )
    Column(Modifier.padding(horizontal = Edge, vertical = 28.dp)) {
        Bone(pulse, Modifier.width(140.dp).height(20.dp))
        Spacer(Modifier.height(16.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            repeat(2) { Bone(pulse, Modifier.weight(1f).aspectRatio(1f), 20) }
        }
        Spacer(Modifier.height(24.dp))
        repeat(4) {
            Row(Modifier.padding(vertical = 5.dp), verticalAlignment = Alignment.CenterVertically) {
                Bone(pulse, Modifier.size(54.dp))
                Spacer(Modifier.width(12.dp))
                Column {
                    Bone(pulse, Modifier.width(180.dp).height(13.dp), 6)
                    Spacer(Modifier.height(8.dp))
                    Bone(pulse, Modifier.width(110.dp).height(11.dp), 6)
                }
            }
        }
    }
}

@Composable
private fun Bone(pulse: State<Float>, modifier: Modifier, radius: Int = 12) {
    val ink = Ink
    Box(modifier.clip(RoundedCornerShape(radius.dp)).drawBehind { drawRect(ink.copy(alpha = pulse.value)) })
}
