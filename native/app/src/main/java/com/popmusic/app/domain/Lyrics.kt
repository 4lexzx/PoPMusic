package com.popmusic.app.domain

/** Trozo de la línea con su momento exacto; el texto conserva sus espacios. */
data class LyricPart(val text: String, val startMs: Long, val endMs: Long)

data class LyricLine(
    val timeMs: Long,
    val text: String,
    val wordTimes: List<Long> = emptyList(),
    val isInstrumental: Boolean = false,
    val parts: List<LyricPart> = emptyList(),
)

data class Lyrics(
    val lines: List<LyricLine>,
    val plainText: String? = null,
    val albumName: String? = null,
    val artistName: String? = null,
    /** Los tiempos por palabra están medidos, no repartidos. */
    val exactWords: Boolean = false,
    /** Ya se comprobó escuchando la canción. */
    val tuned: Boolean = false,
)

/** Índice de la línea que toca en [position], o -1 antes de la primera. */
fun List<LyricLine>.indexAt(position: Long): Int {
    var low = 0
    var high = lastIndex
    while (low <= high) {
        val middle = (low + high) ushr 1
        if (this[middle].timeMs <= position) low = middle + 1 else high = middle - 1
    }
    return high
}
