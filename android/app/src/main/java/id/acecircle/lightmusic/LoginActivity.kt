package id.acecircle.lightmusic

import android.annotation.SuppressLint
import android.app.Activity
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView

/**
 * Google sign-in in a WebView, the way SimpMusic does it on the
 * phone: strip the "; wv" / "Version/..." markers from the
 * WebView user agent (Google treats those as an untrusted
 * browser and blocks sign-in), enable third-party cookies, and
 * accept the login as soon as YouTube auth cookies exist.
 * The cookie session is what InnerTube WEB_REMIX accepts;
 * device-code OAuth tokens are rejected there (HTTP 400) and
 * the Data API is not enabled for the TV client (HTTP 403).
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
            settings.userAgentString = settings.userAgentString
                .replace("; wv", "")
                .replace(Regex("Version/\\d+\\.\\d+ "), "")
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

                override fun doUpdateVisitedHistory(
                    view: WebView?,
                    url: String?,
                    isReload: Boolean,
                ) {
                    checkCookie(cookieManager)
                }

                override fun shouldOverrideUrlLoading(
                    view: WebView?,
                    request: WebResourceRequest?,
                ): Boolean {
                    // Keep Google/YouTube navigation inside the WebView.
                    val host = request?.url?.host ?: return false
                    return !(host.endsWith("google.com") ||
                        host.endsWith("youtube.com") ||
                        host.endsWith("googleusercontent.com"))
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
        val hasAuth = cookie.split(';').any {
            val name = it.trim().substringBefore('=')
            name == "SAPISID" || name == "__Secure-3PAPISID" || name == "LOGIN_INFO"
        }
        if (!hasAuth) return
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
