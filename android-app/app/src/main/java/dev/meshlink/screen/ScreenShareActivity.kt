package dev.meshlink.screen

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import dev.meshlink.core.MeshIpc
import dev.meshlink.service.MeshService

/**
 * Translucent UI-process Activity that requests system `MediaProjection` consent and hands the
 * Binder token directly to `MeshService` (`:svc`) before finishing immediately.
 */
class ScreenShareActivity : ComponentActivity() {

    private val captureLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            runCatching {
                startService(Intent(this, MeshService::class.java).apply {
                    action = MeshIpc.ACTION_SCREEN_START_RESULT
                    putExtra(MeshIpc.EXTRA_RESULT_CODE, result.resultCode)
                    putExtra(MeshIpc.EXTRA_PROJECTION_DATA, data)
                })
            }
        }
        finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) {
            val mpm = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as? MediaProjectionManager
            if (mpm == null) {
                finish()
                return
            }
            runCatching {
                captureLauncher.launch(mpm.createScreenCaptureIntent())
            }.onFailure {
                finish()
            }
        }
    }
}
