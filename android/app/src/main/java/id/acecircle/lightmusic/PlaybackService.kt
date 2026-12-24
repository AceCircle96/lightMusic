package id.acecircle.lightmusic

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.MediaPlayer
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import java.io.File
import kotlin.random.Random

/**
 * Background playback: MediaPlayer + MediaSession + foreground
 * notification (the Android equivalent of the Windows media
 * panel). Queue, shuffle/repeat, cache download and next-song
 * prefetch live here so playback survives the UI being closed.
 * No Discord Rich Presence on Android (by design).
 */
object PlayerController {
    interface Listener {
        fun onStateChanged()
        fun onStatus(message: String)
    }

    var listener: Listener? = null

    var queue: List<Song> = emptyList()
        private set
    var queueIndex: Int = 0
        private set
    var isPlaying: Boolean = false
        private set
    var isLoading: Boolean = false
        private set

    val currentSong: Song? get() = queue.getOrNull(queueIndex)

    internal var service: PlaybackService? = null

    fun playQueue(context: Context, songs: List<Song>, index: Int) {
        queue = songs
        queueIndex = index.coerceIn(0, maxOf(0, songs.size - 1))
        ensureService(context)
        val svc = service
        if (svc != null) svc.playCurrent() else pendingPlay = true
    }

    internal var pendingPlay: Boolean = false

    fun toggle(context: Context) {
        ensureService(context)
        service?.toggle()
    }

    fun next(context: Context) {
        ensureService(context)
        service?.next(manual = true)
    }

    fun previous(context: Context) {
        ensureService(context)
        service?.previous()
    }

    fun seekTo(context: Context, positionMs: Int) {
        service?.seekTo(positionMs)
    }

    fun positionMs(): Int = service?.positionMs() ?: 0
    fun durationMs(): Int = service?.durationMs() ?: 0

    internal fun setIndex(index: Int) {
        queueIndex = index
    }

    internal fun setPlaying(playing: Boolean, loading: Boolean) {
        isPlaying = playing
        isLoading = loading
        listener?.onStateChanged()
        DiscordRpc.onPlaybackChanged()
    }

    internal fun status(message: String) {
        listener?.onStatus(message)
    }

    private fun ensureService(context: Context) {
        val intent = Intent(context, PlaybackService::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            context.startForegroundService(intent)
        } else {
            context.startService(intent)
        }
    }
}

