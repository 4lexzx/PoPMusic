package com.popmusic.app.data.lyrics

import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import android.media.MediaDataSource
import android.content.Context
import android.util.Log
import com.popmusic.app.core.PopCore
import com.popmusic.app.domain.LyricLine
import com.popmusic.app.domain.LyricPart
import com.popmusic.app.domain.Lyrics
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ConcurrentHashMap

class LyricsRepository(context: Context) {

    private val network = LrcLibRepository()
    // "lyrics_v5": las anteriores no se ponían a tiempo escuchando la canción.
    private val directory = File(context.cacheDir, "lyrics_v5").apply { mkdirs() }
    private val offsets = context.getSharedPreferences(OFFSETS_NAME, Context.MODE_PRIVATE)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val jobs = ConcurrentHashMap<String, Deferred<Lyrics?>>()
    private val tuning = Mutex()
    private val memory = ConcurrentHashMap<String, Lyrics>()

    fun prefetch(
        songId: String,
        title: String,
        artist: String,
        durationMs: Long,
    ): Deferred<Lyrics?> {
        val key = key(songId, title, artist, durationMs)
        memory[key]?.let { return scope.async { it } }
        return jobs.computeIfAbsent(key) {
            val deferred = scope.async {
                read(key)?.also { memory[key] = it }
                    ?: search(songId, title, artist, durationMs)?.also {
                        memory[key] = it
                        if (durationMs > 0L) write(key, it)
                    }
            }
            deferred.invokeOnCompletion { jobs.remove(key, deferred) }
            deferred
        }
    }

    /**
     * El motor busca primero tiempos por palabra y descarta los que no
     * coinciden con este audio. Para remixes y otras versiones manda la
     * búsqueda de siempre, que sabe distinguirlas.
     */
    private suspend fun search(songId: String, title: String, artist: String, durationMs: Long): Lyrics? {
        val version = LyricsMatcher.versionTokens(title)
        val special = version.isNotEmpty() && !LyricsMatcher.keepsLyrics(version)
        val exact = runCatching { PopCore.lyrics(title, artist, if (special) 0L else durationMs, songId) }
            .onFailure { Log.w(TAG, "El motor no pudo buscar la letra", it) }
            .getOrNull()
            ?.let(::fromCore)
        if (exact != null && exact.lines.isNotEmpty()) return exact
        val other = network.search(title, artist, durationMs)
        return when {
            other == null -> exact
            exact != null && other.lines.isEmpty() -> exact
            else -> other.copy(lines = withPauses(other.lines))
        }
    }

    private fun fromCore(json: String): Lyrics? {
        val array = JSONArray(json)
        val lines = ArrayList<LyricLine>(array.length())
        val plain = StringBuilder()
        var exact = false
        for (i in 0 until array.length()) {
            val item = array.getJSONObject(i)
            val text = item.optString("text").trim()
            plain.append(text).append('\n')
            val time = item.optDouble("time", -1.0)
            if (time < 0.0) continue
            val words = item.optJSONArray("words")
            val parts = ArrayList<LyricPart>()
            for (j in 0 until (words?.length() ?: 0)) {
                val word = words!!.getJSONObject(j)
                val start = word.optDouble("t").toLong()
                val end = start + word.optDouble("d", 300.0).toLong().coerceAtLeast(1L)
                val piece = word.optString("text")
                val last = parts.lastOrNull()
                // "mis" + "take" es una sola palabra; en chino o japonés cada
                // signo va por su cuenta.
                if (last != null && piece.isNotEmpty() && !last.text.last().isWhitespace() &&
                    !piece.first().isWhitespace() && piece.first().code < CJK_START
                ) {
                    parts[parts.lastIndex] = LyricPart(last.text + piece, last.startMs, end)
                } else if (piece.isNotBlank()) {
                    parts += LyricPart(piece, start, end)
                }
            }
            if (parts.size > 1 && !item.optBoolean("estimated")) exact = true
            lines += LyricLine(time.toLong(), text, isInstrumental = text.isEmpty(), parts = parts)
        }
        if (plain.isBlank()) return null
        return Lyrics(lines = withPauses(lines), plainText = plain.toString().trim(), exactWords = exact)
    }

