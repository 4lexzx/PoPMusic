package com.popmusic.app.ui.screens.recognize

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.popmusic.app.data.recognize.AudioFingerprint
import com.popmusic.app.data.recognize.RecognitionRepository
import com.popmusic.app.data.recognize.RecognitionRepository.Result
import com.popmusic.app.data.youtube.YouTubeRepository
import com.popmusic.app.domain.RecognizedSong
import com.popmusic.app.domain.Song
import com.popmusic.app.media.MicCapture
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import java.text.Normalizer
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.sqrt

sealed interface RecognitionUiState {
    data object Idle : RecognitionUiState
    data object Listening : RecognitionUiState

    /** Ya se sabe qué canción es; se está abriendo. */
    data class Matched(val song: RecognizedSong) : RecognitionUiState
    data class Found(val song: Song) : RecognitionUiState

    /** No es seguro cuál de las versiones suena: elige quien escucha. */
    data class Choose(val song: RecognizedSong, val options: List<Version>) : RecognitionUiState
    data class Error(val title: String, val message: String) : RecognitionUiState
}

/** Una versión de la canción con su etiqueta ("Original", "Remix"…). */
data class Version(val song: Song, val label: String)

class RecognizeViewModel : ViewModel() {

    private val recognition = RecognitionRepository()
    private val youtube = YouTubeRepository()

    var state by mutableStateOf<RecognitionUiState>(RecognitionUiState.Idle)
        private set

    /** Volumen que capta el micrófono (0..1), para la animación. */
    var level by mutableFloatStateOf(0f)
        private set

    /** Lleva un rato sin salir: se avisa de que se sigue buscando. */
    var long by mutableStateOf(false)
        private set

    private var job: Job? = null

    /** Deja la conexión lista para que la primera consulta no espere. */
    fun prepare() {
        viewModelScope.launch { recognition.warmUp() }
    }

