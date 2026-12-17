package dev.meshlink.service

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.util.Size
import uniffi.meshlink_ffi.FfiFsEntry
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * Read-only view of this device's photos, videos and (full build) storage for paired devices.
 * Runs on the service IO thread. `MeshService` checks the user's sharing switch first.
 *
 * Wire paths: `photos`, `videos`, `img:<id>`, `vid:<id>`, `files`, `files/<relative path>`.
 */
class SharedFiles(private val context: Context) {

    data class Page(
        val entries: List<FfiFsEntry> = emptyList(),
        val more: Boolean = false,
        val error: String? = null,
    )

    private val storageRoot: File = Environment.getExternalStorageDirectory()

    private fun granted(vararg perms: String) =
        perms.any { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

    private fun canReadMedia(video: Boolean): Boolean = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> granted(
            if (video) Manifest.permission.READ_MEDIA_VIDEO else Manifest.permission.READ_MEDIA_IMAGES,
            Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED,
        )
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> granted(
            if (video) Manifest.permission.READ_MEDIA_VIDEO else Manifest.permission.READ_MEDIA_IMAGES,
        )
        else -> granted(Manifest.permission.READ_EXTERNAL_STORAGE)
    }

    private fun canReadStorage() =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && Environment.isExternalStorageManager()

    fun list(path: String, offset: Int, limit: Int): Page {
        val page = limit.coerceIn(1, 100)
        val start = offset.coerceAtLeast(0)
        return runCatching {
            when {
                path.isEmpty() -> roots()
                path == "photos" -> media(false, start, page)
                path == "videos" -> media(true, start, page)
                path == "files" || path.startsWith("files/") -> folder(path, start, page)
                else -> Page(error = "That folder isn't available.")
            }
        }.getOrElse { Page(error = "This device couldn't read that folder.") }
    }

    private fun dir(path: String, name: String) = FfiFsEntry(path, name, true, 0UL, 0UL, false)

    private fun roots(): Page {
        val out = mutableListOf(dir("photos", "Photos"), dir("videos", "Videos"))
        if (canReadStorage()) out += dir("files", "Internal storage")
        return Page(out)
    }

    private fun mediaUri(video: Boolean): Uri =
        if (video) MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        else MediaStore.Images.Media.EXTERNAL_CONTENT_URI

    private fun media(video: Boolean, offset: Int, limit: Int): Page {
        if (!canReadMedia(video)) {
            return Page(error = "Allow photo and video access for MeshLink on that device.")
        }
        val out = ArrayList<FfiFsEntry>(limit)
        var more = false
        context.contentResolver.query(
            mediaUri(video),
            arrayOf(
                MediaStore.MediaColumns._ID,
                MediaStore.MediaColumns.DISPLAY_NAME,
                MediaStore.MediaColumns.SIZE,
                MediaStore.MediaColumns.DATE_MODIFIED,
            ),
            null,
            null,
            "${MediaStore.MediaColumns.DATE_ADDED} DESC, ${MediaStore.MediaColumns._ID} DESC",
        )?.use { c ->
            var ok = c.moveToPosition(offset)
            while (ok && out.size < limit) {
                out += FfiFsEntry(
                    path = (if (video) "vid:" else "img:") + c.getLong(0),
                    name = c.getString(1) ?: "Untitled",
                    isDir = false,
                    size = c.getLong(2).coerceAtLeast(0L).toULong(),
                    modifiedUnixMs = (c.getLong(3).coerceAtLeast(0L) * 1000L).toULong(),
                    hasThumb = true,
                )
                ok = c.moveToNext()
            }
            more = ok
        }
        return Page(out, more)
    }

    private fun mediaItem(path: String): Uri? {
        val video = path.startsWith("vid:")
        if (!video && !path.startsWith("img:")) return null
        val id = path.substring(4).toLongOrNull()?.takeIf { it >= 0 } ?: return null
        return if (canReadMedia(video)) ContentUris.withAppendedId(mediaUri(video), id) else null
    }

