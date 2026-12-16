package com.mitiok2002.notesp2p

import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.round

class MainActivity : TauriActivity() {
  // System Back walks the webview history (opening a note pushes an entry), and closes the app
  // only when there is nothing to go back to.
  override val handleBackNavigation: Boolean = true

  private var activeWebView: WebView? = null
  private var lastTopDp: Int = 0
  private var lastBottomDp: Int = 0

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    if (BuildConfig.DEBUG) {
      WebView.setWebContentsDebuggingEnabled(true)
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    activeWebView = webView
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
    webView.postDelayed({ applyInsets(webView, lastTopDp, lastBottomDp) }, 300)
    webView.postDelayed({ applyInsets(webView, lastTopDp, lastBottomDp) }, 1000)
  }

  override fun onResume() {
    super.onResume()
    activeWebView?.let { webView ->
      findViewById<View>(android.R.id.content)?.let { contentView ->
        ViewCompat.getRootWindowInsets(contentView)?.let { rootInsets ->
          updateInsets(webView, contentView, rootInsets)
        }
        ViewCompat.requestApplyInsets(contentView)
      }
      applyInsets(webView, lastTopDp, lastBottomDp)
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
    lastTopDp = round(topInsets.top / density).toInt()
    lastBottomDp = round(bottomInsets.bottom / density).toInt()
    applyInsets(webView, lastTopDp, lastBottomDp)
  }

  private fun applyInsets(webView: WebView, topDp: Int, bottomDp: Int) {
    webView.evaluateJavascript(
      "document.documentElement.style.setProperty('--native-inset-top', '${topDp}px');" +
        "document.documentElement.style.setProperty('--native-inset-bottom', '${bottomDp}px');",
      null
    )
  }
}
