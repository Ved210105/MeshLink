package dev.meshlink.clip.adb

import android.Manifest
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import java.io.BufferedReader
import java.io.InputStreamReader
import kotlin.concurrent.thread

/**
 * Mode D (opt-in ADB helper): silent background clipboard capture (ARCHITECTURE_PLAN.md §3.6).
 *
 * How it works:
 * 1. `MeshService` keeps a `ClipboardManager.OnPrimaryClipChangedListener` registered. When any
 *    other app copies, `ClipboardService` refuses to notify us (we are in the background) and
 *    logs `Denying clipboard access to dev.meshlink`.
 * 2. One long-lived `logcat` child process (blocking read, zero polling) sees that line and
 *    calls [onClipChanged]; the service then briefly takes focus ([FocusOverlay]) to read it.
 *
 * Requires `READ_LOGS` (granted by `tools/adb-helper.sh`) and "Display over other apps".
 * Android 13+ additionally asks the user once per logcat process ("Allow access to all device
 * logs?"); that prompt can only appear while MeshLink is on screen, so the service restarts
 * the watcher whenever the UI becomes visible and [probe]s that it really receives system logs.
 */
class LogcatClipWatcher(
    private val context: Context,
    private val onClipChanged: () -> Unit,
    private val onStatusChanged: (Status) -> Unit,
) {
    enum class Status(val label: String) {
        NO_LOG_GRANT("Off — run tools/adb-helper.sh once to grant READ_LOGS"),
        NO_OVERLAY("Off — allow \"Display over other apps\" for MeshLink"),
        STARTING("Starting…"),
        UNVERIFIED("Running (verifying when MeshLink is in the background)"),
        ACTIVE("Active — every copy syncs automatically"),
        NEEDS_CONSENT("Paused — open MeshLink and tap \"Allow\" on the device-logs prompt"),
    }

    @Volatile
    var status: Status = Status.STARTING
        private set

    @Volatile
    private var proc: Process? = null

    @Volatile
    private var generation = 0

    /** Non-zero while a [probe] waits for its own denial line. */
    @Volatile
    private var probeDeadline = 0L

    @Volatile
    private var lastTriggerMs = 0L

    @Volatile
    private var startInFlight = false

    /** Set by the service: is a MeshLink activity on screen right now? */
    @Volatile
    var uiVisible = false

    /** Whether the current logcat was started while MeshLink was on screen (prompt possible). */
    @Volatile
    private var startedVisible = false

    @Volatile
    private var startedAt = 0L

    /**
     * True while Android's "allow device logs" prompt may still be waiting for the user: the
     * watcher was started with MeshLink on screen less than [CONSENT_WINDOW_MS] ago.
     */
    val consentMayBePending: Boolean
        get() = startedVisible && proc?.isAlive == true &&
            SystemClock.elapsedRealtime() - startedAt < CONSENT_WINDOW_MS

    /** Ignore clipboard-change lines until this time (we just wrote a remote clip ourselves). */
    @Volatile
    var suppressUntilMs = 0L

    private val handler = Handler(Looper.getMainLooper())
    private val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    private val pkg = context.packageName

    fun hasLogGrant(): Boolean =
        context.checkSelfPermission(Manifest.permission.READ_LOGS) == PackageManager.PERMISSION_GRANTED

    fun hasOverlayGrant(): Boolean = Settings.canDrawOverlays(context)

    /** Start (or restart a dead/unconsented) logcat watcher if the grants are present. */
    @Synchronized
    fun ensureRunning(forceRestart: Boolean = false) {
        if (!hasLogGrant()) {
            stopProcess()
            setStatus(Status.NO_LOG_GRANT)
            return
        }
        if (!hasOverlayGrant()) {
            stopProcess()
            setStatus(Status.NO_OVERLAY)
            return
        }
        val alive = proc?.isAlive == true
        if (!forceRestart && startInFlight) return // a start is already in flight
        if (alive && !forceRestart && status != Status.NEEDS_CONSENT) return
        if (!canPromptNow()) {
            // Android 13+ refuses log access to background apps without asking, and then
            // remembers that refusal for ~60 s (so even opening MeshLink right after would
            // get no prompt). Wait for the UI instead and tell the user.
            if (!alive) setStatus(Status.NEEDS_CONSENT)
            return
        }
        restart()
    }

    /**
     * MeshLink came on screen: the only moment Android can show its log-access prompt.
     * Restart a watcher that is dead, or that was refused in the background, but never one that
     * was just started on screen (its prompt may be open right now).
     */
    @Synchronized
    fun onUiVisible() {
        if (!hasLogGrant() || !hasOverlayGrant()) {
            ensureRunning()
            return
        }
        if (startInFlight) return
        val alive = proc?.isAlive == true
        // Started off-screen (boot / update) and not yet proven: Android refuses background
        // log access, so restart now while the prompt can be shown.
        val refusedInBackground = !startedVisible &&
            (status == Status.NEEDS_CONSENT || status == Status.UNVERIFIED)
        val staleRefusal = status == Status.NEEDS_CONSENT && startedVisible &&
            SystemClock.elapsedRealtime() - startedAt >= CONSENT_WINDOW_MS
        if (!alive || refusedInBackground || staleRefusal) restart()
    }

    /**
     * Verify full log access: read the clipboard while unfocused, which makes `ClipboardService`
     * log a denial for our package. Only meaningful while no MeshLink window has focus.
     */
    fun probe() {
        if (proc?.isAlive != true) return
        if (status == Status.ACTIVE) return
        if (uiVisible) return // reads are allowed while we are focused: no denial line to see
        probeDeadline = SystemClock.elapsedRealtime() + PROBE_TIMEOUT_MS
        handler.post { runCatching { cm.primaryClip } }
        handler.postDelayed({
            if (probeDeadline != 0L) {
                probeDeadline = 0L
                Log.w(TAG, "silent clipboard probe got no system log line; log consent missing")
                // A watcher started on screen keeps running: the user may still tap "Allow",
                // and the next probe (or any real copy) then upgrades it to ACTIVE.
                if (!startedVisible) stopProcess()
                setStatus(Status.NEEDS_CONSENT)
            }
        }, PROBE_TIMEOUT_MS + 200L)
    }

    @Synchronized
    fun stop() {
        stopProcess()
    }

    private fun restart() {
        stopProcess()
        val gen = ++generation
        startInFlight = true
        startedVisible = uiVisible || isUiProcessForeground()
        startedAt = SystemClock.elapsedRealtime()
        setStatus(Status.STARTING)
        thread(name = "meshlink-logcat-clip", isDaemon = true) { runLogcat(gen) }
    }

    private fun runLogcat(gen: Int) {
        val now = System.currentTimeMillis()
        // Only lines from now on: an old denial in the ring buffer must not trigger a capture.
        val since = String.format(java.util.Locale.US, "%d.%03d", now / 1000, now % 1000)
        val p = runCatching {
            ProcessBuilder("logcat", "-v", "brief", "-T", since, "ClipboardService:E", "*:S")
                .redirectErrorStream(true)
                .start()
        }.getOrNull()
        if (gen == generation) startInFlight = false
        if (p == null) {
            if (gen == generation) setStatus(Status.NEEDS_CONSENT)
            return
        }
        if (gen != generation) {
            // Superseded while starting: never leave an orphan logcat behind.
            p.destroy()
            return
        }
        proc = p
        if (gen == generation) setStatus(Status.UNVERIFIED)
        runCatching {
            BufferedReader(InputStreamReader(p.inputStream)).use { reader ->
                while (gen == generation) {
                    val line = reader.readLine() ?: break
                    if (!matchesClipboardDenial(line, pkg)) continue
                    if (probeDeadline != 0L) {
                        probeDeadline = 0L
                        setStatus(Status.ACTIVE)
                        continue
                    }
                    if (status != Status.ACTIVE) setStatus(Status.ACTIVE)
                    val nowMs = SystemClock.elapsedRealtime()
                    if (nowMs < suppressUntilMs) continue
                    if (nowMs - lastTriggerMs < RATE_LIMIT_MS) continue
                    lastTriggerMs = nowMs
                    handler.post { onClipChanged() }
                }
            }
        }
        if (gen == generation) {
            proc = null
            // logcat exited on its own (killed, or log access withdrawn): try again shortly.
            handler.postDelayed({ if (gen == generation) ensureRunning() }, RESTART_DELAY_MS)
        }
    }

    /** The log-access prompt can only be shown (and access granted) while MeshLink is on screen. */
    private fun canPromptNow(): Boolean =
        android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU ||
            uiVisible || isUiProcessForeground()

    /** Our UI process is in the foreground (covers the service starting before UI_VISIBLE). */
    private fun isUiProcessForeground(): Boolean {
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as android.app.ActivityManager
        return am.runningAppProcesses.orEmpty().any {
            it.processName == pkg &&
                it.importance == android.app.ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
        }
    }

    private fun stopProcess() {
        generation++
        probeDeadline = 0L
        proc?.destroy()
        proc = null
    }

    private fun setStatus(s: Status) {
        if (status == s) return
        status = s
        Log.i(TAG, "silent clipboard: ${s.name}")
        handler.post { onStatusChanged(s) }
    }

    companion object {
        private const val TAG = "MeshSilentClip"
        private const val RATE_LIMIT_MS = 400L
        private const val PROBE_TIMEOUT_MS = 2500L
        private const val RESTART_DELAY_MS = 5000L
        private const val CONSENT_WINDOW_MS = 60_000L

        /**
         * Matches AOSP & One UI `ClipboardService` background-denial log lines.
         * Covered by unit tests (`LogcatClipWatcherTest`).
         */
        val DENY_REGEX = Regex(
            """Denying clipboard access to\s+([a-zA-Z0-9._]+)""",
            RegexOption.IGNORE_CASE
        )

        fun matchesClipboardDenial(line: String, packageName: String): Boolean {
            val match = DENY_REGEX.find(line) ?: return false
            return match.groupValues[1].trimEnd(',', '.') == packageName
        }
    }
}
