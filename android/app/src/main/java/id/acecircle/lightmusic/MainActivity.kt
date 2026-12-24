package id.acecircle.lightmusic

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.Typeface
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.LruCache
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Spinner
import android.widget.TextView
import android.widget.Toast
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import java.io.File
import java.util.concurrent.Executors

/**
 * Plain native Views UI, mirroring the Windows build: search,
 * list with album covers, player area, transport, shuffle/repeat,
 * lyrics, settings. No Compose/AndroidX, so it stays light on
 * 32-bit and 64-bit phones alike.
 */
class MainActivity : Activity(), PlayerController.Listener {
    private lateinit var settings: Settings
    private var session: Session? = null
    private var items: List<ListItem> = emptyList()
    private var selectedIndex: Int = -1

    private lateinit var searchEdit: EditText
    private lateinit var accountLabel: TextView
    private lateinit var listView: ListView
    private lateinit var coverView: ImageView
    private lateinit var titleLabel: TextView
    private lateinit var artistLabel: TextView
    private lateinit var playButton: Button
    private lateinit var shuffleButton: Button
    private lateinit var repeatButton: Button
    private lateinit var seekBar: SeekBar
    private lateinit var timeLabel: TextView
    private lateinit var statusLabel: TextView

    private val handler = Handler(Looper.getMainLooper())
    private val thumbExecutor = Executors.newFixedThreadPool(3)
    private val thumbCache = LruCache<String, Bitmap>(8 * 1024 * 1024)
    private var seeking = false
    private var dark = false

