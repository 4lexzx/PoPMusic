package com.popmusic.app.ui.theme

import android.content.Context
import android.os.Build
import android.os.PowerManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/**
 * Verdadero cuando el teléfono está tan caliente que Android frena la gráfica
 * (en el del usuario, de 950 a 385 MHz): entonces se quita trabajo invisible.
 */
@Composable
fun rememberHot(): State<Boolean> {
    val context = LocalContext.current
    val hot = remember { mutableStateOf(false) }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        DisposableEffect(context) {
            val power = context.getSystemService(Context.POWER_SERVICE) as PowerManager
            // Al enfriarse espera a bajar del todo, para no ir y venir.
            val listener = PowerManager.OnThermalStatusChangedListener { status ->
                hot.value = status >= if (hot.value) PowerManager.THERMAL_STATUS_MODERATE else PowerManager.THERMAL_STATUS_SEVERE
            }
            power.addThermalStatusListener(context.mainExecutor, listener)
            onDispose { power.removeThermalStatusListener(listener) }
        }
    }
    return hot
}
