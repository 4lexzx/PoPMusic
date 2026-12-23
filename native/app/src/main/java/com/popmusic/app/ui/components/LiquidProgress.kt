package com.popmusic.app.ui.components

import android.graphics.RuntimeShader
import android.os.Build
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import com.popmusic.app.ui.theme.LocalReduceMotion
import kotlin.math.abs
import kotlinx.coroutines.delay

/**
 * Líquido con el color de la carátula: el frente es una ola difuminada (nunca
 * una raya), con luz que recorre lo ya sonado y burbujas que van hacia él.
 */
private const val LIQUID = """
uniform float2 size;
uniform float head;
uniform float time;
uniform float flow;
uniform float dp;
layout(color) uniform half4 tint;

half4 main(float2 p) {
    float2 q = p / dp;
    float h = head / dp;
    float wave = (sin(q.y * 0.10 + time * 1.9) * 6.0 + sin(q.y * 0.21 - time * 1.3) * 3.0) * (0.35 + 0.65 * flow);
    float d = h + wave - q.x;
    float start = clamp(h / 24.0, 0.0, 1.0);
    float body = smoothstep(-30.0, 26.0, d);
    float level = 0.24 + 0.26 * exp(-max(d, 0.0) / 80.0);
    float band = pow(0.5 + 0.5 * sin(q.x * 0.028 + q.y * 0.03 - time * 1.6), 9.0) * 0.20 * flow;
    float glow = exp(-abs(d) / 22.0) * 0.16 * (0.5 + 0.5 * flow);
    float drops = 0.0;
    for (int i = 0; i < 6; i++) {
        float n = float(i);
        float life = fract(n * 0.37 + time * (0.05 + 0.012 * n));
        float2 c = float2(h * life, (size.y / dp) * (0.5 + 0.34 * sin(n * 2.4 + time * 0.7)));
        float r = 1.6 + 0.5 * n;
        drops += smoothstep(r + 1.6, r - 1.0, length(q - c)) * sin(life * 3.1416) * 0.26;
    }
    float a = clamp((body * (level + band + drops * flow) + glow) * start, 0.0, 0.85);
    return half4(tint.rgb * a, a);
}
"""

@Composable
internal fun LiquidProgress(
    durationMs: Long,
    positionProvider: () -> Long,
    isPlaying: Boolean,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    val position by rememberUpdatedState(positionProvider)
    val shown = remember { mutableFloatStateOf(0f) }
    val time = remember { mutableFloatStateOf(0f) }
    val still = LocalReduceMotion.current
    val flow = animateFloatAsState(if (isPlaying && !still) 1f else 0f, tween(700), label = "flow")

    LaunchedEffect(durationMs, isPlaying, still) {
        var last = withFrameNanos { it }
        while (true) {
            val goal = if (durationMs > 0L) (position().toFloat() / durationMs).coerceIn(0f, 1f) else 0f
            // Al cambiar de canción o adelantar, el líquido corre hasta su sitio.
            val gap = goal - shown.floatValue
            shown.floatValue = if (abs(gap) < 0.002f) goal else shown.floatValue + gap * 0.18f
            val moving = isPlaying || flow.value > 0.01f || abs(gap) > 0.002f
            delay(if (moving) 24L else 250L)
            withFrameNanos { now ->
                val step = ((now - last) / 1e9f).coerceAtMost(0.1f)
                last = now
                if (moving) time.floatValue += step * flow.value
            }
        }
    }

    val shader = remember {
        if (Build.VERSION.SDK_INT >= 33) runCatching { RuntimeShader(LIQUID) }.getOrNull() else null
    }
    val brush = remember(shader) { shader?.let { ShaderBrush(it) } }
    Canvas(modifier.clip(RoundedCornerShape(50))) {
        val head = size.width * shown.floatValue
        val now = time.floatValue
        if (Build.VERSION.SDK_INT >= 33 && shader != null && brush != null) {
            shader.setFloatUniform("size", size.width, size.height)
            shader.setFloatUniform("head", head)
            shader.setFloatUniform("time", now)
            shader.setFloatUniform("flow", flow.value)
            shader.setFloatUniform("dp", density)
            shader.setColorUniform("tint", accent.toArgb())
            drawRect(brush)
        } else if (head > 0f) {
            // Sin sombreadores: el mismo frente difuminado, sin olas.
            val end = head + 30.dp.toPx()
            drawRect(
                Brush.horizontalGradient(
                    0f to accent.copy(alpha = 0.22f),
                    (head / end * 0.85f) to accent.copy(alpha = 0.46f),
                    1f to accent.copy(alpha = 0f),
                    endX = end,
                ),
            )
        }
    }
}