    fun start() {
        if (job?.isActive == true) return
        state = RecognitionUiState.Listening
        level = 0f
        long = false
        job = viewModelScope.launch {
            try {
                state = when (val outcome = listen()) {
                    is Result.Match -> {
                        state = RecognitionUiState.Matched(outcome.song)
                        open(outcome.song)
                    }
                    is Result.Unavailable -> RecognitionUiState.Error(
                        title = if (outcome.offline) "Sin conexión" else "Servicio no disponible",
                        message = if (outcome.offline) {
                            "Revisa tu internet e inténtalo otra vez."
                        } else {
                            "Inténtalo de nuevo en unos segundos."
                        },
                    )
                    Result.NoMatch -> RecognitionUiState.Error(
                        title = "No la reconocimos",
                        message = "Acerca el teléfono al altavoz e inténtalo otra vez.",
                    )
                    null -> RecognitionUiState.Error(
                        title = "No se oye nada",
                        message = "El micrófono no capta sonido. Sube el volumen o acércate.",
                    )
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                state = RecognitionUiState.Error(
                    title = "No se pudo escuchar",
                    message = e.message ?: "No se pudo acceder al micrófono.",
                )
            }
        }
    }

    /**
     * Escucha y consulta a la vez: en cuanto hay audio suficiente pregunta,
     * y sigue escuchando mientras llega la respuesta. Gana el primer acierto.
     * Devuelve null si el micrófono no captó nada.
     */
    private suspend fun listen(): Result? = coroutineScope {
        val scope = this
        val match = CompletableDeferred<Result.Match>()
        val offline = AtomicInteger()
        val down = AtomicInteger()
        val answered = AtomicInteger()
        val print = AudioFingerprint()
        val queries = java.util.concurrent.CopyOnWriteArrayList<Job>()
        var next = 0
        val heard = ShortArray(AudioFingerprint.RATE * LISTEN_S)
        var size = 0
        var loud = 0.0
        val altered = java.util.concurrent.atomic.AtomicBoolean()

        val mic = launch {
            MicCapture(AudioFingerprint.RATE).capture { pcm, count ->
                var sum = 0.0
                for (i in 0 until count) sum += pcm[i] * pcm[i].toDouble()
                // Si suena flojo o lejos se sube el volumen antes de analizarlo.
                loud = maxOf(loud * 0.98, sqrt(sum / count))
                val gain = (2_500.0 / loud.coerceAtLeast(1.0)).coerceIn(1.0, 12.0)
                for (i in 0 until count) {
                    pcm[i] = (pcm[i] * gain).toInt().coerceIn(-32_768, 32_767).toShort()
                }
                print.feed(pcm, count)
                val room = minOf(count, heard.size - size)
                pcm.copyInto(heard, size, 0, room)
                size += room
                level = sqrt((sqrt(sum / count) / 3_000.0).coerceIn(0.0, 1.0)).toFloat()

                if (print.heardMs >= CHECKPOINTS_MS[next]) {
                    next++
                    if (print.peakCount >= MIN_PEAKS) {
                        // Pasados unos segundos, solo lo último: el principio
                        // pudo ser ruido o alguien hablando.
                        val recent = if (print.heardMs > WINDOW_MS) AudioFingerprint.ofLast(heard, size, WINDOW_MS) else print
                        val uri = recent.encode()
                        val ms = recent.totalMs
                        queries += scope.launch {
                            when (val result = recognition.recognize(uri, ms)) {
                                is Result.Match -> match.complete(result)
                                is Result.Unavailable ->
                                    (if (result.offline) offline else down).incrementAndGet()
                                Result.NoMatch -> answered.incrementAndGet()
                            }
                        }
                    }
                }
                // Sigue sin salir: puede ser un remix acelerado o ralentizado.
                if (print.heardMs >= ALTERED_FROM_MS && print.peakCount >= MIN_PEAKS &&
                    altered.compareAndSet(false, true)
                ) {
                    long = true
                    val copy = heard.copyOf(size)
                    queries += scope.launch(kotlinx.coroutines.Dispatchers.Default) {
                        for (speed in AudioFingerprint.SPEEDS) {
                            val variant = AudioFingerprint.ofLast(copy, copy.size, WINDOW_MS, speed)
                            val result = recognition.recognize(variant.encode(), variant.totalMs)
                            if (result is Result.Match) {
                                match.complete(Result.Match(result.song.copy(speed = speed)))
                                break
                            }
                            if (result is Result.Unavailable) break
                        }
                    }
                }
                next < CHECKPOINTS_MS.size && !match.isCompleted &&
                    // Si la red falla varias veces seguidas no sirve seguir oyendo.
                    (answered.get() > 0 || offline.get() + down.get() < 3)
            }
        }
        match.invokeOnCompletion {
            mic.cancel()
            queries.forEach { it.cancel() }
        }
        mic.join()
        queries.toList().joinAll()
        level = 0f
        when {
            match.isCompleted -> match.await()
            answered.get() > 0 -> Result.NoMatch
            offline.get() > 0 -> Result.Unavailable(offline = true)
            down.get() > 0 -> Result.Unavailable(offline = false)
            else -> null
        }
    }

    /** Busca el audio de la canción reconocida. */
    private suspend fun open(found: RecognizedSong): RecognitionUiState = coroutineScope {
        val query = "${found.title} ${found.artist}".trim()
        val altered = found.speed > 1.015f || found.speed < 0.985f
        val songs = async { attempt { youtube.search(query) } }
        val best = songs.await().maxByOrNull { score(it, found) }
        // Título y artista coinciden y va a su velocidad: es esa, sin preguntar.
        if (!altered && best != null && isSame(best, found)) {
            return@coroutineScope RecognitionUiState.Found(best)
        }
        val expected = when {
            !altered -> "Original"
            found.speed > 1f -> "Acelerada"
            else -> "Lenta"
        }
        val speedWord = when {
            !altered -> "remix"
            found.speed > 1f -> "sped up remix"
            else -> "slowed remix"
        }
        val videos = async { attempt { youtube.searchVideos(query) } }
        val mixes = async { attempt { youtube.searchVideos("$query $speedWord") } }
        val related = (songs.await() + videos.await() + mixes.await())
            .filter { score(it, found) >= 2 }
            .distinctBy { it.id }
        val options = related
            .map { Version(it, versionOf(it.title)) }
            .sortedByDescending { score(it.song, found) }
            // Pocas de cada clase: hay que poder elegir de un vistazo.
            .groupBy { it.label }
            .flatMap { (label, list) -> list.take(if (label == "Original") 2 else 3) }
            // Primero lo que de verdad suena; la original, siempre a la vista.
            .sortedBy {
                when (it.label) {
                    expected -> 0
                    "Original" -> 1
                    "Remix" -> 2
                    else -> 3
                }
            }
            .take(8)
        when {
            options.isEmpty() -> RecognitionUiState.Error(
                title = found.title,
                message = "Es de ${found.artist}, pero no encontramos el audio.",
            )
            options.size == 1 -> RecognitionUiState.Found(options.first().song)
            else -> RecognitionUiState.Choose(found, options)
        }
    }

    /** Misma canción; si es un remix, además tiene que ser ese remix. */
    private fun isSame(song: Song, found: RecognizedSong): Boolean {
        val points = score(song, found)
        if (points >= 5) return true
        fun bare(title: String) = key(title.substringBefore('(').substringBefore('['))
        return points >= 4 && versionOf(found.title) == "Original" && versionOf(song.title) == "Original" &&
            bare(song.title) == bare(found.title)
    }

    private fun versionOf(title: String): String {
        val t = " ${key(title)} "
        return when {
            listOf("sped up", "speed up", "nightcore", "acelerad").any { it in t } -> "Acelerada"
            listOf("slowed", "reverb", "ralentizad").any { it in t } -> "Lenta"
            listOf(" remix", " rmx", " mashup", " edit ", " bootleg", " mix ").any { it in t } -> "Remix"
            listOf(" live ", "en vivo", "en directo").any { it in t } -> "En vivo"
            listOf("acoustic", "acustic").any { it in t } -> "Acústica"
            " cover " in t -> "Versión"
            else -> "Original"
        }
    }

    private suspend fun attempt(block: suspend () -> List<Song>): List<Song> = try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        emptyList()
    }

