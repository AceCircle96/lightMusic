package id.acecircle.lightmusic

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedReader
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.io.InputStreamReader
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyStore
import javax.net.ssl.SSLSocketFactory

/**
 * Discord Rich Presence for Android, the way SimpMusic's Full
 * build does it: OAuth2 authorization code + PKCE login on
 * Discord's own page (scope openid + sdk.social_layer_presence),
 * then a gateway WebSocket identified with the Bearer token and
 * presence updates (op 3). No user token is ever read.
 *
 * The WebSocket client is hand-rolled (RFC 6455 over TLS) so the
 * APK needs no extra library. Tokens are stored encrypted with
 * an Android Keystore key, like the YouTube session.
 *
 * NOTE: the redirect URI below must be registered on the Discord
 * application (Developer Portal -> OAuth2 -> Redirects) or the
 * login page will refuse it.
 */
object DiscordRpc {
    // Same Discord application as the Windows build ("lightMusic").
    private const val CLIENT_ID = "1585466568412893286"
    private const val REDIRECT_URI = "lightmusic://discord-auth"
    private const val SCOPES = "openid sdk.social_layer_presence"
    private const val GATEWAY_HOST = "gateway.discord.gg"
    private const val USER_AGENT = "Discord-Android/314013;RNA"

    @Volatile
    private var appContext: Context? = null

    fun init(context: Context) {
        appContext = context.applicationContext
    }

    fun isLoggedIn(context: Context): Boolean = loadTokens(context) != null

    fun lastStatus(context: Context): String =
        context.getSharedPreferences("discord", Context.MODE_PRIVATE)
            .getString("last_status", "") ?: ""

    private fun noteStatus(context: Context, message: String) {
        context.getSharedPreferences("discord", Context.MODE_PRIVATE).edit()
            .putString("last_status", message).apply()
    }

    // ------------------------------------------------------------ OAuth

    fun startLogin(context: Context) {
        init(context)
        val verifier = randomToken()
        val state = randomToken()
        context.getSharedPreferences("discord", Context.MODE_PRIVATE).edit()
            .putString("verifier", verifier)
            .putString("state", state)
            .apply()
        val challenge = Base64.encodeToString(
            MessageDigest.getInstance("SHA-256")
                .digest(verifier.toByteArray(Charsets.US_ASCII)),
            Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING
        )
        val url = "https://discord.com/oauth2/authorize" +
            "?client_id=$CLIENT_ID" +
            "&response_type=code" +
            "&redirect_uri=${URLEncoder.encode(REDIRECT_URI, "UTF-8")}" +
            "&scope=${URLEncoder.encode(SCOPES, "UTF-8")}" +
            "&state=$state" +
            "&code_challenge=$challenge" +
            "&code_challenge_method=S256"
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    }

    /** Returns true if [uri] was our Discord redirect. */
    fun handleRedirect(context: Context, uri: Uri?, onResult: (Boolean, String) -> Unit): Boolean {
        if (uri == null || uri.scheme != "lightmusic" || uri.host != "discord-auth") {
            return false
        }
        init(context)
        val prefs = context.getSharedPreferences("discord", Context.MODE_PRIVATE)
        val error = uri.getQueryParameter("error")
        val errorDesc = uri.getQueryParameter("error_description")
        if (error != null) {
            noteStatus(context, "Discord refused: $error ${errorDesc ?: ""}".trim())
            onResult(false, "Discord refused login: $error")
            return true
        }
        val code = uri.getQueryParameter("code")
        val state = uri.getQueryParameter("state")
        val verifier = prefs.getString("verifier", null)
        if (code == null || verifier == null || state != prefs.getString("state", null)) {
            val why = when {
                code == null -> "no code in redirect"
                verifier == null -> "login was not started from this app"
                else -> "state mismatch"
            }
            noteStatus(context, "Redirect received but $why.")
            onResult(false, "Discord login cancelled or invalid ($why).")
            return true
        }
        noteStatus(context, "Redirect received, exchanging code...")
        Thread {
            try {
                val tokens = requestTokens(
                    mapOf(
                        "grant_type" to "authorization_code",
                        "code" to code,
                        "redirect_uri" to REDIRECT_URI,
                        "code_verifier" to verifier,
                    )
                )
                saveTokens(context, tokens)
                noteStatus(context, "Connected.")
                onResult(true, "Discord connected. Rich Presence is on.")
                onPlaybackChanged()
            } catch (e: Exception) {
                noteStatus(context, "Token exchange failed: ${e.message}")
                onResult(false, "Discord login failed: ${e.message}")
            }
        }.apply { isDaemon = true }.start()
        return true
    }

