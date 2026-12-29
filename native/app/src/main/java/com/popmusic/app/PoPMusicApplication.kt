package com.popmusic.app

import kotlinx.coroutines.delay
import java.io.File
import com.popmusic.app.data.lyrics.PartialFile
import com.popmusic.app.core.PopCore
import android.media.MediaDataSource
import android.app.Application
import android.os.StrictMode
import android.os.SystemClock
import android.util.Log
import com.popmusic.app.data.auth.AuthRepository
import com.popmusic.app.data.cloud.CloudSync
import com.popmusic.app.data.downloads.DownloadRepository
import com.popmusic.app.data.images.newImageLoader
import com.popmusic.app.data.info.ArtistInfoRepository
import com.popmusic.app.data.info.TranslationRepository
import com.popmusic.app.data.library.LibraryRepository
import com.popmusic.app.data.music.MusicAccountRepository
import com.popmusic.app.data.music.MusicOAuthManager
import com.popmusic.app.data.music.MusicSyncManager
import com.popmusic.app.data.lyrics.LyricsRepository
import com.popmusic.app.data.prefs.AppPreferences
import com.popmusic.app.player.AudioUrlCache
import com.popmusic.app.player.PlayerConnection

class PoPMusicApplication : Application() {

    lateinit var playerConnection: PlayerConnection
        private set

    lateinit var libraryRepository: LibraryRepository
        private set

    lateinit var downloadRepository: DownloadRepository
        private set

    lateinit var preferences: AppPreferences
        private set

    lateinit var authRepository: AuthRepository
        private set

    lateinit var lyricsRepository: LyricsRepository
        private set

    lateinit var translationRepository: TranslationRepository
        private set

    lateinit var artistInfoRepository: ArtistInfoRepository
        private set

    lateinit var musicAccountRepository: MusicAccountRepository
        private set

    /**
     * Sesión de la sala: vive mientras la app
     * viva, para que navegar fuera de la pantalla no cierre la sala.
     */
    val partySession: com.popmusic.app.data.party.PartySession by lazy {
        com.popmusic.app.data.party.PartySession(this)
    }

    /** "A la cola" desde cualquier pantalla: en una sala, a la cola de todos. */
    fun addToQueue(songs: List<com.popmusic.app.domain.Song>) =
        if (partySession.active) partySession.addSongs(songs) else playerConnection.addToQueue(songs)

    /** Caché en disco de URLs de audio resueltas (arranque perezoso, sin coste inicial). */
    val audioUrlCache: AudioUrlCache by lazy { AudioUrlCache(this, cloudSync::videoFor) }

    /**
     * Audio de la canción para medir su letra: en cuanto hay más de un minuto
     * bajado o, con [whole], cuando está entera.
     */
    suspend fun songAudio(songId: String, whole: Boolean): MediaDataSource? {
        downloadRepository.localFileFor(songId)?.let { return if (whole) null else PartialFile(it, it.length()) }
        val key = audioUrlCache.key(songId)
        val file = File(cacheDir, "audio/${key.replace(Regex("[^A-Za-z0-9._-]"), "_").take(90)}.snd")
        while (true) {
            val full = PopCore.ready(key) == 2
            val size = PopCore.prefix(key)
            if (file.exists() && (full || (!whole && size > 1_300_000L))) return PartialFile(file, size)
            delay(700)
        }
    }

    /** La misma biblioteca en la PC y el celular al entrar con la misma cuenta. */
    val cloudSync: CloudSync by lazy { CloudSync(this, libraryRepository, authRepository, preferences) }

    /**
     * Motor de importación/sincronización con YouTube y Spotify. Es perezoso para
     * no gastar tiempo de arranque: se crea la primera vez que la app lo necesita.
     */
    val musicSync: MusicSyncManager by lazy {
        val youtube = com.popmusic.app.data.youtube.YouTubeRepository()
        MusicSyncManager(
            context = this,
            library = libraryRepository,
            accounts = musicAccountRepository,
            oauth = MusicOAuthManager(this, musicAccountRepository),
            youtube = youtube,
        )
    }

    @Volatile
    private var warmedImageLoader: coil3.ImageLoader? = null

    override fun onCreate() {
        super.onCreate()
        START_UPTIME = SystemClock.uptimeMillis()
        if (BuildConfig.DEBUG) {
            StrictMode.setThreadPolicy(
                StrictMode.ThreadPolicy.Builder()
                    .detectDiskReads()
                    .detectDiskWrites()
                    .detectNetwork()
                    .penaltyLog()
                    .build(),
            )
            StrictMode.setVmPolicy(
                StrictMode.VmPolicy.Builder()
                    .detectLeakedClosableObjects()
                    .penaltyLog()
                    .build(),
            )
        }
        mark("playerConnection") { playerConnection = PlayerConnection(this) }
        mark("libraryRepository") { libraryRepository = LibraryRepository(this) }
        mark("preferences") { preferences = AppPreferences(this) }
        mark("downloadRepository") {
            downloadRepository = DownloadRepository(this, libraryRepository, preferences) { audioUrlCache }
        }
        mark("authRepository") { authRepository = AuthRepository(this) }
        mark("lyricsRepository") { lyricsRepository = LyricsRepository(this) }
        mark("translationRepository") { translationRepository = TranslationRepository() }
        mark("artistInfoRepository") { artistInfoRepository = ArtistInfoRepository() }
        mark("musicAccountRepository") {
            musicAccountRepository = MusicAccountRepository(this)
        }
        coil3.SingletonImageLoader.setSafe { warmedImageLoader ?: newImageLoader(it) }
        Thread({ warmedImageLoader = newImageLoader(this) }, "coil-warmup").start()
        authRepository.restore()
        cloudSync.start()
        Log.d(STARTUP_TAG, "Application.onCreate total ${SystemClock.uptimeMillis() - START_UPTIME}ms")
    }

    private inline fun mark(name: String, block: () -> Unit) {
        val start = SystemClock.uptimeMillis()
        block()
        Log.d(STARTUP_TAG, "$name ${SystemClock.uptimeMillis() - start}ms")
    }

    companion object {
        const val STARTUP_TAG = "StartupPerf"
        var START_UPTIME = 0L
    }
}
