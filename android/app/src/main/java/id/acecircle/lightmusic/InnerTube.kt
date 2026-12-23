package id.acecircle.lightmusic

import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

/**
 * InnerTube WEB_REMIX pieces, ported from the Windows build
 * (src/innertube.rs), which mirrors SimpMusic's scraper: same
 * client identity, headers, SAPISIDHASH auth, search filter,
 * browse ids and parsers (generic JSON walk, exact server order).
 */
object InnerTube {
    const val CLIENT_VERSION = "1.20260304.03.00"
    const val USER_AGENT =
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"
    const val ORIGIN = "https://music.youtube.com"
    private const val BASE = "https://music.youtube.com/youtubei/v1"

    /** Public WEB_REMIX InnerTube key, same one SimpMusic ships. */
    const val API_KEY = "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30"

    /** SearchFilter.FILTER_SONG from SimpMusic. */
    private const val FILTER_SONG = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D"

    fun endpointUrl(endpoint: String) = "$BASE/$endpoint?prettyPrint=false&key=$API_KEY"

    private fun context(visitorData: String?): JSONObject {
        val client = JSONObject()
            .put("clientName", "WEB_REMIX")
            .put("clientVersion", CLIENT_VERSION)
            .put("userAgent", USER_AGENT)
            .put("gl", "ID")
            .put("hl", "id")
        if (!visitorData.isNullOrEmpty()) client.put("visitorData", visitorData)
        return JSONObject().put("client", client)
    }

    fun searchBody(query: String, visitorData: String?): JSONObject =
        JSONObject()
            .put("context", context(visitorData))
            .put("query", query)
            .put("params", FILTER_SONG)

    fun browseBody(
        browseId: String,
        params: String?,
        continuation: String?,
        visitorData: String?,
    ): JSONObject {
        val body = JSONObject()
            .put("context", context(visitorData))
            .put("browseId", browseId)
        if (params != null) body.put("params", params)
        if (continuation != null) body.put("continuation", continuation)
        return body
    }

    fun nextBody(videoId: String, visitorData: String?): JSONObject =
        JSONObject()
            .put("context", context(visitorData))
            .put("videoId", videoId)

    fun extractVisitorData(root: JSONObject): String? =
        root.optJSONObject("responseContext")?.optString("visitorData")?.ifEmpty { null }

    private fun cookieValue(cookie: String, name: String): String? =
        cookie.split(';').firstNotNullOfOrNull { part ->
            val kv = part.trim().split('=', limit = 2)
            if (kv.size == 2 && kv[0] == name) kv[1] else null
        }

    fun sapisidHash(cookie: String, epochSecs: Long): String? {
        val sapisid = cookieValue(cookie, "SAPISID")
            ?: cookieValue(cookie, "__Secure-3PAPISID") ?: return null
        val digest = MessageDigest.getInstance("SHA-1")
            .digest("$epochSecs $sapisid $ORIGIN".toByteArray(Charsets.UTF_8))
        val hex = digest.joinToString("") { "%02x".format(it) }
        return "SAPISIDHASH ${epochSecs}_$hex"
    }

    fun headers(session: Session?, epochSecs: Long): Map<String, String> {
        val out = linkedMapOf(
            "Content-Type" to "application/json",
            "X-Goog-Api-Format-Version" to "1",
            "X-YouTube-Client-Name" to "1",
            "X-YouTube-Client-Version" to CLIENT_VERSION,
            "x-origin" to ORIGIN,
            "Referer" to "$ORIGIN/",
            "User-Agent" to USER_AGENT,
        )
        if (session != null) {
            out["X-Goog-Authuser"] = session.authUser.toString()
            if (!session.pageId.isNullOrEmpty()) out["X-Goog-Pageid"] = session.pageId
            if (session.accessToken.isNotEmpty()) {
                out["Authorization"] = "Bearer ${session.accessToken}"
            } else {
                out["Cookie"] = session.cookie
                sapisidHash(session.cookie, epochSecs)?.let { out["Authorization"] = it }
            }
        }
        return out
    }

    // ------------------------------------------------------------ parsing

    private fun runsText(v: JSONObject?): String {
        if (v == null) return ""
        val runs = v.optJSONArray("runs")
        if (runs != null) {
            val sb = StringBuilder()
            for (i in 0 until runs.length()) {
                sb.append(runs.optJSONObject(i)?.optString("text") ?: "")
            }
            return sb.toString()
        }
        return v.optString("simpleText")
    }

