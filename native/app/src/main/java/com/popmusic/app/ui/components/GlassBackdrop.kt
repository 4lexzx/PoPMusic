package com.popmusic.app.ui.components

import android.content.Context
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import coil3.BitmapImage
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import com.popmusic.app.core.PopCore
import com.popmusic.app.ui.theme.Black
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/**
 * Carátula desenfocada de fondo. El desenfoque se calcula UNA vez en Rust
 * sobre una copia diminuta y se guarda; dibujarla ya no cuesta nada, a
 * diferencia del desenfoque en vivo, que se repetía en cada fotograma.
 */
@Composable
fun GlassBackdrop(
    url: String?,
    modifier: Modifier = Modifier,
    imageAlpha: Float = 0.65f,
    dimTop: Float = 0.35f,
    dimBottom: Float = 0.94f,
) {
    val context = LocalContext.current
    var image by remember { mutableStateOf(url?.let(blurred::get)) }
    LaunchedEffect(url) {
        image = when {
            url.isNullOrBlank() -> null
            else -> blurred.get(url) ?: blurCover(context, url)?.also { blurred.put(url, it) }
        }
    }
    Box(modifier = modifier) {
        Crossfade(image, animationSpec = tween(500), label = "backdrop") { cover ->
            Canvas(Modifier.fillMaxSize()) {
                if (cover == null) return@Canvas
                // Recorte centrado, como ContentScale.Crop.
                val side = maxOf(size.width, size.height)
                drawImage(
                    image = cover,
                    dstOffset = IntOffset(
                        ((size.width - side) / 2f).roundToInt(),
                        ((size.height - side) / 2f).roundToInt(),
                    ),
                    dstSize = IntSize(side.roundToInt(), side.roundToInt()),
                    alpha = imageAlpha,
                    filterQuality = FilterQuality.High,
                )
            }
        }
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        listOf(Black.copy(alpha = dimTop), Black.copy(alpha = dimBottom)),
                    ),
                ),
        )
    }
}

private const val SIDE = 72
private const val RADIUS = 6
private val blurred = LruCache<String, ImageBitmap>(24)

private suspend fun blurCover(context: Context, url: String): ImageBitmap? = withContext(Dispatchers.IO) {
    runCatching {
        val request = ImageRequest.Builder(context).data(url).size(SIDE * 2).build()
        val source = (SingletonImageLoader.get(context).execute(request).image as? BitmapImage)?.bitmap
            ?: return@runCatching null
        // Las imágenes "hardware" no dejan leer sus píxeles.
        val readable = if (source.config == Bitmap.Config.HARDWARE) {
            source.copy(Bitmap.Config.ARGB_8888, false)
        } else {
            source
        }
        val side = minOf(readable.width, readable.height)
        val square = Bitmap.createBitmap(readable, (readable.width - side) / 2, (readable.height - side) / 2, side, side)
        val small = Bitmap.createScaledBitmap(square, SIDE, SIDE, true)
        val pixels = IntArray(SIDE * SIDE)
        small.getPixels(pixels, 0, SIDE, 0, 0, SIDE, SIDE)
        PopCore.blur(pixels, SIDE, SIDE, RADIUS)
        Bitmap.createBitmap(pixels, SIDE, SIDE, Bitmap.Config.ARGB_8888).asImageBitmap()
    }.getOrNull()
}
