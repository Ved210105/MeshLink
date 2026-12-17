package dev.meshlink.clip

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.widget.Toast
import dev.meshlink.service.MeshService

/**
 * Sends files to paired devices (runs in `:svc`, next to the engine, so open file descriptors
 * go straight to Rust with no copying).
 *
 * - Share sheet: "Send to MeshLink devices" for any file type, one or many.
 * - In-app "Send Files": opens the system file picker ([EXTRA_PICK]).
 * [EXTRA_TARGET] = a device id, or absent for every connected device.
 */
class SendFilesActivity : Activity() {
    private var target: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        target = intent.getStringExtra(EXTRA_TARGET)
        when {
            intent.getBooleanExtra(EXTRA_PICK, false) && savedInstanceState == null -> {
                val pick = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                    putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                }
                runCatching { startActivityForResult(pick, REQ_PICK) }.onFailure { finish() }
            }
            intent.action == Intent.ACTION_SEND || intent.action == Intent.ACTION_SEND_MULTIPLE -> {
                send(sharedUris(intent))
                finish()
            }
            else -> finish()
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_PICK && resultCode == RESULT_OK && data != null) {
            val uris = buildList {
                data.data?.let { add(it) }
                val clip = data.clipData
                if (clip != null) for (i in 0 until clip.itemCount) clip.getItemAt(i).uri?.let { add(it) }
            }.distinct()
            send(uris)
        }
        finish()
    }

    private fun send(uris: List<Uri>) {
        val svc = MeshService.instance
        if (svc == null || uris.isEmpty()) {
            Toast.makeText(this, "MeshLink is starting — try again in a moment", Toast.LENGTH_SHORT).show()
            MeshService.start(this)
            return
        }
        var queued = 0
        for (uri in uris) {
            val name = displayName(uri)
            // detachFd hands ownership to Rust, which streams and closes it.
            val fd = runCatching { contentResolver.openFileDescriptor(uri, "r")?.detachFd() }.getOrNull()
            if (fd != null && svc.sendFileFd(target, fd, name)) queued++
        }
        val msg = when (queued) {
            0 -> "Couldn't read the selected file"
            1 -> "Sending 1 file…"
            else -> "Sending $queued files…"
        }
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }

    private fun displayName(uri: Uri): String {
        runCatching {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0)?.let { return it }
            }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "file"
    }

    private fun sharedUris(i: Intent): List<Uri> {
        val out = mutableListOf<Uri>()
        if (i.action == Intent.ACTION_SEND_MULTIPLE) {
            val list = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                i.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                i.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
            }
            list?.let { out.addAll(it) }
        } else {
            val u = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                i.getParcelableExtra(Intent.EXTRA_STREAM)
            }
            u?.let { out.add(it) }
        }
        return out
    }

    companion object {
        const val EXTRA_PICK = "pick"
        const val EXTRA_TARGET = "target"
        private const val REQ_PICK = 7
    }
}
