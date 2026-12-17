package dev.meshlink.widget

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.util.SizeF
import android.util.TypedValue
import android.view.View
import android.widget.RemoteViews
import dev.meshlink.R
import dev.meshlink.clip.ClipCaptureActivity
import dev.meshlink.clip.SendFilesActivity
import dev.meshlink.core.MeshIpc
import dev.meshlink.service.MeshService
import dev.meshlink.ui.MainActivity

/**
 * Maps [HomeContent] onto the generated `widget_*` layouts.
 *
 * Every layout has a two-page [android.widget.ViewFlipper]. New content goes into the hidden page
 * and the flipper switches to it, so the launcher cross-fades old → new with a slight overshoot
 * (`anim/widget_fade_in` / `widget_fade_out`). Views are recycled across breakpoints that share a
 * layout, so every property a breakpoint might change is set explicitly every time.
 */
internal object HomeWidgetRenderer {
    private const val SOFT_ALPHA = 0x2E
    private const val TINT_ALPHA = 0x33
    private const val ON_COLOR_SOFT_ALPHA = 0x40
    private const val WHITE = 0xFFFFFFFF.toInt()

    // PendingIntent request codes: widgetId × 64 + page × 32 + slot (root 0, actions 1–4, rows 8–15).
    private const val SLOT_ROOT = 0
    private const val SLOT_ACTION = 1
    private const val SLOT_ROW = 8

    /**
     * Full RemoteViews for a placed widget. On Android 12+ this is a size map, so the launcher
     * picks the breakpoint itself (and re-picks on resize without asking us); older versions get
     * the breakpoint for the size in [sizeDp].
     */
    fun build(
        ctx: Context,
        widgetId: Int,
        cfg: HomeWidgetConfig,
        content: HomeContent,
        previous: HomeContent?,
        page: Int,
        sizeDp: Pair<Float, Float>?,
    ): RemoteViews {
        val specs = HomeSpec.table(ctx.resources.configuration.fontScale)
        val target = Target(widgetId, interactive = true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val map = LinkedHashMap<SizeF, RemoteViews>()
            for (spec in specs) {
                map[SizeF(spec.minW, spec.minH)] = one(ctx, target, cfg, content, previous, page, spec)
            }
            return RemoteViews(map)
        }
        val (w, h) = sizeDp ?: (110f to 110f)
        return one(ctx, target, cfg, content, previous, page, HomeSpec.pick(specs, w, h))
    }

    /** Non-interactive RemoteViews for the setup screen's live preview. */
    fun preview(ctx: Context, cfg: HomeWidgetConfig, content: HomeContent, previous: HomeContent?, page: Int, spec: HomeSpec): RemoteViews =
        one(ctx, Target(0, interactive = false), cfg, content, previous, page, spec)

    fun layoutRes(layout: HomeLayout, onColor: Boolean): Int = when (layout) {
        HomeLayout.S -> if (onColor) R.layout.widget_s_on_color else R.layout.widget_s
        HomeLayout.M -> if (onColor) R.layout.widget_m_on_color else R.layout.widget_m
        HomeLayout.L -> if (onColor) R.layout.widget_l_on_color else R.layout.widget_l
        HomeLayout.LT -> if (onColor) R.layout.widget_lt_on_color else R.layout.widget_lt
        HomeLayout.XL -> if (onColor) R.layout.widget_xl_on_color else R.layout.widget_xl
        HomeLayout.XLT -> if (onColor) R.layout.widget_xlt_on_color else R.layout.widget_xlt
    }

    private data class Target(val widgetId: Int, val interactive: Boolean)

    private fun one(
        ctx: Context,
        target: Target,
        cfg: HomeWidgetConfig,
        content: HomeContent,
        previous: HomeContent?,
        page: Int,
        spec: HomeSpec,
    ): RemoteViews {
        val onColor = cfg.surface == HomeSurface.GRADIENT
        val rv = RemoteViews(ctx.packageName, layoutRes(spec.layout, onColor))
        val night = isNight(ctx)
        val hue = content.hue ?: cfg.resolvedHue
        applySurface(rv, cfg.surface, hue, night)
        // Hidden page first (what was showing), then the page we flip to.
        val other = 1 - page
        val previousHue = previous?.let { it.hue ?: cfg.resolvedHue } ?: hue
        fillPage(ctx, rv, target, cfg, spec, previous ?: content, previousHue, other, night)
        fillPage(ctx, rv, target, cfg, spec, content, hue, page, night)
        rv.setDisplayedChild(R.id.w_flipper, page)
        return rv
    }

