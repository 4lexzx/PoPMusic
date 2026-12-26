package com.popmusic.app.ui.glass

import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.neverEqualPolicy
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.layer.CompositingStrategy
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.toSize
import com.popmusic.app.ui.glass.backdrop.Backdrop

/** El desenfoque esconde de sobra que se calcule a un cuarto de tamaño. */
private const val STRIP_SCALE = 0.25f
private const val MAX_GLASSES = 6

/**
 * Lo que hay detrás de la barra de abajo, preparado UNA vez para todas las
 * piezas de cristal: un desenfoque pequeño y una sola pasada de lente. Antes
 * cada pieza hacía las suyas (unas quince por fotograma) y la gráfica no llegaba.
 */
class GlassStrip internal constructor(
    private val source: Backdrop,
    private val soft: GraphicsLayer,
    private val bent: GraphicsLayer,
    private val lensPx: Float,
) : Backdrop {
    private var place: LayoutCoordinates? by mutableStateOf(null, neverEqualPolicy())
    private val glasses = LinkedHashMap<Any, Rect>()
    private val shader: Any? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) RuntimeShader(LENS) else null

    /** Con sombreadores propios la lente también se hace aquí. */
    val lens: Boolean get() = shader != null

    override val isCoordinatesDependent = true

    /** Zona que se prepara: va justo debajo de los cristales. */
    val modifier = Modifier
        .onGloballyPositioned { place = it }
        .drawBehind {
            val at = place ?: return@drawBehind
            val small = IntSize((size.width * STRIP_SCALE).toInt().coerceAtLeast(1), (size.height * STRIP_SCALE).toInt().coerceAtLeast(1))
            soft.record(this, layoutDirection, small) {
                scale(STRIP_SCALE, Offset.Zero) {
                    with(source) { drawBackdrop(this@scale, at, null) }
                }
            }
            if (lens) {
                bent.record(this, layoutDirection, IntSize(size.width.toInt(), size.height.toInt())) {
                    scale(1f / STRIP_SCALE, Offset.Zero) { drawLayer(soft) }
                }
            }
        }

    /** Dónde está cada cristal; la lente se recalcula solo si alguno se mueve. */
    fun set(key: Any, at: LayoutCoordinates?) {
        val strip = place?.takeIf { it.isAttached }
        val next = if (at == null || strip == null || !at.isAttached) {
            null
        } else {
            Rect(strip.localPositionOf(at), at.size.toSize())
        }
        val before = if (next == null) glasses.remove(key) else glasses.put(key, next)
        if (before != next && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) bend()
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun bend() {
        val s = shader as RuntimeShader
        val boxes = FloatArray(MAX_GLASSES * 4)
        glasses.values.toList().takeLast(MAX_GLASSES).forEachIndexed { i, r ->
            boxes[i * 4] = r.center.x
            boxes[i * 4 + 1] = r.center.y
            boxes[i * 4 + 2] = r.width / 2f
            boxes[i * 4 + 3] = r.height / 2f
        }
        s.setFloatUniform("boxes", boxes)
        s.setFloatUniform("lens", lensPx)
        bent.renderEffect = RenderEffect.createRuntimeShaderEffect(s, "content").asComposeRenderEffect()
    }

    /** Trozo que toca a un cristal, ya con su lente; el recorte lo pone quien llama. */
    fun DrawScope.glass(key: Any, tint: Color) {
        val r = glasses[key] ?: return
        translate(-r.left, -r.top) { drawLayer(bent) }
        drawRect(tint, size = size)
    }

    override fun DrawScope.drawBackdrop(
        density: Density,
        coordinates: LayoutCoordinates?,
        layerBlock: (GraphicsLayerScope.() -> Unit)?,
    ) {
        val at = place?.takeIf { it.isAttached } ?: return
        val offset = at.localPositionOf(coordinates ?: return)
        withTransform({
            translate(-offset.x, -offset.y)
            scale(1f / STRIP_SCALE, 1f / STRIP_SCALE, Offset.Zero)
        }) { drawLayer(soft) }
    }
}

