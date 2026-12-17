package dev.meshlink.notif

import android.app.Notification
import android.app.RemoteInput
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.BlendModeColorFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.os.Bundle
import android.os.SystemClock
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import dev.meshlink.core.MeshIpc
import dev.meshlink.core.MeshPrefs
import dev.meshlink.service.MeshService
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.ConcurrentHashMap

/**
 * Runs in `:svc` (same process as `MeshService`, so remote replies, quick actions, dismissal
 * sync, and call actions can reach it).
 *
 * On the Phone it mirrors all non-ongoing, non-system notifications to paired devices with
 * cached 64×64 PNG app icons (≤ 16 KiB), all quick actions (`RemoteInput` + buttons), and
 * dismissal sync, and caches `Notification.CallStyle` answer/decline `PendingIntent`s.
 * Never logs message bodies, OTPs, or phone numbers (AGENTS.md §4).
 */
class MeshNotificationListener : NotificationListenerService() {

    private val lastForwarded = ConcurrentHashMap<String, Pair<Int, Long>>()
    private val forwardedKeys = ConcurrentHashMap.newKeySet<String>()
    private val iconCacheLock = Any()
    private val iconCache = object : LinkedHashMap<String, ByteArray>(ICON_CACHE_MAX, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ByteArray>?): Boolean =
            size > ICON_CACHE_MAX
    }

    override fun onListenerConnected() {
        super.onListenerConnected()
        instance = this
        // Pre-warm app icons for currently active notifications so peers get them right away.
        runCatching {
            activeNotifications?.forEach { sbn ->
                if (sbn.packageName != packageName) {
                    activeNotifs[sbn.key] = sbn
                    if (packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)) {
                        ensureCachedIconFile(sbn.packageName, sbn.notification)
                    }
                }
            }
        }
    }

    override fun onListenerDisconnected() {
        if (instance === this) instance = null
        activeNotifs.clear()
        forwardedKeys.clear()
        super.onListenerDisconnected()
    }

    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        val item = sbn ?: return
        if (item.packageName == packageName) return
        val notif = item.notification ?: return
        activeNotifs[item.key] = item

        // Only the phone bridges its notifications; tablets are receivers/controllers.
        if (!packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)) return
        val mirrorEnabled = MeshService.instance?.isMirrorNotificationsEnabled()
            ?: MeshPrefs(this).mirrorNotifications
        if (!mirrorEnabled) return
        if (!shouldForward(item, notif)) return

        val extras = notif.extras
        val title = extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val text = (extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)
            ?: extras?.getCharSequence(Notification.EXTRA_TEXT)
            ?: extras?.getCharSequence(Notification.EXTRA_SUB_TEXT))?.toString().orEmpty()
        if (title.isEmpty() && text.isEmpty()) return

        // Apps re-post the same notification often; forward only real changes.
        val sig = (title + "\u0000" + text).hashCode()
        val now = SystemClock.elapsedRealtime()
        val prev = lastForwarded[item.key]
        if (prev != null && prev.first == sig && now - prev.second < 30_000L) return
        lastForwarded[item.key] = sig to now
        if (lastForwarded.size > 200) lastForwarded.clear()

        forwardedKeys.add(item.key)
        if (forwardedKeys.size > 256) forwardedKeys.clear()

        val appName = runCatching {
            val ai = packageManager.getApplicationInfo(item.packageName, 0)
            packageManager.getApplicationLabel(ai).toString()
        }.getOrDefault(item.packageName)

        val iconPath = ensureCachedIconFile(item.packageName, notif)?.absolutePath

        val actions = notif.actions.orEmpty()
        val titles = ArrayList(actions.map { it.title?.toString().orEmpty() })
        val isReply = BooleanArray(actions.size) { i ->
            actions[i].remoteInputs?.any { it.allowFreeFormInput } == true
        }

        runCatching {
            startService(Intent(this, MeshService::class.java).apply {
                action = MeshIpc.ACTION_NOTIF_POST
                putExtra(MeshIpc.EXTRA_NOTIF_KEY, item.key)
                putExtra(MeshIpc.EXTRA_APP_PKG, item.packageName)
                putExtra(MeshIpc.EXTRA_APP_NAME, appName)
                putExtra(MeshIpc.EXTRA_TITLE, title)
                putExtra(MeshIpc.EXTRA_TEXT, text)
                putStringArrayListExtra(MeshIpc.EXTRA_ACTION_TITLES, titles)
                putExtra(MeshIpc.EXTRA_ACTION_IS_REPLY, isReply)
                if (iconPath != null) putExtra(MeshIpc.EXTRA_ICON_PATH, iconPath)
            })
        }
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?) {
        val key = sbn?.key ?: return
        activeNotifs.remove(key)
        lastForwarded.remove(key)
        val wasForwarded = forwardedKeys.remove(key)
        if (wasForwarded && packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)) {
            runCatching {
                startService(Intent(this, MeshService::class.java).apply {
                    action = MeshIpc.ACTION_NOTIF_REMOVED
                    putExtra(MeshIpc.EXTRA_NOTIF_KEY, key)
                })
            }
        }
    }

    /** Dismiss a notification on this phone when a paired Desktop or Tablet swipes it away. */
    fun dismissNotification(key: String) {
        activeNotifs.remove(key)
        lastForwarded.remove(key)
        forwardedKeys.remove(key)
        runCatching { cancelNotification(key) }
    }

    /**
     * Returns cached `(packageName, filePath)` pairs for all icons known to the listener
     * (including currently active notifications) so `MeshService` can push them to a newly
     * connected Desktop or Tablet peer immediately.
     */
    fun cachedIconSnapshot(): List<Pair<String, String>> {
        val pkgs = LinkedHashSet<String>()
        synchronized(iconCacheLock) { pkgs.addAll(iconCache.keys) }
        for (sbn in activeNotifs.values) {
            if (sbn.packageName != packageName) {
                ensureCachedIconFile(sbn.packageName, sbn.notification)
                pkgs.add(sbn.packageName)
            }
        }
        val out = ArrayList<Pair<String, String>>(pkgs.size)
        for (pkg in pkgs) {
            val file = MeshIpc.notifIconFile(cacheDir, pkg)
            val cached = synchronized(iconCacheLock) { iconCache[pkg] }
            if (!file.exists() && cached != null) {
                writeAtomically(file, cached)
            }
            if (file.exists()) {
                out.add(pkg to file.absolutePath)
            }
        }
        return out
    }

    private fun ensureCachedIconFile(pkg: String, notif: Notification): File? {
        val outFile = MeshIpc.notifIconFile(cacheDir, pkg)
        val cached = synchronized(iconCacheLock) { iconCache[pkg] }
        if (cached != null) {
            if (!outFile.exists()) writeAtomically(outFile, cached)
            return if (outFile.exists()) outFile else null
        }

        val pngBytes = extractIconPng(pkg, notif) ?: return null
        synchronized(iconCacheLock) {
            iconCache[pkg] = pngBytes
        }
        return if (writeAtomically(outFile, pngBytes)) outFile else null
    }

    /**
     * Always tries to extract a crisp 64×64 PNG (≤ 16 KiB) for EVERY notification:
     * 1. `packageManager.getApplicationIcon(pkg)` if distinct from the generic Android default icon.
     * 2. `notif.getLargeIcon()?.loadDrawable(this)` (often high-res app/sender artwork).
     * 3. `notif.smallIcon?.loadDrawable(this)` rendered cleanly on an accent rounded badge.
     * 4. `packageManager.getApplicationIcon(pkg)` as a final fallback.
     */
    private fun extractIconPng(pkg: String, notif: Notification): ByteArray? {
        val defaultState = runCatching { packageManager.defaultActivityIcon.constantState }.getOrNull()
        val appDrawable = runCatching { packageManager.getApplicationIcon(pkg) }.getOrNull()
        val isGenericDefault = appDrawable != null && defaultState != null &&
            appDrawable.constantState == defaultState

        if (appDrawable != null && !isGenericDefault) {
            renderDrawableWithinBudget(appDrawable, withBadgeColor = null)?.let { return it }
        }

        val largeDrawable = runCatching { notif.getLargeIcon()?.loadDrawable(this) }.getOrNull()
        if (largeDrawable != null) {
            renderDrawableWithinBudget(largeDrawable, withBadgeColor = null)?.let { return it }
        }

        val smallDrawable = runCatching { notif.smallIcon?.loadDrawable(this) }.getOrNull()
        if (smallDrawable != null) {
            val badgeBg = if (notif.color != Notification.COLOR_DEFAULT) {
                notif.color or 0xFF000000.toInt()
            } else {
                0xFF0284C7.toInt()
            }
            renderDrawableWithinBudget(smallDrawable, withBadgeColor = badgeBg)?.let { return it }
        }

        if (appDrawable != null) {
            renderDrawableWithinBudget(appDrawable, withBadgeColor = null)?.let { return it }
        }
        return null
    }

    private fun renderDrawableWithinBudget(drawable: Drawable, withBadgeColor: Int?): ByteArray? {
        for (sizePx in intArrayOf(ICON_SIZE_PX, 48, 36)) {
            val bytes = renderDrawableToPng(drawable, sizePx, withBadgeColor) ?: continue
            if (bytes.size in 1..MAX_ICON_BYTES) return bytes
        }
        return null
    }

    private fun renderDrawableToPng(
        drawable: Drawable,
        sizePx: Int,
        withBadgeColor: Int?,
    ): ByteArray? {
        val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        return try {
            val canvas = Canvas(bmp)
            val d = drawable.constantState?.newDrawable(resources)?.mutate() ?: drawable.mutate()
            if (withBadgeColor != null) {
                val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = withBadgeColor }
                val radius = sizePx * 0.24f
                canvas.drawRoundRect(RectF(0f, 0f, sizePx.toFloat(), sizePx.toFloat()), radius, radius, paint)
                val inset = (sizePx * 0.20f).toInt()
                d.colorFilter = BlendModeColorFilter(Color.WHITE, BlendMode.SRC_IN)
                d.setBounds(inset, inset, sizePx - inset, sizePx - inset)
                d.draw(canvas)
            } else {
                d.setBounds(0, 0, sizePx, sizePx)
                d.draw(canvas)
            }
            val baos = ByteArrayOutputStream(4096)
            if (!bmp.compress(Bitmap.CompressFormat.PNG, 100, baos)) return null
            baos.toByteArray()
        } catch (_: Throwable) {
            null
        } finally {
            bmp.recycle()
        }
    }

    private fun writeAtomically(target: File, bytes: ByteArray): Boolean = runCatching {
        val dir = target.parentFile ?: return false
        if (!dir.exists()) dir.mkdirs()
        val tmp = File(dir, "${target.name}.${System.nanoTime()}.tmp")
        tmp.writeBytes(bytes)
        if (!tmp.renameTo(target)) {
            target.writeBytes(bytes)
            tmp.delete()
        }
        true
    }.getOrDefault(false)

    private fun shouldForward(sbn: StatusBarNotification, n: Notification): Boolean {
        if (sbn.packageName == "android" || sbn.packageName == "com.android.systemui") return false
        if (sbn.isOngoing) return false
        val flags = n.flags
        if (flags and Notification.FLAG_GROUP_SUMMARY != 0) return false
        if (flags and Notification.FLAG_FOREGROUND_SERVICE != 0) return false
        if (flags and Notification.FLAG_LOCAL_ONLY != 0) return false
        when (n.category) {
            Notification.CATEGORY_CALL, // handled by CallMonitor / CALL_STATE
            Notification.CATEGORY_PROGRESS,
            Notification.CATEGORY_SERVICE,
            Notification.CATEGORY_TRANSPORT,
            Notification.CATEGORY_SYSTEM,
            Notification.CATEGORY_STATUS -> return false
        }
        val ranking = Ranking()
        if (currentRanking?.getRanking(sbn.key, ranking) == true &&
            ranking.importance < android.app.NotificationManager.IMPORTANCE_LOW
        ) {
            return false
        }
        return true
    }

    /**
     * Send a reply/action from another device. If [actionIndex] does not point at a reply
     * action but [replyText] is given, the first `RemoteInput` action is used.
     */
    fun replyToNotification(key: String, actionIndex: Int, replyText: String?): Boolean {
        val sbn = activeNotifs[key] ?: return false
        val actions = sbn.notification.actions ?: return false
        var action = actions.getOrNull(actionIndex)
        if (!replyText.isNullOrEmpty() && action?.remoteInputs.isNullOrEmpty()) {
            action = actions.firstOrNull { !it.remoteInputs.isNullOrEmpty() }
        }
        val target = action ?: return false
        val pi = target.actionIntent ?: return false

        val remoteInputs = target.remoteInputs
        return runCatching {
            if (!replyText.isNullOrEmpty() && !remoteInputs.isNullOrEmpty()) {
                val fillIn = Intent()
                val bundle = Bundle().apply {
                    for (ri in remoteInputs) {
                        putCharSequence(ri.resultKey, replyText)
                    }
                }
                RemoteInput.addResultsToIntent(remoteInputs, fillIn, bundle)
                pi.send(this, 0, fillIn)
            } else {
                pi.send()
            }
            true
        }.getOrDefault(false)
    }

    /**
     * Primary call control path: find the active `Notification.CATEGORY_CALL` notification
     * (e.g. Samsung Phone / Google Dialer `CallStyle`) and invoke its Answer or Decline action.
     */
    fun triggerCallNotificationAction(answer: Boolean): Boolean {
        val callSbn = activeNotifs.values.firstOrNull {
            it.notification.category == Notification.CATEGORY_CALL
        } ?: return false
        val actions = callSbn.notification.actions ?: return false
        val target = actions.firstOrNull { act ->
            val label = act.title?.toString()?.lowercase().orEmpty()
            if (answer) {
                label.contains("answer") || label.contains("accept")
            } else {
                label.contains("decline") || label.contains("reject") ||
                    label.contains("hang up") || label.contains("hangup") ||
                    label.contains("end")
            }
        } ?: return false
        val pi = target.actionIntent ?: return false

        return runCatching {
            pi.send()
            true
        }.getOrDefault(false)
    }

    companion object {
        private const val ICON_SIZE_PX = 64
        private const val MAX_ICON_BYTES = 16_384
        private const val ICON_CACHE_MAX = 64

        @Volatile
        var instance: MeshNotificationListener? = null
            private set

        private val activeNotifs = ConcurrentHashMap<String, StatusBarNotification>()
    }
}