    private fun JSONObject?.ptr(vararg keys: String): JSONObject? {
        var cur: JSONObject? = this
        for (k in keys) cur = cur?.optJSONObject(k)
        return cur
    }

    private fun pickThumbnail(v: JSONObject): String? {
        val arrays = listOf(
            v.ptr("thumbnail", "musicThumbnailRenderer", "thumbnail")?.optJSONArray("thumbnails"),
            v.ptr("thumbnailRenderer", "musicThumbnailRenderer", "thumbnail")
                ?.optJSONArray("thumbnails"),
            v.optJSONObject("thumbnail")?.optJSONArray("thumbnails"),
        )
        for (arr in arrays) {
            if (arr == null || arr.length() == 0) continue
            val cands = mutableListOf<Pair<Int, String>>()
            for (i in 0 until arr.length()) {
                val t = arr.optJSONObject(i) ?: continue
                val url = t.optString("url").ifEmpty { null } ?: continue
                cands.add(t.optInt("width", 0) to url)
            }
            if (cands.isEmpty()) continue
            cands.sortBy { it.first }
            return (cands.firstOrNull { it.first >= 120 } ?: cands.last()).second
        }
        return null
    }

    private fun flexColumnText(v: JSONObject, idx: Int): String {
        val cols = v.optJSONArray("flexColumns") ?: return ""
        val col = cols.optJSONObject(idx) ?: return ""
        return runsText(col.ptr("musicResponsiveListItemFlexColumnRenderer", "text"))
    }

    private fun isDuration(s: String): Boolean {
        val parts = s.trim().split(':')
        return (parts.size == 2 || parts.size == 3) &&
            parts.all { it.isNotEmpty() && it.all(Char::isDigit) }
    }

    private fun findWatchVideoId(v: JSONObject): String? {
        v.optJSONObject("playlistItemData")?.optString("videoId")?.ifEmpty { null }
            ?.let { return it }
        v.ptr("navigationEndpoint", "watchEndpoint")?.optString("videoId")
            ?.ifEmpty { null }?.let { return it }
        val cols = v.optJSONArray("flexColumns") ?: return null
        for (i in 0 until cols.length()) {
            val runs = cols.optJSONObject(i)
                ?.ptr("musicResponsiveListItemFlexColumnRenderer", "text")
                ?.optJSONArray("runs") ?: continue
            for (j in 0 until runs.length()) {
                runs.optJSONObject(j)
                    ?.ptr("navigationEndpoint", "watchEndpoint")
                    ?.optString("videoId")?.ifEmpty { null }?.let { return it }
            }
        }
        return null
    }

    private fun parseResponsiveItem(v: JSONObject): ListItem? {
        val title = flexColumnText(v, 0)
        if (title.isEmpty()) return null
        val subtitle = flexColumnText(v, 1)
        val browseId = v.ptr("navigationEndpoint", "browseEndpoint")
            ?.optString("browseId")?.ifEmpty { null }
        if (browseId != null && browseId.startsWith("VL")) {
            return ListItem.PlaylistItem(
                PlaylistEntry(browseId, title, subtitle, pickThumbnail(v))
            )
        }
        val videoId = findWatchVideoId(v) ?: return null
        var duration = ""
        val fixed = v.optJSONArray("fixedColumns")
        if (fixed != null) {
            for (i in 0 until fixed.length()) {
                val txt = runsText(
                    fixed.optJSONObject(i)
                        ?.ptr("musicResponsiveListItemFixedColumnRenderer", "text")
                )
                if (isDuration(txt)) {
                    duration = txt.trim()
                    break
                }
            }
        }
        var artist = subtitle
        if (duration.isEmpty()) {
            val last = subtitle.substringAfterLast(" • ", "")
            if (isDuration(last)) {
                duration = last.trim()
                artist = subtitle.substringBeforeLast(" • ")
            }
        }
        artist = artist.split(" • ")
            .filter { it !in setOf("Song", "Video", "Lagu", "Episode") }
            .joinToString(" • ")
        return ListItem.SongItem(Song(videoId, title, artist, duration, pickThumbnail(v)))
    }