/** Cristal que sale de la franja compartida. */
@Composable
internal fun Modifier.stripGlass(strip: GlassStrip, tint: Color): Modifier {
    val key = remember { Any() }
    var moved by remember { mutableStateOf(Unit, neverEqualPolicy()) }
    DisposableEffect(strip) { onDispose { strip.set(key, null) } }
    return onGloballyPositioned {
        strip.set(key, it)
        moved = Unit
    }.drawBehind {
        moved
        with(strip) { glass(key, tint) }
    }
}

@RequiresApi(Build.VERSION_CODES.S)
@Composable
fun rememberGlassStrip(source: Backdrop, blurDp: Float, saturation: Float, lensDp: Float): GlassStrip {
    val soft = rememberGraphicsLayer()
    val bent = rememberGraphicsLayer()
    val density = LocalDensity.current.density
    return remember(source, soft, bent, density, blurDp, saturation, lensDp) {
        val radius = blurDp * density * STRIP_SCALE
        val color = RenderEffect.createColorFilterEffect(ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(saturation) }))
        soft.renderEffect = RenderEffect.createBlurEffect(radius, radius, color, Shader.TileMode.CLAMP).asComposeRenderEffect()
        soft.compositingStrategy = CompositingStrategy.Offscreen
        bent.compositingStrategy = CompositingStrategy.Offscreen
        GlassStrip(source, soft, bent, lensDp * density)
    }
}

/**
 * Misma lente y misma dispersión de color que [com.popmusic.app.ui.glass.backdrop],
 * para todas las piezas (redondeadas del todo) en una pasada.
 */
private const val LENS = """
uniform shader content;
uniform float4 boxes[$MAX_GLASSES];
uniform float lens;

half4 main(float2 coord) {
    float best = 1.0;
    float4 box = float4(0.0);
    for (int i = 0; i < $MAX_GLASSES; i++) {
        float4 b = boxes[i];
        float r = min(b.z, b.w);
        float2 q = abs(coord - b.xy) - (b.zw - float2(r));
        float sd = length(max(q, 0.0)) - r + min(max(q.x, q.y), 0.0);
        if (b.z > 0.0 && sd < best) { best = sd; box = b; }
    }
    if (best >= 1.0) return half4(0.0);
    if (-best >= lens) return content.eval(coord);
    float2 c = coord - box.xy;
    float r = min(box.z, box.w);
    float k = 1.0 - min(-min(best, 0.0) / lens, 1.0);
    float d = -(1.0 - sqrt(1.0 - k * k)) * lens;
    float2 q = abs(c) - (box.zw - float2(r));
    float2 g;
    if (q.x >= 0.0 || q.y >= 0.0) {
        g = sign(c) * normalize(max(q, 0.0) + float2(0.0001));
    } else {
        float gx = step(q.y, q.x);
        g = sign(c) * float2(gx, 1.0 - gx);
    }
    g = normalize(g + normalize(c + float2(0.0001)));
    float2 at = coord + d * g;
    float2 s = d * g * ((c.x * c.y) / (box.z * box.w));
    half4 a1 = content.eval(at + s);
    half4 a2 = content.eval(at + s * 0.6667);
    half4 a3 = content.eval(at + s * 0.3333);
    half4 a4 = content.eval(at);
    half4 a5 = content.eval(at - s * 0.3333);
    half4 a6 = content.eval(at - s * 0.6667);
    half4 a7 = content.eval(at - s);
    return half4(
        (a1.r + a2.r + a3.r) / 3.5 + a7.r / 7.0,
        a2.g / 7.0 + (a3.g + a4.g + a5.g) / 3.5,
        (a5.b + a6.b + a7.b) / 3.0,
        1.0
    );
}"""
