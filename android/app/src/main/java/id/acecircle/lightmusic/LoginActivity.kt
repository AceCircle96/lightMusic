package id.acecircle.lightmusic

import android.app.Activity
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Device-code Google login: shows a short code, the user enters
 * it at google.com/device in their browser (already signed in
 * there), and we poll until YouTube approves. Google blocks
 * sign-in inside embedded WebViews, so this is the reliable
 * same-phone login. QR Login Sync remains for a second phone.
 */
class LoginActivity : Activity() {
    private val handler = Handler(Looper.getMainLooper())
    @Volatile private var polling = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(48, 48, 48, 48)
        }
        val instructions = TextView(this).apply {
            text = "1. Tap \"Open google.com/device\" (or open it in any browser).\n" +
                "2. Sign in with your Google account if asked.\n" +
                "3. Enter this code:"
            textSize = 16f
        }
        val codeLabel = TextView(this).apply {
            text = "..."
            textSize = 40f
            setTypeface(typeface, Typeface.BOLD)
            gravity = Gravity.CENTER
            setPadding(0, 32, 0, 32)
            setTextIsSelectable(true)
        }
        val statusLabel = TextView(this).apply {
            text = "Getting a login code..."
            textSize = 15f
            gravity = Gravity.CENTER
        }
        val openButton = Button(this).apply {
            text = "Open google.com/device"
            isAllCaps = false
            isEnabled = false
        }
        layout.addView(instructions)
        layout.addView(codeLabel)
        layout.addView(openButton)
        layout.addView(statusLabel)
        setContentView(layout)

        Thread {
            try {
                val device = OAuth.requestDeviceCode()
                handler.post {
                    codeLabel.text = device.userCode
                    statusLabel.text = "Waiting for you to enter the code..."
                    openButton.isEnabled = true
                    openButton.setOnClickListener {
                        startActivity(
                            Intent(Intent.ACTION_VIEW, Uri.parse(device.verificationUrl))
                        )
                    }
                }
                polling = true
                val deadline = System.currentTimeMillis() + device.expiresInSecs * 1000L
                while (polling && System.currentTimeMillis() < deadline) {
                    Thread.sleep(device.intervalSecs * 1000L)
                    val session = OAuth.pollToken(device.deviceCode)
                    if (session != null) {
                        SessionStore.save(this, session)
                        handler.post {
                            statusLabel.text = "Logged in. Returning..."
                            setResult(RESULT_OK)
                            finish()
                        }
                        return@Thread
                    }
                }
                if (polling) {
                    handler.post {
                        statusLabel.text = "Code expired. Go back and tap Login again."
                    }
                }
            } catch (e: Exception) {
                handler.post { statusLabel.text = "Login failed: ${e.message}" }
            }
        }.apply { isDaemon = true }.start()
    }

    override fun onDestroy() {
        polling = false
        super.onDestroy()
    }
}