    private fun parseTwoRowItem(v: JSONObject): ListItem? {
        val title = runsText(v.optJSONObject("title"))
        if (title.isEmpty()) return null
        val subtitle = runsText(v.optJSONObject("subtitle"))
        val browseId = v.ptr("navigationEndpoint", "browseEndpoint")
            ?.optString("browseId")?.ifEmpty { null }
        if (browseId != null) {
            if (browseId.startsWith("VL")) {
                return ListItem.PlaylistItem(
                    PlaylistEntry(browseId, title, subtitle, pickThumbnail(v))
                )
            }
            return null // albums/artists are not openable in v1
        }
        v.ptr("navigationEndpoint", "watchPlaylistEndpoint")?.optString("playlistId")
            ?.ifEmpty { null }?.let { pid ->
                return ListItem.PlaylistItem(
                    PlaylistEntry("VL$pid", title, subtitle, pickThumbnail(v))
                )
            }
        val videoId = v.ptr("navigationEndpoint", "watchEndpoint")
            ?.optString("videoId")?.ifEmpty { null } ?: return null
        return ListItem.SongItem(Song(videoId, title, subtitle, "", pickThumbnail(v)))
    }

    private fun parseShelfContents(contents: JSONArray): List<ListItem> {
        val out = mutableListOf<ListItem>()
        for (i in 0 until contents.length()) {
            val entry = contents.optJSONObject(i) ?: continue
            entry.optJSONObject("musicResponsiveListItemRenderer")
                ?.let { parseResponsiveItem(it) }?.let { out.add(it) }
                ?: entry.optJSONObject("musicTwoRowItemRenderer")
                    ?.let { parseTwoRowItem(it) }?.let { out.add(it) }
        }
        return out
    }

    private fun findShelf(v: Any?): JSONObject? {
        when (v) {
            is JSONObject -> {
                v.optJSONObject("musicPlaylistShelfRenderer")?.let { return it }
                val keys = v.keys()
                while (keys.hasNext()) findShelf(v.opt(keys.next()))?.let { return it }
            }
            is JSONArray -> for (i in 0 until v.length()) findShelf(v.opt(i))?.let { return it }
        }
        return null
    }

    /** Items in exact server order (shelf order, else document walk). */
    fun parseItems(root: JSONObject): List<ListItem> {
        findShelf(root)?.optJSONArray("contents")?.let { contents ->
            val out = parseShelfContents(contents)
            if (out.isNotEmpty()) return out
        }
        val out = mutableListOf<ListItem>()
        fun walk(v: Any?) {
            when (v) {
                is JSONObject -> {
                    v.optJSONObject("musicResponsiveListItemRenderer")?.let { item ->
                        parseResponsiveItem(item)?.let { if (it !in out) out.add(it) }
                        return
                    }
                    v.optJSONObject("musicTwoRowItemRenderer")?.let { item ->
                        parseTwoRowItem(item)?.let { if (it !in out) out.add(it) }
                        return
                    }
                    val keys = v.keys()
                    while (keys.hasNext()) walk(v.opt(keys.next()))
                }
                is JSONArray -> for (i in 0 until v.length()) walk(v.opt(i))
            }
        }
        walk(root)
        return out
    }

    private fun findPlaylistShelf(root: JSONObject): JSONObject? {
        fun firstInSections(sections: JSONArray?): JSONObject? {
            if (sections == null) return null
            for (i in 0 until sections.length()) {
                sections.optJSONObject(i)?.optJSONObject("musicPlaylistShelfRenderer")
                    ?.let { return it }
            }
            return null
        }
        val twoCol = root.ptr("contents", "twoColumnBrowseResultsRenderer")
        firstInSections(
            twoCol?.ptr("secondaryContents", "sectionListRenderer")?.optJSONArray("contents")
        )?.let { return it }
        val tabArrays = listOf(
            root.ptr("contents", "singleColumnBrowseResultsRenderer")?.optJSONArray("tabs"),
            twoCol?.optJSONArray("tabs"),
        )
        for (tabs in tabArrays) {
            val sections = tabs?.optJSONObject(0)
                ?.ptr("tabRenderer", "content", "sectionListRenderer")
                ?.optJSONArray("contents")
            firstInSections(sections)?.let { return it }
        }
        return findShelf(root)
    }

    /** Playlist page items ONLY: no recommendation shelves mixed in. */
    fun parsePlaylistItems(root: JSONObject): List<ListItem> {
        findPlaylistShelf(root)?.optJSONArray("contents")?.let {
            return parseShelfContents(it)
        }
        root.ptr("continuationContents", "musicPlaylistShelfContinuation")
            ?.optJSONArray("contents")?.let { return parseShelfContents(it) }
        val actions = root.optJSONArray("onResponseReceivedActions")
        if (actions != null) {
            for (i in 0 until actions.length()) {
                actions.optJSONObject(i)
                    ?.ptr("appendContinuationItemsAction")
                    ?.optJSONArray("continuationItems")
                    ?.let { return parseShelfContents(it) }
            }
        }
        return emptyList()
    }

