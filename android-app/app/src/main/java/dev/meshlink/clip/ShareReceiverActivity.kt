package dev.meshlink.clip

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import dev.meshlink.core.MeshIpc
import dev.meshlink.service.MeshService

/**
 * Mode B: Share Sheet target ("Copy to MeshLink") handling `ACTION_SEND` for text and images.
 */
class ShareReceiverActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleShare(intent)
        finish()
    }

    private fun handleShare(intent: Intent?) {
        if (intent?.action != Intent.ACTION_SEND) return
        val type = intent.type ?: return
        when {
            type.startsWith("text/") -> {
                val text = intent.getStringExtra(Intent.EXTRA_TEXT)
                if (!text.isNullOrEmpty()) {
                    startService(Intent(this, MeshService::class.java).apply {
                        action = MeshIpc.ACTION_SEND_CLIP_TEXT
                        putExtra(MeshIpc.EXTRA_TEXT, text)
                        putExtra(MeshIpc.EXTRA_EXPLICIT, true)
                    })
                    Toast.makeText(this, "Sent to your MeshLink devices", Toast.LENGTH_SHORT).show()
                }
            }
            type.startsWith("image/") -> {
                val uri: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                if (uri != null && ClipboardBridge(this).sendImageUri(uri, explicit = true)) {
                    Toast.makeText(this, "Image sent to your MeshLink devices", Toast.LENGTH_SHORT).show()
                }
            }
        }
    }
}
