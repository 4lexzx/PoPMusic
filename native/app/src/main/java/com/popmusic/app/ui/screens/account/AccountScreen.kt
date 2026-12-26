package com.popmusic.app.ui.screens.account

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowBack
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Login
import androidx.compose.material.icons.rounded.Logout
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.data.auth.AuthSession
import com.popmusic.app.data.library.LibraryRepository
import com.popmusic.app.data.recent.RecentStore
import com.popmusic.app.domain.Song
import com.popmusic.app.ui.components.GlassDialog
import com.popmusic.app.ui.components.GlassDialogActions
import com.popmusic.app.ui.components.GlassDialogHeader
import com.popmusic.app.ui.components.GlassPrimaryButton
import com.popmusic.app.ui.components.GlassTextButton
import com.popmusic.app.ui.components.GlassTextField
import com.popmusic.app.ui.components.PopIconButton
import com.popmusic.app.ui.components.TrackRow
import com.popmusic.app.ui.components.panel
import com.popmusic.app.ui.screens.library.LibraryViewModel
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.Muted
import com.popmusic.app.ui.theme.Surface2

/**
 * Perfil de cuenta (icono de la persona). Quién eres, qué escuchas más y las
 * opciones de la cuenta.
 */
@Composable
fun AccountScreen(
    onBack: () -> Unit,
    onOpenPlaylist: (String) -> Unit,
    onPlay: (List<Song>, Int) -> Unit,
    onOpenAuth: () -> Unit,
    onSignOut: () -> Unit,
    onOpenHistory: () -> Unit = {},
    onOpenTastes: () -> Unit = {},
    onOpenSettings: () -> Unit = {},
    session: AuthSession?,
    modifier: Modifier = Modifier,
    viewModel: LibraryViewModel = viewModel(),
) {
    val state by viewModel.state.collectAsState()
    val preferences = (LocalContext.current.applicationContext as PoPMusicApplication).preferences
    val nickname by preferences.nickname.collectAsState()
    var editing by rememberSaveable { mutableStateOf(false) }
    val fallback = session?.email?.substringBefore("@")?.takeIf { it.isNotBlank() } ?: "Invitado"
    val name = nickname.ifBlank { fallback }

    Column(
        modifier = modifier
            .fillMaxSize()
            .statusBarsPadding()
            .padding(horizontal = 16.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.clip(CircleShape).background(Surface2)) {
                PopIconButton(
                    icon = Icons.Rounded.ArrowBack,
                    filled = true,
                    contentDescription = "Volver",
                    onClick = onBack,
                )
            }
            Spacer(Modifier.size(14.dp))
            Text(
                text = "Cuenta",
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold,
                color = Ink,
                modifier = Modifier.weight(1f),
            )
        }

        val context = LocalContext.current
        val played = remember { RecentStore.played(context) }
        val top = remember(played) { played.sortedByDescending { it.plays }.take(5) }
        val artists = remember(played) {
            played.filter { it.song.artist.isNotBlank() }
                .groupBy { it.song.artist.split(" - Topic", ",", "&").first().trim() }
                .map { (artist, list) -> artist to list.sumOf { it.plays } }
                .sortedByDescending { it.second }
                .take(8)
        }
        LazyColumn(
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(bottom = 170.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(key = "profile") {
                ProfileCard(
                    name = name,
                    detail = session?.email ?: "Inicia sesión para sincronizar tu música",
                    avatarUrl = session?.avatarUrl,
                    onEdit = { editing = true },
                )
            }
            item(key = "stats") {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Stat(state.favorites.size, "Favoritas", Icons.Rounded.Favorite, Modifier.weight(1f)) {
                        onOpenPlaylist(LibraryRepository.FAVORITES_ID)
                    }
                    Stat(state.downloads.size, "Descargas", Icons.Rounded.Download, Modifier.weight(1f)) {
                        onOpenPlaylist(LibraryRepository.DOWNLOADS_ID)
                    }
                    Stat(played.size, "Escuchadas", Icons.Rounded.History, Modifier.weight(1f), onOpenHistory)
                }
            }
            if (artists.size >= 3) {
                item(key = "artists") {
                    Column {
                        Title("Tus artistas del momento")
                        LazyRow(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            items(artists, key = { it.first }) { (artist, plays) -> TopArtist(artist, plays) }
                        }
                    }
                }
            }
            if (top.size >= 3) {
                item(key = "top") {
                    Column {
                        Title("Tus más escuchadas")
                        Column(Modifier.clip(CardShape).panel(CardShape, 0.55f).padding(6.dp)) {
                            top.forEachIndexed { i, entry ->
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(
                                        "${i + 1}",
                                        Modifier.width(30.dp),
                                        style = MaterialTheme.typography.titleMedium,
                                        fontWeight = FontWeight.Bold,
                                        color = if (i == 0) Ink else Muted,
                                        textAlign = TextAlign.Center,
                                    )
                                    TrackRow(
                                        title = entry.song.title,
                                        artist = entry.song.artist,
                                        artworkUrl = entry.song.thumbnailUrl,
                                        songId = entry.song.id,
                                        onClick = { onPlay(top.map { it.song }, i) },
                                    )
                                }
                            }
                        }
                    }
                }
            }
            item(key = "options") {
                Column {
                    Title("Tu cuenta")
                    Column(Modifier.clip(CardShape).panel(CardShape, 0.55f)) {
                        Option(Icons.Rounded.AutoAwesome, "Gustos musicales", "Ajusta lo que te recomendamos", onOpenTastes)
                        Option(Icons.Rounded.Settings, "Ajustes", "Sonido, apariencia y más", onOpenSettings)
                        if (session != null) {
                            val cloud = (context.applicationContext as PoPMusicApplication).cloudSync
                            val status by cloud.status.collectAsState()
                            Option(Icons.Rounded.CloudSync, "Biblioteca en la nube", status, cloud::now)
                            Option(Icons.Rounded.Logout, "Cerrar sesión", null, onSignOut)
                        } else {
                            Option(Icons.Rounded.Login, "Iniciar sesión", "Guarda tu música en la nube", onOpenAuth)
                        }
                    }
                }
            }
        }
    }

    if (editing) {
        var draft by rememberSaveable { mutableStateOf(nickname) }
        GlassDialog(onDismiss = { editing = false }) {
            GlassDialogHeader(
                title = "Tu apodo",
                subtitle = "Se muestra en tu cuenta y en las salas.",
                onClose = { editing = false },
            )
            Spacer(Modifier.height(16.dp))
            GlassTextField(
                value = draft,
                onValueChange = { draft = it.take(20) },
                placeholder = fallback,
            )
            Spacer(Modifier.height(6.dp))
            Text(
                "${draft.length} de 20 · Déjalo vacío para usar «$fallback»",
                style = MaterialTheme.typography.bodySmall,
                color = Muted,
            )
            Spacer(Modifier.height(18.dp))
            GlassDialogActions {
                GlassTextButton(
                    text = "Cancelar",
                    onClick = { editing = false },
                    modifier = Modifier.weight(1f),
                )
                GlassPrimaryButton(
                    text = "Guardar",
                    onClick = {
                        preferences.setNickname(draft)
                        editing = false
                    },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}