class PlaybackService : Service() {
    private var player: MediaPlayer? = null
    private var mediaSession: MediaSession? = null
    private var audioManager: AudioManager? = null
    private var focusRequest: AudioFocusRequest? = null
    private lateinit var settings: Settings
    private lateinit var cache: CacheStore
    private var currentFile: File? = null
    private var coverBitmap: Bitmap? = null
    private var playGeneration = 0
    private var prepared = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        DiscordRpc.init(this)
        PlayerController.service = this
        settings = Settings(this)
        cache = CacheStore(File(filesDir, "cache"))
        audioManager = getSystemService(Context.AUDIO_SERVICE) as AudioManager
        createChannel()
        mediaSession = MediaSession(this, "lightMusic").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = toggle(forcePlay = true)
                override fun onPause() = toggle(forcePlay = false)
                override fun onSkipToNext() = next(manual = true)
                override fun onSkipToPrevious() = previous()
                override fun onSeekTo(pos: Long) = seekTo(pos.toInt())
                override fun onStop() = stopPlayback()
            })
            isActive = true
        }
        startForeground(NOTIFICATION_ID, buildNotification())
        if (PlayerController.pendingPlay) {
            PlayerController.pendingPlay = false
            playCurrent()
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_TOGGLE -> toggle()
            ACTION_NEXT -> next(manual = true)
            ACTION_PREV -> previous()
            ACTION_STOP -> stopPlayback()
        }
        return START_STICKY
    }

    override fun onDestroy() {
        player?.release()
        player = null
        mediaSession?.release()
        PlayerController.service = null
        PlayerController.setPlaying(false, false)
        super.onDestroy()
    }

    // ------------------------------------------------------------ playback

    fun playCurrent() {
        val song = PlayerController.currentSong ?: return
        val generation = ++playGeneration
        prepared = false
        PlayerController.setPlaying(false, true)
        PlayerController.status("Loading ${song.title}...")
        updateNotification()
        Thread {
            try {
                val wasCached = cache.cachedFile(song.videoId, settings.quality) != null
                val file = Net.downloadToCache(cache, song.videoId, settings.quality) {
                    generation == playGeneration
                }
                cache.enforceLimit(settings.cacheLimitBytes, file)
                if (generation != playGeneration) return@Thread
                currentFile = file
                mainHandler.post {
                    if (generation == playGeneration) {
                        startPlayer(file, song, wasCached)
                    }
                }
                prefetchNext()
            } catch (e: Exception) {
                if (generation == playGeneration) {
                    mainHandler.post {
                        PlayerController.setPlaying(false, false)
                        PlayerController.status("Failed to play: ${e.message}")
                    }
                }
            }
        }.apply { isDaemon = true }.start()
        loadCover(song)
    }

    private fun startPlayer(file: File, song: Song, wasCached: Boolean) {
        requestAudioFocus()
        player?.release()
        val mp = MediaPlayer()
        player = mp
        mp.setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build()
        )
        mp.setWakeMode(applicationContext, PowerManager.PARTIAL_WAKE_LOCK)
        mp.setOnPreparedListener {
            prepared = true
            it.start()
            PlayerController.setPlaying(true, false)
            PlayerController.status(
                if (wasCached) "Playing (cache): ${song.title}" else "Playing: ${song.title}"
            )
            updateSession()
            updateNotification()
        }
        mp.setOnCompletionListener { next(manual = false) }
        mp.setOnErrorListener { _, what, extra ->
            PlayerController.setPlaying(false, false)
            PlayerController.status("Playback error ($what/$extra)")
            true
        }
        try {
            mp.setDataSource(file.absolutePath)
            mp.prepareAsync()
        } catch (e: Exception) {
            PlayerController.setPlaying(false, false)
            PlayerController.status("Failed to play: ${e.message}")
        }
    }

    fun toggle(forcePlay: Boolean? = null) {
        val mp = player
        if (mp == null || !prepared) {
            if (PlayerController.currentSong != null) playCurrent()
            return
        }
        val shouldPlay = forcePlay ?: !mp.isPlaying
        if (shouldPlay) {
            requestAudioFocus()
            mp.start()
            PlayerController.setPlaying(true, false)
        } else {
            mp.pause()
            PlayerController.setPlaying(false, false)
        }
        updateSession()
        updateNotification()
    }

    fun next(manual: Boolean) {
        val queue = PlayerController.queue
        if (queue.isEmpty()) return
        val repeat = settings.repeat
        if (!manual && repeat == RepeatMode.ONE) {
            playCurrent()
            return
        }
        val nextIndex = when {
            settings.shuffle && queue.size > 1 -> {
                var pick = Random.nextInt(queue.size)
                while (pick == PlayerController.queueIndex) {
                    pick = Random.nextInt(queue.size)
                }
                pick
            }
            PlayerController.queueIndex + 1 < queue.size ->
                PlayerController.queueIndex + 1
            repeat == RepeatMode.ALL || manual -> 0
            else -> {
                PlayerController.setPlaying(false, false)
                PlayerController.status("End of queue.")
                updateSession()
                updateNotification()
                return
            }
        }
        PlayerController.setIndex(nextIndex)
        playCurrent()
    }

    fun previous() {
        val queue = PlayerController.queue
        if (queue.isEmpty()) return
        // Restart the song if we are well into it, like most players.
        if (positionMs() > 3000) {
            seekTo(0)
            return
        }
        val prev = if (PlayerController.queueIndex > 0) {
            PlayerController.queueIndex - 1
        } else {
            queue.size - 1
        }
        PlayerController.setIndex(prev)
        playCurrent()
    }

    fun seekTo(positionMs: Int) {
        if (prepared) {
            player?.seekTo(positionMs)
            updateSession()
        }
    }

    fun positionMs(): Int = if (prepared) player?.currentPosition ?: 0 else 0
    fun durationMs(): Int = if (prepared) player?.duration ?: 0 else 0

    private fun stopPlayback() {
        playGeneration++
        player?.stop()
        player?.release()
        player = null
        prepared = false
        PlayerController.setPlaying(false, false)
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun prefetchNext() {
        val queue = PlayerController.queue
        if (queue.size < 2) return
        val nextSong = when {
            settings.shuffle -> null // unknown until it plays
            PlayerController.queueIndex + 1 < queue.size ->
                queue[PlayerController.queueIndex + 1]
            settings.repeat == RepeatMode.ALL -> queue[0]
            else -> null
        } ?: return
        if (cache.cachedFile(nextSong.videoId, settings.quality) != null) return
        Thread {
            try {
                val file = Net.downloadToCache(cache, nextSong.videoId, settings.quality)
                cache.enforceLimit(settings.cacheLimitBytes, currentFile ?: file)
            } catch (e: Exception) {
                // Prefetch is best-effort.
            }
        }.apply {
            isDaemon = true
            priority = Thread.MIN_PRIORITY
        }.start()
    }

    private fun loadCover(song: Song) {
        val url = song.thumbnailUrl ?: run {
            coverBitmap = null
            return
        }
        Thread {
            val bytes = Net.fetchBytes(url)
            val bitmap = bytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
            mainHandler.post {
                if (PlayerController.currentSong?.videoId == song.videoId) {
                    coverBitmap = bitmap
                    updateSession()
                    updateNotification()
                }
            }
        }.apply { isDaemon = true }.start()
    }

    // ------------------------------------------------------------ session

    private fun requestAudioFocus() {
        val am = audioManager ?: return
        if (Build.VERSION.SDK_INT >= 26) {
            // Reuse one request: building a new one each time makes
            // Android report AUDIOFOCUS_LOSS to the previous listener,
            // which paused playback right after resume.
            val existing = focusRequest
            if (existing != null) {
                am.requestAudioFocus(existing)
                return
            }
            val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build()
                )
                .setOnAudioFocusChangeListener { change ->
                    if (change == AudioManager.AUDIOFOCUS_LOSS ||
                        change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
                    ) {
                        if (player?.isPlaying == true) toggle(forcePlay = false)
                    }
                }
                .build()
            focusRequest = request
            am.requestAudioFocus(request)
        } else {
            @Suppress("DEPRECATION")
            am.requestAudioFocus(
                null, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN
            )
        }
    }

    private fun updateSession() {
        val song = PlayerController.currentSong
        val session = mediaSession ?: return
        if (song != null) {
            val metadata = MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, song.title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, song.artist)
                .putLong(MediaMetadata.METADATA_KEY_DURATION, durationMs().toLong())
            coverBitmap?.let {
                metadata.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it)
            }
            session.setMetadata(metadata.build())
        }
        val state = if (PlayerController.isPlaying) {
            PlaybackState.STATE_PLAYING
        } else if (PlayerController.isLoading) {
            PlaybackState.STATE_BUFFERING
        } else {
            PlaybackState.STATE_PAUSED
        }
        session.setPlaybackState(
            PlaybackState.Builder()
                .setState(state, positionMs().toLong(), 1.0f)
                .setActions(
                    PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                        PlaybackState.ACTION_SKIP_TO_NEXT or
                        PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                        PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP
                )
                .build()
        )
    }

    // ------------------------------------------------------------ notification

    private fun createChannel() {
        if (Build.VERSION.SDK_INT >= 26) {
            val channel = NotificationChannel(
                CHANNEL_ID, "Playback", NotificationManager.IMPORTANCE_LOW
            )
            val manager = getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(channel)
        }
    }

    private fun actionIntent(action: String, requestCode: Int): PendingIntent {
        val intent = Intent(this, PlaybackService::class.java).setAction(action)
        return PendingIntent.getService(
            this, requestCode, intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
    }

    private fun buildNotification(): Notification {
        val song = PlayerController.currentSong
        val openIntent = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val builder = if (Build.VERSION.SDK_INT >= 26) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION") Notification.Builder(this)
        }
        builder
            .setContentTitle(song?.title ?: "lightMusic")
            .setContentText(song?.artist ?: "Ready")
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentIntent(openIntent)
            .setOngoing(PlayerController.isPlaying)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .addAction(
                android.R.drawable.ic_media_previous, "Previous",
                actionIntent(ACTION_PREV, 1)
            )
            .addAction(
                if (PlayerController.isPlaying) {
                    android.R.drawable.ic_media_pause
                } else {
                    android.R.drawable.ic_media_play
                },
                if (PlayerController.isPlaying) "Pause" else "Play",
                actionIntent(ACTION_TOGGLE, 2)
            )
            .addAction(
                android.R.drawable.ic_media_next, "Next",
                actionIntent(ACTION_NEXT, 3)
            )
        coverBitmap?.let { builder.setLargeIcon(it) }
        mediaSession?.sessionToken?.let { token ->
            builder.setStyle(
                Notification.MediaStyle()
                    .setMediaSession(token)
                    .setShowActionsInCompactView(0, 1, 2)
            )
        }
        return builder.build()
    }

    private fun updateNotification() {
        val manager = getSystemService(NotificationManager::class.java)
        manager.notify(NOTIFICATION_ID, buildNotification())
    }

    companion object {
        private const val CHANNEL_ID = "playback"
        private const val NOTIFICATION_ID = 1
        const val ACTION_TOGGLE = "id.acecircle.lightmusic.TOGGLE"
        const val ACTION_NEXT = "id.acecircle.lightmusic.NEXT"
        const val ACTION_PREV = "id.acecircle.lightmusic.PREV"
        const val ACTION_STOP = "id.acecircle.lightmusic.STOP"

        private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())
    }
}
