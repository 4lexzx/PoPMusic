package com.popmusic.app.data.party

import com.popmusic.app.domain.Song
import org.json.JSONArray
import org.json.JSONObject

/**
 * Modelo de la sala: cola compartida en vivo. El estado completo viaja por
 * broadcast (gana el cambio con número más alto), sin base de datos:
 * Supabase Realtime solo transporta.
 */

/** Participante de la sala (presencia por broadcast, sin tablas). */
data class PartyParticipant(
    val id: String,
    val name: String,
    /** Foto de perfil de la cuenta (si el proveedor la compartió). */
    val avatarUrl: String? = null,
    val lastSeen: Long = System.currentTimeMillis(),
)

/** Snapshot compartido de la reproducción. */
data class PartySnapshot(
    val queue: List<Song>,
    val index: Int,
    val playing: Boolean,
    /** Posición (ms) en el instante [updatedAt] del emisor. */
    val positionMs: Long,
    val updatedAt: Long,
    val updatedBy: String,
    /** Número de cambio: siempre vale el más alto. 0 = versión antigua de la app. */
    val rev: Long = 0L,
    /** Quién hizo el cambio y en qué reloj está medido [at]. */
    val from: String = "",
    /** Momento (reloj de [from]) en que la canción está en [positionMs]; puede ser futuro. */
    val at: Long = 0L,
    /** false = todos cargan la canción y esperan la señal de salida. */
    val started: Boolean = true,
    /** Cambio de canción por haber terminado la anterior, no por alguien. */
    val auto: Boolean = false,
    val hostId: String = "",
    val hostName: String = "",
    /** Solo el creador controla; los demás únicamente añaden. */
    val hostOnly: Boolean = false,
    val repeatMode: Int = 0,
    val shuffle: Boolean = false,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("queue", songsToJson(queue))
        put("index", index)
        put("playing", playing)
        put("position", positionMs)
        put("updatedAt", updatedAt)
        put("by", updatedBy)
        put("rev", rev)
        put("from", from)
        put("at", at)
        put("started", started)
        put("auto", auto)
        put("host", hostId)
        put("hostName", hostName)
        put("hostOnly", hostOnly)
        put("repeat", repeatMode)
        put("shuffle", shuffle)
    }

    companion object {
        fun fromJson(obj: JSONObject): PartySnapshot? {
            val queueArray = obj.optJSONArray("queue") ?: return null
            val queue = songsFromJson(queueArray)
            return PartySnapshot(
                queue = queue,
                index = obj.optInt("index").coerceAtLeast(0),
                playing = obj.optBoolean("playing"),
                positionMs = obj.optLong("position").coerceAtLeast(0L),
                updatedAt = obj.optLong("updatedAt"),
                updatedBy = obj.optString("by"),
                rev = obj.optLong("rev"),
                from = obj.optString("from"),
                at = obj.optLong("at"),
                started = obj.optBoolean("started", true),
                auto = obj.optBoolean("auto"),
                hostId = obj.optString("host"),
                hostName = obj.optString("hostName"),
                hostOnly = obj.optBoolean("hostOnly"),
                repeatMode = obj.optInt("repeat"),
                shuffle = obj.optBoolean("shuffle"),
            )
        }
    }
}

internal fun songsToJson(songs: List<Song>): JSONArray = JSONArray().apply {
    songs.forEach { song ->
        put(JSONObject().apply {
            put("id", song.id)
            put("title", song.title)
            put("artist", song.artist)
            put("duration", song.durationSeconds)
            put("thumb", song.thumbnailUrl ?: "")
            put("stream", song.streamUrl ?: "")
        })
    }
}

internal fun songsFromJson(array: JSONArray): List<Song> = buildList {
    for (i in 0 until array.length()) {
        val item = array.optJSONObject(i) ?: continue
        val id = item.optString("id")
        if (id.isBlank()) continue
        add(
            Song(
                id = id,
                title = item.optString("title"),
                artist = item.optString("artist"),
                durationSeconds = item.optLong("duration"),
                thumbnailUrl = item.optString("thumb").ifBlank { null },
                streamUrl = item.optString("stream").ifBlank { null },
            ),
        )
    }
}

/** Estado de la conexión de la sala. */
enum class PartyStatus {
    IDLE,
    CONNECTING,
    JOINED,
    ERROR,
}