    fun logout(context: Context) {
        clearTokens(context)
        disconnect()
    }

    private data class Tokens(
        val access: String,
        val refresh: String,
        val expiresAtMs: Long,
    )

    private fun requestTokens(form: Map<String, String>): Tokens {
        val body = (form + ("client_id" to CLIENT_ID)).entries.joinToString("&") {
            "${URLEncoder.encode(it.key, "UTF-8")}=${URLEncoder.encode(it.value, "UTF-8")}"
        }
        val conn = URL("https://discord.com/api/v10/oauth2/token")
            .openConnection() as HttpURLConnection
        conn.requestMethod = "POST"
        conn.connectTimeout = 15_000
        conn.readTimeout = 15_000
        conn.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
        conn.setRequestProperty("User-Agent", USER_AGENT)
        conn.doOutput = true
        conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
        val text = (if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream)
            ?.bufferedReader()?.readText() ?: ""
        if (conn.responseCode !in 200..299) {
            throw Exception("HTTP ${conn.responseCode}")
        }
        val json = JSONObject(text)
        return Tokens(
            access = json.getString("access_token"),
            refresh = json.optString("refresh_token"),
            expiresAtMs = System.currentTimeMillis() +
                json.optLong("expires_in", 3600) * 1000,
        )
    }

    @Synchronized
    private fun accessToken(forceRefresh: Boolean): String? {
        val context = appContext ?: return null
        var tokens = loadTokens(context) ?: return null
        if (forceRefresh || System.currentTimeMillis() > tokens.expiresAtMs - 60_000) {
            if (tokens.refresh.isEmpty()) return null
            tokens = try {
                requestTokens(
                    mapOf(
                        "grant_type" to "refresh_token",
                        "refresh_token" to tokens.refresh,
                    )
                )
            } catch (e: Exception) {
                return null
            }
            saveTokens(context, tokens)
        }
        return tokens.access
    }

    private fun randomToken(): String {
        val bytes = ByteArray(32)
        SecureRandom().nextBytes(bytes)
        return Base64.encodeToString(
            bytes, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING
        )
    }

