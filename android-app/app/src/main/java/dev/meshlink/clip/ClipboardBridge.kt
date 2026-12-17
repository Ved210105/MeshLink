package dev.meshlink.clip

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.PersistableBundle
import androidx.core.content.FileProvider
import dev.meshlink.core.MeshIpc
import dev.meshlink.service.MeshService
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.security.MessageDigest

/**
 * Reads & writes the Android system clipboard (ARCHITECTURE_PLAN.md §3.5–§3.6).
 *
 * - Incoming images are saved under `cacheDir/clip/<sha256>.<png|jpg>` (newest 10 kept so
 *   clipboard URIs stay valid) and written via `ClipData.newUri` + [ClipFileProvider], so
 *   Samsung Notes, WhatsApp, Chrome and Gmail paste them natively.
 * - Our own writes carry `EXTRA_IS_REMOTE_DEVICE` and the "MeshLink" label so they are never
 *   captured and echoed back.
 * - Reads honour `ClipDescription.EXTRA_IS_SENSITIVE` (password managers; AGENTS.md §4).
 */
class ClipboardBridge(private val context: Context) {
    private val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    private val clipDir = File(context.cacheDir, "clip").apply { mkdirs() }

    /** What was found on the clipboard when we had focus. */
    sealed class Captured {
        data class Text(val text: String) : Captured()
        data class Image(val uri: Uri) : Captured()
    }

    fun writeText(text: String, sensitive: Boolean = false) {
        val clip = ClipData.newPlainText(LABEL_TEXT, text)
        markRemote(clip, sensitive = sensitive)
        cm.setPrimaryClip(clip)
    }

    /** Store [bytes] (PNG or JPEG) in the clip cache without touching the clipboard. */
    fun cacheImageFile(bytes: ByteArray): File {
        val ext = if (isJpeg(bytes)) "jpg" else "png"
        val file = File(clipDir, "${sha256Hex(bytes)}.$ext")
        if (!file.exists()) file.writeBytes(bytes)
        file.setLastModified(System.currentTimeMillis())
        pruneOldClipFiles()
        return file
    }

    /** Persist [bytes] (PNG or JPEG) and put a `content://` URI for it on the clipboard. */
    fun writeImage(bytes: ByteArray): File {
        val file = cacheImageFile(bytes)
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.clip", file)
        val clip = ClipData.newUri(context.contentResolver, LABEL_IMAGE, uri)
        markRemote(clip)
        cm.setPrimaryClip(clip)
        return file
    }

    /**
     * Read the primary clip. Only works while one of our windows has input focus (or for the
     * default IME). Returns `null` for empty, sensitive, or MeshLink-originated clips.
     */
    fun readPrimaryClip(): Captured? {
        val clip = runCatching { cm.primaryClip }.getOrNull() ?: return null
        if (clip.itemCount == 0) return null
        val desc = clip.description
        val extras = desc.extras
        if (extras?.getBoolean(EXTRA_SENSITIVE, false) == true) return null
        if (extras?.getBoolean(EXTRA_REMOTE_DEVICE, false) == true) return null
        val label = desc.label?.toString()
        if (label == LABEL_TEXT || label == LABEL_IMAGE) return null

        val item = clip.getItemAt(0)
        val uri = item.uri
        if (uri != null) {
            val isImage = desc.hasMimeType("image/*") ||
                runCatching { context.contentResolver.getType(uri) }.getOrNull()
                    ?.startsWith("image/") == true
            if (isImage) return Captured.Image(uri)
        }
        val text = item.text?.toString()
            ?: runCatching { item.coerceToText(context)?.toString() }.getOrNull()
        return if (text.isNullOrEmpty()) null else Captured.Text(text)
    }

    /**
     * Load an image URI as PNG/JPEG/WebP bytes the mesh can carry. Other formats (HEIC, GIF,
     * BMP) are decoded once, downscaled to ≤ [MAX_DIMENSION] px, and re-encoded as PNG.
     */
    fun loadImageBytes(uri: Uri): ByteArray? {
        val raw = runCatching {
            context.contentResolver.openInputStream(uri)?.use { readCapped(it, MAX_IMAGE_BYTES) }
        }.getOrNull() ?: return null
        if (raw.isEmpty()) return null
        if (isPng(raw) || isJpeg(raw) || isWebp(raw)) return raw
        return runCatching {
            val source = ImageDecoder.createSource(java.nio.ByteBuffer.wrap(raw))
            val bmp = ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                val longest = maxOf(info.size.width, info.size.height)
                var sample = 1
                while (longest / sample > MAX_DIMENSION) sample *= 2
                decoder.setTargetSampleSize(sample)
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
            bmp.recycle()
            out.toByteArray()
        }.getOrNull()
    }

