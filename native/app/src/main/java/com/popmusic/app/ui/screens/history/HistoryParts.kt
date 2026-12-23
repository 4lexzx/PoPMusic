package com.popmusic.app.ui.screens.history

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.popmusic.app.data.recent.RecentStore
import com.popmusic.app.ui.components.Artwork
import com.popmusic.app.ui.components.prepareOnTouch
import com.popmusic.app.ui.theme.Faint
import com.popmusic.app.ui.theme.Ink
import com.popmusic.app.ui.theme.pressScale
import java.util.Calendar

@Composable
internal fun Heading(text: String, actions: @Composable () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp).height(40.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text,
            Modifier.weight(1f),
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
        )
        actions()
    }
}

@Composable
internal fun RepeatedCard(entry: RecentStore.Played, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Column(
        Modifier
            .width(116.dp)
            .prepareOnTouch(entry.song.id)
            .pressScale(interaction, pressedScale = 0.95f)
            .clickable(interaction, null, onClick = onClick),
    ) {
        Artwork(entry.song.thumbnailUrl, Modifier.size(116.dp), cornerRadius = 18.dp)
        Spacer(Modifier.height(8.dp))
        Text(
            entry.song.title,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            color = Ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text("${entry.plays} veces", style = MaterialTheme.typography.bodySmall, color = Faint, maxLines = 1)
    }
}

internal fun dayOf(at: Long): Long = Calendar.getInstance().run {
    timeInMillis = at
    get(Calendar.YEAR) * 1000L + get(Calendar.DAY_OF_YEAR)
}

internal fun byDay(list: List<RecentStore.Played>): List<Pair<String, List<RecentStore.Played>>> {
    val now = System.currentTimeMillis()
    val day = 24 * 3_600_000L
    return list.groupBy {
        when {
            dayOf(it.at) == dayOf(now) -> "Hoy"
            dayOf(it.at) == dayOf(now - day) -> "Ayer"
            now - it.at < 7 * day -> "Esta semana"
            now - it.at < 30 * day -> "Este mes"
            else -> "Antes"
        }
    }.toList()
}

internal fun ago(at: Long): String {
    val now = System.currentTimeMillis()
    val minutes = (now - at) / 60_000
    val days = minutes / (24 * 60)
    return when {
        at <= 0L -> "hace tiempo"
        minutes < 1 -> "ahora"
        minutes < 60 -> "hace $minutes min"
        dayOf(at) == dayOf(now) -> "hace ${minutes / 60} h"
        days < 2 -> "ayer"
        else -> "hace $days días"
    }
}