    // ------------------------------------------------------ token store

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getEntry("lightmusic-discord", null) as? KeyStore.SecretKeyEntry)
            ?.let { return it.secretKey }
        val generator = KeyGenerator.getInstance(
            KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore"
        )
        generator.init(
            KeyGenParameterSpec.Builder(
                "lightmusic-discord",
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return generator.generateKey()
    }

    private fun saveTokens(context: Context, tokens: Tokens) {
        val json = JSONObject()
            .put("access", tokens.access)
            .put("refresh", tokens.refresh)
            .put("expiresAt", tokens.expiresAtMs)
            .toString()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val sealed = cipher.iv + cipher.doFinal(json.toByteArray(Charsets.UTF_8))
        context.getSharedPreferences("discord", Context.MODE_PRIVATE).edit()
            .putString("sealed", Base64.encodeToString(sealed, Base64.NO_WRAP))
            .apply()
    }

    private fun loadTokens(context: Context): Tokens? {
        val stored = context.getSharedPreferences("discord", Context.MODE_PRIVATE)
            .getString("sealed", null) ?: return null
        return try {
            val sealed = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(
                Cipher.DECRYPT_MODE, key(),
                GCMParameterSpec(128, sealed.copyOfRange(0, 12))
            )
            val json = JSONObject(
                String(
                    cipher.doFinal(sealed.copyOfRange(12, sealed.size)),
                    Charsets.UTF_8
                )
            )
            Tokens(
                json.optString("access"),
                json.optString("refresh"),
                json.optLong("expiresAt", 0),
            ).takeIf { it.access.isNotEmpty() }
        } catch (e: Exception) {
            null
        }
    }

    private fun clearTokens(context: Context) {
        context.getSharedPreferences("discord", Context.MODE_PRIVATE).edit()
            .remove("sealed").apply()
    }

    // ---------------------------------------------------------- presence

    @Volatile
    private var gateway: Gateway? = null

    @Volatile
    private var pendingPresence: JSONObject? = null

    /** Call whenever playback state changes. Safe from any thread. */
    fun onPlaybackChanged() {
        val context = appContext ?: return
        if (!isLoggedIn(context)) return
        // Presence building may hit the network (external asset),
        // so never do it on the caller's thread.
        Thread { updatePresence() }.apply { isDaemon = true }.start()
    }

    private fun updatePresence() {
        val song = PlayerController.currentSong
        pendingPresence = if (song == null || PlayerController.isLoading) {
            null
        } else {
            buildPresence(song)
        }
        val gw = gateway
        if (gw == null) {
            val fresh = Gateway()
            gateway = fresh
            fresh.start()
        } else {
            gw.sendPresence()
        }
    }

    fun disconnect() {
        gateway?.close()
        gateway = null
        pendingPresence = null
    }

    private fun buildPresence(song: Song): JSONObject {
        val now = System.currentTimeMillis()
        val activity = JSONObject()
            .put("name", "lightMusic")
            .put("type", 2) // Listening
            .put("application_id", CLIENT_ID)
            .put("details", song.title.take(128))
        val state = if (PlayerController.isPlaying) {
            song.artist
        } else if (song.artist.isEmpty()) {
            "Paused"
        } else {
            "${song.artist} (paused)"
        }
        if (state.isNotEmpty()) activity.put("state", state.take(128))
        if (PlayerController.isPlaying) {
            val position = PlayerController.positionMs().toLong()
            val duration = PlayerController.durationMs().toLong()
            val timestamps = JSONObject().put("start", now - position)
            if (duration > position) {
                timestamps.put("end", now + (duration - position))
            }
            activity.put("timestamps", timestamps)
        }
        song.thumbnailUrl?.takeIf { it.startsWith("https://") }?.let { url ->
            externalAsset(url)?.let { asset ->
                activity.put(
                    "assets",
                    JSONObject()
                        .put("large_image", asset)
                        .put("large_text", song.title.take(128))
                )
            }
        }
        activity.put("buttons", JSONArray().put("Listen on YouTube Music"))
        activity.put(
            "metadata",
            JSONObject().put(
                "button_urls",
                JSONArray().put("https://music.youtube.com/watch?v=${song.videoId}")
            )
        )
        return JSONObject()
            .put("activities", JSONArray().put(activity))
            .put("afk", true)
            .put("since", now)
            .put("status", "online")
    }

    private val assetCache = mutableMapOf<String, String>()

    /** Discord shows external images only as mp: proxy paths. */
    private fun externalAsset(url: String): String? {
        synchronized(assetCache) { assetCache[url]?.let { return it } }
        val token = accessToken(false) ?: return null
        return try {
            val conn = URL(
                "https://discord.com/api/v9/applications/$CLIENT_ID/external-assets"
            ).openConnection() as HttpURLConnection
            conn.requestMethod = "POST"
            conn.connectTimeout = 10_000
            conn.readTimeout = 10_000
            conn.setRequestProperty("Authorization", "Bearer $token")
            conn.setRequestProperty("Content-Type", "application/json")
            conn.setRequestProperty("User-Agent", USER_AGENT)
            conn.doOutput = true
            conn.outputStream.use {
                it.write(
                    JSONObject().put("urls", JSONArray().put(url))
                        .toString().toByteArray(Charsets.UTF_8)
                )
            }
            if (conn.responseCode !in 200..299) return null
            val array = JSONArray(conn.inputStream.bufferedReader().readText())
            val path = array.optJSONObject(0)
                ?.optString("external_asset_path")?.takeIf { it.isNotEmpty() }
                ?: return null
            val asset = "mp:$path"
            synchronized(assetCache) { assetCache[url] = asset }
            asset
        } catch (e: Exception) {
            null
        }
    }

    // ----------------------------------------------------------- gateway

    /**
     * Minimal Discord gateway client: hello -> identify (Bearer)
     * -> heartbeat + presence updates, with reconnect backoff.
     * One 4004 (auth failed) gets a token refresh retry; fatal
     * setup codes stop reconnecting.
     */
    private class Gateway {
        @Volatile
        private var closed = false
        @Volatile
        private var ready = false
        @Volatile
        private var out: OutputStream? = null
        private var sequence: Int? = null
        private val sendLock = Any()

        fun start() {
            Thread { runLoop() }.apply { isDaemon = true }.start()
        }

        fun close() {
            closed = true
            try {
                out?.close()
            } catch (e: Exception) {
                // ignore
            }
        }

        fun sendPresence() {
            if (!ready) return
            val presence = pendingPresence ?: JSONObject()
                .put("activities", JSONArray())
                .put("afk", true)
                .put("since", System.currentTimeMillis())
                .put("status", "online")
            send(JSONObject().put("op", 3).put("d", presence).toString())
        }

        private fun runLoop() {
            var backoffMs = 2_000L
            var refreshedAfterAuthFail = false
            while (!closed) {
                val closeCode = try {
                    connectOnce()
                } catch (e: Exception) {
                    -1
                }
                ready = false
                out = null
                if (closed) return
                appContext?.let {
                    noteStatus(it, "Gateway closed ($closeCode), reconnecting...")
                }
                if (closeCode in setOf(4010, 4011, 4012, 4013, 4014)) return
                if (closeCode == 4004) {
                    if (refreshedAfterAuthFail) return
                    refreshedAfterAuthFail = true
                    if (accessToken(true) == null) return
                }
                try {
                    Thread.sleep(backoffMs)
                } catch (e: InterruptedException) {
                    return
                }
                backoffMs = (backoffMs * 2).coerceAtMost(60_000)
            }
        }

        /** Returns the gateway close code, or -1 on transport error. */
        private fun connectOnce(): Int {
            val token = accessToken(false) ?: return 4004
            val socket = SSLSocketFactory.getDefault()
                .createSocket(GATEWAY_HOST, 443)
            socket.soTimeout = 90_000
            val input = socket.getInputStream()
            val output = socket.getOutputStream()
            out = output
            // WebSocket upgrade handshake.
            val wsKey = Base64.encodeToString(
                ByteArray(16).also { SecureRandom().nextBytes(it) },
                Base64.NO_WRAP
            )
            val request = "GET /?v=10&encoding=json HTTP/1.1\r\n" +
                "Host: $GATEWAY_HOST\r\n" +
                "Upgrade: websocket\r\n" +
                "Connection: Upgrade\r\n" +
                "Sec-WebSocket-Key: $wsKey\r\n" +
                "Sec-WebSocket-Version: 13\r\n" +
                "User-Agent: $USER_AGENT\r\n\r\n"
            output.write(request.toByteArray(Charsets.US_ASCII))
            output.flush()
            val reader = BufferedReader(InputStreamReader(input, Charsets.US_ASCII))
            val statusLine = reader.readLine() ?: return -1
            if (!statusLine.contains("101")) return -1
            while (true) {
                val line = reader.readLine() ?: return -1
                if (line.isEmpty()) break
            }
            // NOTE: BufferedReader may have buffered frame bytes.
            // Discord sends nothing before the upgrade completes,
            // and headers end at the blank line, so this is safe
            // in practice; frames are read from the raw stream.
            var heartbeatThread: Thread? = null
            try {
                while (!closed) {
                    val frame = readFrame(input) ?: return -1
                    when (frame.opcode) {
                        0x8 -> { // close
                            val code = if (frame.payload.size >= 2) {
                                ((frame.payload[0].toInt() and 0xFF) shl 8) or
                                    (frame.payload[1].toInt() and 0xFF)
                            } else {
                                -1
                            }
                            return code
                        }
                        0x9 -> sendFrame(0xA, frame.payload) // ping -> pong
                        0x1 -> handleText(
                            String(frame.payload, Charsets.UTF_8), token
                        ) { interval ->
                            heartbeatThread?.interrupt()
                            heartbeatThread = Thread {
                                try {
                                    Thread.sleep(
                                        (interval * Math.random()).toLong()
                                    )
                                    while (!closed) {
                                        sendHeartbeat()
                                        Thread.sleep(interval)
                                    }
                                } catch (e: InterruptedException) {
                                    // replaced or closing
                                }
                            }.apply { isDaemon = true }
                            heartbeatThread?.start()
                        }
                    }
                }
                return -1
            } finally {
                heartbeatThread?.interrupt()
                try {
                    socket.close()
                } catch (e: Exception) {
                    // ignore
                }
            }
        }

        private fun handleText(
            text: String,
            token: String,
            onHello: (Long) -> Unit,
        ) {
            val payload = try {
                JSONObject(text)
            } catch (e: Exception) {
                return
            }
            if (!payload.isNull("s")) sequence = payload.optInt("s")
            when (payload.optInt("op")) {
                10 -> { // hello
                    val interval = payload.optJSONObject("d")
                        ?.optLong("heartbeat_interval", 41_250) ?: 41_250
                    onHello(interval)
                    val identify = JSONObject()
                        .put("token", "Bearer $token")
                        .put("intents", 0)
                        .put(
                            "properties",
                            JSONObject()
                                .put("os", "android")
                                .put("browser", "Discord Android")
                                .put("device", CLIENT_ID)
                        )
                        .put("compress", false)
                    send(JSONObject().put("op", 2).put("d", identify).toString())
                }
                0 -> { // dispatch
                    if (payload.optString("t") == "READY" ||
                        payload.optString("t") == "RESUMED"
                    ) {
                        ready = true
                        appContext?.let { noteStatus(it, "Connected, presence sent.") }
                        sendPresence()
                    }
                }
                1 -> sendHeartbeat()
                7, 9 -> close() // reconnect / invalid session: loop restarts
            }
        }

        private fun sendHeartbeat() {
            val d = sequence?.toString() ?: "null"
            send("{\"op\":1,\"d\":$d}")
        }

        private fun send(text: String) {
            sendFrame(0x1, text.toByteArray(Charsets.UTF_8))
        }

        /** Client frames must be masked (RFC 6455). */
        private fun sendFrame(opcode: Int, payload: ByteArray) {
            val output = out ?: return
            synchronized(sendLock) {
                try {
                    val mask = ByteArray(4).also { SecureRandom().nextBytes(it) }
                    val header = ByteArrayOutputStream()
                    header.write(0x80 or opcode)
                    when {
                        payload.size < 126 ->
                            header.write(0x80 or payload.size)
                        payload.size <= 0xFFFF -> {
                            header.write(0x80 or 126)
                            header.write(payload.size shr 8)
                            header.write(payload.size and 0xFF)
                        }
                        else -> {
                            header.write(0x80 or 127)
                            for (shift in 56 downTo 0 step 8) {
                                header.write(
                                    ((payload.size.toLong() shr shift) and 0xFF).toInt()
                                )
                            }
                        }
                    }
                    header.write(mask)
                    val masked = ByteArray(payload.size) { i ->
                        (payload[i].toInt() xor mask[i % 4].toInt()).toByte()
                    }
                    output.write(header.toByteArray())
                    output.write(masked)
                    output.flush()
                } catch (e: Exception) {
                    // reconnect loop will notice on read
                }
            }
        }

        private class Frame(val opcode: Int, val payload: ByteArray)

        private fun readFrame(input: InputStream): Frame? {
            var opcode = -1
            val assembled = ByteArrayOutputStream()
            while (true) {
                val b0 = input.read()
                if (b0 < 0) return null
                val b1 = input.read()
                if (b1 < 0) return null
                val fin = b0 and 0x80 != 0
                val op = b0 and 0x0F
                val masked = b1 and 0x80 != 0
                var length = (b1 and 0x7F).toLong()
                if (length == 126L) {
                    length = ((readByte(input) shl 8) or readByte(input)).toLong()
                } else if (length == 127L) {
                    length = 0
                    repeat(8) { length = (length shl 8) or readByte(input).toLong() }
                }
                val mask = if (masked) ByteArray(4) { readByte(input).toByte() } else null
                val payload = ByteArray(length.toInt())
                var read = 0
                while (read < payload.size) {
                    val n = input.read(payload, read, payload.size - read)
                    if (n < 0) return null
                    read += n
                }
                if (mask != null) {
                    for (i in payload.indices) {
                        payload[i] =
                            (payload[i].toInt() xor mask[i % 4].toInt()).toByte()
                    }
                }
                if (op == 0x9 || op == 0xA || op == 0x8) {
                    return Frame(op, payload)
                }
                if (opcode == -1) opcode = op
                assembled.write(payload)
                if (fin) return Frame(opcode, assembled.toByteArray())
            }
        }

        private fun readByte(input: InputStream): Int {
            val b = input.read()
            if (b < 0) throw Exception("eof")
            return b
        }
    }
}