    /**
     * From an Activity in any process: read the clipboard (we have focus) and hand it to
     * `MeshService`. `explicit` = the user asked for it (tile / button), so repeats still go out.
     */
    fun captureAndSendPrimaryClip(explicit: Boolean = true): Boolean {
        return when (val c = readPrimaryClip()) {
            is Captured.Text -> {
                context.startService(Intent(context, MeshService::class.java).apply {
                    action = MeshIpc.ACTION_SEND_CLIP_TEXT
                    putExtra(MeshIpc.EXTRA_TEXT, c.text)
                    putExtra(MeshIpc.EXTRA_EXPLICIT, explicit)
                })
                true
            }
            is Captured.Image -> sendImageUri(c.uri, explicit)
            null -> false
        }
    }

    /** Hand an image URI to `MeshService` via a private cache file (Intent extras are size-capped). */
    fun sendImageUri(uri: Uri, explicit: Boolean = true): Boolean {
        val bytes = loadImageBytes(uri) ?: return false
        val tmp = File(clipDir, "out_${System.nanoTime()}.bin")
        tmp.writeBytes(bytes)
        context.startService(Intent(context, MeshService::class.java).apply {
            action = MeshIpc.ACTION_SEND_CLIP_IMAGE
            putExtra(MeshIpc.EXTRA_FILE_PATH, tmp.absolutePath)
            putExtra(MeshIpc.EXTRA_EXPLICIT, explicit)
        })
        return true
    }

    /** Mark our own writes: suppresses Android 14's "copied" preview and our echo capture. */
    private fun markRemote(clip: ClipData, sensitive: Boolean = false) {
        clip.description.extras = PersistableBundle().apply {
            putBoolean(EXTRA_REMOTE_DEVICE, true)
            if (sensitive) putBoolean(EXTRA_SENSITIVE, true)
        }
    }

    /**
     * Delete cached clipboard images. The newest file is kept because the image currently on
     * the system clipboard may still point at it (pasting must keep working).
     */
    fun clearCachedImages() {
        val files = clipDir.listFiles()?.sortedByDescending { it.lastModified() } ?: return
        files.drop(1).forEach { it.delete() }
    }

    private fun pruneOldClipFiles() {
        val files = clipDir.listFiles { f -> !f.name.startsWith("out_") }
            ?.sortedByDescending { it.lastModified() } ?: return
        if (files.size > MAX_CACHED_IMAGES) {
            files.drop(MAX_CACHED_IMAGES).forEach { it.delete() }
        }
        // Stale outbound temp files (service died before consuming them).
        val cutoff = System.currentTimeMillis() - 10 * 60_000L
        clipDir.listFiles { f -> f.name.startsWith("out_") && f.lastModified() < cutoff }
            ?.forEach { it.delete() }
    }

    companion object {
        const val LABEL_TEXT = "MeshLink"
        const val LABEL_IMAGE = "MeshLink image"
        /** `ClipDescription.EXTRA_IS_SENSITIVE` (API 33) as a literal for minSdk 29. */
        private const val EXTRA_SENSITIVE = "android.content.extra.IS_SENSITIVE"
        /** `ClipDescription.EXTRA_IS_REMOTE_DEVICE` (API 34) as a literal; older OSes ignore it. */
        private const val EXTRA_REMOTE_DEVICE = "android.content.extra.IS_REMOTE_DEVICE"
        private const val MAX_CACHED_IMAGES = 10
        private const val MAX_IMAGE_BYTES = 64 * 1024 * 1024
        private const val MAX_DIMENSION = 4096

        fun isPng(b: ByteArray) = b.size >= 8 && b[0] == 0x89.toByte() && b[1] == 'P'.code.toByte() &&
            b[2] == 'N'.code.toByte() && b[3] == 'G'.code.toByte()

        fun isJpeg(b: ByteArray) = b.size >= 3 && b[0] == 0xFF.toByte() && b[1] == 0xD8.toByte() &&
            b[2] == 0xFF.toByte()

        fun isWebp(b: ByteArray) = b.size >= 12 && String(b, 0, 4, Charsets.US_ASCII) == "RIFF" &&
            String(b, 8, 4, Charsets.US_ASCII) == "WEBP"

        private fun readCapped(input: InputStream, max: Int): ByteArray? {
            val out = ByteArrayOutputStream()
            val buf = ByteArray(64 * 1024)
            var total = 0
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > max) return null
                out.write(buf, 0, n)
            }
            return out.toByteArray()
        }

        fun sha256Hex(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256")
                .digest(bytes)
                .joinToString("") { "%02x".format(it) }
    }
}
