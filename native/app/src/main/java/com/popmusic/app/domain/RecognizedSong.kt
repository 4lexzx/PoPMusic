package com.popmusic.app.domain

data class RecognizedSong(
    val title: String,
    val artist: String,
    val album: String? = null,
    val artworkUrl: String? = null,
    /** Suena más rápida (>1) o más lenta (<1) que la original: es un remix. */
    val speed: Float = 1f,
)
