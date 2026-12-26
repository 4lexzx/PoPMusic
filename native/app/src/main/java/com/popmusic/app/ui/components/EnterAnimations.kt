package com.popmusic.app.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import com.popmusic.app.ui.theme.LocalReduceMotion

/**
 * Fundido corto la primera vez que algo aparece en pantalla. Al volver a una
 * pantalla o al subir y bajar por una lista ya está ahí: no se repite.
 */
@Composable
fun Modifier.enterOnVisible(delayMillis: Int = 0): Modifier {
    if (LocalReduceMotion.current) return this
    var seen by rememberSaveable { mutableStateOf(false) }
    val progress = remember { Animatable(if (seen) 1f else 0f) }
    LaunchedEffect(Unit) {
        seen = true
        if (progress.value < 1f) {
            progress.animateTo(1f, tween(160, delayMillis.coerceAtMost(60), FastOutSlowInEasing))
        }
    }
    return graphicsLayer {
        alpha = progress.value
        translationY = (1f - progress.value) * 10f
    }
}
