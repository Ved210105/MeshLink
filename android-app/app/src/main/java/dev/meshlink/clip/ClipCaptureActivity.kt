package dev.meshlink.clip

import android.app.Activity
import android.os.Bundle
import dev.meshlink.service.MeshService

/**
 * Translucent, no-history activity (runs in `:svc`). Reads the system clipboard as soon as it
 * gains window focus (< 100 ms) and finishes immediately.
 *
 * - Mode A: launched by [ClipTileService] (explicit user push).
 * - Mode D fallback: launched by `MeshService` when the focus overlay could not get focus.
 */
class ClipCaptureActivity : Activity() {
    private var captured = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        overridePendingTransition(0, 0)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && !captured) {
            captured = true
            val explicit = !intent.getBooleanExtra(EXTRA_SILENT, false)
            val svc = MeshService.instance
            if (svc != null) {
                svc.captureFocusedClipboard(explicit)
            } else {
                ClipboardBridge(this).captureAndSendPrimaryClip(explicit)
            }
            finish()
            overridePendingTransition(0, 0)
        }
    }

    companion object {
        const val EXTRA_SILENT = "silent"
    }
}
