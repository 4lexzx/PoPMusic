package com.popmusic.app.ui.screens.library

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.data.music.MusicService
import com.popmusic.app.domain.Playlist
import com.popmusic.app.domain.Song
import com.popmusic.app.ui.components.ArtworkCollage
import com.popmusic.app.ui.components.BrandIcons
import com.popmusic.app.ui.components.SolidMenuDivider
import com.popmusic.app.ui.components.SolidMenuRow
import com.popmusic.app.ui.theme.Danger
import com.popmusic.app.ui.theme.Faint
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.pressScale

/** Opciones de una playlist: lo más usado con botones, lo demás en filas. */
@Composable
internal fun PlaylistMenu(
    playlist: Playlist,
    canSync: Boolean,
    onPlay: (List<Song>, Int) -> Unit,
    onSync: () -> Unit,
    onExport: (MusicService) -> Unit,
    onRename: () -> Unit,
    onDelete: () -> Unit,
    dismiss: () -> Unit,
) {
    val context = LocalContext.current
    val app = context.applicationContext as PoPMusicApplication
    val songs = playlist.songs
    val count = if (songs.size == 1) "1 canción" else "${songs.size} canciones"
    fun run(action: () -> Unit) {
        dismiss()
        action()
    }
    Column(Modifier.width(228.dp)) {
        Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            ArtworkCollage(
                urls = songs.take(4).map { it.thumbnailUrl },
                modifier = Modifier.size(42.dp),
                cornerRadius = 10.dp,
                iconSize = 18.dp,
            )
            Spacer(Modifier.width(10.dp))
            Column {
                Text(
                    playlist.name,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.Bold,
                    color = Ink,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(count, style = MaterialTheme.typography.bodySmall, color = Faint)
            }
        }
        if (songs.isNotEmpty()) {
            Row(
                Modifier.fillMaxWidth().padding(4.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Tile(Icons.Rounded.PlayArrow, "Oír", Modifier.weight(1f)) { run { onPlay(songs, 0) } }
                Tile(Icons.Rounded.Shuffle, "Mezclar", Modifier.weight(1f)) {
                    run { onPlay(songs.shuffled(), 0) }
                }
                Tile(Icons.Rounded.QueueMusic, "A la cola", Modifier.weight(1f)) {
                    run {
                        app.playerConnection.addToQueue(songs)
                        Toast.makeText(context, "Añadida a la cola", Toast.LENGTH_SHORT).show()
                    }
                }
            }
            SolidMenuRow(Icons.Rounded.Download, "Descargar todo") {
                run {
                    val pending = songs.filterNot { app.downloadRepository.isDownloaded(it.id) }
                    pending.forEach { app.downloadRepository.download(it) }
                    val text = if (pending.isEmpty()) "Ya está descargada" else "Descargando ${pending.size}"
                    Toast.makeText(context, text, Toast.LENGTH_SHORT).show()
                }
            }
        }
        if (canSync) SolidMenuRow(Icons.Rounded.Sync, "Sincronizar…") { run(onSync) }
        SolidMenuRow(BrandIcons.YouTube, "Exportar a YouTube", iconTint = Color.Unspecified) {
            run { onExport(MusicService.YOUTUBE) }
        }
        SolidMenuRow(BrandIcons.Spotify, "Exportar a Spotify", iconTint = Color.Unspecified) {
            run { onExport(MusicService.SPOTIFY) }
        }
        SolidMenuRow(Icons.Rounded.Edit, "Cambiar nombre") { run(onRename) }
        SolidMenuDivider()
        SolidMenuRow(Icons.Rounded.Delete, "Eliminar playlist", tint = Danger) { run(onDelete) }
    }
}

@Composable
private fun Tile(icon: ImageVector, label: String, modifier: Modifier, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Column(
        modifier
            .pressScale(interaction, pressedScale = 0.93f)
            .clip(RoundedCornerShape(12.dp))
            .background(Ink.copy(alpha = 0.08f))
            .clickable(interaction, ripple(), onClick = onClick)
            .padding(vertical = 9.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(icon, null, Modifier.size(20.dp), tint = Ink)
        Spacer(Modifier.height(4.dp))
        Text(label, style = MaterialTheme.typography.labelMedium, color = Ink, maxLines = 1)
    }
}