    private val bg get() = if (dark) Color.rgb(18, 18, 18) else Color.WHITE
    private val surface get() = if (dark) Color.rgb(30, 30, 30) else Color.rgb(245, 245, 245)
    private val fg get() = if (dark) Color.rgb(237, 237, 237) else Color.rgb(20, 20, 20)
    private val muted get() = if (dark) Color.rgb(160, 160, 160) else Color.rgb(100, 100, 100)

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        DiscordRpc.init(this)
        installCrashLogger()
        settings = Settings(this)
        session = SessionStore.load(this)
        OAuth.onRefreshed = { refreshed -> SessionStore.save(this, refreshed) }
        dark = when (settings.theme) {
            ThemeChoice.LIGHT -> false
            ThemeChoice.DARK -> true
            ThemeChoice.DEVICE ->
                (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                    Configuration.UI_MODE_NIGHT_YES
        }
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 1)
        }
        buildUi()
        refreshAccount()
        PlayerController.listener = this
        onStateChanged()
        handler.post(tick)
        handleDiscordRedirect(intent)
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == 2 && resultCode == RESULT_OK) {
            session = SessionStore.load(this)
            refreshAccount()
            status("Logged in.")
            showLibrary()
        }
    }

    override fun onDestroy() {
        handler.removeCallbacks(tick)
        if (PlayerController.listener === this) PlayerController.listener = null
        super.onDestroy()
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        handleDiscordRedirect(intent)
    }

    private fun handleDiscordRedirect(intent: android.content.Intent?) {
        DiscordRpc.handleRedirect(this, intent?.data) { ok, message ->
            handler.post { status(message) }
        }
    }

    private fun installCrashLogger() {
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            try {
                val log = java.io.StringWriter()
                error.printStackTrace(java.io.PrintWriter(log))
                File(filesDir, "crash.txt").writeText(
                    "${java.util.Date()}\n$log"
                )
            } catch (e: Exception) {
                // ignore
            }
            previous?.uncaughtException(thread, error)
        }
        val crashFile = File(filesDir, "crash.txt")
        if (crashFile.exists()) {
            val text = crashFile.readText()
            crashFile.delete()
            handler.post {
                AlertDialog.Builder(this)
                    .setTitle("Last crash")
                    .setMessage(text.take(3000))
                    .setPositiveButton("OK", null)
                    .show()
            }
        }
    }

    private val tick = object : Runnable {
        override fun run() {
            if (::playButton.isInitialized) {
                playButton.text = when {
                    PlayerController.isLoading -> "Loading..."
                    PlayerController.isPlaying -> "Pause"
                    else -> "Play"
                }
            }
            if (!seeking) {
                val duration = PlayerController.durationMs()
                val position = PlayerController.positionMs()
                seekBar.max = maxOf(duration, 1)
                seekBar.progress = position
                timeLabel.text = "${formatTime(position)} / ${formatTime(duration)}"
            }
            handler.postDelayed(this, 500)
        }
    }

    private fun formatTime(ms: Int): String {
        val totalSeconds = ms / 1000
        return "%d:%02d".format(totalSeconds / 60, totalSeconds % 60)
    }

    // ------------------------------------------------------------ UI build

    private fun label(text: String, size: Float = 14f, color: Int = fg): TextView =
        TextView(this).apply {
            this.text = text
            textSize = size
            setTextColor(color)
        }

    private fun button(text: String, onClick: () -> Unit): Button =
        Button(this).apply {
            this.text = text
            isAllCaps = false
            setTextColor(fg)
            setBackgroundColor(surface)
            setOnClickListener { onClick() }
        }

    private fun row(vararg views: View): LinearLayout =
        LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            views.forEach { addView(it) }
        }

    private fun weighted(view: View, weight: Float = 1f): View {
        view.layoutParams = LinearLayout.LayoutParams(
            0, ViewGroup.LayoutParams.WRAP_CONTENT, weight
        )
        return view
    }

    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(bg)
            setPadding(dp(12), dp(12), dp(12), dp(12))
        }

        searchEdit = EditText(this).apply {
            hint = "Search songs..."
            setTextColor(fg)
            setHintTextColor(muted)
            setBackgroundColor(surface)
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            setSingleLine()
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_SEARCH) {
                    doSearch()
                    true
                } else {
                    false
                }
            }
        }
        root.addView(
            row(
                weighted(searchEdit, 3f),
                button("Search") { doSearch() },
            )
        )
        accountLabel = label("", 13f, muted)
        root.addView(accountLabel)
        root.addView(
            row(
                weighted(button("Playlists") { showLibrary() }),
                weighted(button("Login") {
                    startActivityForResult(Intent(this, LoginActivity::class.java), 2)
                }),
                weighted(button("QR Login") { showQrLogin() }),
                weighted(button("Settings") { showSettings() }),
            )
        )

        listView = ListView(this).apply {
            setBackgroundColor(bg)
            dividerHeight = 0
            setOnItemClickListener { _, _, position, _ ->
                selectedIndex = position
                previewSelected()
            }
            setOnItemLongClickListener { _, _, position, _ ->
                selectedIndex = position
                openSelected()
                true
            }
        }
        root.addView(
            listView,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f
            )
        )

        coverView = ImageView(this).apply {
            setBackgroundColor(surface)
            scaleType = ImageView.ScaleType.CENTER_CROP
            layoutParams = LinearLayout.LayoutParams(dp(84), dp(84))
        }
        titleLabel = label("No song yet.", 18f).apply {
            setTypeface(typeface, Typeface.BOLD)
            maxLines = 2
        }
        artistLabel = label("", 14f, muted).apply { maxLines = 1 }
        val titleColumn = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), 0, 0, 0)
            addView(titleLabel)
            addView(artistLabel)
        }
        root.addView(row(coverView, weighted(titleColumn, 1f)))

        playButton = button("Play") { PlayerController.toggle(this) }
        root.addView(
            row(
                weighted(button("<<") { PlayerController.previous(this) }),
                weighted(playButton),
                weighted(button(">>") { PlayerController.next(this) }),
                weighted(button("Open / Play") { openSelected() }, 1.4f),
            )
        )
        shuffleButton = button(shuffleLabel()) {
            settings.shuffle = !settings.shuffle
            shuffleButton.text = shuffleLabel()
        }
        repeatButton = button(repeatLabel()) {
            settings.repeat = settings.repeat.next()
            repeatButton.text = repeatLabel()
        }
        root.addView(
            row(
                weighted(shuffleButton, 1.2f),
                weighted(repeatButton, 1.2f),
                weighted(button("Lyrics") { showLyrics() }),
            )
        )

        seekBar = SeekBar(this).apply {
            max = 1
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                    if (fromUser) {
                        timeLabel.text =
                            "${formatTime(progress)} / ${formatTime(PlayerController.durationMs())}"
                    }
                }

                override fun onStartTrackingTouch(bar: SeekBar?) {
                    seeking = true
                }

                override fun onStopTrackingTouch(bar: SeekBar?) {
                    seeking = false
                    PlayerController.seekTo(this@MainActivity, bar?.progress ?: 0)
                }
            })
        }
        timeLabel = label("0:00 / 0:00", 13f, muted)
        root.addView(row(weighted(seekBar, 3f), timeLabel))

        val audioManager = getSystemService(Context.AUDIO_SERVICE) as AudioManager
        val volumeBar = SeekBar(this).apply {
            max = audioManager.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
            progress = audioManager.getStreamVolume(AudioManager.STREAM_MUSIC)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                    if (fromUser) {
                        audioManager.setStreamVolume(AudioManager.STREAM_MUSIC, progress, 0)
                    }
                }

                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        statusLabel = label("Ready.", 13f, muted).apply { maxLines = 2 }
        root.addView(row(label("Vol", 13f, muted), weighted(volumeBar, 1f), weighted(statusLabel, 2f)))

        setContentView(root)
    }

    private fun shuffleLabel() = if (settings.shuffle) "Shuffle: On" else "Shuffle: Off"
    private fun repeatLabel() = "Repeat: ${settings.repeat.label}"

    // ------------------------------------------------------------ list

    private inner class ItemAdapter : ArrayAdapter<ListItem>(this, 0, items) {
        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val rowView = (convertView as? LinearLayout) ?: LinearLayout(this@MainActivity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(4), dp(6), dp(4), dp(6))
                val cover = ImageView(this@MainActivity).apply {
                    scaleType = ImageView.ScaleType.CENTER_CROP
                    layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
                    tag = "cover"
                }
                val texts = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(dp(10), 0, 0, 0)
                    tag = "texts"
                    addView(label("", 15f).apply { tag = "title"; maxLines = 1 })
                    addView(label("", 13f, muted).apply { tag = "subtitle"; maxLines = 1 })
                }
                addView(cover)
                addView(texts)
            }
            val item = items[position]
            val (title, subtitle, thumb) = when (item) {
                is ListItem.SongItem -> Triple(
                    item.song.title,
                    listOf(item.song.artist, item.song.duration)
                        .filter { it.isNotEmpty() }.joinToString(" • "),
                    item.song.thumbnailUrl
                )
                is ListItem.PlaylistItem -> Triple(
                    "[Playlist] ${item.playlist.title}",
                    item.playlist.subtitle,
                    item.playlist.thumbnailUrl
                )
            }
            val texts = rowView.findViewWithTag<LinearLayout>("texts")
            texts.findViewWithTag<TextView>("title").text = title
            texts.findViewWithTag<TextView>("subtitle").text = subtitle
            val cover = rowView.findViewWithTag<ImageView>("cover")
            cover.setBackgroundColor(surface)
            cover.setImageBitmap(null)
            if (thumb != null) loadThumb(thumb, cover)
            val isCurrent = PlayerController.currentSong != null &&
                item is ListItem.SongItem &&
                item.song.videoId == PlayerController.currentSong?.videoId
            rowView.setBackgroundColor(
                if (isCurrent) {
                    if (dark) Color.rgb(38, 79, 120) else Color.rgb(210, 228, 248)
                } else {
                    bg
                }
            )
            return rowView
        }
    }

    private fun loadThumb(url: String, into: ImageView) {
        thumbCache.get(url)?.let {
            into.setImageBitmap(it)
            return
        }
        // Do not touch into.tag: list rows use it to find the cover.
        into.contentDescription = url
        thumbExecutor.execute {
            val bytes = Net.fetchBytes(url) ?: return@execute
            val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                ?: return@execute
            thumbCache.put(url, bitmap)
            handler.post {
                if (into.contentDescription == url) into.setImageBitmap(bitmap)
            }
        }
    }

    private fun showItems(newItems: List<ListItem>, heading: String) {
        items = newItems
        selectedIndex = -1
        listView.adapter = ItemAdapter()
        status("$heading (${newItems.size})")
    }

    private fun previewSelected() {
        if (PlayerController.queue.isNotEmpty()) return
        when (val item = items.getOrNull(selectedIndex)) {
            is ListItem.SongItem -> setNow(item.song.title, item.song.artist, item.song.thumbnailUrl)
            is ListItem.PlaylistItem ->
                setNow(item.playlist.title, item.playlist.subtitle, item.playlist.thumbnailUrl)
            null -> {}
        }
    }

    private fun setNow(title: String, artist: String, thumbnailUrl: String?) {
        titleLabel.text = title
        artistLabel.text = artist
        coverView.setImageBitmap(null)
        if (thumbnailUrl != null) loadThumb(thumbnailUrl, coverView)
    }

    // ------------------------------------------------------------ actions

    private fun status(message: String) {
        handler.post { statusLabel.text = message }
    }

    private fun doSearch() {
        val query = searchEdit.text.toString().trim()
        if (query.isEmpty()) return
        status("Searching...")
        val currentSession = session
        Thread {
            try {
                val songs = Net.search(query, currentSession)
                handler.post {
                    showItems(songs.map { ListItem.SongItem(it) }, "Results for \"$query\"")
                }
            } catch (e: Exception) {
                status("Search failed: ${e.message}")
            }
        }.apply { isDaemon = true }.start()
    }

    private fun showLibrary() {
        if (session == null) {
            status("Not logged in. Press QR Login first.")
            return
        }
        status("Loading your playlists...")
        val currentSession = session
        Thread {
            try {
                if (currentSession != null && currentSession.cookie.isEmpty() &&
                    currentSession.refreshToken.isNotEmpty()
                ) {
                    val found = DataApi.myPlaylists(currentSession)
                    handler.post { showItems(found, "My Playlists") }
                    return@Thread
                }
                val found = Net.browse("FEmusic_liked_playlists", null, currentSession)
                    .filterIsInstance<ListItem.PlaylistItem>()
                    .toMutableList()
                for (special in listOf(
                    PlaylistEntry("VLLM", "Liked Songs", "", null),
                    PlaylistEntry("FEmusic_mixed_for_you", "Mixed for You", "", null),
                )) {
                    if (found.none { it.playlist.browseId == special.browseId }) {
                        found.add(ListItem.PlaylistItem(special))
                    }
                }
                handler.post { showItems(found, "My Playlists") }
            } catch (e: Exception) {
                status("Failed to load playlists: ${e.message}")
            }
        }.apply { isDaemon = true }.start()
    }

    private fun openSelected() {
        when (val item = items.getOrNull(selectedIndex)) {
            is ListItem.SongItem -> {
                // Queue follows the opened list in exact order.
                val songs = items.filterIsInstance<ListItem.SongItem>().map { it.song }
                val index = songs.indexOfFirst { it.videoId == item.song.videoId }
                    .coerceAtLeast(0)
                PlayerController.playQueue(this, songs, index)
            }
            is ListItem.PlaylistItem -> openPlaylist(item.playlist)
            null -> {
                if (PlayerController.currentSong != null) {
                    PlayerController.toggle(this)
                } else {
                    status("Select a song or playlist first.")
                }
            }
        }
    }

    private fun openPlaylist(entry: PlaylistEntry) {
        status("Opening ${entry.title}...")
        val currentSession = session
        Thread {
            try {
                if (currentSession != null &&
                    (entry.browseId == "YTLIKED" || entry.browseId.startsWith("YTPL:"))
                ) {
                    val songs = if (entry.browseId == "YTLIKED") {
                        DataApi.likedSongs(currentSession)
                    } else {
                        DataApi.playlistSongs(
                            currentSession, entry.browseId.removePrefix("YTPL:")
                        )
                    }
                    handler.post {
                        showItems(songs.map { ListItem.SongItem(it) }, entry.title)
                    }
                    return@Thread
                }
                val params = if (entry.browseId.startsWith("VL")) "wAEB" else null
                val found = Net.browse(entry.browseId, params, currentSession)
                handler.post { showItems(found, entry.title) }
            } catch (e: Exception) {
                status("Failed to open playlist: ${e.message}")
            }
        }.apply { isDaemon = true }.start()
    }

    private fun refreshAccount() {
        accountLabel.text = session?.let {
            val name = it.accountName.ifEmpty { it.accountEmail }
            if (name.isEmpty()) "Logged in" else "Logged in as $name"
        } ?: "Not logged in"
    }

    // ------------------------------------------------------------ dialogs

    private fun styleDialog(dialog: AlertDialog) {
        dialog.window?.setBackgroundDrawable(
            android.graphics.drawable.ColorDrawable(surface)
        )
        val titleId = resources.getIdentifier("alertTitle", "id", "android")
        dialog.findViewById<TextView>(titleId)?.setTextColor(fg)
        dialog.findViewById<TextView>(android.R.id.message)?.setTextColor(fg)
    }

    private fun showLyrics() {
        val song = PlayerController.currentSong
            ?: (items.getOrNull(selectedIndex) as? ListItem.SongItem)?.song
        if (song == null) {
            status("Play or select a song first.")
            return
        }
        val textView = label("Loading lyrics...", 15f).apply {
            setPadding(dp(16), dp(16), dp(16), dp(16))
            setTextIsSelectable(true)
        }
        val scroll = ScrollView(this).apply { addView(textView) }
        AlertDialog.Builder(this)
            .setTitle(
                if (song.artist.isEmpty()) song.title else "${song.title} — ${song.artist}"
            )
            .setView(scroll)
            .setPositiveButton("Close", null)
            .show()
            .also { styleDialog(it) }
        val currentSession = session
        Thread {
            val text = try {
                when (val result = Net.lyrics(song.videoId, currentSession)) {
                    null -> "No lyrics available for this song."
                    else -> if (result.second != null) {
                        "${result.first}\n\n${result.second}"
                    } else {
                        result.first
                    }
                }
            } catch (e: Exception) {
                "Could not load lyrics.\n\n${e.message}"
            }
            handler.post { textView.text = text }
        }.apply { isDaemon = true }.start()
    }

    private fun showSettings() {
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(8), dp(16), dp(8))
        }
        fun spinner(labels: List<String>, selected: Int): Spinner =
            Spinner(this).apply {
                adapter = ArrayAdapter(
                    this@MainActivity,
                    android.R.layout.simple_spinner_dropdown_item,
                    labels
                )
                setSelection(selected)
            }
        val qualitySpinner = spinner(
            Quality.entries.map { it.label }, settings.quality.ordinal
        )
        val cacheLabels = listOf("500 MB", "1 GB", "2 GB", "5 GB")
        val cacheValues = listOf(500L, 1024L, 2048L, 5120L).map { it * 1024 * 1024 }
        val cacheSpinner = spinner(
            cacheLabels,
            cacheValues.indexOfFirst { it == settings.cacheLimitBytes }.coerceAtLeast(1)
        )
        val themeSpinner = spinner(
            ThemeChoice.entries.map { it.label }, settings.theme.ordinal
        )
        layout.addView(label("Quality"))
        layout.addView(qualitySpinner)
        layout.addView(label("Cache limit"))
        layout.addView(cacheSpinner)
        layout.addView(label("Theme"))
        layout.addView(themeSpinner)
        val cache = CacheStore(File(filesDir, "cache"))
        layout.addView(label("Cache size: ${cache.totalBytes() / (1024 * 1024)} MB", 13f, muted))
        val discordButton = button(
            if (DiscordRpc.isLoggedIn(this)) {
                "Discord Rich Presence: On (tap to disconnect)"
            } else {
                "Connect Discord Rich Presence"
            }
        ) {
            if (DiscordRpc.isLoggedIn(this)) {
                DiscordRpc.logout(this)
                status("Discord disconnected.")
            } else {
                DiscordRpc.startLogin(this)
            }
        }
        layout.addView(discordButton)
        val discordStatus = DiscordRpc.lastStatus(this)
        if (discordStatus.isNotEmpty()) {
            layout.addView(label("Discord: $discordStatus", 13f, muted))
        }

        AlertDialog.Builder(this)
            .setTitle("Settings")
            .setView(layout)
            .setNeutralButton("Clear cache") { _, _ ->
                Thread {
                    val protect = PlayerController.currentSong?.let {
                        cache.cachedFile(it.videoId, settings.quality)
                    }
                    cache.clear(protect)
                    status("Cache cleared.")
                }.apply { isDaemon = true }.start()
            }
            .setNegativeButton("Logout") { _, _ ->
                session = null
                SessionStore.clear(this)
                refreshAccount()
                status("Logged out. Cookie removed from this phone.")
            }
            .setPositiveButton("Save") { _, _ ->
                settings.quality = Quality.entries[qualitySpinner.selectedItemPosition]
                settings.cacheLimitBytes = cacheValues[cacheSpinner.selectedItemPosition]
                val newTheme = ThemeChoice.entries[themeSpinner.selectedItemPosition]
                val themeChanged = newTheme != settings.theme
                settings.theme = newTheme
                status("Settings saved.")
                if (themeChanged) recreate()
            }
            .show()
            .also { styleDialog(it) }
    }

    private fun showQrLogin() {
        val qrView = ImageView(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(260), dp(260))
            setBackgroundColor(Color.WHITE)
        }
        val statusView = label(
            "Scan with SimpMusic on another phone (same WiFi), " +
                "or open the invite in SimpMusic on this phone.",
            14f
        ).apply { setPadding(dp(16), dp(8), dp(16), dp(8)) }
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            addView(qrView)
            addView(statusView)
        }
        var server: QrLoginServer? = null
        val dialog = AlertDialog.Builder(this)
            .setTitle("QR Login")
            .setView(layout)
            .setNeutralButton("Copy invite") { _, _ ->
                server?.inviteUri?.let { uri ->
                    val clipboard =
                        getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                    clipboard.setPrimaryClip(ClipData.newPlainText("lightMusic login", uri))
                    Toast.makeText(this, "Invite copied", Toast.LENGTH_SHORT).show()
                }
            }
            .setNegativeButton("Open in SimpMusic") { _, _ ->
                server?.inviteUri?.let { uri ->
                    try {
                        startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(uri)))
                    } catch (e: Exception) {
                        Toast.makeText(
                            this, "SimpMusic not found on this phone", Toast.LENGTH_LONG
                        ).show()
                    }
                }
            }
            .setPositiveButton("Close", null)
            .create()
        dialog.setOnDismissListener { server?.stop() }
        dialog.show()

        server = QrLoginServer(
            deviceName = Build.MODEL ?: "Android",
            onStatus = { message -> handler.post { statusView.text = message } },
            onSession = { newSession ->
                handler.post {
                    session = newSession
                    SessionStore.save(this, newSession)
                    refreshAccount()
                    status("Logged in as ${newSession.accountName.ifEmpty { newSession.accountEmail }}")
                    dialog.dismiss()
                    showLibrary()
                }
            },
            onError = { message -> handler.post { statusView.text = message } },
        )
        if (server.start()) {
            qrView.setImageBitmap(qrBitmap(server.inviteUri, dp(260)))
        }
    }

    private fun qrBitmap(text: String, size: Int): Bitmap? {
        return try {
            val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
            val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.RGB_565)
            for (x in 0 until size) {
                for (y in 0 until size) {
                    bitmap.setPixel(x, y, if (matrix[x, y]) Color.BLACK else Color.WHITE)
                }
            }
            bitmap
        } catch (e: Exception) {
            null
        }
    }

    // ------------------------------------------------------------ player listener

    override fun onStateChanged() {
        handler.post {
            playButton.text = when {
                PlayerController.isLoading -> "Loading..."
                PlayerController.isPlaying -> "Pause"
                else -> "Play"
            }
            PlayerController.currentSong?.let { song ->
                setNow(song.title, song.artist, song.thumbnailUrl)
            }
            (listView.adapter as? ItemAdapter)?.notifyDataSetChanged()
        }
    }

    override fun onStatus(message: String) {
        status(message)
    }
}