    private fun applySurface(rv: RemoteViews, surface: HomeSurface, hue: HomeHue, night: Boolean) {
        when (surface) {
            HomeSurface.GLASS -> {
                rv.setImageViewResource(R.id.w_bg, R.drawable.widget_bg_glass)
                rv.setViewVisibility(R.id.w_tint, View.GONE)
                rv.setViewVisibility(R.id.w_sheen, View.VISIBLE)
            }
            HomeSurface.SOLID -> {
                rv.setImageViewResource(R.id.w_bg, R.drawable.widget_bg_solid)
                rv.setViewVisibility(R.id.w_tint, View.GONE)
                rv.setViewVisibility(R.id.w_sheen, View.GONE)
            }
            HomeSurface.TINTED -> {
                rv.setImageViewResource(R.id.w_bg, R.drawable.widget_bg_solid)
                rv.setViewVisibility(R.id.w_tint, View.VISIBLE)
                color(rv, R.id.w_tint, "setColorFilter", hue, night)
                rv.setInt(R.id.w_tint, "setImageAlpha", TINT_ALPHA)
                rv.setViewVisibility(R.id.w_sheen, View.GONE)
            }
            HomeSurface.GRADIENT -> {
                // On-color layout: the shape is filled with the hue under the sheen and shade.
                color(rv, R.id.w_bg, "setColorFilter", hue, night)
                rv.setViewVisibility(R.id.w_sheen, View.VISIBLE)
                rv.setViewVisibility(R.id.w_shade, View.VISIBLE)
            }
        }
    }

