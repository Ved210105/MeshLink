package dev.meshlink.clip

import android.content.Context
import android.database.ContentObserver
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import android.provider.MediaStore

/**
 * Mode C: watches `MediaStore.Images` for fresh screenshots (< 15 s old, fully written) under
 * `DCIM/Screenshots` or `Pictures/Screenshots` and hands them to [onScreenshotUri].
 * Queries run on a background thread, never the main thread.
 */
class ScreenshotObserver(
    private val context: Context,
    thread: HandlerThread,
    private val onScreenshotUri: (Uri) -> Unit,
) : ContentObserver(Handler(thread.looper)) {

    private var lastSentId: Long = -1L

    fun register() {
        context.contentResolver.registerContentObserver(
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
            true,
            this
        )
    }

    fun unregister() {
        runCatching { context.contentResolver.unregisterContentObserver(this) }
    }

    override fun onChange(selfChange: Boolean, uri: Uri?) {
        super.onChange(selfChange, uri)
        val projection = arrayOf(
            MediaStore.Images.Media._ID,
            MediaStore.Images.Media.RELATIVE_PATH,
            MediaStore.Images.Media.DATE_ADDED,
            MediaStore.Images.Media.IS_PENDING,
        )
        runCatching {
            context.contentResolver.query(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                projection,
                null,
                null,
                "${MediaStore.Images.Media.DATE_ADDED} DESC"
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return
                val id = cursor.getLong(0)
                val relPath = cursor.getString(1) ?: ""
                val addedSecs = cursor.getLong(2)
                val pending = cursor.getInt(3) != 0
                val nowSecs = System.currentTimeMillis() / 1000L
                if (pending || id == lastSentId || (nowSecs - addedSecs) > 15) return
                if (relPath.contains("Screenshots", ignoreCase = true)) {
                    lastSentId = id
                    onScreenshotUri(
                        Uri.withAppendedPath(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id.toString())
                    )
                }
            }
        }
    }
}
