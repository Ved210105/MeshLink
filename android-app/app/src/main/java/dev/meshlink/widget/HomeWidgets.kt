package dev.meshlink.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.format.DateFormat
import android.util.Log
import dev.meshlink.service.MeshService
import java.io.File
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.max

/**
 * Home-screen widget refresh, in the `:svc` process.
 *
 * Event-driven: MeshService calls [requestRefresh] whenever its state changes. Bursts coalesce
 * into at most one redraw per [MIN_INTERVAL_MS] through a single one-shot main-thread post, and a
 * redraw whose content did not change sends nothing. With no state changes nothing is scheduled at
 * all (AGENTS.md §1 wakeup rule; `updatePeriodMillis` is 0).
 */
internal object HomeWidgets {
    private const val TAG = "HomeWidgets"
    private const val MIN_INTERVAL_MS = 1000L
    private const val COALESCE_MS = 250L

    private val main = Handler(Looper.getMainLooper())
    private val lock = Any()
    private var scheduled = false
    private var lastRunMs = 0L
    private var appContext: Context? = null

    /** What each widget shows now (main thread only): drives the cross-fade page and change check. */
    private data class Shown(val key: Int, val page: Int, val content: HomeContent)
    private val shown = HashMap<Int, Shown>()

    private val refreshRunnable = Runnable {
        val ctx = synchronized(lock) {
            scheduled = false
            lastRunMs = SystemClock.uptimeMillis()
            appContext
        } ?: return@Runnable
        refreshAll(ctx, force = false)
    }

    /** Thread-safe; schedules one coalesced redraw of every placed widget. */
    fun requestRefresh(ctx: Context) {
        synchronized(lock) {
            appContext = ctx.applicationContext
            if (scheduled) return
            scheduled = true
            val wait = max(COALESCE_MS, lastRunMs + MIN_INTERVAL_MS - SystemClock.uptimeMillis())
            main.postDelayed(refreshRunnable, wait)
        }
    }

    /** Main thread. [force] redraws even unchanged widgets (theme, text size or config changes). */
    fun refreshAll(ctx: Context, force: Boolean) {
        val mgr = AppWidgetManager.getInstance(ctx) ?: return
        val ids = runCatching { mgr.getAppWidgetIds(ComponentName(ctx, HomeWidgetProvider::class.java)) }
            .getOrNull() ?: return
        if (ids.isEmpty()) return
        update(ctx, mgr, ids, force)
    }

    /** Main thread. */
    fun update(ctx: Context, mgr: AppWidgetManager, ids: IntArray, force: Boolean) {
        val data = MeshService.instance?.widgetSnapshot() ?: HomeWidgetData.OFF
        val configs = HomeWidgetStore.load(ctx)
        val fmt = timeFormat(ctx)
        for (id in ids) {
            val cfg = configs[id] ?: HomeWidgetConfig()
            val content = HomeContentBuilder.build(cfg, data, fmt)
            val key = 31 * content.hashCode() + cfg.hashCode()
            val old = shown[id]
            if (!force && old?.key == key) continue
            val page = if (old == null) 0 else 1 - old.page
            val sent = runCatching {
                val rv = HomeWidgetRenderer.build(ctx, id, cfg, content, old?.content, page, sizeOf(mgr, id))
                mgr.updateAppWidget(id, rv)
            }
            if (sent.isSuccess) {
                shown[id] = Shown(key, page, content)
            } else {
                // Local log only, no content (AGENTS.md §4).
                Log.w(TAG, "Widget $id update failed: ${sent.exceptionOrNull()?.javaClass?.simpleName}")
            }
        }
    }

    fun forget(ids: IntArray) {
        ids.forEach { shown.remove(it) }
    }

    /** Portrait width × landscape-safe height in dp, for the pre-Android 12 breakpoint pick. */
    private fun sizeOf(mgr: AppWidgetManager, id: Int): Pair<Float, Float>? {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) return null
        val o = mgr.getAppWidgetOptions(id) ?: return null
        val w = o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)
        val h = o.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT)
        return if (w > 0 && h > 0) w.toFloat() to h.toFloat() else null
    }

    fun timeFormat(ctx: Context): HomeTimeFormat {
        val zone = ZoneId.systemDefault()
        val locale = Locale.getDefault()
        val clock = DateTimeFormatter.ofPattern(if (DateFormat.is24HourFormat(ctx)) "HH:mm" else "h:mm a", locale)
        val weekday = DateTimeFormatter.ofPattern("EEE", locale)
        val date = DateTimeFormatter.ofPattern("d MMM", locale)
        val today = LocalDate.now(zone)
        return HomeTimeFormat { ms ->
            if (ms <= 0L) return@HomeTimeFormat ""
            val t = Instant.ofEpochMilli(ms).atZone(zone)
            val day = t.toLocalDate()
            when {
                day == today -> clock.format(t)
                day.isAfter(today.minusDays(6)) && !day.isAfter(today) -> weekday.format(t)
                else -> date.format(t)
            }
        }
    }
}

/**
 * Per-widget looks, shared by the setup screen (UI process, writes) and the provider (`:svc`,
 * reads) through one small text file in app storage, replaced atomically. Read on every redraw
 * (a few hundred bytes, at most once a second) so the two processes never disagree.
 */
internal object HomeWidgetStore {
    private const val FILE = "home_widgets.txt"
    private val lock = Any()

    private fun file(ctx: Context) = File(ctx.filesDir, FILE)

    fun load(ctx: Context): Map<Int, HomeWidgetConfig> = synchronized(lock) {
        val f = file(ctx)
        if (!f.exists()) return emptyMap()
        HomeWidgetConfig.decodeAll(runCatching { f.readText() }.getOrNull())
    }

    fun get(ctx: Context, id: Int): HomeWidgetConfig? = load(ctx)[id]

    fun put(ctx: Context, id: Int, cfg: HomeWidgetConfig) = edit(ctx) { it[id] = cfg }

    fun remove(ctx: Context, ids: IntArray) = edit(ctx) { m -> ids.forEach { m.remove(it) } }

    /** Backup/restore hands the widgets new ids. */
    fun remap(ctx: Context, oldIds: IntArray, newIds: IntArray) = edit(ctx) { m ->
        val moved = oldIds.indices.mapNotNull { i -> m.remove(oldIds[i])?.let { newIds.getOrNull(i)?.to(it) } }
        moved.forEach { (id, cfg) -> m[id] = cfg }
    }

    private fun edit(ctx: Context, block: (MutableMap<Int, HomeWidgetConfig>) -> Unit) = synchronized(lock) {
        val m = load(ctx).toMutableMap()
        block(m)
        val f = file(ctx)
        runCatching {
            val tmp = File(f.parentFile, "$FILE.tmp")
            tmp.writeText(HomeWidgetConfig.encodeAll(m))
            if (!tmp.renameTo(f)) {
                f.writeText(HomeWidgetConfig.encodeAll(m))
                tmp.delete()
            }
        }
        Unit
    }
}
