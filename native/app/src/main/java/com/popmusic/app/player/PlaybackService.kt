package com.popmusic.app.player

import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Bundle
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.media.audiofx.Equalizer
import android.media.audiofx.LoudnessEnhancer
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.SeekParameters
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionCommands
import androidx.media3.session.SessionResult
import com.popmusic.app.MainActivity
import com.popmusic.app.AppCloseReceiver
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.popmusic.app.data.youtube.NewPipeDownloader
import com.popmusic.app.PoPMusicApplication
import com.popmusic.app.core.PopCore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

class PlaybackService : MediaSessionService() {

    private var mediaSession: MediaSession? = null

    /** Pausa hecha por las funciones inteligentes (silencio o auriculares retirados). */
    private var smartPaused = false
    private lateinit var audioManager: AudioManager

    /**
     * "Pausa al silenciar" (ringer mode) y marca de pausa cuando se
     * desconectan los auriculares, para poder reanudarlos al reconectar.
     */
    private val smartReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                AudioManager.RINGER_MODE_CHANGED_ACTION -> {
                    if (!sharedPrefs.getBoolean("pause_on_mute", true)) return
                    val player = mediaSession?.player ?: return
                    if (
                        audioManager.ringerMode != AudioManager.RINGER_MODE_NORMAL &&
                        player.isPlaying
                    ) {
                        smartPaused = true
                        autoPausedAt = android.os.SystemClock.elapsedRealtime()
                        player.pause()
                        Log.d(TAG, "Pausa automatica: dispositivo silenciado")
                    }
                }