    private fun fillPage(
        ctx: Context,
        rv: RemoteViews,
        target: Target,
        cfg: HomeWidgetConfig,
        spec: HomeSpec,
        c: HomeContent,
        hue: HomeHue,
        p: Int,
        night: Boolean,
    ) {
        val onColor = cfg.surface == HomeSurface.GRADIENT
        val layout = spec.layout
        val density = ctx.resources.displayMetrics.density

        // Icon well: soft hue disc + hue glyph (white glyph on the gradient surface).
        rv.setImageViewResource(WidgetIds.ICON[p], iconRes(c.icon))
        if (onColor) {
            rv.setInt(WidgetIds.WELL_BG[p], "setColorFilter", WHITE)
            rv.setInt(WidgetIds.ICON[p], "setColorFilter", WHITE)
            rv.setInt(WidgetIds.WELL_BG[p], "setImageAlpha", ON_COLOR_SOFT_ALPHA)
        } else {
            color(rv, WidgetIds.WELL_BG[p], "setColorFilter", hue, night)
            color(rv, WidgetIds.ICON[p], "setColorFilter", hue, night)
            rv.setInt(WidgetIds.WELL_BG[p], "setImageAlpha", SOFT_ALPHA)
        }

        rv.setTextViewText(WidgetIds.TITLE[p], c.title)
        rv.setViewVisibility(WidgetIds.TITLE[p], if (cfg.showTitle) View.VISIBLE else View.INVISIBLE)
        rv.setTextViewText(WidgetIds.HERO[p], c.hero)
        rv.setTextViewText(WidgetIds.CAPTION[p], c.caption)

        when (layout) {
            HomeLayout.S -> {
                val pad = ((if (spec.tiny) 9 else 11) * density).toInt()
                rv.setViewPadding(WidgetIds.PAGE[p], pad, pad, pad, pad)
                rv.setViewVisibility(WidgetIds.HEAD[p], if (spec.tiny) View.GONE else View.VISIBLE)
                rv.setTextViewTextSize(WidgetIds.HERO[p], TypedValue.COMPLEX_UNIT_SP, if (spec.tiny) 20f else 24f)
                rv.setViewVisibility(WidgetIds.CAPTION[p], if (spec.secondLine) View.VISIBLE else View.GONE)
            }
            HomeLayout.M -> {
                val padH = (12 * density).toInt()
                val padV = ((if (spec.secondLine) 12 else 8) * density).toInt()
                rv.setViewPadding(WidgetIds.PAGE[p], padH, padV, padH, padV)
                val line = if (spec.secondLine) View.VISIBLE else View.GONE
                rv.setViewVisibility(WidgetIds.HERO[p], line)
                rv.setViewVisibility(WidgetIds.SUMMARY[p], line)
                rv.setTextViewText(WidgetIds.SUMMARY[p], c.summary)
                if (!spec.secondLine) {
                    // Compact strip: the title line carries the headline instead.
                    val head = listOfNotNull(c.title.takeIf { cfg.showTitle }, "${c.hero} ${c.caption}".trim())
                    rv.setTextViewText(WidgetIds.TITLE[p], head.joinToString(" · "))
                    rv.setViewVisibility(WidgetIds.TITLE[p], View.VISIBLE)
                }
            }
            else -> Unit
        }

        // Rows: column-major, `spec.rows` per column.
        val cap = layout.rowsPerColumn
        for (col in 0 until layout.columns) {
            for (r in 0 until cap) {
                val slot = col * cap + r
                val row = if (r < spec.rows) c.rows.getOrNull(col * spec.rows + r) else null
                fillRow(ctx, rv, target, slot, p, row, night)
            }
        }
        if (cap > 0) {
            val showEmpty = spec.rows > 0 && c.rows.isEmpty() && c.empty.isNotEmpty()
            rv.setTextViewText(WidgetIds.EMPTY[p], c.empty)
            rv.setViewVisibility(WidgetIds.EMPTY[p], if (showEmpty) View.VISIBLE else View.GONE)
        }

        // Actions: the first is filled (primary), the rest soft.
        for (i in 0 until layout.actions) {
            val a = c.actions.getOrNull(i)
            val id = WidgetIds.ACT[i][p]
            if (a == null) {
                rv.setViewVisibility(id, View.GONE)
                continue
            }
            rv.setViewVisibility(id, View.VISIBLE)
            rv.setContentDescription(id, a.label)
            rv.setImageViewResource(WidgetIds.ACT_ICON[i][p], iconRes(a.icon))
            rv.setTextViewText(WidgetIds.ACT_LABEL[i][p], a.label)
            val primary = i == 0
            when {
                onColor -> {
                    rv.setInt(WidgetIds.ACT_BG[i][p], "setColorFilter", WHITE)
                    rv.setInt(WidgetIds.ACT_BG[i][p], "setImageAlpha", if (primary) 0x66 else ON_COLOR_SOFT_ALPHA)
                    rv.setInt(WidgetIds.ACT_ICON[i][p], "setColorFilter", WHITE)
                    rv.setTextColor(WidgetIds.ACT_LABEL[i][p], WHITE)
                }
                primary -> {
                    color(rv, WidgetIds.ACT_BG[i][p], "setColorFilter", hue, night)
                    rv.setInt(WidgetIds.ACT_BG[i][p], "setImageAlpha", 0xFF)
                    rv.setInt(WidgetIds.ACT_ICON[i][p], "setColorFilter", WHITE)
                    rv.setTextColor(WidgetIds.ACT_LABEL[i][p], WHITE)
                }
                else -> {
                    color(rv, WidgetIds.ACT_BG[i][p], "setColorFilter", hue, night)
                    rv.setInt(WidgetIds.ACT_BG[i][p], "setImageAlpha", SOFT_ALPHA)
                    color(rv, WidgetIds.ACT_ICON[i][p], "setColorFilter", hue, night)
                    color(rv, WidgetIds.ACT_LABEL[i][p], "setTextColor", hue, night)
                }
            }
            click(ctx, rv, target, id, p, SLOT_ACTION + i, a.target)
        }

        click(ctx, rv, target, WidgetIds.PAGE[p], p, SLOT_ROOT, c.target)
    }

    private fun fillRow(ctx: Context, rv: RemoteViews, target: Target, slot: Int, p: Int, row: HomeRow?, night: Boolean) {
        val id = WidgetIds.ROW[slot][p]
        if (row == null) {
            rv.setViewVisibility(id, View.GONE)
            return
        }
        rv.setViewVisibility(id, View.VISIBLE)
        rv.setTextViewText(WidgetIds.ROW_TITLE[slot][p], row.title)
        rv.setTextViewText(WidgetIds.ROW_SUB[slot][p], row.subtitle)
        rv.setViewVisibility(WidgetIds.ROW_SUB[slot][p], if (row.subtitle.isEmpty()) View.GONE else View.VISIBLE)
        rv.setTextViewText(WidgetIds.ROW_END[slot][p], row.trailing)
        rv.setViewVisibility(WidgetIds.ROW_END[slot][p], if (row.trailing.isEmpty()) View.GONE else View.VISIBLE)
        val dot = row.dot
        if (dot == null) {
            rv.setViewVisibility(WidgetIds.ROW_DOT[slot][p], View.GONE)
        } else {
            rv.setViewVisibility(WidgetIds.ROW_DOT[slot][p], View.VISIBLE)
            color(rv, WidgetIds.ROW_DOT[slot][p], "setColorFilter", dot, night)
        }
        row.target?.let { click(ctx, rv, target, id, p, SLOT_ROW + slot, it) }
    }

