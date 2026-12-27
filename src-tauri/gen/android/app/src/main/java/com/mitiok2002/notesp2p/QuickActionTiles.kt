package com.mitiok2002.notesp2p

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

abstract class BaseQuickActionTileService(
  private val intentAction: String,
  private val requestCode: Int,
) : TileService() {

  override fun onStartListening() {
    super.onStartListening()
    qsTile?.let {
      it.state = Tile.STATE_INACTIVE
      it.updateTile()
    }
  }

  override fun onClick() {
    super.onClick()
    unlockAndRun {
      launchQuickAction()
    }
  }

  private fun launchQuickAction() {
    val intent = Intent(this, MainActivity::class.java).apply {
      action = intentAction
      flags = Intent.FLAG_ACTIVITY_NEW_TASK or
        Intent.FLAG_ACTIVITY_CLEAR_TOP or
        Intent.FLAG_ACTIVITY_SINGLE_TOP
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      val pendingIntent = PendingIntent.getActivity(
        this,
        requestCode,
        intent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
      startActivityAndCollapse(pendingIntent)
    } else {
      @Suppress("DEPRECATION")
      startActivityAndCollapse(intent)
    }
  }
}

class NewNoteTileService : BaseQuickActionTileService(MainActivity.ACTION_NEW_NOTE, 1001)

class VoiceNoteTileService : BaseQuickActionTileService(MainActivity.ACTION_VOICE_NOTE, 1002)
