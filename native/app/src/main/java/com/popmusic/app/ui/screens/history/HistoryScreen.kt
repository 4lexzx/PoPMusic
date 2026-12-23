package com.popmusic.app.ui.screens.history

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.data.recent.RecentStore
import com.popmusic.app.domain.Song
import com.popmusic.app.ui.components.EmptyState
import com.popmusic.app.ui.components.GlassButton
import com.popmusic.app.ui.components.GlassDialog
import com.popmusic.app.ui.components.GlassDialogActions
import com.popmusic.app.ui.components.GlassDialogHeader
import com.popmusic.app.ui.components.GlassPrimaryButton
import com.popmusic.app.ui.components.GlassTextButton
import com.popmusic.app.ui.components.GlassTextField
import com.popmusic.app.ui.components.SolidMenuRow
import com.popmusic.app.ui.components.TrackRow
import com.popmusic.app.ui.theme.Danger
import com.popmusic.app.ui.theme.Faint

/** Lo escuchado, por días, con lo que más se repite arriba. */
@Composable
fun HistoryScreen(
    onBack: () -> Unit,
    onPlay: (List<Song>, Int) -> Unit,
    onAddToPlaylist: (Song) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    var played by remember { mutableStateOf(RecentStore.played(context)) }
    var query by remember { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    val library by (context.applicationContext as PoPMusicApplication).libraryRepository.state.collectAsState()
    val favorites = remember(library.favorites) { library.favorites.mapTo(HashSet()) { it.id } }

    val shown = remember(played, query) {
        val text = query.trim()
        played.filter {
            text.isEmpty() || it.song.title.contains(text, true) || it.song.artist.contains(text, true)
        }
    }
    val songs = remember(shown) { shown.map { it.song } }
    val days = remember(shown) { byDay(shown) }
    val repeated = remember(played) {
        played.filter { it.plays > 1 }.sortedByDescending { it.plays }.take(12)
    }

    Column(modifier.fillMaxSize().statusBarsPadding()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            GlassButton(Icons.Rounded.ArrowBack, "Volver", onBack, size = 42.dp)
            Column(Modifier.weight(1f).padding(start = 6.dp)) {
                Text("Recientes", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                if (played.isNotEmpty()) {
                    val today = remember(played) {
                        val now = dayOf(System.currentTimeMillis())
                        played.count { dayOf(it.at) == now }
                    }
                    Text(
                        if (today > 0) "$today hoy · ${played.size} en total" else "${played.size} canciones",
                        style = MaterialTheme.typography.bodySmall,
                        color = Faint,
                    )
                }
            }
            if (played.isNotEmpty()) {
                GlassButton(
                    if (searching) Icons.Rounded.Close else Icons.Rounded.Search,
                    if (searching) "Cerrar búsqueda" else "Buscar en recientes",
                    onClick = {
                        searching = !searching
                        query = ""
                    },
                    size = 42.dp,
                )
                GlassButton(
                    Icons.Rounded.DeleteSweep,
                    "Borrar historial",
                    onClick = { confirmClear = true },
                    size = 42.dp,
                )
            }
        }

        if (searching) {
            GlassTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = "Busca en lo que has escuchado",
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            )
        }

        if (shown.isEmpty()) {
            EmptyState(
                title = if (played.isEmpty()) "Sin historial todavía" else "Nada con ese nombre",
                subtitle = if (played.isEmpty()) {
                    "Las canciones que escuches aparecerán aquí."
                } else {
                    "Prueba con otra palabra o con el artista."
                },
                icon = { Icon(Icons.Rounded.History, null, Modifier.size(40.dp), tint = Faint) },
            )
        } else {
            LazyColumn(contentPadding = PaddingValues(bottom = 170.dp)) {
                if (query.isBlank() && repeated.size >= 3) {
                    item(key = "repeated") {
                        Column {
                            Heading("Lo que más repites")
                            LazyRow(
                                contentPadding = PaddingValues(horizontal = 16.dp),
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                items(repeated, key = { it.song.id }) { entry ->
                                    RepeatedCard(entry) {
                                        onPlay(repeated.map { it.song }, repeated.indexOf(entry))
                                    }
                                }
                            }
                        }
                    }
                }
                var index = 0
                days.forEachIndexed { d, (day, entries) ->
                    val first = index
                    index += entries.size
                    item(key = "day-$day") {
                        Heading(day) {
                            if (d == 0) {
                                GlassButton(
                                    Icons.Rounded.Shuffle, "Aleatorio",
                                    { onPlay(songs.shuffled(), 0) }, size = 38.dp, iconSize = 19.dp,
                                )
                                Spacer(Modifier.width(8.dp))
                                GlassButton(
                                    Icons.Rounded.PlayArrow, "Reproducir",
                                    { onPlay(songs, 0) }, size = 38.dp, iconSize = 21.dp,
                                )
                            }
                        }
                    }
                    items(entries.size, key = { entries[it].song.id }) { i ->
                        val entry = entries[i]
                        TrackRow(
                            title = entry.song.title,
                            artist = "${entry.song.artist} · ${ago(entry.at)}",
                            artworkUrl = entry.song.thumbnailUrl,
                            liked = entry.song.id in favorites,
                            songId = entry.song.id,
                            modifier = Modifier.padding(horizontal = 10.dp),
                            onClick = { onPlay(songs, first + i) },
                            moreMenu = { dismiss ->
                                SolidMenuRow(Icons.Rounded.PlaylistAdd, "Añadir a playlist") {
                                    dismiss()
                                    onAddToPlaylist(entry.song)
                                }
                                SolidMenuRow(Icons.Rounded.Close, "Quitar del historial", tint = Danger) {
                                    dismiss()
                                    RecentStore.remove(context, entry.song.id)
                                    played = played.filter { it.song.id != entry.song.id }
                                }
                            },
                        )
                    }
                }
            }
        }
    }

    if (confirmClear) {
        GlassDialog(onDismiss = { confirmClear = false }) {
            GlassDialogHeader(
                title = "¿Borrar el historial?",
                subtitle = "Se quitan las ${played.size} canciones de Recientes. No afecta a tus playlists.",
                onClose = { confirmClear = false },
            )
            Spacer(Modifier.height(18.dp))
            GlassDialogActions {
                GlassTextButton(
                    text = "Cancelar",
                    onClick = { confirmClear = false },
                    modifier = Modifier.weight(1f),
                )
                GlassPrimaryButton(
                    text = "Borrar",
                    onClick = {
                        RecentStore.clear(context)
                        played = emptyList()
                        confirmClear = false
                    },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}
