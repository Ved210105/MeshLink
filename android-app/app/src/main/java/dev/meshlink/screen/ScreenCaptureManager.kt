package dev.meshlink.screen

import android.content.Context
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Handler
import android.os.SystemClock
import android.view.WindowManager
import java.io.ByteArrayOutputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.max
import kotlin.math.min

/**
 * Captures screen frames via Android's `MediaProjection` + `VirtualDisplay` + `ImageReader`
 * inside the isolated `:svc` process.
 *
 * - Scales down to max 720p while preserving screen aspect ratio.
 * - Throttles to ~6 FPS (min 160 ms between encoded frames).
 * - Immediately recycles transient Bitmaps and closes every `Image` in `finally` to keep `:svc`
 *   memory footprint minimal (AGENTS.md §1 & §4).
 * - Never imports Compose or `androidx.lifecycle`.
 */
class ScreenCaptureManager(
    context: Context,
    private val projection: MediaProjection,
    private val ioHandler: Handler,
    private val onFrame: (seq: Int, width: Int, height: Int, jpegBytes: ByteArray) -> Unit,
    private val onStopped: () -> Unit,
) {
    val width: Int
    val height: Int
    private val densityDpi: Int

    private val stopped = AtomicBoolean(false)
    private val seqCounter = AtomicInteger(0)
    private var lastFrameMs = 0L

    private var imageReader: ImageReader? = null
    private var virtualDisplay: VirtualDisplay? = null

    private val projectionCallback = object : MediaProjection.Callback() {
        override fun onStop() {
            stopInternal(notify = true)
        }
    }

    init {
        val (rawW, rawH, dpi) = queryDisplayMetrics(context)
        val (scaledW, scaledH) = computeCaptureSize(rawW, rawH)
        width = scaledW
        height = scaledH
        densityDpi = dpi
    }

    fun start(): Boolean {
        if (stopped.get()) return false
        return runCatching {
            val reader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
            imageReader = reader
            reader.setOnImageAvailableListener({ r -> onImageAvailable(r) }, ioHandler)

            // Android 14+ requires registering a MediaProjection.Callback BEFORE createVirtualDisplay.
            projection.registerCallback(projectionCallback, ioHandler)
            virtualDisplay = projection.createVirtualDisplay(
                "MeshLinkScreen",
                width,
                height,
                densityDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                reader.surface,
                null,
                ioHandler,
            )
            true
        }.getOrElse {
            stopInternal(notify = false)
            false
        }
    }

    fun stop() {
        stopInternal(notify = false)
    }

    private fun stopInternal(notify: Boolean) {
        if (!stopped.compareAndSet(false, true)) return
        runCatching { imageReader?.setOnImageAvailableListener(null, null) }
        runCatching { virtualDisplay?.release() }
        virtualDisplay = null
        runCatching { imageReader?.close() }
        imageReader = null
        runCatching { projection.unregisterCallback(projectionCallback) }
        runCatching { projection.stop() }
        if (notify) {
            onStopped()
        }
    }

    private fun onImageAvailable(reader: ImageReader) {
        if (stopped.get()) {
            runCatching { reader.acquireLatestImage()?.close() }
            return
        }
        val now = SystemClock.elapsedRealtime()
        if (now - lastFrameMs < MIN_FRAME_INTERVAL_MS) {
            runCatching { reader.acquireLatestImage()?.close() }
            return
        }

        val image = runCatching { reader.acquireLatestImage() }.getOrNull() ?: return
        var rawBmp: Bitmap? = null
        var croppedBmp: Bitmap? = null
        try {
            lastFrameMs = now
            val planes = image.planes
            if (planes.isEmpty()) return
            val plane = planes[0]
            val buffer = plane.buffer ?: return
            val pixelStride = plane.pixelStride
            val rowStride = plane.rowStride
            if (pixelStride <= 0) return

            val rowPadding = rowStride - pixelStride * width
            val paddedWidth = width + (rowPadding / pixelStride)
            rawBmp = Bitmap.createBitmap(paddedWidth, height, Bitmap.Config.ARGB_8888)
            rawBmp.copyPixelsFromBuffer(buffer)

            val encodeTarget = if (paddedWidth != width) {
                croppedBmp = Bitmap.createBitmap(rawBmp, 0, 0, width, height)
                rawBmp.recycle()
                rawBmp = null
                croppedBmp
            } else {
                rawBmp
            }

            val jpeg = encodeJpeg(encodeTarget) ?: return
            val seq = seqCounter.incrementAndGet()
            onFrame(seq, width, height, jpeg)
        } catch (_: Throwable) {
            // Transient capture error during rotation or projection teardown; ignore frame.
        } finally {
            croppedBmp?.recycle()
            rawBmp?.recycle()
            runCatching { image.close() }
        }
    }

    private fun encodeJpeg(bmp: Bitmap): ByteArray? {
        val baos = ByteArrayOutputStream(64 * 1024)
        if (!bmp.compress(Bitmap.CompressFormat.JPEG, QUALITY_DEFAULT, baos)) return null
        if (baos.size() > SOFT_MAX_BYTES) {
            baos.reset()
            if (!bmp.compress(Bitmap.CompressFormat.JPEG, QUALITY_FALLBACK, baos)) return null
        }
        if (baos.size() > HARD_MAX_BYTES) {
            baos.reset()
            if (!bmp.compress(Bitmap.CompressFormat.JPEG, QUALITY_MIN, baos)) return null
        }
        if (baos.size() > HARD_MAX_BYTES) return null
        return baos.toByteArray()
    }

    private fun queryDisplayMetrics(context: Context): Triple<Int, Int, Int> {
        val dm = context.resources.displayMetrics
        val dpi = dm.densityDpi.coerceAtLeast(160)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val wm = context.getSystemService(WindowManager::class.java)
            val bounds = wm?.maximumWindowMetrics?.bounds
            if (bounds != null && bounds.width() > 0 && bounds.height() > 0) {
                return Triple(bounds.width(), bounds.height(), dpi)
            }
        }
        val w = dm.widthPixels.coerceAtLeast(360)
        val h = dm.heightPixels.coerceAtLeast(640)
        return Triple(w, h, dpi)
    }

    private fun computeCaptureSize(rawW: Int, rawH: Int): Pair<Int, Int> {
        val longEdge = max(rawW, rawH).toFloat()
        val shortEdge = min(rawW, rawH).toFloat()
        val scale = min(1f, min(MAX_LONG_EDGE / longEdge, MAX_SHORT_EDGE / shortEdge))
        val w = ((rawW * scale).toInt() and 0x7FFF_FFFE).coerceAtLeast(2)
        val h = ((rawH * scale).toInt() and 0x7FFF_FFFE).coerceAtLeast(2)
        return w to h
    }

    companion object {
        const val TARGET_FPS = 6
        private const val MIN_FRAME_INTERVAL_MS = 160L
        private const val MAX_LONG_EDGE = 1280f
        private const val MAX_SHORT_EDGE = 720f
        private const val QUALITY_DEFAULT = 65
        private const val QUALITY_FALLBACK = 45
        private const val QUALITY_MIN = 30
        private const val SOFT_MAX_BYTES = 480 * 1024
        private const val HARD_MAX_BYTES = 512 * 1024
    }
}