    /** +2 título, +2 artista, +1 título idéntico (ni remix ni en vivo). */
    private fun score(song: Song, found: RecognizedSong): Int {
        val title = key(song.title)
        val bare = key(found.title.substringBefore('(').substringBefore('['))
        var points = 0
        if (title == key(found.title)) points++
        if (bare.isNotEmpty() && title.contains(bare)) points += 2
        val artist = key(found.artist.split(',', '&').first().substringBefore(" feat"))
        if (artist.isNotEmpty() && "${key(song.artist)} $title".contains(artist)) points += 2
        return points
    }

    private fun key(text: String): String =
        Normalizer.normalize(text.lowercase(), Normalizer.Form.NFD)
            .filterNot { Character.getType(it) == Character.NON_SPACING_MARK.toInt() }
            .map { if (it.isLetterOrDigit()) it else ' ' }
            .joinToString("")
            .split(' ').filter { it.isNotEmpty() }.joinToString(" ")

    /** Deja de escuchar y vuelve al inicio. */
    fun cancel() {
        job?.cancel()
        job = null
        level = 0f
        state = RecognitionUiState.Idle
    }

    private companion object {
        /** Momentos en los que se consulta con lo oído hasta entonces. */
        val CHECKPOINTS_MS = intArrayOf(1_700, 2_300, 3_100, 4_500, 6_500, 9_000, 12_000, 15_500)

        const val LISTEN_S = 17
        const val WINDOW_MS = 9_000
        const val ALTERED_FROM_MS = 7_500

        /** Con menos picos no hay música: silencio o micrófono tapado. */
        const val MIN_PEAKS = 20
    }
}
