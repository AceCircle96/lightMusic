package id.acecircle.lightmusic

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class Song(
    val videoId: String,
    val title: String,
    val artist: String,
    val duration: String,
    val thumbnailUrl: String?,
)

data class PlaylistEntry(
    val browseId: String,
    val title: String,
    val subtitle: String,
    val thumbnailUrl: String?,
)

sealed interface ListItem {
    data class SongItem(val song: Song) : ListItem
    data class PlaylistItem(val playlist: PlaylistEntry) : ListItem
}

data class Session(
    val cookie: String,
    val pageId: String?,
    val authUser: Long,
    val dataSyncId: String,
    val accountName: String,
    val accountEmail: String,
    var accessToken: String = "",
    var refreshToken: String = "",
    var tokenExpiryEpochSecs: Long = 0,
)

enum class Quality(val label: String, val capBps: Int?) {
    LOW("Low", 96_000),
    MEDIUM("Medium", 160_000),
    HIGH("High", null);

    companion object {
        fun fromName(name: String?) = entries.firstOrNull { it.name == name } ?: HIGH
    }
}

enum class ThemeChoice(val label: String) {
    LIGHT("Light"), DARK("Dark"), DEVICE("Device");

    companion object {
        fun fromName(name: String?) = entries.firstOrNull { it.name == name } ?: DEVICE
    }
}

enum class RepeatMode(val label: String) {
    OFF("Off"), ALL("All"), ONE("One");

    fun next() = entries[(ordinal + 1) % entries.size]

    companion object {
        fun fromName(name: String?) = entries.firstOrNull { it.name == name } ?: OFF
    }
}

/** Persisted app settings (quality, cache limit, theme, shuffle/repeat). */
class Settings(context: Context) {
    private val prefs: SharedPreferences =
        context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var quality: Quality
        get() = Quality.fromName(prefs.getString("quality", null))
        set(v) = prefs.edit().putString("quality", v.name).apply()

    /** Cache limit in bytes: 500 MB / 1 GB / 2 GB / 5 GB. */
    var cacheLimitBytes: Long
        get() = prefs.getLong("cache_limit", 1024L * 1024 * 1024)
        set(v) = prefs.edit().putLong("cache_limit", v).apply()

    var theme: ThemeChoice
        get() = ThemeChoice.fromName(prefs.getString("theme", null))
        set(v) = prefs.edit().putString("theme", v.name).apply()

    var shuffle: Boolean
        get() = prefs.getBoolean("shuffle", false)
        set(v) = prefs.edit().putBoolean("shuffle", v).apply()

    var repeat: RepeatMode
        get() = RepeatMode.fromName(prefs.getString("repeat", null))
        set(v) = prefs.edit().putString("repeat", v.name).apply()
}

/**
 * Login cookie storage, encrypted with an Android Keystore key
 * (the Android equivalent of the Windows build's DPAPI session.bin).
 * Never stored in plain text.
 */
object SessionStore {
    private const val PREFS = "session"
    private const val KEY_ALIAS = "lightmusic-session"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getEntry(KEY_ALIAS, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return generator.generateKey()
    }

    fun save(context: Context, session: Session) {
        val json = JSONObject()
            .put("cookie", session.cookie)
            .put("pageId", session.pageId ?: JSONObject.NULL)
            .put("authUser", session.authUser)
            .put("dataSyncId", session.dataSyncId)
            .put("accountName", session.accountName)
            .put("accountEmail", session.accountEmail)
            .put("accessToken", session.accessToken)
            .put("refreshToken", session.refreshToken)
            .put("tokenExpiry", session.tokenExpiryEpochSecs)
            .toString()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val sealed = cipher.iv + cipher.doFinal(json.toByteArray(Charsets.UTF_8))
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("sealed", Base64.encodeToString(sealed, Base64.NO_WRAP))
            .apply()
    }

    fun load(context: Context): Session? {
        val stored = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString("sealed", null) ?: return null
        return try {
            val sealed = Base64.decode(stored, Base64.NO_WRAP)
            val iv = sealed.copyOfRange(0, 12)
            val ct = sealed.copyOfRange(12, sealed.size)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv))
            val json = JSONObject(String(cipher.doFinal(ct), Charsets.UTF_8))
            Session(
                cookie = json.optString("cookie"),
                pageId = json.optString("pageId").ifEmpty { null },
                authUser = json.optLong("authUser", 0),
                dataSyncId = json.optString("dataSyncId"),
                accountName = json.optString("accountName"),
                accountEmail = json.optString("accountEmail"),
                accessToken = json.optString("accessToken"),
                refreshToken = json.optString("refreshToken"),
                tokenExpiryEpochSecs = json.optLong("tokenExpiry", 0),
            ).takeIf { it.cookie.isNotEmpty() || it.refreshToken.isNotEmpty() }
        } catch (e: Exception) {
            null
        }
    }

    fun clear(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().clear().apply()
    }
}
