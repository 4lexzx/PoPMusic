package com.popmusic.app.core

/** Motor en Rust (`native/rust`): audio por trozos con caché en disco y letras. */
object PopCore {
    init {
        System.loadLibrary("popcore")
    }

    // Respuestas de [length] y [read] cuando no hay datos.
    const val END = -1L
    const val FAILED = -2L
    const val NEED_URL = -3L
    const val WAIT = -4L

    @JvmStatic external fun init(dir: String, limitBytes: Long, userAgent: String)
    @JvmStatic external fun open(key: String, position: Long): Long
    @JvmStatic external fun length(handle: Long): Long
    @JvmStatic external fun setUrl(handle: Long, url: String)
    @JvmStatic external fun read(handle: Long, buffer: ByteArray, offset: Int, length: Int): Int
    @JvmStatic external fun close(handle: Long)

    /** 0 = nada guardado, 1 = el principio, 2 = entera. */
    @JvmStatic external fun ready(key: String): Int

    /** Guarda el principio de la canción; espera como mucho [maxWaitMs]. */
    @JvmStatic external fun prepare(key: String, url: String, maxWaitMs: Long): Boolean
    @JvmStatic external fun trim()

    /** Baja la canción entera (con [url] vacía, si ya está guardada). */
    @JvmStatic external fun download(key: String, url: String): Boolean

    /** Avance de [download] de 0 a 1, o [FAILED] / [NEED_URL]. */
    @JvmStatic external fun progress(key: String): Float

    /** Copia a [to] lo descargado y termina la descarga. */
    @JvmStatic external fun export(key: String, to: String): Boolean

    /** Formato de YouTube de lo guardado: "251", "140"… */
    @JvmStatic external fun format(key: String): String

    /** Bytes seguidos ya guardados desde el principio de la canción. */
    @JvmStatic external fun prefix(key: String): Long

    // Oír una canción para poner su letra a tiempo: abrir, dar muestras y
    // cerrar. [earClose] da los ms que hay que correrla (NaN: no está claro).
    @JvmStatic external fun earOpen(rate: Int, channels: Int): Long
    @JvmStatic external fun earPush(ear: Long, pcm: ShortArray, count: Int)
    @JvmStatic external fun earClose(ear: Long, lines: String): Double

    /** Desenfoca la imagen en el sitio (ARGB, un entero por píxel). */
    @JvmStatic external fun blur(pixels: IntArray, width: Int, height: Int, radius: Int)

    /** Clave con la que la PC y el celular reconocen la misma canción. */
    @JvmStatic external fun cloudKey(title: String, artist: String): String

    /** Sincroniza la biblioteca con la nube (mismas reglas que la PC). */
    @JvmStatic external fun cloudSync(request: String): String

    /** Letra en JSON con tiempos por palabra, o null. Con duración 0, solo la medida sobre [videoId]. */
    @JvmStatic external fun lyrics(title: String, artist: String, durationMs: Long, videoId: String): String?
}