    /** Marca la introducción y los tramos sin voz para no dejar una frase encendida. */
    private fun withPauses(lines: List<LyricLine>): List<LyricLine> {
        if (lines.isEmpty()) return lines
        val out = ArrayList<LyricLine>(lines.size + 8)
        if (lines.first().timeMs > PAUSE_MS && lines.first().text.isNotBlank()) {
            out += LyricLine(0L, "", isInstrumental = true)
        }
        lines.forEachIndexed { i, line ->
            if (line.isInstrumental && out.lastOrNull()?.isInstrumental == true) return@forEachIndexed
            out += line
            val next = lines.getOrNull(i + 1) ?: return@forEachIndexed
            val end = line.parts.lastOrNull()?.endMs ?: return@forEachIndexed
            if (!line.isInstrumental && !next.isInstrumental && next.timeMs - end > PAUSE_MS) {
                out += LyricLine(end + 400L, "", isInstrumental = true)
            }
        }
        return out
    }

    suspend fun load(
        songId: String,
        title: String,
        artist: String,
        durationMs: Long,
    ): Lyrics? {
        if (title.isBlank()) return null
        val key = key(songId, title, artist, durationMs)
        memory[key]?.let { return it }
        return prefetch(songId, title, artist, durationMs).await()
    }

    /**
     * Escucha la canción ([open] da el audio) y corre la letra hasta donde de
     * verdad entra la voz. Se hace una vez por canción.
     */
    suspend fun tune(
        songId: String,
        title: String,
        artist: String,
        durationMs: Long,
        lyrics: Lyrics,
        audio: suspend (retry: Boolean) -> MediaDataSource?,
    ): Lyrics? = withContext(Dispatchers.IO) {
        if (lyrics.tuned || lyrics.lines.isEmpty()) return@withContext null
        val key = key(songId, title, artist, durationMs)
        // El reproductor y la pantalla de letra la piden a la vez.
        tuning.withLock {
            memory[key]?.takeIf { it.tuned } ?: measure(songId, lyrics, audio).also {
                memory[key] = it
                write(key, it)
            }
        }
    }

    private suspend fun measure(songId: String, lyrics: Lyrics, audio: suspend (Boolean) -> MediaDataSource?): Lyrics {
        val lines = JSONArray().apply {
            lyrics.lines.filterNot { it.isInstrumental }.forEach { line ->
                put(JSONObject().put("time", line.timeMs).put("text", line.text).put("estimated", !lyrics.exactWords).apply {
                    if (line.parts.isNotEmpty()) {
                        put("words", JSONArray().apply {
                            line.parts.forEach { put(JSONObject().put("t", it.startMs).put("d", it.endMs - it.startMs).put("text", it.text)) }
                        })
                    }
                })
            }
        }.toString()
        var by = Double.NaN
        for (retry in listOf(false, true)) {
            val source = audio(retry) ?: break
            by = LyricsEar.offset(source, lines)
            if (!by.isNaN()) break
        }
        Log.d(TAG, "letra de $songId: $by ms")
        val shift = if (by.isNaN()) 0L else by.toLong()
        fun Long.moved() = if (this > 0L) (this + shift).coerceAtLeast(1L) else this
        return lyrics.copy(
            lines = lyrics.lines.map { line ->
                line.copy(
                    timeMs = line.timeMs.moved(),
                    wordTimes = line.wordTimes.map { it.moved() },
                    parts = line.parts.map { it.copy(startMs = it.startMs.moved(), endMs = it.endMs.moved()) },
                )
            },
            tuned = true,
        )
    }

    fun offsetMs(songId: String, title: String, artist: String, durationMs: Long): Int =
        offsets.getInt(key(songId, title, artist, durationMs), 0)

