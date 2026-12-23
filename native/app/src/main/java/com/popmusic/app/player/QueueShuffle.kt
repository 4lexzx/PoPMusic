package com.popmusic.app.player

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.source.ShuffleOrder

/**
 * Orden aleatorio que no pierde canciones: empieza en la que suena y lo que se
 * añade va al final. El de Media3 lo reparte también entre las ya pasadas, y
 * "siguiente" se quedaba sin ninguna con la cola llena.
 */
@OptIn(UnstableApi::class)
class QueueShuffle private constructor(private val order: IntArray) : ShuffleOrder {
    private val place = IntArray(order.size).also { p -> order.forEachIndexed { i, v -> p[v] = i } }

    override fun getLength() = order.size
    override fun getNextIndex(index: Int) = order.getOrElse(place[index] + 1) { C.INDEX_UNSET }
    override fun getPreviousIndex(index: Int) = order.getOrElse(place[index] - 1) { C.INDEX_UNSET }
    override fun getLastIndex() = order.lastOrNull() ?: C.INDEX_UNSET
    override fun getFirstIndex() = order.firstOrNull() ?: C.INDEX_UNSET

    override fun cloneAndInsert(insertionIndex: Int, insertionCount: Int): ShuffleOrder {
        val kept = order.map { if (it >= insertionIndex) it + insertionCount else it }
        val added = (insertionIndex until insertionIndex + insertionCount).shuffled()
        return QueueShuffle((kept + added).toIntArray())
    }

    override fun cloneAndRemove(indexFrom: Int, indexToExclusive: Int): ShuffleOrder {
        val count = indexToExclusive - indexFrom
        return QueueShuffle(
            order.filter { it !in indexFrom until indexToExclusive }
                .map { if (it >= indexToExclusive) it - count else it }
                .toIntArray(),
        )
    }

    override fun cloneAndClear(): ShuffleOrder = QueueShuffle(IntArray(0))

    companion object {
        fun startingAt(current: Int, count: Int) = QueueShuffle(
            (listOf(current).filter { it in 0 until count } + (0 until count).filter { it != current }.shuffled())
                .toIntArray(),
        )
    }
}
