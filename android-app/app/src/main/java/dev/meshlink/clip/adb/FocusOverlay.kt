package dev.meshlink.clip.adb

import android.content.Context
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.WindowManager

/**
 * Mode D helper: attaches an invisible 1×1 `TYPE_APPLICATION_OVERLAY` window that *can* take
 * input focus, runs [captureOnce]'s callback as soon as it is focused (clipboard reads are then
 * allowed), and removes itself (~30–60 ms). `FLAG_ALT_FOCUSABLE_IM` keeps the current app's
 * keyboard attached, and `FLAG_NOT_TOUCH_MODAL` lets touches outside the 1×1 px pass through.
 */
class FocusOverlay(private val context: Context) {
    private val mainHandler = Handler(Looper.getMainLooper())

    @Volatile
    private var busy = false

    /**
     * @param onFocused runs on the main thread while the overlay has focus.
     * @param onNoFocus runs if focus never arrived (some OEM builds); caller may fall back to a
     *   transparent activity.
     */
    fun captureOnce(onFocused: () -> Unit, onNoFocus: () -> Unit) {
        if (!Settings.canDrawOverlays(context)) {
            onNoFocus()
            return
        }
        mainHandler.post {
            if (busy) return@post
            busy = true
            val wm = context.getSystemService(Context.WINDOW_SERVICE) as WindowManager
            val params = WindowManager.LayoutParams(
                1,
                1,
                WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                // Touch-modal-off (not NOT_TOUCHABLE: untrusted non-touchable overlays are not
                // given focus on some builds); only the 1×1 px corner itself is touchable.
                WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or
                    WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM or
                    WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                PixelFormat.TRANSLUCENT
            ).apply {
                gravity = Gravity.TOP or Gravity.START
                title = "MeshLinkClipFocus"
            }

            var done = false
            val view = object : View(context) {
                override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
                    super.onWindowFocusChanged(hasWindowFocus)
                    if (hasWindowFocus && !done) {
                        done = true
                        runCatching { onFocused() }
                        // Never remove the window from inside its own focus callback:
                        // ViewRootImpl keeps using the view right after this returns.
                        val self = this
                        mainHandler.post {
                            runCatching { wm.removeView(self) }
                            busy = false
                        }
                    }
                }
            }

            val added = runCatching { wm.addView(view, params) }.isSuccess
            if (!added) {
                busy = false
                onNoFocus()
                return@post
            }
            mainHandler.postDelayed({
                if (!done) {
                    done = true
                    runCatching { wm.removeView(view) }
                    busy = false
                    onNoFocus()
                }
            }, FOCUS_TIMEOUT_MS)
        }
    }

    companion object {
        private const val FOCUS_TIMEOUT_MS = 400L
    }
}
