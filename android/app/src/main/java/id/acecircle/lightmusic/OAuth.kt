package id.acecircle.lightmusic

import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/**
 * YouTube TV device-code OAuth login (the flow SmartTube/yt-dlp
 * use): show a short code, the user enters it at
 * google.com/device in any browser, we poll for tokens.
 * Google blocks sign-in inside embedded WebViews
 * ("This browser or app may not be secure"), so this replaces
 * the WebView login. The refresh token is stored encrypted via
 * SessionStore; access tokens are refreshed as needed.
 */
object OAuth {
    // Public YouTube TV client (same one yt-dlp ships).
    private const val CLIENT_ID =
        "861556708454-d6dlm3lh05idd8npek18k6be8ba3oc68.apps.googleusercontent.com"
    private const val CLIENT_SECRET = "SboVhoG9s0rNafixCSGGKXAT"
    private const val SCOPE = "https://www.googleapis.com/auth/youtube"

    data class DeviceCode(
        val deviceCode: String,
        val userCode: String,
        val verificationUrl: String,
        val intervalSecs: Int,
        val expiresInSecs: Int,
    )

    private fun postForm(url: String, params: Map<String, String>): JSONObject {
        val body = params.entries.joinToString("&") { (k, v) ->
            "${URLEncoder.encode(k, "UTF-8")}=${URLEncoder.encode(v, "UTF-8")}"
        }
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.requestMethod = "POST"
        conn.connectTimeout = 15_000
        conn.readTimeout = 30_000
        conn.doOutput = true
        conn.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
        conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
        val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
        val text = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: "{}"
        return JSONObject(text)
    }

    fun requestDeviceCode(): DeviceCode {
        val v = postForm(
            "https://www.youtube.com/o/oauth2/device/code",
            mapOf("client_id" to CLIENT_ID, "scope" to SCOPE)
        )
        val deviceCode = v.optString("device_code")
        if (deviceCode.isEmpty()) {
            throw Exception("Could not get a login code: ${v.optString("error")}")
        }
        return DeviceCode(
            deviceCode = deviceCode,
            userCode = v.optString("user_code"),
            verificationUrl = v.optString("verification_url", "https://www.google.com/device"),
            intervalSecs = v.optInt("interval", 5),
            expiresInSecs = v.optInt("expires_in", 1800),
        )
    }

    /** Poll once. Returns a Session when approved, null while pending. */
    fun pollToken(deviceCode: String): Session? {
        val v = postForm(
            "https://www.youtube.com/o/oauth2/token",
            mapOf(
                "client_id" to CLIENT_ID,
                "client_secret" to CLIENT_SECRET,
                "device_code" to deviceCode,
                "grant_type" to "urn:ietf:params:oauth:grant-type:device_code",
            )
        )
        val error = v.optString("error")
        if (error == "authorization_pending" || error == "slow_down") return null
        val accessToken = v.optString("access_token")
        if (accessToken.isEmpty()) {
            throw Exception("Login failed: ${error.ifEmpty { "no token" }}")
        }
        return Session(
            cookie = "",
            pageId = null,
            authUser = 0,
            dataSyncId = "",
            accountName = "",
            accountEmail = "",
            accessToken = accessToken,
            refreshToken = v.optString("refresh_token"),
            tokenExpiryEpochSecs =
                System.currentTimeMillis() / 1000 + v.optLong("expires_in", 3600),
        )
    }

    /** Refresh the access token in place if it is (nearly) expired. */
    fun refreshIfNeeded(session: Session) {
        if (session.refreshToken.isEmpty()) return
        val now = System.currentTimeMillis() / 1000
        if (session.accessToken.isNotEmpty() && now < session.tokenExpiryEpochSecs - 60) {
            return
        }
        val v = postForm(
            "https://www.youtube.com/o/oauth2/token",
            mapOf(
                "client_id" to CLIENT_ID,
                "client_secret" to CLIENT_SECRET,
                "refresh_token" to session.refreshToken,
                "grant_type" to "refresh_token",
            )
        )
        val accessToken = v.optString("access_token")
        if (accessToken.isNotEmpty()) {
            session.accessToken = accessToken
            session.tokenExpiryEpochSecs = now + v.optLong("expires_in", 3600)
            onRefreshed?.invoke(session)
        }
    }

    /** Set by the UI so refreshed tokens get persisted. */
    var onRefreshed: ((Session) -> Unit)? = null
}