                AudioManager.ACTION_AUDIO_BECOMING_NOISY -> {
                    smartPaused = true
                }
            }
        }
    }

    /** "Reanudar al conectar": retoma cuando aparece un nuevo destino de audio. */
    private val audioDeviceCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) {
            if (!sharedPrefs.getBoolean("resume_on_headset", true)) return
            if (!smartPaused) return
            val player = mediaSession?.player ?: return
            val isOutput = addedDevices.any { it.isSink }
            if (!isOutput || player.mediaItemCount == 0 || player.isPlaying) return
            smartPaused = false
            player.play()
            Log.d(TAG, "Reproduccion reanudada al reconectar auriculares")
        }
    }

    private val audioUrlCache by lazy {
        (application as PoPMusicApplication).audioUrlCache
    }
    private val downloadRepository by lazy {
        (application as PoPMusicApplication).downloadRepository
    }
    private val scopeJob = SupervisorJob()
    private val scope = CoroutineScope(scopeJob + Dispatchers.IO)
    private val main = Handler(Looper.getMainLooper())
    private var preloadJob: Job? = null

    /** Canción que ya se reintentó tras un error. */
    private var retriedId: String? = null

    /** Canciones seguidas que no se pudieron reproducir. */
    private var failures = 0
    private var equalizer: Equalizer? = null
    private var loudnessEnhancer: LoudnessEnhancer? = null
    private var fadeAnimator: android.animation.ValueAnimator? = null
    private val sharedPrefs: SharedPreferences by lazy {
        getSharedPreferences("popmusic_prefs", Context.MODE_PRIVATE)
    }
    private val instantPlay: Boolean by lazy {
        sharedPrefs.getBoolean("instant_play", false)
    }
    private val prefsListener = SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
        when (key) {
            "eq_enabled", "eq_bands" -> applyEqualizer()
            "skip_silence" -> applySkipSilence()
            "sleep_at" -> scheduleSleep()
            "volume_boost" -> applyBoost()
            "fade_in" -> {
                if (!sharedPrefs.getBoolean("fade_in", true)) {
                    fadeAnimator?.cancel()
                    fadeAnimator = null
                    runCatching { mediaSession?.player?.volume = 1f }
                }
            }
        }
    }
    private val sleepRunnable = Runnable {
        autoPausedAt = android.os.SystemClock.elapsedRealtime()
        mediaSession?.player?.pause()
        sharedPrefs.edit().putLong("sleep_at", 0L).apply()
    }
    private val snapshotRunnable = Runnable { saveSnapshot() }
    private val positionSyncRunnable = object : Runnable {
        override fun run() {
            // Cierre a los 8 min: mientras suena música, la marca de
            // actividad se refresca aquí (si el estado quedara desfasado,
            // la alarma no podría cerrar con una marca vieja).
            markActiveIfStale()
            scheduleSnapshotSave(0L)
            main.postDelayed(this, 5_000L)
        }
    }

    /** Hora (elapsedRealtime) del último cambio de pista, para la ventana de fade-in. */
    private var lastTransitionAt = 0L

    /**
     * Crossfade: atenúa el volumen durante los últimos segundos de la pista
     * (proporcional al tiempo restante). El fade-in de la transición sube el
     * volumen al empezar la siguiente. Se ignora mientras corre el fade-in
     * para no pisarlo, y se restaura el volumen si el usuario hace seek.
     */
    private val crossfadeRunnable = object : Runnable {
        override fun run() {
            val player = mediaSession?.player
            if (player != null && player.isPlaying && !instantPlay) {
                val windowMs = sharedPrefs.getInt("crossfade_seconds", 0).coerceIn(0, 10) * 1000L
                val now = android.os.SystemClock.elapsedRealtime()
                val fadeInWindow = sharedPrefs.getBoolean("fade_in", true) &&
                    now - lastTransitionAt < FADE_IN_MS + 80L
                val duration = player.duration
                val remaining =
                    if (duration > 0L) duration - player.currentPosition else Long.MAX_VALUE
                when {
                    fadeInWindow -> Unit // manda el fade-in de la transición

                    windowMs > 0L && remaining in 1..windowMs -> {
                        player.volume = (remaining.toFloat() / windowMs).coerceIn(0f, 1f)
                    }

                    player.volume < 0.999f -> player.volume = 1f
                }
            }
            main.postDelayed(this, CROSSFADE_TICK_MS)
        }
    }

    private val preloadRunnable = Runnable { preload() }

    override fun onCreate() {
        super.onCreate()
        // Tras un cierre a los 8 min (AppCloseReceiver puso la bandera para
        // que onDestroy no re-guarde la cola), un arranque nuevo vuelve a
        // permitir guardar snapshots.
        closeForGood = false

        sharedPrefs.registerOnSharedPreferenceChangeListener(prefsListener)
        audioManager = getSystemService(Context.AUDIO_SERVICE) as AudioManager

        val httpDataSourceFactory = DefaultHttpDataSource.Factory()
            .setAllowCrossProtocolRedirects(true)
            .setUserAgent(NewPipeDownloader.USER_AGENT)
        val dataSourceFactory = DefaultDataSource.Factory(this, httpDataSourceFactory)
        val loadControl = DefaultLoadControl.Builder()
            .setBufferDurationsMs(
                MIN_BUFFER_MS,
                MAX_BUFFER_MS,
                BUFFER_FOR_PLAYBACK_MS,
                BUFFER_FOR_PLAYBACK_AFTER_REBUFFER_MS,
            )
            .setPrioritizeTimeOverSizeThresholds(true)
            .build()

        val player = ExoPlayer.Builder(this)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                    .setUsage(C.USAGE_MEDIA)
                    .build(),
                true,
            )
            .setMediaSourceFactory(
                DefaultMediaSourceFactory(
                    SongDataSource.Factory(audioUrlCache, downloadRepository::localFileFor, dataSourceFactory),
                ).setLoadErrorHandlingPolicy(SongDataSource.RetryPolicy()),
            )
            .setLoadControl(loadControl)
            .setHandleAudioBecomingNoisy(true)
            // Cadena de audio estilo Echo: recorta el silencio también al
            // terminar la pista (el procesador por defecto de Media3 deja
            // hasta 2 s de cola muda antes de pasar a la siguiente).
            .setRenderersFactory(EchoRenderersFactory(this))
            .build()

        player.setSeekParameters(SeekParameters.CLOSEST_SYNC)
        // Media3 precarga la pista siguiente con su propio pipeline: al saltar,
        // el audio ya está en buffering y entra sin el hueco de ~0,8 s.
        runCatching {
            player.setPreloadConfiguration(ExoPlayer.PreloadConfiguration(10_000_000L))
        }.onFailure {
            Log.w(TAG, "Precarga nativa no disponible", it)
        }

        player.addListener(object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                Log.e(TAG, "Error de reproduccion (${error.errorCodeName})", error)
                handlePlaybackError(player, error)
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_READY) {
                    Log.d("SkipPerf", "ready ${player.currentMediaItem?.mediaId} @${android.os.SystemClock.elapsedRealtime()}")
                    failures = 0
                    retriedId = null
                    schedulePreload(300L)
                }
                scheduleSnapshotSave()
            }

            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                // Cierre a los 8 min: dar play/pausa (desde app o notificación)
                // es actividad del usuario; el cierre se mide desde aquí.
                markActive()
                Log.d(CLOSE_TAG, "actividad: playWhenReady=$playWhenReady (cierre en 8 min desde ahora)")
                // Quedó sin cargar (se abrió sin red o falló): cargarla ahora.
                if (playWhenReady && player.playbackState == Player.STATE_IDLE) player.prepare()
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                markActive()
                applyEqualizer()
                applyBoost()
                if (isPlaying) {
                    smartPaused = false
                    main.removeCallbacks(positionSyncRunnable)
                    main.postDelayed(positionSyncRunnable, 5_000L)
                } else {
                    main.removeCallbacks(positionSyncRunnable)
                    scheduleSnapshotSave()
                }
            }

            override fun onTimelineChanged(timeline: Timeline, reason: Int) {
                schedulePreload(PRELOAD_DELAY_MS)
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                Log.d("SkipPerf", "transition ${mediaItem?.mediaId} @${android.os.SystemClock.elapsedRealtime()}")
                markActive()
                lastTransitionAt = android.os.SystemClock.elapsedRealtime()
                // Cola nueva: el aleatorio empieza en la elegida.
                if (reason == Player.MEDIA_ITEM_TRANSITION_REASON_PLAYLIST_CHANGED) shuffleFromCurrent(player)
                applyFadeIn(player)
                scheduleSnapshotSave()
                schedulePreload(PRELOAD_DELAY_MS)
            }

            override fun onShuffleModeEnabledChanged(shuffleEnabled: Boolean) {
                if (shuffleEnabled) shuffleFromCurrent(player)
                // Cambia cuál es la siguiente.
                schedulePreload(0L)
                // Item 5: el botón de aleatorio de la notificación refleja el
                // estado (icono on/off) y se reconstruye la notificación.
                updateMediaButtons()
            }

            override fun onRepeatModeChanged(repeatMode: Int) {
                // Item 2 (tanda 3): el botón de REPETIR de la notificación
                // refleja el modo actual (off/todo/una) y se reconstruye.
                updateMediaButtons()
            }
        })

        // Nota: esto corre ANTES de crear mediaSession, así que hay que
        // aplicarlo sobre el player directamente (antes nunca se activaba
        // al arrancar la app; solo al cambiar la preferencia).
        runCatching { player.skipSilenceEnabled = sharedPrefs.getBoolean("skip_silence", false) }
            .onFailure { Log.w(TAG, "No se pudo activar omision de silencios", it) }
        scheduleSleep()
        restorePlaybackSnapshot(player)
        main.postDelayed(crossfadeRunnable, CROSSFADE_TICK_MS)

        live = player
        mediaSession = MediaSession.Builder(this, player)
            .setCallback(QueueCallback())
            // Item 2 (tanda 3): tocar la notificación abre la app en el reproductor
            // (MainActivity es singleTask → onNewIntent) y la notificación
            // incluye el botón de ALEATORIO junto a los controles. El comando
            // custom de REPETIR se declara en QueueCallback.onConnect.
            .setSessionActivity(playerSessionActivity())
            .setMediaButtonPreferences(
                listOf(
                    shuffleMediaButton(player.shuffleModeEnabled),
                    repeatMediaButton(player.repeatMode),
                ),
            )
            .build()

        applyBoost()
        onRoomChange = { main.post { applyRoomMode() } }
        applyRoomMode()

        registerSmartPlayback()
    }

    /**
     * PendingIntent de la sesión de media (item 5): es el contentIntent de la
     * notificación; al tocarla, MainActivity recibe el extra y abre el
     * reproductor vía [PlayerOpenBus].
     */
    private fun playerSessionActivity(): PendingIntent {
        val intent = Intent(this, MainActivity::class.java).apply {
            putExtra(PlayerOpenBus.EXTRA_OPEN_PLAYER, true)
            addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        }
        return PendingIntent.getActivity(
            this,
            REQUEST_OPEN_PLAYER,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    /**
     * Botón de ALEATORIO de la notificación (item 5): `COMMAND_SET_SHUFFLE_MODE`
     * alterna el modo aleatorio al pulsarlo (y actualiza su icono on/off).
     */
    private fun shuffleMediaButton(shuffleOn: Boolean): CommandButton =
        CommandButton.Builder(
            if (shuffleOn) CommandButton.ICON_SHUFFLE_ON else CommandButton.ICON_SHUFFLE_OFF,
        )
            .setPlayerCommand(Player.COMMAND_SET_SHUFFLE_MODE)
            .setDisplayName("Aleatorio")
            .setSlots(CommandButton.SLOT_OVERFLOW)
            .build()

    /**
     * Botón de REPETIR de la notificación (item 2, tanda 3): acción custom
     * [COMMAND_CYCLE_REPEAT] que alterna off → todo → una → off.
     */
    private fun repeatMediaButton(repeatMode: Int): CommandButton =
        CommandButton.Builder(
            when (repeatMode) {
                Player.REPEAT_MODE_ALL -> CommandButton.ICON_REPEAT_ALL
                Player.REPEAT_MODE_ONE -> CommandButton.ICON_REPEAT_ONE
                else -> CommandButton.ICON_REPEAT_OFF
            },
        )
            .setSessionCommand(SessionCommand(COMMAND_CYCLE_REPEAT, Bundle()))
            .setDisplayName("Repetir")
            .setSlots(CommandButton.SLOT_OVERFLOW)
            .build()

    /** Reconstruye los botones de acción de la notificación con el estado real. */
    private fun updateMediaButtons() {
        val player = mediaSession?.player ?: return
        runCatching {
            mediaSession?.setMediaButtonPreferences(
                listOf(
                    shuffleMediaButton(player.shuffleModeEnabled),
                    repeatMediaButton(player.repeatMode),
                ),
            )
        }.onFailure { Log.w(TAG, "No se pudieron actualizar los botones de notificacion", it) }
    }

    /** Escucha silencio y conexiones de auriculares (features "smart playback"). */
    private fun registerSmartPlayback() {
        val filter = IntentFilter().apply {
            addAction(AudioManager.RINGER_MODE_CHANGED_ACTION)
            addAction(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        }
        runCatching {
            if (Build.VERSION.SDK_INT >= 34) {
                registerReceiver(smartReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
            } else {
                registerReceiver(smartReceiver, filter)
            }
        }.onFailure {
            Log.w(TAG, "No se pudo registrar el receiver de audio inteligente", it)
        }
        audioManager.registerAudioDeviceCallback(audioDeviceCallback, main)
    }

    private fun applyEqualizer() {
        val player = mediaSession?.player ?: run {
            equalizer?.enabled = false
            return
        }
        val enabled = sharedPrefs.getBoolean("eq_enabled", false)
        val bands = sharedPrefs.getString("eq_bands", null)
            ?.split(",")
            ?.mapNotNull { it.trim().toFloatOrNull() }
            ?.takeIf { it.size == 5 }
            ?: listOf(0f, 0f, 0f, 0f, 0f)

        if (!enabled) {
            runCatching { equalizer?.setEnabled(false) }
                .onFailure { Log.w(TAG, "No se pudo desactivar el equalizador", it) }
            return
        }

        val eq = equalizer ?: runCatching {
            val sessionId = (player as? ExoPlayer)?.audioSessionId ?: return
            if (sessionId == 0) return
            Equalizer(0, sessionId).also { equalizer = it }
        }.getOrNull()

        if (eq == null) {
            Log.w(TAG, "Equalizador no disponible en esta sesion de audio")
            return
        }

        runCatching {
            val deviceBands = eq.numberOfBands.toInt()
            val range = eq.bandLevelRange ?: shortArrayOf(-1500, 1500)
            val maxDb = range[1] / 100f
            val covered = bands.map { it.coerceIn(-maxDb, maxDb) }
            for (band in 0 until deviceBands) {
                val index =
                    if (deviceBands == 1) 4 else (band * 4 / (deviceBands - 1)).coerceIn(0, 4)
                eq.setBandLevel(band.toShort(), (covered[index] * 100).toInt().toShort())
            }
            eq.setEnabled(true)
        }.onFailure { Log.e(TAG, "Error aplicando niveles del equalizador", it) }
    }

    private fun applySkipSilence() {
        val player = mediaSession?.player ?: return
        (player as? ExoPlayer)?.skipSilenceEnabled =
            roomUnavailable == null && sharedPrefs.getBoolean("skip_silence", false)
    }

    /** En una sala todos van al mismo segundo: sin recortes y con saltos exactos. */
    private fun applyRoomMode() {
        val player = mediaSession?.player as? ExoPlayer ?: return
        player.setSeekParameters(if (roomUnavailable != null) SeekParameters.EXACT else SeekParameters.CLOSEST_SYNC)
        applySkipSilence()
    }

    private fun shuffleFromCurrent(player: ExoPlayer) {
        player.setShuffleOrder(QueueShuffle.startingAt(player.currentMediaItemIndex, player.mediaItemCount))
    }

    /** Fundido de entrada suave al cambiar de pista (preferencia "Transición suave"). */
    private fun applyFadeIn(player: Player) {
        val crossfade = sharedPrefs.getInt("crossfade_seconds", 0)
        // Con crossfade activo sí hace falta subir el volumen aunque el
        // fade-in esté desactivado: la salida del anterior dejó volumen 0.
        if (instantPlay || (!sharedPrefs.getBoolean("fade_in", true) && crossfade <= 0)) {
            runCatching { player.volume = 1f }
            return
        }
        fadeAnimator?.cancel()
        runCatching { player.volume = 0f }
        val animator = android.animation.ValueAnimator.ofFloat(0f, 1f).apply {
            duration = FADE_IN_MS
            addUpdateListener { animation ->
                runCatching { player.volume = animation.animatedValue as Float }
            }
        }
        fadeAnimator = animator
        runCatching { animator.start() }
    }

    private fun applyBoost() {
        val player = mediaSession?.player ?: run {
            runCatching<Unit> { loudnessEnhancer?.setEnabled(false) }
            return
        }
        val boostDb = sharedPrefs.getFloat("volume_boost", 0f)

        if (boostDb <= 0f) {
            runCatching<Unit> { loudnessEnhancer?.setEnabled(false) }
                .onFailure { Log.w(TAG, "No se pudo desactivar boost de volumen", it) }
            return
        }

        val sessionId = (player as? ExoPlayer)?.audioSessionId ?: return
        if (sessionId == 0) return

        val enh = loudnessEnhancer ?: runCatching<LoudnessEnhancer?> {
            LoudnessEnhancer(sessionId).also { loudnessEnhancer = it }
        }.getOrNull()

        if (enh == null) {
            Log.w(TAG, "LoudnessEnhancer no disponible en esta sesion")
            return
        }

        runCatching<Unit> {
            enh.setTargetGain((boostDb * 100).toInt())
            enh.setEnabled(true)
        }.onFailure { Log.e(TAG, "Error aplicando boost de volumen", it) }
    }

    private fun scheduleSleep() {
        val at = sharedPrefs.getLong("sleep_at", 0L)
        main.removeCallbacks(sleepRunnable)
        if (at <= System.currentTimeMillis()) return
        main.postDelayed(sleepRunnable, at - System.currentTimeMillis())
    }

    private fun scheduleSnapshotSave(delayMs: Long = 300L) {
        main.removeCallbacks(snapshotRunnable)
        if (delayMs > 0L) {
            main.postDelayed(snapshotRunnable, delayMs)
        } else {
            main.post(snapshotRunnable)
        }
    }

    /**
     * Guarda cuándo hubo última actividad de reproducción (play/pausa/cambio
     * de pista). El cierre a los 8 min ([com.popmusic.app.AppCloseReceiver])
     * se mide desde aquí: una pausa momentánea (asistente de voz, TikTok,
     * audio de WhatsApp…) NO cierra la app, solo empieza la cuenta de 8 min.
     */
    private fun markActive() {
        lastMarkAt = System.currentTimeMillis()
        runCatching {
            sharedPrefs.edit()
                .putLong(PlaybackService.KEY_LAST_ACTIVE, lastMarkAt)
                .apply()
        }
    }

    /** Como [markActive] pero solo si la marca tiene ≥ 30 s (tick de 5 s). */
    private fun markActiveIfStale() {
        if (System.currentTimeMillis() - lastMarkAt >= 30_000L) markActive()
    }

    @Volatile private var lastMarkAt = 0L

    private fun saveSnapshot() {
        // Cierre total en curso: la cola ya se borró, no re-guardarla.
        if (closeForGood) return
        val player = mediaSession?.player ?: return
        val editor = sharedPrefs.edit()
        if (player.mediaItemCount == 0) {
            editor.remove(SNAPSHOT_KEY).apply()
            return
        }

        val queue = JSONArray()
        val limit = minOf(player.mediaItemCount, SNAPSHOT_MAX_ITEMS)
        for (i in 0 until limit) {
            val item = player.getMediaItemAt(i)
            val meta = item.mediaMetadata
            queue.put(
                JSONObject().apply {
                    put("id", item.mediaId)
                    put("title", meta.title?.toString().orEmpty())
                    put("artist", meta.artist?.toString().orEmpty())
                    put("thumb", meta.artworkUri?.toString().orEmpty())
                    // Dirección directa (mp3 de podcast) o vacío si es de YouTube.
                    put("uri", directUri(item.localConfiguration?.uri?.toString().orEmpty()))
                },
            )
        }

        val snapshot = JSONObject().apply {
            put("savedAt", System.currentTimeMillis())
            put("queue", queue)
            put("index", player.currentMediaItemIndex)
            put("positionMs", player.currentPosition.coerceAtLeast(0L))
            put("shuffle", player.shuffleModeEnabled)
            put("repeatMode", player.repeatMode)
        }
        editor.putString(SNAPSHOT_KEY, snapshot.toString()).apply()
    }

    private fun restorePlaybackSnapshot(player: ExoPlayer) {
        if (player.mediaItemCount != 0) return
        val raw = sharedPrefs.getString(SNAPSHOT_KEY, null) ?: return
        val snapshot = runCatching { JSONObject(raw) }.getOrNull() ?: return
        val savedAt = snapshot.optLong("savedAt", 0L)
        val fresh = savedAt > 0L && System.currentTimeMillis() - savedAt <= SNAPSHOT_TTL_MS
        if (!fresh) {
            sharedPrefs.edit().remove(SNAPSHOT_KEY).apply()
            return
        }

        val queueJson = snapshot.optJSONArray("queue") ?: return
        val items = buildList {
            for (i in 0 until queueJson.length()) {
                val obj = queueJson.optJSONObject(i) ?: continue
                val id = obj.optString("id")
                if (id.isBlank()) continue
                val savedUri = directUri(obj.optString("uri"))
                add(
                    MediaItem.Builder()
                        .setMediaId(id)
                        .setUri(
                            savedUri.ifBlank { "https://www.youtube.com/watch?v=$id" },
                        )
                        .setMediaMetadata(
                            MediaMetadata.Builder()
                                .setTitle(obj.optString("title"))
                                .setArtist(obj.optString("artist"))
                                .setArtworkUri(obj.optString("thumb").takeIf { it.isNotBlank() }?.let { android.net.Uri.parse(it) })
                                .setIsPlayable(true)
                                .build(),
                        )
                        .build(),
                )
            }
        }
        if (items.isEmpty()) return

        val index = snapshot.optInt("index", 0).coerceIn(0, items.lastIndex)
        val positionMs = snapshot.optLong("positionMs", 0L).coerceAtLeast(0L)
        val shuffle = snapshot.optBoolean("shuffle", false)
        val repeatMode = snapshot.optInt("repeatMode", Player.REPEAT_MODE_OFF)

        player.setMediaItems(items, index, positionMs)
        player.shuffleModeEnabled = shuffle
        player.repeatMode = repeatMode
        player.playWhenReady = false
        Log.d(TAG, "Sesion restaurada: ${items.size} pistas, index $index")
        // Con la canción guardada o con red se deja lista en pausa.
        if (hasNetwork() || hasAudio(items[index].mediaId)) player.prepare()
    }

    /** Las direcciones de YouTube caducan: solo se guardan las de podcasts. */
    private fun directUri(uri: String): String =
        if (uri.startsWith("http") && "youtube.com/watch" !in uri && "googlevideo.com" !in uri) uri else ""

    /**
     * ¿Hay red saliendo? Sin ella ninguna URL remota es utilizable: los
     * reintentos solo generarían una cadena de errores que salta canciones.
     */
    private fun hasNetwork(): Boolean {
        val cm = runCatching {
            getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        }.getOrNull() ?: return true
        val net = cm.activeNetwork ?: return false
        return cm.getNetworkCapabilities(net)
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
    }

    private inner class QueueCallback : MediaSession.Callback {

        override fun onConnect(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
        ): MediaSession.ConnectionResult {
            // Item 2 (tanda 3): sin declarar el comando custom de REPETIR como
            // disponible, media3 no expone su botón en la notificación (el
            // resultado de onConnect alimenta los comandos de la sesión legacy).
            // Ojo con super.onConnect(): devuelve SessionCommands.EMPTY + extras
            // NOT_IMPLEMENTED; si se copian, media3 lo trata como implementación
            // por defecto y NO registra los comandos en la sesión legacy. Se parte
            // de AcceptedResultBuilder(session, controller), que aplica los
            // comandos por defecto según la confianza del controller.
            val base = MediaSession.ConnectionResult.AcceptedResultBuilder(mediaSession, controller).build()
            val sessionCommands = SessionCommands.Builder()
                .addSessionCommands(base.availableSessionCommands.commands)
                .add(SessionCommand(COMMAND_CYCLE_REPEAT, Bundle()))
                .build()
            return MediaSession.ConnectionResult.AcceptedResultBuilder(mediaSession, controller)
                .setAvailableSessionCommands(sessionCommands)
                .build()
        }

        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: List<MediaItem>,
        ): ListenableFuture<List<MediaItem>> {
            // Responde al momento: el audio se busca al cargar cada canción.
            return Futures.immediateFuture(mediaItems)
        }

        override fun onCustomCommand(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            customCommand: SessionCommand,
            args: Bundle,
        ): ListenableFuture<SessionResult> {
            // Item 2 (tanda 3): botón REPETIR de la notificación → ciclo
            // desactivado → repetir todo → repetir una → desactivado.
            if (customCommand.customAction == COMMAND_CYCLE_REPEAT) {
                val player = mediaSession.player
                player.repeatMode = when (player.repeatMode) {
                    Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
                    Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
                    else -> Player.REPEAT_MODE_OFF
                }
                updateMediaButtons()
                Log.d(TAG, "Repetir alterado desde la notificacion: modo ${player.repeatMode}")
                return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }
            return Futures.immediateFuture(SessionResult(SessionResult.RESULT_ERROR_NOT_SUPPORTED))
        }
    }

    private fun schedulePreload(delayMs: Long) {
        main.removeCallbacks(preloadRunnable)
        main.postDelayed(preloadRunnable, delayMs)
    }

    /**
     * Deja listo el principio de las canciones que vienen, en el orden REAL en
     * que van a sonar (también en aleatorio), y el de la anterior.
     */
    private fun preload() {
        val player = mediaSession?.player ?: return
        val timeline = player.currentTimeline
        val current = player.currentMediaItemIndex
        if (timeline.isEmpty || current == C.INDEX_UNSET) return
        val loop = if (player.repeatMode == Player.REPEAT_MODE_ALL) Player.REPEAT_MODE_ALL else Player.REPEAT_MODE_OFF
        val shuffle = player.shuffleModeEnabled
        val order = LinkedHashSet<Int>()
        var index = current
        while (order.size < PRELOAD_NEXT) {
            index = timeline.getNextWindowIndex(index, loop, shuffle)
            if (index == C.INDEX_UNSET || index == current || !order.add(index)) break
        }
        val previous = timeline.getPreviousWindowIndex(current, loop, shuffle)
        if (previous != C.INDEX_UNSET && previous != current) order.add(previous)
        val ids = order.mapNotNull { i ->
            player.getMediaItemAt(i).localConfiguration?.uri?.let(SongDataSource::songId)
        }
        val playing = player.currentMediaItem?.localConfiguration?.uri?.let(SongDataSource::songId)

        preloadJob?.cancel()
        preloadJob = scope.launch {
            // Primero la que se quiere oír: hasta que no tenga audio, nada más.
            var waited = 0
            while (playing != null && waited < 60 && !hasAudio(playing)) {
                delay(100)
                waited++
            }
            val pending = Channel<String>(Channel.UNLIMITED)
            ids.forEach { pending.trySend(it) }
            pending.close()
            repeat(PRELOAD_WORKERS) {
                launch { for (id in pending) preloadSong(id) }
            }
        }
    }

    private fun hasAudio(id: String): Boolean =
        downloadRepository.localFileFor(id) != null || PopCore.ready(audioUrlCache.key(id)) > 0

    private suspend fun preloadSong(id: String) {
        if (hasAudio(id) || !hasNetwork() || audioUrlCache.isQuiet()) return
        try {
            val url = audioUrlCache.url(id)
            PopCore.prepare(audioUrlCache.key(id), url, 6_000L)
        } catch (e: SongUnavailableException) {
            // Ya se sabe que no va a sonar: se quita antes de que le toque,
            // así nunca aparece su portada para luego saltársela.
            Log.w(TAG, "No disponible, fuera de la cola: $id")
            main.post { dropFromQueue(id) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(TAG, "No se pudo preparar $id: ${e.message}")
        }
    }

    private fun dropFromQueue(id: String) {
        roomUnavailable?.let { return it(id) }
        val player = mediaSession?.player ?: return
        for (i in player.mediaItemCount - 1 downTo 0) {
            if (i != player.currentMediaItemIndex && player.getMediaItemAt(i).mediaId == id) {
                player.removeMediaItem(i)
            }
        }
    }

    /**
     * La carga ya reintenta por su cuenta sin cambiar de canción; aquí solo
     * llega lo que no tuvo arreglo. Nunca se recorren canciones en cadena.
     */
    private fun handlePlaybackError(player: Player, error: PlaybackException) {
        val id = player.currentMediaItem?.mediaId ?: return
        val causes = generateSequence<Throwable>(error.cause) { it.cause }.take(6).toList()
        val unavailable = causes.any { it is SongUnavailableException }
        val room = roomUnavailable
        when {
            // En una sala nadie salta por su cuenta.
            room != null && unavailable -> room(id)

            // En pausa no se mueve nada; sin red o con YouTube frenando
            // fallarían todas: se espera a que se vuelva a dar a reproducir.
            !player.playWhenReady -> Unit

            !hasNetwork() || causes.any { it is YouTubeBusyException } -> autoPause(player)

            !unavailable && retriedId != id -> {
                retriedId = id
                audioUrlCache.invalidate(id)
                player.prepare()
            }

            room == null && ++failures <= MAX_FAILURES && player.hasNextMediaItem() -> {
                player.seekToNextMediaItem()
                player.prepare()
            }

            else -> {
                failures = 0
                autoPause(player)
            }
        }
    }

    private fun autoPause(player: Player) {
        autoPausedAt = android.os.SystemClock.elapsedRealtime()
        player.pause()
    }

    override fun onGetSession(
        controllerInfo: MediaSession.ControllerInfo,
    ): MediaSession? = mediaSession

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (closeForGood) return
        Log.d(CLOSE_TAG, "onTaskRemoved: ventana de recientes cerrada → cierre total")
        // Quitar la notificación antes de parar el servicio: MediaSessionService
        // en foreground mantiene la notificación viva si solo se llama a stopSelf.
        stopForeground(Service.STOP_FOREGROUND_REMOVE)
        // Borra la cola guardada, suelta el controlador y termina el servicio.
        // Al volver a abrir la app no se retoma la última canción ni aparece
        // el mini reproductor: es como si se acabara de instalar.
        AppCloseReceiver.closeForGood(applicationContext)
        stopSelf()
    }

    override fun onDestroy() {
        Log.d(CLOSE_TAG, "servicio destruido (closeForGood=$closeForGood)")
        super.onDestroy()
        live = null
        onRoomChange = null
        if (!closeForGood) runCatching { saveSnapshot() }
        runCatching { unregisterReceiver(smartReceiver) }
        runCatching { audioManager.unregisterAudioDeviceCallback(audioDeviceCallback) }
        sharedPrefs.unregisterOnSharedPreferenceChangeListener(prefsListener)
        main.removeCallbacksAndMessages(null)
        runCatching<Unit> { equalizer?.release() }
        equalizer = null
        runCatching<Unit> { loudnessEnhancer?.release() }
        loudnessEnhancer = null
        fadeAnimator?.cancel()
        fadeAnimator = null
        scopeJob.cancel()
        mediaSession?.run {
            player.release()
            release()
        }
        mediaSession = null
    }

    companion object {
        /**
         * Cierre total desde [com.popmusic.app.AppCloseReceiver] (8 min): el
         * servicio se detiene antes de matar el proceso (MediaSessionService es
         * START_STICKY y si muere con el servicio vivo el sistema lo revive y
         * re-publica la notificación). Con la bandera activa, onDestroy NO
         * re-guarda la cola que el receptor acaba de borrar.
         */
        @Volatile
        var closeForGood = false

        /** El reproductor de verdad: el mando solo estima por dónde va. */
        @Volatile
        var live: Player? = null
            private set

        /** Cuándo pausó la app por su cuenta (silencio, temporizador, sin red). */
        @Volatile
        var autoPausedAt = -10_000L
            private set

        /**
         * Por dónde va el sonido de verdad. El controlador solo lo sabe cada 3 s
         * y entre medias lo calcula: no sirve para sincronizar una sala.
         */
        fun livePositionMs(index: Int): Long? =
            live?.takeIf { it.currentMediaItemIndex == index }?.let {
                val age = if (it.isPlaying) SoundClock.ageMs() else 0L
                it.currentPosition + (age * it.playbackParameters.speed).toLong()
            }

        private var onRoomChange: (() -> Unit)? = null

        /** Con sala abierta: recibe la canción que este celular no puede reproducir. */
        @Volatile
        var roomUnavailable: ((String) -> Unit)? = null
            set(value) {
                field = value
                onRoomChange?.invoke()
            }

        const val TAG = "PlaybackService"
        /** Tag compartido con AppCloseReceiver para ver el cierre 8 min en un solo filtro. */
        const val CLOSE_TAG = "AppClose"
        /** Canciones siguientes que se dejan listas para sonar al instante. */
        const val PRELOAD_NEXT = 6
        const val PRELOAD_WORKERS = 2
        const val PRELOAD_DELAY_MS = 150L

        /** Canciones rotas seguidas que se saltan antes de parar. */
        const val MAX_FAILURES = 2

        /** Acción custom del botón de repetir de la notificación. */
        const val COMMAND_CYCLE_REPEAT = "popmusic.CYCLE_REPEAT"
        const val MIN_BUFFER_MS = 15_000
        const val MAX_BUFFER_MS = 50_000
        const val BUFFER_FOR_PLAYBACK_MS = 200
        const val BUFFER_FOR_PLAYBACK_AFTER_REBUFFER_MS = 1_000
        const val SNAPSHOT_KEY = "playback_snapshot"
        const val SNAPSHOT_MAX_ITEMS = 100
        const val SNAPSHOT_TTL_MS = 6L * 60L * 60L * 1000L
        /** Pref con el timestamp de la última actividad de reproducción. */
        const val KEY_LAST_ACTIVE = "last_active_at"
        const val REQUEST_OPEN_PLAYER = 4401
        const val FADE_IN_MS = 220L
        const val CROSSFADE_TICK_MS = 100L
    }
}

