package com.popmusic.app.ui.components

import com.popmusic.app.ui.theme.LocalReduceMotion
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Pantalla que se cierra bajándola con el dedo, desde cualquier sitio. */
class SwipeDownState internal constructor(private val scope: CoroutineScope, density: Float, start: Float) {
    private val anim = Animatable(start)
    private var target = 0f
    private var up = 0f
    private var closing = false
    internal var height = 1f
    internal var close: () -> Unit = {}
    internal var swipeUp: (() -> Unit)? = null

    private val distance = 120f * density
    private val flick = 520f * density
    private val upDistance = 70f * density

    val offset: Float get() = anim.value

    /** Sube desde abajo la primera vez, ya montada: así no se salta el principio. */
    internal suspend fun enter() {
        repeat(2) { withFrameNanos { } }
        anim.animateTo(0f, spring(Spring.DampingRatioNoBouncy, 340f))
    }

    internal fun begin() {
        up = 0f
        if (!closing) target = anim.value
    }

    internal fun drag(delta: Float): Float {
        if (closing) return delta
        val before = target
        target = (target + delta).coerceAtLeast(0f)
        up += delta - (target - before)
        if (target != before) scope.launch { anim.snapTo(target) }
        return target - before
    }

    internal fun release(velocity: Float) {
        if (closing) return
        val open = swipeUp
        when {
            target > distance || (velocity > flick && target > 0f) -> dismiss(velocity)
            open != null && target == 0f && (up < -upDistance || (up < 0f && velocity < -flick)) -> open()
            else -> {
                target = 0f
                scope.launch { anim.animateTo(0f, spring(0.82f, 420f), velocity) }
            }
        }
        up = 0f
    }

    /** Cierra la pantalla bajándola, igual que con el dedo. */
    fun leave() {
        if (!closing) dismiss(0f)
    }

    // En un ámbito propio: otro toque no puede cancelar el cierre.
    private fun dismiss(velocity: Float) {
        closing = true
        scope.launch {
            anim.animateTo(
                height,
                spring(Spring.DampingRatioNoBouncy, 380f, visibilityThreshold = 24f),
                velocity.coerceAtLeast(0f),
            )
            close()
        }
    }

    /**
     * Para listas: se cierra al tirar hacia abajo estando arriba del todo.
     */
    internal val scroll = object : NestedScrollConnection {
        override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
            if (source == NestedScrollSource.UserInput && target > 0f && available.y < 0f) {
                Offset(0f, drag(available.y))
            } else {
                Offset.Zero
            }

        override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset =
            if (source == NestedScrollSource.UserInput && available.y > 0f) {
                Offset(0f, drag(available.y))
            } else {
                Offset.Zero
            }

        override suspend fun onPreFling(available: Velocity): Velocity = when {
            closing -> available
            target > 0f -> available.also { release(it.y) }
            else -> Velocity.Zero
        }
    }
}

@Composable
fun rememberSwipeDown(onClose: () -> Unit, onSwipeUp: (() -> Unit)? = null): SwipeDownState {
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current.density
    val currentClose by rememberUpdatedState(onClose)
    val currentUp by rememberUpdatedState(onSwipeUp)
    var entered by rememberSaveable { mutableStateOf(false) }
    val still = LocalReduceMotion.current
    val start = if (entered || still) 0f else LocalWindowInfo.current.containerSize.height.toFloat()
    val state = remember(density) {
        SwipeDownState(scope, density, start).apply {
            close = { currentClose() }
            if (onSwipeUp != null) swipeUp = { currentUp?.invoke() }
        }
    }
    LaunchedEffect(state) {
        if (!entered) {
            entered = true
            if (start > 0f) state.enter()
        }
    }
    return state
}

/** Pantalla entera: se baja desde cualquier sitio. */
@Composable
fun Modifier.swipeDown(state: SwipeDownState): Modifier = swipeDownSurface(state)
    .nestedScroll(state.scroll)
    .swipeDownHandle(state)

/** La zona que se agarra para bajar la pantalla. */
@Composable
fun Modifier.swipeDownHandle(state: SwipeDownState): Modifier = draggable(
    orientation = Orientation.Vertical,
    state = rememberDraggableState { state.drag(it) },
    onDragStarted = { state.begin() },
    onDragStopped = { state.release(it) },
)

/** Lo que se mueve con el dedo. */
@Composable
fun Modifier.swipeDownSurface(state: SwipeDownState): Modifier = this
    .onSizeChanged { state.height = it.height.toFloat().coerceAtLeast(1f) }
    .graphicsLayer {
        translationY = state.offset
        val t = (state.offset / (state.height * 0.25f)).coerceIn(0f, 1f)
        if (t > 0f) {
            shape = RoundedCornerShape(topStart = (36f * t).dp, topEnd = (36f * t).dp)
            clip = true
        }
    }
