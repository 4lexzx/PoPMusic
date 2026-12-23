package com.popmusic.app.ui.screens.account

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Edit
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
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import com.popmusic.app.ui.components.Artwork
import com.popmusic.app.ui.components.panel
import com.popmusic.app.ui.components.rememberArtistPhoto
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.Muted
import com.popmusic.app.ui.theme.Surface2
import com.popmusic.app.ui.theme.Surface3
import com.popmusic.app.ui.theme.blurIfSupported
import com.popmusic.app.ui.theme.pressScale

internal val CardShape = RoundedCornerShape(22.dp)

@Composable
internal fun Title(text: String) {
    Text(
        text,
        Modifier.padding(top = 12.dp, bottom = 10.dp),
        style = MaterialTheme.typography.titleLarge,
        fontWeight = FontWeight.Bold,
        color = Ink,
    )
}

/** La foto, muy desenfocada, da color a la tarjeta. */
@Composable
internal fun ProfileCard(name: String, detail: String, avatarUrl: String?, onEdit: () -> Unit) {
    val hasPhoto = !avatarUrl.isNullOrBlank()
    val content = if (hasPhoto) Color.White else Ink
    Box(Modifier.fillMaxWidth().height(132.dp).clip(CardShape).background(Surface2)) {
        if (hasPhoto) {
            AsyncImage(
                model = avatarUrl,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize().blurIfSupported(38.dp),
            )
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f)))
        }
        Row(
            Modifier.fillMaxSize().padding(start = 18.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .size(84.dp)
                    .clip(CircleShape)
                    .background(Surface3)
                    .border(2.dp, content.copy(alpha = 0.7f), CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                if (hasPhoto) {
                    AsyncImage(
                        model = avatarUrl,
                        contentDescription = "Foto de perfil",
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Text(
                        name.take(1).uppercase(),
                        style = MaterialTheme.typography.headlineMedium,
                        fontWeight = FontWeight.Bold,
                        color = Ink,
                    )
                }
            }
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    name,
                    style = MaterialTheme.typography.headlineMedium,
                    fontWeight = FontWeight.Bold,
                    color = content,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    detail,
                    style = MaterialTheme.typography.bodyMedium,
                    color = content.copy(alpha = 0.75f),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Icon(
                Icons.Rounded.Edit,
                "Cambiar apodo",
                Modifier.clip(CircleShape).clickable(onClick = onEdit).padding(13.dp).size(19.dp),
                tint = content.copy(alpha = 0.85f),
            )
        }
    }
}

@Composable
internal fun Stat(count: Int, label: String, icon: ImageVector, modifier: Modifier, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier
            .pressScale(interaction, pressedScale = 0.95f)
            .clip(shape)
            .panel(shape, 0.55f)
            .clickable(interaction, ripple(), onClick = onClick)
            .padding(14.dp),
    ) {
        Icon(icon, null, Modifier.size(19.dp), tint = Muted)
        Spacer(Modifier.height(10.dp))
        Text("$count", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Ink)
        Text(label, style = MaterialTheme.typography.bodySmall, color = Muted, maxLines = 1)
    }
}

@Composable
internal fun TopArtist(name: String, plays: Int) {
    val photo = rememberArtistPhoto(name)
    Column(Modifier.width(84.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Artwork(photo.url, Modifier.size(84.dp), cornerRadius = 42.dp)
        Spacer(Modifier.height(6.dp))
        Text(
            name,
            style = MaterialTheme.typography.labelLarge,
            color = Ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            if (plays == 1) "1 vez" else "$plays veces",
            style = MaterialTheme.typography.bodySmall,
            color = Muted,
        )
    }
}

@Composable
internal fun Option(icon: ImageVector, title: String, detail: String?, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(interaction, ripple(), onClick = onClick)
            .pressScale(interaction, pressedScale = 0.98f)
            .padding(horizontal = 16.dp, vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, Modifier.size(22.dp), tint = Ink)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = Ink)
            if (detail != null) Text(detail, style = MaterialTheme.typography.bodySmall, color = Muted)
        }
        Icon(Icons.Rounded.ChevronRight, null, Modifier.size(20.dp), tint = Muted)
    }
}
