package id.acecircle.lightmusic

import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL

/**
 * Network layer, ported from the Windows build (src/net.rs +
 * src/player.rs): InnerTube search/browse/lyrics, and direct
 * stream download (VISIONOS client first, then IOS, then
 * ANDROID_VR) into the storage cache. There is no yt-dlp on
 * Android; the direct path is the only path, with the same
 * per-client download variants the Windows build retries with.
 */
object Net {
    @Volatile
    private var visitorData: String? = null

    private fun epochSecs() = System.currentTimeMillis() / 1000

    private fun postJson(
        url: String,
        body: JSONObject,
        headers: Map<String, String>,
    ): JSONObject {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.requestMethod = "POST"
        conn.connectTimeout = 15_000
        conn.readTimeout = 30_000
        conn.doOutput = true
        headers.forEach { (k, v) -> conn.setRequestProperty(k, v) }
        conn.outputStream.use { it.write(body.toString().toByteArray(Charsets.UTF_8)) }
        val status = conn.responseCode
        val stream = if (status in 200..299) conn.inputStream else conn.errorStream
        val text = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
        if (status !in 200..299) {
            val message = try {
                JSONObject(text).optJSONObject("error")?.optString("message")
                    ?.take(120).orEmpty()
            } catch (e: Exception) {
                ""
            }
            throw Exception(
                if (message.isEmpty()) "HTTP $status" else "HTTP $status ($message)"
            )
        }
        return JSONObject(text)
    }

    private fun postInnerTube(
        endpoint: String,
        body: JSONObject,
        session: Session?,
    ): JSONObject {
        // TV-client OAuth tokens are rejected by WEB_REMIX
        // (HTTP 400); only cookie sessions authenticate here.
        // OAuth account data goes through DataApi instead.
        val authSession = session?.takeIf { it.cookie.isNotEmpty() }
        val v = postJson(
            InnerTube.endpointUrl(endpoint),
            body,
            InnerTube.headers(authSession, epochSecs())
        )
        InnerTube.extractVisitorData(v)?.let { visitorData = it }
        return v
    }

    fun search(query: String, session: Session?): List<Song> {
        val v = postInnerTube("search", InnerTube.searchBody(query, visitorData), session)
        return InnerTube.parseSongs(v)
    }

    /** Browse a page and follow continuations (bounded), exact order. */
    fun browse(browseId: String, params: String?, session: Session?): List<ListItem> {
        val items = mutableListOf<ListItem>()
        var continuation: String? = null
        val isPlaylist = browseId.startsWith("VL")
        for (page in 0 until 6) {
            val body = InnerTube.browseBody(browseId, params, continuation, visitorData)
            val v = postInnerTube("browse", body, session)
            val pageItems =
                if (isPlaylist) InnerTube.parsePlaylistItems(v) else InnerTube.parseItems(v)
            for (item in pageItems) if (item !in items) items.add(item)
            val next =
                if (isPlaylist) InnerTube.findPlaylistContinuation(v)
                else InnerTube.findContinuation(v)
            if (next == null || next == continuation) break
            continuation = next
            if (items.size >= 1000) break
        }
        return items
    }

    /** Plain lyrics via the watch page's Lyrics tab; null if none. */
    fun lyrics(videoId: String, session: Session?): Pair<String, String?>? {
        val v = postInnerTube("next", InnerTube.nextBody(videoId, visitorData), session)
        val browseId = InnerTube.findLyricsBrowseId(v) ?: return null
        val page = postInnerTube(
            "browse",
            InnerTube.browseBody(browseId, null, null, visitorData),
            session
        )
        return InnerTube.parseLyrics(page)
    }