    private fun storageFile(path: String): File? =
        if (canReadStorage()) resolveInside(storageRoot, path) else null

    private fun folder(path: String, offset: Int, limit: Int): Page {
        val folder = storageFile(path) ?: return Page(error = "That folder isn't available.")
        val all = (folder.listFiles() ?: return Page(error = "This device couldn't read that folder."))
            .mapNotNull { f -> "$path/${f.name}".let { p -> storageFile(p)?.let { p to it } } }
            .sortedWith(compareBy({ !it.second.isDirectory }, { it.second.name.lowercase() }))
        val page = all.drop(offset).take(limit).map { (p, f) ->
            FfiFsEntry(
                path = p,
                name = f.name,
                isDir = f.isDirectory,
                size = if (f.isDirectory) 0UL else f.length().toULong(),
                modifiedUnixMs = f.lastModified().coerceAtLeast(0L).toULong(),
                hasThumb = false,
            )
        }
        return Page(page, offset + page.size < all.size)
    }

    /** Open a shared file for sending: `(descriptor, name)`, or null if it isn't shared. */
    fun open(path: String): Pair<ParcelFileDescriptor, String>? = runCatching {
        val uri = mediaItem(path)
        if (uri != null) {
            val name = context.contentResolver.query(
                uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null,
            )?.use { if (it.moveToFirst()) it.getString(0) else null } ?: return null
            context.contentResolver.openFileDescriptor(uri, "r")?.let { it to name }
        } else {
            storageFile(path)?.takeIf { it.isFile }?.let {
                ParcelFileDescriptor.open(it, ParcelFileDescriptor.MODE_READ_ONLY) to it.name
            }
        }
    }.getOrNull()

    /** Small PNG preview (empty when there is none or it would be too big to send). */
    fun thumb(path: String): ByteArray = runCatching {
        val uri = mediaItem(path) ?: return ByteArray(0)
        val bmp = context.contentResolver.loadThumbnail(uri, Size(THUMB_PX, THUMB_PX), null)
        val scale = THUMB_PX.toFloat() / maxOf(bmp.width, bmp.height)
        val small = if (scale < 1f) {
            Bitmap.createScaledBitmap(
                bmp,
                (bmp.width * scale).toInt().coerceAtLeast(1),
                (bmp.height * scale).toInt().coerceAtLeast(1),
                true,
            )
        } else bmp
        val out = ByteArrayOutputStream()
        small.compress(Bitmap.CompressFormat.PNG, 100, out)
        if (small !== bmp) small.recycle()
        bmp.recycle()
        out.toByteArray().takeIf { it.size <= MAX_THUMB_BYTES } ?: ByteArray(0)
    }.getOrDefault(ByteArray(0))

    companion object {
        private const val THUMB_PX = 96
        private const val MAX_THUMB_BYTES = 48 * 1024

        /**
         * Resolve `files/...` strictly inside [root]: no `..`, hidden names, `Android` app data,
         * or links that lead outside.
         */
        fun resolveInside(root: File, path: String): File? {
            if (path != "files" && !path.startsWith("files/")) return null
            val parts = path.split('/').drop(1)
            if (parts.any { it.isEmpty() || it.startsWith(".") }) return null
            if (parts.firstOrNull()?.equals("Android", ignoreCase = true) == true) return null
            val base = root.canonicalFile
            val real = parts.fold(base) { f, p -> File(f, p) }.canonicalFile
            if (real != base && !real.path.startsWith(base.path + File.separator)) return null
            val inner = real.path.removePrefix(base.path).split(File.separatorChar).filter { it.isNotEmpty() }
            if (inner.any { it.startsWith(".") }) return null
            if (inner.firstOrNull()?.equals("Android", ignoreCase = true) == true) return null
            return real.takeIf { it.exists() }
        }
    }
}