    fun setOffsetMs(songId: String, title: String, artist: String, durationMs: Long, value: Int) {
        offsets.edit()
            .putInt(key(songId, title, artist, durationMs), value.coerceIn(-5_000, 5_000))
            .apply()
    }

    private fun key(songId: String, title: String, artist: String, durationMs: Long): String {
        if (songId.isNotBlank()) return "id_$songId"
        return "meta_${title.trim()}|${artist.trim()}|${durationMs / 1_000}"
    }

    private fun file(key: String): File {
        val safe = key.replace(Regex("[^A-Za-z0-9._-]"), "_").take(80)
        return File(directory, "$safe-${key.hashCode().toUInt().toString(16)}.json")
    }

    private fun read(key: String): Lyrics? = runCatching {
        val file = file(key)
        if (!file.exists()) return null
        val root = JSONObject(file.readText())
        val array = root.optJSONArray("lines") ?: JSONArray()
        val lines = buildList {
            for (i in 0 until array.length()) {
                val item = array.optJSONObject(i) ?: continue
                val text = item.optString("text")
                val wordTimesArray = item.optJSONArray("wordTimes") ?: JSONArray()
                val wordTimes = buildList {
                    for (j in 0 until wordTimesArray.length()) {
                        add(wordTimesArray.optLong(j))
                    }
                }
                if (text.isBlank() && !item.optBoolean("isInstrumental")) continue
                val partsArray = item.optJSONArray("parts") ?: JSONArray()
                add(
                    LyricLine(
                        timeMs = item.optLong("timeMs"),
                        text = text,
                        wordTimes = wordTimes,
                        isInstrumental = item.optBoolean("isInstrumental"),
                        parts = List(partsArray.length()) { j ->
                            val part = partsArray.getJSONArray(j)
                            LyricPart(part.getString(0), part.getLong(1), part.getLong(2))
                        },
                    ),
                )
            }
        }
        val plain = root.optString("plainText").takeIf { it.isNotBlank() }
        if (lines.isEmpty() && plain == null) null else Lyrics(
            lines = lines,
            plainText = plain,
            albumName = root.optString("albumName").takeIf { it.isNotBlank() },
            artistName = root.optString("artistName").takeIf { it.isNotBlank() },
            exactWords = root.optBoolean("exactWords"),
            tuned = root.optBoolean("tuned"),
        )
    }.onFailure { Log.w(TAG, "Could not read cached lyrics", it) }.getOrNull()

    private fun write(key: String, lyrics: Lyrics) = runCatching {
        val file = file(key)
        val temp = File(file.parentFile, "${file.name}.tmp")
        val root = JSONObject().apply {
            put("lines", JSONArray().apply {
                lyrics.lines.forEach { line ->
                    put(JSONObject().apply {
                        put("timeMs", line.timeMs)
                        put("text", line.text)
                        put("wordTimes", JSONArray().apply {
                            line.wordTimes.forEach { put(it) }
                        })
                        put("isInstrumental", line.isInstrumental)
                        put("parts", JSONArray().apply {
                            line.parts.forEach { put(JSONArray().put(it.text).put(it.startMs).put(it.endMs)) }
                        })
                    })
                }
            })
            put("exactWords", lyrics.exactWords)
            put("tuned", lyrics.tuned)
            lyrics.plainText?.let { put("plainText", it) }
            lyrics.albumName?.let { put("albumName", it) }
            lyrics.artistName?.let { put("artistName", it) }
        }
        temp.writeText(root.toString())
        if (!temp.renameTo(file)) {
            file.delete()
            temp.renameTo(file)
        }
    }.onFailure { Log.w(TAG, "Could not cache lyrics", it) }

    private companion object {
        const val TAG = "LyricsRepository"
        const val OFFSETS_NAME = "lyrics_offsets"
        const val PAUSE_MS = 5_000L
        const val CJK_START = 0x2E80
    }
}
