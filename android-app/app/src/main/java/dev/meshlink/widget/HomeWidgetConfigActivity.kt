package dev.meshlink.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import dev.meshlink.core.MeshPrefs
import dev.meshlink.ui.board.WidgetBoardStore
import dev.meshlink.ui.screens.PanelLabel
import dev.meshlink.ui.screens.Swatch
import dev.meshlink.ui.theme.CascadeState
import dev.meshlink.ui.theme.LocalCascade
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.LocalMotionStyle
import dev.meshlink.ui.theme.LocalReducedMotion
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshFilterPill
import dev.meshlink.ui.theme.MeshGroupRow
import dev.meshlink.ui.theme.MeshGroupedCard
import dev.meshlink.ui.theme.MeshHairline
import dev.meshlink.ui.theme.MeshPhysics
import dev.meshlink.ui.theme.MeshSegmentedControl
import dev.meshlink.ui.theme.MeshSwitch
import dev.meshlink.ui.theme.MeshTheme

/**
 * Home-screen widget setup: shown when a widget is added, and again from "Reconfigure" on
 * Android 12+. UI process only (Compose); it writes the look to [HomeWidgetStore] and asks the
 * `:svc` provider to redraw. The preview is the real widget layout rendered from sample data.
 */
class HomeWidgetConfigActivity : ComponentActivity() {
    private var widgetId = AppWidgetManager.INVALID_APPWIDGET_ID

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        widgetId = intent?.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
            ?: AppWidgetManager.INVALID_APPWIDGET_ID
        // Backing out without saving must not leave a half-made widget behind.
        setResult(RESULT_CANCELED, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId))
        if (widgetId == AppWidgetManager.INVALID_APPWIDGET_ID) {
            finish()
            return
        }
        val existing = HomeWidgetStore.get(this, widgetId)
        val themeMode = MeshPrefs(this).loadSnapshot().themeMode
        val motion = WidgetBoardStore(this).board.motion
        enableEdgeToEdge()
        setContent {
            MeshTheme(themeMode = themeMode, motionStyle = motion) {
                CompositionLocalProvider(LocalCascade provides remember { CascadeState() }) {
                    HomeWidgetSetup(
                        initial = existing ?: HomeWidgetConfig(),
                        isNew = existing == null,
                        onSave = ::save,
                        onCancel = ::finish,
                    )
                }
            }
        }
    }

    private fun save(cfg: HomeWidgetConfig) {
        HomeWidgetStore.put(this, widgetId, cfg)
        sendBroadcast(
            Intent(AppWidgetManager.ACTION_APPWIDGET_UPDATE)
                .setComponent(ComponentName(this, HomeWidgetProvider::class.java))
                .putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, intArrayOf(widgetId)),
        )
        setResult(RESULT_OK, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId))
        finish()
    }
}

/** Preview frames (dp) chosen to land on the Small, Medium, Large and Extra large breakpoints. */
private val PREVIEW_SIZES = listOf(100f to 100f, 300f to 88f, 170f to 180f, 330f to 180f)
private val PREVIEW_LABELS = listOf("Small", "Medium", "Large", "Extra large")

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HomeWidgetSetup(
    initial: HomeWidgetConfig,
    isNew: Boolean,
    onSave: (HomeWidgetConfig) -> Unit,
    onCancel: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    var cfg by remember { mutableStateOf(initial) }
    var sizeIndex by remember { mutableIntStateOf(2) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(pal.canvas)
            .systemBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text(
            text = if (isNew) "Add widget" else "Edit widget",
            style = MaterialTheme.typography.headlineSmall.copy(fontWeight = FontWeight.SemiBold),
            color = pal.text,
        )
        Text(
            text = "Pick what it shows and how it looks. Resize it on your home screen and the layout follows.",
            style = MaterialTheme.typography.bodyMedium,
            color = pal.textSecondary,
        )

        WidgetPreview(cfg = cfg, sizeIndex = sizeIndex)
        MeshSegmentedControl(options = PREVIEW_LABELS, selectedIndex = sizeIndex, onSelect = { sizeIndex = it })

        MeshCard {
            PanelLabel("Shows")
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                HomeKind.entries.forEach { k ->
                    MeshFilterPill(label = k.label, selected = cfg.kind == k, onClick = { cfg = cfg.copy(kind = k) })
                }
            }
        }

        MeshCard {
            PanelLabel("Style")
            val surfaces = HomeSurface.entries
            MeshSegmentedControl(
                options = surfaces.map { it.label },
                selectedIndex = surfaces.indexOf(cfg.surface),
                onSelect = { cfg = cfg.copy(surface = surfaces[it]) },
            )
            PanelLabel("Color")
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Swatch(color = null, label = "Automatic", selected = cfg.hue == null, onClick = { cfg = cfg.copy(hue = null) })
                HomeHue.entries.forEach { h ->
                    Swatch(
                        color = Color(h.color(pal.isDark)),
                        label = h.label,
                        selected = cfg.hue == h,
                        onClick = { cfg = cfg.copy(hue = h) },
                    )
                }
            }
        }

        MeshGroupedCard {
            MeshGroupRow(
                title = "Show title",
                trailing = { MeshSwitch(checked = cfg.showTitle, onCheckedChange = { cfg = cfg.copy(showTitle = it) }) },
            )
            MeshHairline(insetStart = 16.dp)
            MeshGroupRow(
                title = "Hide previews",
                subtitle = "Clips, messages and alert text show as \"Hidden\" on the home screen",
                trailing = { MeshSwitch(checked = cfg.hideContent, onCheckedChange = { cfg = cfg.copy(hideContent = it) }) },
            )
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            MeshButton(text = "Cancel", onClick = onCancel, modifier = Modifier.weight(1f), large = true)
            MeshButton(
                text = if (isNew) "Add widget" else "Save",
                onClick = { onSave(cfg) },
                modifier = Modifier.weight(1f),
                kind = MeshButtonKind.Primary,
                large = true,
            )
        }
    }
}

