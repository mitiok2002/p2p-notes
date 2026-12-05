package com.mitiok2002.notesp2p

import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  // System Back walks the webview history (opening a note pushes an entry), and closes the app
  // only when there is nothing to go back to.
  override val handleBackNavigation: Boolean = true

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }
}