    /** Hue color that follows the launcher's light/dark mode (Android 12+ resolves it on the host). */
    private fun color(rv: RemoteViews, viewId: Int, method: String, hue: HomeHue, night: Boolean) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            rv.setColorInt(viewId, method, hue.light, hue.dark)
        } else {
            rv.setInt(viewId, method, hue.color(night))
        }
    }

    private fun click(ctx: Context, rv: RemoteViews, target: Target, viewId: Int, page: Int, slot: Int, action: HomeTarget) {
        if (!target.interactive) return
        rv.setOnClickPendingIntent(viewId, pendingIntent(ctx, target.widgetId * 64 + page * 32 + slot, action))
    }

    fun pendingIntent(ctx: Context, requestCode: Int, action: HomeTarget): PendingIntent {
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        return when (action) {
            is HomeTarget.Open -> PendingIntent.getActivity(
                ctx,
                requestCode,
                Intent(ctx, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                    .putExtra(MeshIpc.EXTRA_OPEN_TAB, action.tab),
                flags,
            )
            HomeTarget.SendClipboard -> PendingIntent.getActivity(
                ctx,
                requestCode,
                Intent(ctx, ClipCaptureActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                flags,
            )
            HomeTarget.SendFiles -> PendingIntent.getActivity(
                ctx,
                requestCode,
                Intent(ctx, SendFilesActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    .putExtra(SendFilesActivity.EXTRA_PICK, true),
                flags,
            )
            else -> PendingIntent.getForegroundService(ctx, requestCode, serviceIntent(ctx, action), flags)
        }
    }

    private fun serviceIntent(ctx: Context, action: HomeTarget): Intent {
        val i = Intent(ctx, MeshService::class.java)
        when (action) {
            is HomeTarget.SetPaused -> i.setAction(MeshIpc.ACTION_SET_PAUSED).putExtra(MeshIpc.EXTRA_PAUSED, action.paused)
            HomeTarget.HotspotStart -> i.setAction(MeshIpc.ACTION_HOTSPOT_TRIGGER)
            HomeTarget.HotspotStop -> i.setAction(MeshIpc.ACTION_HOTSPOT_STOP)
            is HomeTarget.Ring -> i.setAction(MeshIpc.ACTION_SEND_RING)
                .putExtra(MeshIpc.EXTRA_DEVICE_ID, action.deviceId)
                .putExtra(MeshIpc.EXTRA_RING_START, true)
            is HomeTarget.Recopy -> i.setAction(MeshIpc.ACTION_RECOPY)
                .putExtra(MeshIpc.EXTRA_INDEX, action.index)
                .putExtra(MeshIpc.EXTRA_CLIP_HASH, action.hash)
            is HomeTarget.CopyOtp -> i.setAction(MeshIpc.ACTION_COPY_OTP).putExtra(MeshIpc.EXTRA_OTP_CODE, action.code)
            HomeTarget.ClearAlerts -> i.setAction(MeshIpc.ACTION_CLEAR_NOTIFS)
            is HomeTarget.Open, HomeTarget.SendClipboard, HomeTarget.SendFiles -> Unit
        }
        return i
    }

    fun iconRes(icon: HomeIcon): Int = when (icon) {
        HomeIcon.NETWORK -> R.drawable.ic_widget_network
        HomeIcon.DEVICES -> R.drawable.ic_widget_devices
        HomeIcon.CLIPBOARD -> R.drawable.ic_widget_clipboard
        HomeIcon.PHONE -> R.drawable.ic_widget_phone
        HomeIcon.MESSAGE -> R.drawable.ic_widget_message
        HomeIcon.BELL -> R.drawable.ic_widget_bell
        HomeIcon.HOTSPOT -> R.drawable.ic_widget_hotspot
        HomeIcon.FOLDER -> R.drawable.ic_widget_folder
        HomeIcon.SPARKLE -> R.drawable.ic_widget_sparkle
        HomeIcon.ACTIVITY -> R.drawable.ic_widget_activity
        HomeIcon.SEND -> R.drawable.ic_widget_send
        HomeIcon.PLAY -> R.drawable.ic_widget_play
        HomeIcon.PAUSE -> R.drawable.ic_widget_pause
        HomeIcon.COPY -> R.drawable.ic_widget_copy
        HomeIcon.QRCODE -> R.drawable.ic_widget_qrcode
        HomeIcon.SPEAKER -> R.drawable.ic_widget_speaker
        HomeIcon.WIDGETS -> R.drawable.ic_widget_widgets
    }

    private fun isNight(ctx: Context): Boolean =
        ctx.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
}
