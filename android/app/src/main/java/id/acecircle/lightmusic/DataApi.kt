package id.acecircle.lightmusic

import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/**
 * YouTube Data API v3 account library for device-code OAuth
 * sessions. InnerTube WEB_REMIX rejects TV-client OAuth tokens
 * (HTTP 400 invalid argument; they are only accepted under the
 * TVHTML5 context), so account playlists/liked songs come from
 * the official API instead. Cookie (QR sync) sessions keep using
 * InnerTube, which also covers Mixed for You.
 */
object DataApi {
    private fun get(path: String, session: Session): JSONObject {
        OAuth.refreshIfNeeded(session)
        val conn = URL("https://www.googleapis.com/youtube/v3/$path")
            .openConnection() as HttpURLConnection
        conn.connectTimeout = 15_000
        conn.readTimeout = 30_000
        conn.setRequestProperty("Authorization", "Bearer ${session.accessToken}")
        val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
        val text = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: "{}"
        if (conn.responseCode !in 200..299) {
            val message = try {
                JSONObject(text).optJSONObject("error")?.optString("message")
                    ?.take(120).orEmpty()
            } catch (e: Exception) {
                ""
            }
            throw Exception(
                if (message.isEmpty()) "HTTP ${conn.responseCode}"
                else "HTTP ${conn.responseCode} ($message)"
            )
        }
        return JSONObject(text)
    }

    private fun thumb(snippet: JSONObject?): String? {
        val thumbs = snippet?.optJSONObject("thumbnails") ?: return null
        for (size in listOf("medium", "default", "high")) {
            thumbs.optJSONObject(size)?.optString("url")?.ifEmpty { null }
                ?.let { return it }
        }
        return null
    }

    /** Liked Songs shortcut + the account's own playlists. */
    fun myPlaylists(session: Session): List<ListItem> {
        val out = mutableListOf<ListItem>(
            ListItem.PlaylistItem(PlaylistEntry("YTLIKED", "Liked Songs", "", null))
        )
        var pageToken: String? = null
        do {
            val path = "playlists?part=snippet,contentDetails&mine=true&maxResults=50" +
                (pageToken?.let { "&pageToken=${URLEncoder.encode(it, "UTF-8")}" } ?: "")
            val v = get(path, session)
            val items = v.optJSONArray("items")
            if (items != null) {
                for (i in 0 until items.length()) {
                    val item = items.optJSONObject(i) ?: continue
                    val id = item.optString("id")
                    if (id.isEmpty()) continue
                    val snippet = item.optJSONObject("snippet")
                    val count = item.optJSONObject("contentDetails")
                        ?.optInt("itemCount", -1) ?: -1
                    out.add(
                        ListItem.PlaylistItem(
                            PlaylistEntry(
                                browseId = "YTPL:$id",
                                title = snippet?.optString("title") ?: "Playlist",
                                subtitle = if (count >= 0) "$count songs" else "",
                                thumbnailUrl = thumb(snippet),
                            )
                        )
                    )
                }
            }
            pageToken = v.optString("nextPageToken").ifEmpty { null }
        } while (pageToken != null)
        return out
    }

    fun playlistSongs(session: Session, playlistId: String): List<Song> {
        val out = mutableListOf<Song>()
        var pageToken: String? = null
        do {
            val path = "playlistItems?part=snippet,contentDetails&maxResults=50" +
                "&playlistId=${URLEncoder.encode(playlistId, "UTF-8")}" +
                (pageToken?.let { "&pageToken=${URLEncoder.encode(it, "UTF-8")}" } ?: "")
            val v = get(path, session)
            val items = v.optJSONArray("items")
            if (items != null) {
                for (i in 0 until items.length()) {
                    val item = items.optJSONObject(i) ?: continue
                    val videoId = item.optJSONObject("contentDetails")
                        ?.optString("videoId")?.ifEmpty { null } ?: continue
                    val snippet = item.optJSONObject("snippet")
                    val title = snippet?.optString("title") ?: continue
                    if (title == "Deleted video" || title == "Private video") continue
                    out.add(
                        Song(
                            videoId = videoId,
                            title = title,
                            artist = snippet.optString("videoOwnerChannelTitle")
                                .removeSuffix(" - Topic"),
                            duration = "",
                            thumbnailUrl = thumb(snippet),
                        )
                    )
                }
            }
            pageToken = v.optString("nextPageToken").ifEmpty { null }
        } while (pageToken != null && out.size < 1000)
        return out
    }

    fun likedSongs(session: Session): List<Song> {
        val out = mutableListOf<Song>()
        var pageToken: String? = null
        do {
            val path = "videos?part=snippet&myRating=like&maxResults=50" +
                (pageToken?.let { "&pageToken=${URLEncoder.encode(it, "UTF-8")}" } ?: "")
            val v = get(path, session)
            val items = v.optJSONArray("items")
            if (items != null) {
                for (i in 0 until items.length()) {
                    val item = items.optJSONObject(i) ?: continue
                    val videoId = item.optString("id").ifEmpty { null } ?: continue
                    val snippet = item.optJSONObject("snippet")
                    out.add(
                        Song(
                            videoId = videoId,
                            title = snippet?.optString("title") ?: "",
                            artist = (snippet?.optString("channelTitle") ?: "")
                                .removeSuffix(" - Topic"),
                            duration = "",
                            thumbnailUrl = thumb(snippet),
                        )
                    )
                }
            }
            pageToken = v.optString("nextPageToken").ifEmpty { null }
        } while (pageToken != null && out.size < 1000)
        return out
    }
}
