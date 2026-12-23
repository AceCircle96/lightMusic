package id.acecircle.lightmusic

import android.util.Base64
import org.json.JSONObject
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * SimpMusic Login Sync receiver, ported from the Windows build
 * (src/loginsync.rs + src/win/login.rs): show a QR invite, the
 * phone app scans it and POSTs a sealed hello, then the sealed
 * sign-ins. AES-256-GCM with kind/reply-bound AAD, byte-compatible
 * with the unmodified phone app.
 *
 * On Android the QR can be scanned by SimpMusic on another phone,
 * or the invite link opened directly in SimpMusic on this phone.
 */
class QrLoginServer(
    private val deviceName: String,
    private val onStatus: (String) -> Unit,
    private val onSession: (Session) -> Unit,
    private val onError: (String) -> Unit,
) {
    private val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
    @Volatile private var server: ServerSocket? = null
    @Volatile private var running = false

    /** Invite URI to encode as QR; call after [start]. */
    var inviteUri: String = ""
        private set

    fun start(): Boolean {
        val hosts = localIpv4Addresses()
        if (hosts.isEmpty()) {
            onError("No WiFi/LAN address found. Connect to WiFi first.")
            return false
        }
        val socket = ServerSocket(0)
        server = socket
        running = true
        val encodedKey = Base64.encodeToString(key, Base64.URL_SAFE or Base64.NO_WRAP)
        inviteUri = "simpmusic://login-sync?h=${hosts.joinToString(",")}" +
            "&p=${socket.localPort}&k=$encodedKey"
        Thread { acceptLoop(socket) }.apply { isDaemon = true }.start()
        return true
    }

    fun stop() {
        running = false
        try {
            server?.close()
        } catch (e: Exception) {
            // already closed
        }
    }

    private fun acceptLoop(socket: ServerSocket) {
        while (running) {
            val client = try {
                socket.accept()
            } catch (e: Exception) {
                break
            }
            Thread { handle(client) }.apply { isDaemon = true }.start()
        }
    }

    private fun handle(client: Socket) {
        client.use { sock ->
            try {
                sock.soTimeout = 30_000
                // Read raw bytes: the body is sealed binary, so no
                // text decoding anywhere near it.
                val input = sock.getInputStream()
                val head = StringBuilder()
                var matched = 0
                while (matched < 4) {
                    val b = input.read()
                    if (b < 0) return
                    head.append(b.toChar())
                    matched = when {
                        matched == 0 && b == '\r'.code -> 1
                        matched == 1 && b == '\n'.code -> 2
                        matched == 2 && b == '\r'.code -> 3
                        matched == 3 && b == '\n'.code -> 4
                        else -> if (b == '\r'.code) 1 else 0
                    }
                    if (head.length > 16 * 1024) return
                }
                val lines = head.toString().split("\r\n")
                val path = lines.firstOrNull()?.split(' ')?.getOrNull(1) ?: return
                var contentLength = 0
                for (line in lines.drop(1)) {
                    if (line.startsWith("Content-Length:", ignoreCase = true)) {
                        contentLength = line.substringAfter(':').trim().toIntOrNull() ?: 0
                    }
                }
                if (contentLength > MAX_BODY_BYTES) {
                    respond(sock, 413, ByteArray(0))
                    return
                }
                val sealed = ByteArray(contentLength)
                var read = 0
                while (read < contentLength) {
                    val n = input.read(sealed, read, contentLength - read)
                    if (n < 0) break
                    read += n
                }
                val body = sealed.copyOf(read)

                val kind = when (path) {
                    "/v1/hello" -> "hello"
                    "/v1/logins" -> "logins"
                    "/v1/cancel" -> "cancel"
                    else -> {
                        respond(sock, 404, ByteArray(0))
                        return
                    }
                }
                val plain = openSealed(kind, reply = false, body)
                if (plain == null) {
                    respond(sock, 400, ByteArray(0))
                    return
                }
                when (kind) {
                    "hello" -> {
                        onStatus("Phone connected, waiting for sign-ins...")
                        val reply = JSONObject()
                            .put("name", deviceName)
                            .put("os", "Android")
                            .toString().toByteArray(Charsets.UTF_8)
                        respond(sock, 200, seal("hello", reply = true, reply))
                    }
                    "logins" -> {
                        val session = parsePayload(plain)
                        val ack = """{"services":["YOUTUBE"]}"""
                            .toByteArray(Charsets.UTF_8)
                        respond(sock, 200, seal("logins", reply = true, ack))
                        onSession(session)
                        stop()
                    }
                    "cancel" -> {
                        respond(sock, 200, seal("cancel", reply = true, ByteArray(0)))
                        onError("Login cancelled on the phone.")
                        stop()
                    }
                }
            } catch (e: Exception) {
                onError("Login failed: ${e.message}")
            }
        }
    }

    private fun respond(sock: Socket, status: Int, body: ByteArray) {
        val reason = when (status) {
            200 -> "OK"
            400 -> "Bad Request"
            404 -> "Not Found"
            413 -> "Payload Too Large"
            else -> "Error"
        }
        val head = "HTTP/1.1 $status $reason\r\n" +
            "Content-Type: application/octet-stream\r\n" +
            "Content-Length: ${body.size}\r\n" +
            "Connection: close\r\n\r\n"
        sock.getOutputStream().apply {
            write(head.toByteArray(Charsets.US_ASCII))
            write(body)
            flush()
        }
    }

    private fun aad(kind: String, reply: Boolean): ByteArray =
        "simpmusic-login-sync/v1/$kind/${if (reply) "reply" else "request"}"
            .toByteArray(Charsets.UTF_8)

    private fun seal(kind: String, reply: Boolean, plain: ByteArray): ByteArray {
        val nonce = ByteArray(12).also { SecureRandom().nextBytes(it) }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.ENCRYPT_MODE,
            SecretKeySpec(key, "AES"),
            GCMParameterSpec(128, nonce)
        )
        cipher.updateAAD(aad(kind, reply))
        return nonce + cipher.doFinal(plain)
    }

    private fun openSealed(kind: String, reply: Boolean, sealed: ByteArray): ByteArray? {
        if (sealed.size < 12 + 16) return null
        return try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(
                Cipher.DECRYPT_MODE,
                SecretKeySpec(key, "AES"),
                GCMParameterSpec(128, sealed.copyOfRange(0, 12))
            )
            cipher.updateAAD(aad(kind, reply))
            cipher.doFinal(sealed.copyOfRange(12, sealed.size))
        } catch (e: Exception) {
            null
        }
    }

    private fun parsePayload(plain: ByteArray): Session {
        val bundle = JSONObject(String(plain, Charsets.UTF_8))
        val yt = bundle.optJSONObject("youtube")
            ?: throw Exception("payload has no YouTube login")
        val cookie = yt.optString("cookie")
        if (cookie.isBlank()) throw Exception("empty cookie from phone")
        val accounts = yt.optJSONArray("accounts")
        var account: JSONObject? = null
        if (accounts != null) {
            for (i in 0 until accounts.length()) {
                val a = accounts.optJSONObject(i) ?: continue
                if (account == null) account = a
                if (a.optBoolean("isUsed")) {
                    account = a
                    break
                }
            }
        }
        return Session(
            cookie = cookie,
            pageId = yt.optString("pageId").ifEmpty { null },
            authUser = yt.optLong("authUser", 0),
            dataSyncId = yt.optString("dataSyncId"),
            accountName = account?.optString("name") ?: "",
            accountEmail = account?.optString("email") ?: "",
        )
    }

    companion object {
        private const val MAX_BODY_BYTES = 4 * 1024 * 1024

        fun localIpv4Addresses(): List<String> {
            val out = mutableListOf<String>()
            try {
                val interfaces = NetworkInterface.getNetworkInterfaces()
                while (interfaces.hasMoreElements()) {
                    val iface = interfaces.nextElement()
                    if (!iface.isUp || iface.isLoopback) continue
                    val addresses = iface.inetAddresses
                    while (addresses.hasMoreElements()) {
                        val addr = addresses.nextElement()
                        if (addr is Inet4Address && !addr.isLoopbackAddress) {
                            addr.hostAddress?.let { out.add(it) }
                        }
                    }
                }
            } catch (e: Exception) {
                // return what we have
            }
            return out
        }
    }
}