    private fun continuationInRows(rows: JSONArray?): String? {
        if (rows == null) return null
        for (i in rows.length() - 1 downTo 0) {
            rows.optJSONObject(i)
                ?.ptr(
                    "continuationItemRenderer", "continuationEndpoint",
                    "continuationCommand"
                )
                ?.optString("token")?.ifEmpty { null }?.let { return it }
        }
        return null
    }

    private fun continuationInContinuations(owner: JSONObject?): String? {
        val conts = owner?.optJSONArray("continuations") ?: return null
        for (i in 0 until conts.length()) {
            conts.optJSONObject(i)?.optJSONObject("nextContinuationData")
                ?.optString("continuation")?.ifEmpty { null }?.let { return it }
        }
        return null
    }

    fun findPlaylistContinuation(root: JSONObject): String? {
        findPlaylistShelf(root)?.let { shelf ->
            continuationInRows(shelf.optJSONArray("contents"))?.let { return it }
            continuationInContinuations(shelf)?.let { return it }
        }
        val cont = root.ptr("continuationContents", "musicPlaylistShelfContinuation")
        continuationInRows(cont?.optJSONArray("contents"))?.let { return it }
        continuationInContinuations(cont)?.let { return it }
        val actions = root.optJSONArray("onResponseReceivedActions")
        if (actions != null) {
            for (i in 0 until actions.length()) {
                val items = actions.optJSONObject(i)
                    ?.ptr("appendContinuationItemsAction")
                    ?.optJSONArray("continuationItems")
                continuationInRows(items)?.let { return it }
            }
        }
        return null
    }

    fun findContinuation(root: JSONObject): String? {
        fun walk(v: Any?): String? {
            when (v) {
                is JSONObject -> {
                    v.ptr(
                        "continuationItemRenderer", "continuationEndpoint",
                        "continuationCommand"
                    )?.optString("token")?.ifEmpty { null }?.let { return it }
                    v.optJSONObject("nextContinuationData")
                        ?.optString("continuation")?.ifEmpty { null }?.let { return it }
                    val keys = v.keys()
                    while (keys.hasNext()) walk(v.opt(keys.next()))?.let { return it }
                }
                is JSONArray -> for (i in 0 until v.length()) walk(v.opt(i))?.let { return it }
            }
            return null
        }
        return walk(root)
    }

    fun parseSongs(root: JSONObject): List<Song> =
        parseItems(root).filterIsInstance<ListItem.SongItem>().map { it.song }

    /** Lyrics tab browseId (MPLY...) from a `next` response. */
    fun findLyricsBrowseId(root: JSONObject): String? {
        fun walk(v: Any?): String? {
            when (v) {
                is JSONObject -> {
                    v.optJSONObject("tabRenderer")
                        ?.ptr("endpoint", "browseEndpoint")
                        ?.optString("browseId")?.ifEmpty { null }
                        ?.takeIf { it.startsWith("MPLY") }?.let { return it }
                    val keys = v.keys()
                    while (keys.hasNext()) walk(v.opt(keys.next()))?.let { return it }
                }
                is JSONArray -> for (i in 0 until v.length()) walk(v.opt(i))?.let { return it }
            }
            return null
        }
        return walk(root)
    }

    /** Plain lyrics text (+ source footer) from a lyrics browse page. */
    fun parseLyrics(root: JSONObject): Pair<String, String?>? {
        fun walk(v: Any?): Pair<String, String?>? {
            when (v) {
                is JSONObject -> {
                    for (key in listOf(
                        "musicDescriptionShelfRenderer", "musicLyricsShelfRenderer"
                    )) {
                        val shelf = v.optJSONObject(key) ?: continue
                        val text = runsText(shelf.optJSONObject("description"))
                        if (text.isNotBlank()) {
                            val footer = runsText(shelf.optJSONObject("footer"))
                                .ifBlank { null }
                            return text to footer
                        }
                    }
                    val keys = v.keys()
                    while (keys.hasNext()) walk(v.opt(keys.next()))?.let { return it }
                }
                is JSONArray -> for (i in 0 until v.length()) walk(v.opt(i))?.let { return it }
            }
            return null
        }
        return walk(root)
    }
}
