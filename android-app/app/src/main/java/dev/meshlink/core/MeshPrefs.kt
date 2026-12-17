package dev.meshlink.core

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONObject
import java.io.File

/**
 * Persistent MeshLink user preferences shared cleanly across UI and `:svc` processes.
 *
 * Uses `SharedPreferences` as the primary store and mirrors writes to an atomic JSON snapshot
 * (`filesDir/meshlink_prefs.json`) so the isolated `:svc` process and killable UI process never
 * read stale in-memory `SharedPreferences` caches across process boundaries.
 * Never imports Compose or `androidx.lifecycle` (AGENTS.md §4).
 */
class MeshPrefs(context: Context) {

    data class Snapshot(
        val themeMode: String = THEME_SYSTEM,
        val connectionsPaused: Boolean = false,
        val mirrorNotifications: Boolean = true,
        val syncClipboard: Boolean = true,
        val playRingSound: Boolean = true,
        /** Let paired devices browse and download (read-only). */
        val shareFiles: Boolean = false,
    )

    private val appContext = context.applicationContext
    private val prefs: SharedPreferences =
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    private val mirrorFile = File(appContext.filesDir, MIRROR_FILE_NAME)

    var themeMode: String
        get() = normalizeTheme(loadSnapshot().themeMode)
        set(value) = update(loadSnapshot().copy(themeMode = normalizeTheme(value)))

    var connectionsPaused: Boolean
        get() = loadSnapshot().connectionsPaused
        set(value) = update(loadSnapshot().copy(connectionsPaused = value))

    var mirrorNotifications: Boolean
        get() = loadSnapshot().mirrorNotifications
        set(value) = update(loadSnapshot().copy(mirrorNotifications = value))

    var syncClipboard: Boolean
        get() = loadSnapshot().syncClipboard
        set(value) = update(loadSnapshot().copy(syncClipboard = value))

    var playRingSound: Boolean
        get() = loadSnapshot().playRingSound
        set(value) = update(loadSnapshot().copy(playRingSound = value))

    /** Read the freshest snapshot (prefers atomic disk mirror for cross-process consistency). */
    fun loadSnapshot(): Snapshot {
        val fromDisk = readMirrorFile()
        if (fromDisk != null) return fromDisk
        return Snapshot(
            themeMode = normalizeTheme(prefs.getString(KEY_THEME_MODE, THEME_SYSTEM)),
            connectionsPaused = prefs.getBoolean(KEY_CONNECTIONS_PAUSED, false),
            mirrorNotifications = prefs.getBoolean(KEY_MIRROR_NOTIFICATIONS, true),
            syncClipboard = prefs.getBoolean(KEY_SYNC_CLIPBOARD, true),
            playRingSound = prefs.getBoolean(KEY_PLAY_RING_SOUND, true),
            shareFiles = prefs.getBoolean(KEY_SHARE_FILES, false),
        )
    }

    /** Atomically persist all preferences to both SharedPreferences and the disk mirror. */
    fun update(snapshot: Snapshot) {
        val normalized = snapshot.copy(themeMode = normalizeTheme(snapshot.themeMode))
        prefs.edit()
            .putString(KEY_THEME_MODE, normalized.themeMode)
            .putBoolean(KEY_CONNECTIONS_PAUSED, normalized.connectionsPaused)
            .putBoolean(KEY_MIRROR_NOTIFICATIONS, normalized.mirrorNotifications)
            .putBoolean(KEY_SYNC_CLIPBOARD, normalized.syncClipboard)
            .putBoolean(KEY_PLAY_RING_SOUND, normalized.playRingSound)
            .putBoolean(KEY_SHARE_FILES, normalized.shareFiles)
            .apply()
        writeMirrorFile(normalized)
    }

    private fun readMirrorFile(): Snapshot? {
        if (!mirrorFile.exists()) return null
        return runCatching {
            val obj = JSONObject(mirrorFile.readText(Charsets.UTF_8))
            Snapshot(
                themeMode = normalizeTheme(obj.optString(KEY_THEME_MODE, THEME_SYSTEM)),
                connectionsPaused = obj.optBoolean(KEY_CONNECTIONS_PAUSED, false),
                mirrorNotifications = obj.optBoolean(KEY_MIRROR_NOTIFICATIONS, true),
                syncClipboard = obj.optBoolean(KEY_SYNC_CLIPBOARD, true),
                playRingSound = obj.optBoolean(KEY_PLAY_RING_SOUND, true),
                shareFiles = obj.optBoolean(KEY_SHARE_FILES, false),
            )
        }.getOrNull()
    }

    private fun writeMirrorFile(snapshot: Snapshot) {
        runCatching {
            val obj = JSONObject().apply {
                put(KEY_THEME_MODE, snapshot.themeMode)
                put(KEY_CONNECTIONS_PAUSED, snapshot.connectionsPaused)
                put(KEY_MIRROR_NOTIFICATIONS, snapshot.mirrorNotifications)
                put(KEY_SYNC_CLIPBOARD, snapshot.syncClipboard)
                put(KEY_PLAY_RING_SOUND, snapshot.playRingSound)
                put(KEY_SHARE_FILES, snapshot.shareFiles)
            }
            val dir = mirrorFile.parentFile
            if (dir != null && !dir.exists()) dir.mkdirs()
            val tmp = File(mirrorFile.parentFile, "${mirrorFile.name}.${System.nanoTime()}.tmp")
            tmp.writeText(obj.toString(), Charsets.UTF_8)
            if (!tmp.renameTo(mirrorFile)) {
                mirrorFile.writeText(obj.toString(), Charsets.UTF_8)
                tmp.delete()
            }
        }
    }

    companion object {
        const val PREFS_NAME = "meshlink_prefs"
        private const val MIRROR_FILE_NAME = "meshlink_prefs.json"

        const val THEME_SYSTEM = "system"
        const val THEME_LIGHT = "light"
        const val THEME_DARK = "dark"

        const val KEY_THEME_MODE = "themeMode"
        const val KEY_CONNECTIONS_PAUSED = "connectionsPaused"
        const val KEY_MIRROR_NOTIFICATIONS = "mirrorNotifications"
        const val KEY_SYNC_CLIPBOARD = "syncClipboard"
        const val KEY_PLAY_RING_SOUND = "playRingSound"
        const val KEY_SHARE_FILES = "shareFiles"

        fun normalizeTheme(raw: String?): String = when (raw) {
            THEME_LIGHT -> THEME_LIGHT
            THEME_DARK -> THEME_DARK
            else -> THEME_SYSTEM
        }
    }
}
