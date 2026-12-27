package com.mitiok2002.notesp2p

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.wifi.WifiManager
import android.os.Bundle
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlin.math.round

class MainActivity : TauriActivity() {
  companion object {
    const val ACTION_NEW_NOTE = "com.mitiok2002.notesp2p.ACTION_NEW_NOTE"
    const val ACTION_VOICE_NOTE = "com.mitiok2002.notesp2p.ACTION_VOICE_NOTE"
  }

  // System Back walks the webview history (opening a note pushes an entry), and closes the app
  // only when there is nothing to go back to.
  override val handleBackNavigation: Boolean = true

  private var activeWebView: WebView? = null
  @Volatile private var pendingQuickAction: String? = null
  private var lastTopDp: Int = 0
  private var lastBottomDp: Int = 0
  private var lastImeDp: Int = 0
  private val multicastLock: WifiManager.MulticastLock? by lazy {
    val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    wifi?.createMulticastLock("notes-p2p-mdns")?.apply {
      setReferenceCounted(false)
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    val initialLight = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) != Configuration.UI_MODE_NIGHT_YES
    applySystemBarAppearance(initialLight)
    if (BuildConfig.DEBUG) {
      WebView.setWebContentsDebuggingEnabled(true)
    }
    if (savedInstanceState == null) {
      handleQuickActionIntent(intent)
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    handleQuickActionIntent(intent)
  }

  private fun handleQuickActionIntent(intent: Intent?) {
    val mapped = when (intent?.action) {
      ACTION_NEW_NOTE -> "new_note"
      ACTION_VOICE_NOTE -> "voice_note"
      else -> return
    }
    pendingQuickAction = mapped
    intent.action = null
    activeWebView?.let { webView ->
      webView.post {
        webView.evaluateJavascript(
          "window.dispatchEvent(new CustomEvent('notes-quick-action'));",
          null
        )
      }
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    activeWebView = webView
    webView.addJavascriptInterface(SystemBarsBridge(), "NotesNative")
    val contentView = findViewById<View>(android.R.id.content)
    if (contentView != null) {
      ViewCompat.setOnApplyWindowInsetsListener(contentView) { v, windowInsets ->
        updateInsets(webView, v, windowInsets)
        ViewCompat.onApplyWindowInsets(v, windowInsets)
      }
      ViewCompat.getRootWindowInsets(contentView)?.let { rootInsets ->
        updateInsets(webView, contentView, rootInsets)
      }
      ViewCompat.requestApplyInsets(contentView)
    }
    webView.postDelayed({ applyInsets(webView, lastTopDp, lastBottomDp, lastImeDp) }, 300)
    webView.postDelayed({ applyInsets(webView, lastTopDp, lastBottomDp, lastImeDp) }, 1000)
  }

  override fun onResume() {
    super.onResume()
    try {
      multicastLock?.let { lock ->
        if (!lock.isHeld) {
          lock.acquire()
        }
      }
    } catch (_: Throwable) {
      // Some devices or restricted profiles deny multicast lock changes.
    }
    activeWebView?.let { webView ->
      findViewById<View>(android.R.id.content)?.let { contentView ->
        ViewCompat.getRootWindowInsets(contentView)?.let { rootInsets ->
          updateInsets(webView, contentView, rootInsets)
        }
        ViewCompat.requestApplyInsets(contentView)
      }
      applyInsets(webView, lastTopDp, lastBottomDp, lastImeDp)
    }
  }

  override fun onPause() {
    releaseMulticastLock()
    super.onPause()
  }

  override fun onDestroy() {
    releaseMulticastLock()
    super.onDestroy()
  }

  private fun releaseMulticastLock() {
    try {
      multicastLock?.let { lock ->
        if (lock.isHeld) {
          lock.release()
        }
      }
    } catch (_: Throwable) {
      // Ignore release failures when the lock is already invalid or released.
    }
  }

  private fun updateInsets(webView: WebView, v: View, windowInsets: WindowInsetsCompat) {
    val density = v.resources.displayMetrics.density
    val topInsets = windowInsets.getInsets(
      WindowInsetsCompat.Type.statusBars() or WindowInsetsCompat.Type.displayCutout()
    )
    val bottomInsets = windowInsets.getInsets(
      WindowInsetsCompat.Type.navigationBars() or WindowInsetsCompat.Type.displayCutout()
    )
    val imeInsets = windowInsets.getInsets(WindowInsetsCompat.Type.ime())
    lastTopDp = round(topInsets.top / density).toInt()
    lastBottomDp = round(bottomInsets.bottom / density).toInt()
    lastImeDp = round(imeInsets.bottom / density).toInt()
    applyInsets(webView, lastTopDp, lastBottomDp, lastImeDp)
  }

  private fun applySystemBarAppearance(light: Boolean) {
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = light
    controller.isAppearanceLightNavigationBars = light
  }

  inner class SystemBarsBridge {
    @JavascriptInterface
    fun setLightSystemBars(light: Boolean) {
      runOnUiThread {
        applySystemBarAppearance(light)
      }
    }

    @JavascriptInterface
    fun consumePendingAction(): String {
      val action = pendingQuickAction ?: return ""
      pendingQuickAction = null
      return action
    }
  }

  private fun applyInsets(webView: WebView, topDp: Int, bottomDp: Int, imeDp: Int) {
    webView.evaluateJavascript(
      "document.documentElement.style.setProperty('--native-inset-top', '${topDp}px');" +
        "document.documentElement.style.setProperty('--native-inset-bottom', '${bottomDp}px');" +
        "document.documentElement.style.setProperty('--native-ime-bottom', '${imeDp}px');" +
        "window.dispatchEvent(new CustomEvent('notes-ime-change', { detail: { height: ${imeDp} } }));",
      null
    )
  }
}
