package id.acecircle.lightmusic

import android.annotation.SuppressLint
import android.app.Activity
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView

/**
 * Google sign-in in a WebView, the same way SimpMusic logs in on
 * the phone itself: load YouTube Music, let the user sign in,
 * then read the session cookie from the WebView cookie store.
 * Needed because SimpMusic's QR invite link cannot be opened
 * from the same phone ("This link is not supported"); QR sync
 * still works from a second phone.
 */
class LoginActivity : Activity() {
    private lateinit var statusLabel: TextView
    private var done = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        statusLabel = TextView(this).apply {
            text = "Sign in with your Google account..."
            textSize = 15f
            setPadding(32, 24, 32, 24)
        }
        val progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal)
        layout.addView(statusLabel)
        layout.addView(progress)

        val cookieManager = CookieManager.getInstance()
        cookieManager.setAcceptCookie(true)

        val webView = WebView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f
            )
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            // A desktop-ish UA avoids Google's "browser may not be
            // secure" block for embedded WebViews.
            settings.userAgentString = InnerTube.USER_AGENT
            cookieManager.setAcceptThirdPartyCookies(this, true)
            webChromeClient = object : WebChromeClient() {
                override fun onProgressChanged(view: WebView?, newProgress: Int) {
                    progress.progress = newProgress
                    progress.visibility =
                        if (newProgress >= 100) android.view.View.GONE
                        else android.view.View.VISIBLE
                }
            }
            webViewClient = object : WebViewClient() {
                override fun onPageFinished(view: WebView?, url: String?) {
                    checkCookie(cookieManager)
                }
            }
        }
        layout.addView(webView)
        setContentView(layout)
        webView.loadUrl("https://music.youtube.com")
    }

    private fun checkCookie(cookieManager: CookieManager) {
        if (done) return
        val cookie = cookieManager.getCookie("https://music.youtube.com") ?: return
        val hasSapisid = cookie.split(';').any {
            val name = it.trim().substringBefore('=')
            name == "SAPISID" || name == "__Secure-3PAPISID"
        }
        if (!hasSapisid) return
        done = true
        val session = Session(
            cookie = cookie,
            pageId = null,
            authUser = 0,
            dataSyncId = "",
            accountName = "",
            accountEmail = "",
        )
        SessionStore.save(this, session)
        statusLabel.text = "Logged in. Returning..."
        setResult(RESULT_OK)
        finish()
    }
}