/**
 * The real widget, inflated from the same RemoteViews the launcher gets (sample data, no taps).
 * Every change re-applies onto the live view, so the flipper cross-fades exactly as it will on
 * the home screen; the frame springs between preview sizes.
 */
@Composable
private fun WidgetPreview(cfg: HomeWidgetConfig, sizeIndex: Int) {
    val pal = LocalMeshPalette.current
    val ctx = LocalContext.current
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val fontScale = LocalDensity.current.fontScale
    val (w, h) = PREVIEW_SIZES[sizeIndex]
    val spec = remember(w, h, fontScale) { HomeSpec.pick(HomeSpec.table(fontScale), w, h) }
    val data = remember { HomeWidgetData.sample(System.currentTimeMillis()) }
    val fmt = remember(ctx) { HomeWidgets.timeFormat(ctx) }
    val content = HomeContentBuilder.build(cfg, data, fmt)
    val holder = remember { PreviewHolder() }
    val width by animateDpAsState(w.dp, MeshPhysics.bouncy(style, reduced), label = "previewW")
    val height by animateDpAsState(h.dp, MeshPhysics.bouncy(style, reduced), label = "previewH")
    val wallpaper = remember(pal) {
        Brush.linearGradient(
            listOf(pal.accent.copy(alpha = 0.55f), pal.purple.copy(alpha = 0.45f), pal.teal.copy(alpha = 0.5f)),
        )
    }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(232.dp)
            .clip(RoundedCornerShape(22.dp))
            .background(wallpaper),
        contentAlignment = Alignment.Center,
    ) {
        AndroidView(
            factory = { FrameLayout(it) },
            modifier = Modifier.size(width, height),
            update = { frame -> holder.show(frame, frame.context, cfg, content, spec) },
        )
    }
}

/** Keeps the inflated preview and which flipper page is showing. */
private class PreviewHolder {
    private var layoutRes = 0
    private var page = 0
    private var last: Triple<HomeWidgetConfig, HomeContent, HomeSpec>? = null

    fun show(frame: FrameLayout, ctx: Context, cfg: HomeWidgetConfig, content: HomeContent, spec: HomeSpec) {
        val now = Triple(cfg, content, spec)
        if (now == last && frame.childCount > 0) return
        val res = HomeWidgetRenderer.layoutRes(spec.layout, cfg.surface == HomeSurface.GRADIENT)
        val fresh = frame.childCount == 0 || res != layoutRes
        page = if (fresh) 0 else 1 - page
        val previous = if (fresh) null else last?.second
        val rv = HomeWidgetRenderer.preview(ctx, cfg, content, previous, page, spec)
        runCatching {
            if (fresh) {
                frame.removeAllViews()
                frame.addView(
                    rv.apply(ctx, frame),
                    FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
                )
            } else {
                rv.reapply(ctx, frame.getChildAt(0))
            }
        }
        layoutRes = res
        last = now
    }
}
