package dev.meshlink.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.os.PowerManager
import android.os.SystemClock
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import java.io.File
import java.util.concurrent.ConcurrentHashMap

/**
 * File-transfer side effects for `MeshService` (`:svc`): progress / done notifications, a
 * partial wake lock while any transfer runs (a phone with its screen off must not stall
 * mid-file), and moving verified downloads into the public `Download/MeshLink` folder.
 */
class FileTransfers(private val context: Context) {
    private val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    private val wakeLock = (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "MeshLink:fileTransfer")
        .apply { setReferenceCounted(false) }

    private data class Active(val name: String, val incoming: Boolean, var lastNotifyMs: Long)
    private val active = ConcurrentHashMap<String, Active>()

    /** Where the Rust engine writes incoming files before they are verified and published. */
    val stagingDir: File = File(context.filesDir, "incoming").apply { mkdirs() }

    init {
        nm.createNotificationChannel(
            NotificationChannel(CH_PROGRESS, "File transfers", NotificationManager.IMPORTANCE_LOW)
        )
        nm.createNotificationChannel(
            NotificationChannel(CH_DONE, "Received files", NotificationManager.IMPORTANCE_DEFAULT)
        )
    }

    private fun key(peer: String, fileId: ULong, incoming: Boolean) = "$peer/$fileId/$incoming"

    private fun notifId(k: String) = 4000 + (k.hashCode() and 0x3FFF)

    fun onProgress(peer: String, fileId: ULong, name: String, done: ULong, total: ULong, incoming: Boolean) {
        val k = key(peer, fileId, incoming)
        val a = active.getOrPut(k) { Active(name, incoming, 0L) }
        updateWakeLock()
        val now = SystemClock.elapsedRealtime()
        // Android drops notification updates beyond ~5/s per app: refresh at most once a second.
        if (now - a.lastNotifyMs < 1000L && done < total) return
        a.lastNotifyMs = now
        val pct = if (total == 0UL) 100 else ((done.toDouble() / total.toDouble()) * 100).toInt()
        val n = Notification.Builder(context, CH_PROGRESS)
            .setSmallIcon(if (incoming) android.R.drawable.stat_sys_download else android.R.drawable.stat_sys_upload)
            .setContentTitle(if (incoming) "Receiving $name" else "Sending $name")
            .setContentText("${human(done)} of ${human(total)}")
            .setProgress(100, pct, false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
        runCatching { nm.notify(notifId(k), n) }
    }

    fun onFinished(peer: String, fileId: ULong, incoming: Boolean) {
        val k = key(peer, fileId, incoming)
        active.remove(k)
        nm.cancel(notifId(k))
        updateWakeLock()
    }

    /**
     * Move a verified file from [stagingDir] into `Download/MeshLink` (MediaStore, no storage
     * permission needed) and post a "tap to open" notification. Runs on a background thread.
     */
    fun publishReceived(path: String, fromName: String): Uri? {
        val src = File(path)
        if (!src.exists()) return null
        val name = src.name
        val mime = MimeTypeMap.getSingleton()
            .getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, mime)
            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/MeshLink")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val uri = runCatching {
            resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
        }.getOrNull() ?: return null
        val copied = runCatching {
            resolver.openOutputStream(uri)?.use { out -> src.inputStream().use { it.copyTo(out, 256 * 1024) } }
            true
        }.getOrDefault(false)
        if (!copied) {
            runCatching { resolver.delete(uri, null, null) }
            return null
        }
        resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
        src.delete()

        val open = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, mime)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        val pi = PendingIntent.getActivity(
            context,
            uri.hashCode(),
            Intent.createChooser(open, "Open $name").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val n = Notification.Builder(context, CH_DONE)
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("Received $name")
            .setContentText("From $fromName · saved to Downloads/MeshLink")
            .setContentIntent(pi)
            .setAutoCancel(true)
            .build()
        runCatching { nm.notify(5000 + (uri.hashCode() and 0x3FFF), n) }
        return uri
    }

    fun notifyFailure(title: String, reason: String) {
        val n = Notification.Builder(context, CH_DONE)
            .setSmallIcon(android.R.drawable.stat_notify_error)
            .setContentTitle(title)
            .setContentText(reason)
            .setAutoCancel(true)
            .build()
        runCatching { nm.notify(5000 + (title.hashCode() and 0x3FFF), n) }
    }

    private fun updateWakeLock() {
        if (active.isEmpty()) {
            if (wakeLock.isHeld) runCatching { wakeLock.release() }
        } else if (!wakeLock.isHeld) {
            // Safety timeout: a transfer that never reports again cannot pin the CPU forever.
            runCatching { wakeLock.acquire(30 * 60_000L) }
        }
    }

    fun release() {
        active.clear()
        if (wakeLock.isHeld) runCatching { wakeLock.release() }
    }

    companion object {
        private const val CH_PROGRESS = "meshlink_transfers"
        private const val CH_DONE = "meshlink_received"

        fun human(bytes: ULong): String {
            val b = bytes.toDouble()
            return when {
                b >= 1 shl 30 -> String.format(java.util.Locale.US, "%.1f GB", b / (1 shl 30))
                b >= 1 shl 20 -> String.format(java.util.Locale.US, "%.1f MB", b / (1 shl 20))
                b >= 1 shl 10 -> String.format(java.util.Locale.US, "%.0f KB", b / (1 shl 10))
                else -> "$bytes B"
            }
        }
    }
}