    fun fetchBytes(url: String, maxBytes: Int = 2 * 1024 * 1024): ByteArray? {
        return try {
            val conn = URL(url).openConnection() as HttpURLConnection
            conn.connectTimeout = 10_000
            conn.readTimeout = 15_000
            conn.setRequestProperty("User-Agent", InnerTube.USER_AGENT)
            if (conn.responseCode !in 200..299) return null
            conn.inputStream.use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buf = ByteArray(16 * 1024)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    if (out.size() > maxBytes) return null
                }
                out.toByteArray()
            }
        } catch (e: Exception) {
            null
        }
    }

    // ------------------------------------------------- direct stream

    private data class PlayerClient(
        val name: String,
        val clientId: String,
        val version: String,
        val apiKey: String,
        val userAgent: String,
        val extraContext: Map<String, Any>,
    )

    // Same clients/order as the Windows build (yt-dlp research):
    // VISIONOS plain m4a URLs need no PO token; IOS / ANDROID_VR
    // can answer 403 per IP, so they are fallbacks.
    private val clients = listOf(
        PlayerClient(
            "VISIONOS", "101", "1.02", "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
            mapOf(
                "deviceMake" to "Apple", "deviceModel" to "RealityDevice17,1",
                "osName" to "visionOS", "osVersion" to "26.5.23O471"
            )
        ),
        PlayerClient(
            "IOS", "5", "21.26.4", "AIzaSyB-63vPrdThhKuerbB2N_l7Kwwcxj6yUAc",
            "com.google.ios.youtube/21.26.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
            mapOf(
                "deviceMake" to "Apple", "deviceModel" to "iPhone16,2",
                "osName" to "iPhone", "osVersion" to "18.3.2.22D82"
            )
        ),
        PlayerClient(
            "ANDROID_VR", "28", "1.65.10", "AIzaSyA8eiZmM1FaDVjRy-df2KTyQ_vz_yYM39w",
            "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
            mapOf(
                "deviceMake" to "Oculus", "deviceModel" to "Quest 3",
                "androidSdkVersion" to 32, "osName" to "Android", "osVersion" to "12L"
            )
        ),
    )

    private fun playerBody(client: PlayerClient, videoId: String): JSONObject {
        val c = JSONObject()
            .put("clientName", client.name)
            .put("clientVersion", client.version)
            .put("userAgent", client.userAgent)
            .put("hl", "en")
            .put("timeZone", "UTC")
            .put("utcOffsetMinutes", 0)
        client.extraContext.forEach { (k, v) -> c.put(k, v) }
        return JSONObject()
            .put("context", JSONObject().put("client", c))
            .put("videoId", videoId)
            .put(
                "playbackContext",
                JSONObject().put(
                    "contentPlaybackContext",
                    JSONObject().put("html5Preference", "HTML5_PREF_WANTS")
                )
            )
            .put("contentCheckOk", true)
            .put("racyCheckOk", true)
    }

    // visitorData for the direct player path ONLY, fetched fresh
    // from the homepage like yt-dlp, cached 30 minutes. Reusing
    // the WEB_REMIX vd here got googlevideo 403s on Windows;
    // a download 403 forces one fresh-vd retry (see below).
    private var playerVd: String? = null
    private var playerVdAt: Long = 0

    private fun playerVisitorData(forceFresh: Boolean): String? {
        val now = System.currentTimeMillis()
        if (!forceFresh && playerVd != null && now - playerVdAt < 30 * 60 * 1000) {
            return playerVd
        }
        val fresh = fetchVisitorDataFromHomepage() ?: return playerVd
        playerVd = fresh
        playerVdAt = now
        return fresh
    }

    private fun fetchVisitorDataFromHomepage(): String? {
        val bytes = fetchBytes("https://www.youtube.com/", 4 * 1024 * 1024) ?: return null
        val html = String(bytes, Charsets.UTF_8)
        val marker = "\"visitorData\":\""
        val start = html.indexOf(marker)
        if (start < 0) return null
        val rest = html.substring(start + marker.length)
        val end = rest.indexOf('"')
        if (end <= 0) return null
        return rest.substring(0, end)
    }

    /** Pick the m4a/AAC stream URL for [quality]; plain URLs only. */
    private fun pickStreamUrl(response: JSONObject, quality: Quality): String {
        val status = response.optJSONObject("playabilityStatus")?.optString("status") ?: ""
        if (status != "OK") {
            val reason = response.optJSONObject("playabilityStatus")
                ?.optString("reason") ?: ""
            throw Exception("player status $status $reason".trim())
        }
        val formats = response.optJSONObject("streamingData")
            ?.optJSONArray("adaptiveFormats")
            ?: throw Exception("player response has no adaptiveFormats")
        val candidates = mutableListOf<Pair<Int, String>>()
        for (i in 0 until formats.length()) {
            val f = formats.optJSONObject(i) ?: continue
            if (!f.optString("mimeType").startsWith("audio/mp4")) continue
            if (f.optInt("audioChannels", 2) > 2) continue
            val url = f.optString("url")
            if (!url.startsWith("http")) continue
            candidates.add(f.optInt("bitrate", 0) to url)
        }
        if (candidates.isEmpty()) throw Exception("player response has no plain m4a URL")
        candidates.sortBy { it.first }
        val cap = quality.capBps
        return if (cap == null) {
            candidates.last().second
        } else {
            (candidates.lastOrNull { it.first <= cap } ?: candidates.first()).second
        }
    }

    private fun resolveStream(
        client: PlayerClient,
        videoId: String,
        quality: Quality,
        vd: String?,
    ): String {
        val headers = mutableMapOf(
            "Content-Type" to "application/json",
            "User-Agent" to client.userAgent,
            "X-YouTube-Client-Name" to client.clientId,
            "X-YouTube-Client-Version" to client.version,
            "Origin" to "https://www.youtube.com",
        )
        vd?.let { headers["X-Goog-Visitor-Id"] = it }
        val url =
            "https://www.youtube.com/youtubei/v1/player?prettyPrint=false&key=${client.apiKey}"
        val response = postJson(url, playerBody(client, videoId), headers)
        return pickStreamUrl(response, quality)
    }

    private const val CHUNK = 1024 * 1024

    /**
     * Download [url] to [part] trying, in order: client UA + Range
     * header chunks, client UA + range query parameter chunks, then
     * one plain full GET. Returns bytes written.
     */
    private fun downloadWithVariants(
        url: String,
        userAgent: String,
        part: File,
        stillWanted: () -> Boolean,
    ): Long {
        var lastError: Exception? = null
        for (variant in 0..2) {
            try {
                return downloadVariant(url, userAgent, part, variant, stillWanted)
            } catch (e: Exception) {
                if (!stillWanted()) throw e
                lastError = e
                part.delete()
            }
        }
        throw lastError ?: Exception("download failed")
    }

    private fun downloadVariant(
        url: String,
        userAgent: String,
        part: File,
        variant: Int,
        stillWanted: () -> Boolean,
    ): Long {
        var written = 0L
        FileOutputStream(part).use { out ->
            if (variant == 2) {
                // Plain full GET, no Range at all.
                val conn = URL(url).openConnection() as HttpURLConnection
                conn.connectTimeout = 15_000
                conn.readTimeout = 30_000
                conn.setRequestProperty("User-Agent", userAgent)
                if (conn.responseCode !in 200..299) {
                    throw Exception("download HTTP ${conn.responseCode}")
                }
                conn.inputStream.use { input ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        if (!stillWanted()) throw Exception("cancelled")
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        written += n
                    }
                }
                return written
            }
            var start = 0L
            while (true) {
                if (!stillWanted()) throw Exception("cancelled")
                val end = start + CHUNK - 1
                val chunkUrl = if (variant == 1) {
                    val sep = if (url.contains('?')) "&" else "?"
                    "$url${sep}range=$start-$end"
                } else {
                    url
                }
                val conn = URL(chunkUrl).openConnection() as HttpURLConnection
                conn.connectTimeout = 15_000
                conn.readTimeout = 30_000
                conn.setRequestProperty("User-Agent", userAgent)
                if (variant == 0) conn.setRequestProperty("Range", "bytes=$start-$end")
                val status = conn.responseCode
                if (status == 416) break // range past EOF: done
                if (status !in 200..299) throw Exception("download HTTP $status")
                var chunkBytes = 0L
                conn.inputStream.use { input ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        chunkBytes += n
                    }
                }
                written += chunkBytes
                if (chunkBytes < CHUNK) break
                start += chunkBytes
            }
        }
        if (written == 0L) throw Exception("download produced no bytes")
        return written
    }

    /**
     * Download a song into the cache (direct path, client by
     * client). Returns the cached file. Throws with the last
     * error if every client fails.
     */
    fun downloadToCache(
        cache: CacheStore,
        videoId: String,
        quality: Quality,
        stillWanted: () -> Boolean = { true },
    ): File {
        cache.cachedFile(videoId, quality)?.let {
            cache.touch(it)
            return it
        }
        var lastError: Exception? = null
        for (round in 0..1) {
            val vd = playerVisitorData(forceFresh = round == 1)
            val roundClients = if (round == 0) clients else clients
            for ((index, client) in roundClients.withIndex()) {
                try {
                    val url = resolveStream(client, videoId, quality, vd)
                    val part = cache.partFileFor(videoId, quality)
                    downloadWithVariants(url, client.userAgent, part, stillWanted)
                    val target = cache.fileFor(videoId, quality)
                    if (target.exists()) target.delete()
                    if (!part.renameTo(target)) {
                        part.copyTo(target, overwrite = true)
                        part.delete()
                    }
                    cache.touch(target)
                    return target
                } catch (e: Exception) {
                    if (!stillWanted()) throw e
                    lastError = e
                    // VISIONOS 403 in round 0: retry once with a
                    // brand-new visitorData before other clients.
                    if (round == 0 && index == 0 &&
                        (e.message?.contains("403") == true)
                    ) {
                        break
                    }
                }
            }
            if (round == 0 && lastError?.message?.contains("403") != true) break
        }
        throw lastError ?: Exception("could not resolve stream")
    }
}
