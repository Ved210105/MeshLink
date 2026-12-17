package dev.meshlink.ui.board

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import dev.meshlink.ui.MeshDestination
import dev.meshlink.ui.theme.MeshPalette
import dev.meshlink.ui.theme.MotionStyle

// ================================================================================================
// Widget board model — the Android twin of `desktop-agent/src/board.rs`.
//
// Same kinds, sizes, surfaces, hues, wiggle and fade options, and the same first-fit packing, so a
// board feels identical on every device. Lives in the UI process only (SharedPreferences
// "meshlink_widgets"); the `:svc` process never reads it.
// ================================================================================================

enum class WidgetKind(val label: String, val destination: MeshDestination, val defaultHue: Hue) {
    MESH("Mesh Status", MeshDestination.DEVICES, Hue.BLUE),
    DEVICES("Devices", MeshDestination.DEVICES, Hue.GREEN),
    CLIPBOARD("Clipboard", MeshDestination.CLIPBOARD, Hue.ORANGE),
    CALLS("Calls", MeshDestination.CALLS, Hue.GREEN),
    MESSAGES("Messages", MeshDestination.CALLS, Hue.TEAL),
    NOTIFICATIONS("Notifications", MeshDestination.ALERTS, Hue.RED),
    HOTSPOT("Hotspot", MeshDestination.HOTSPOT, Hue.INDIGO),
    FILES("Transfers", MeshDestination.FILES, Hue.PURPLE),
    ACTIONS("Quick Actions", MeshDestination.HOME, Hue.PINK),
    ACTIVITY("Activity", MeshDestination.ACTIVITY, Hue.PURPLE),
}

enum class WidgetSize(val label: String, val short: String, val cols: Int, val rows: Int) {
    SMALL("Small", "S", 1, 1),
    MEDIUM("Medium", "M", 2, 1),
    LARGE("Large", "L", 2, 2),
    EXTRA_LARGE("Extra Large", "XL", 4, 2),
    ;

    /** `(columns, rows)` on a grid [gridCols] wide. */
    fun span(gridCols: Int): Pair<Int, Int> = minOf(cols, gridCols.coerceAtLeast(1)) to rows

    fun next(): WidgetSize = entries[(ordinal + 1) % entries.size]
}

enum class WidgetStyle(val label: String) {
    GLASS("Glass"),
    SOLID("Solid"),
    TINTED("Tinted"),
    GRADIENT("Gradient"),
}

enum class Hue {
    BLUE, INDIGO, PURPLE, PINK, RED, ORANGE, GREEN, TEAL;

    fun color(pal: MeshPalette): Color = when (this) {
        BLUE -> pal.accent
        INDIGO -> pal.indigo
        PURPLE -> pal.purple
        PINK -> pal.pink
        RED -> pal.red
        ORANGE -> pal.orange
        GREEN -> pal.green
        TEAL -> pal.teal
    }
}

/** Edit-mode wiggle strength. */
enum class Jiggle(val label: String, val factor: Float) {
    OFF("Off", 0f),
    SUBTLE("Subtle", 0.5f),
    NORMAL("Normal", 1f),
    WILD("Wild", 2.2f),
}

/** Fade in / fade out speed (multiplies the spring frequency). */
enum class FadeSpeed(val label: String, val factor: Float) {
    SLOW("Slow", 0.45f),
    NORMAL("Normal", 1f),
    FAST("Fast", 1.9f),
}

data class WidgetInstance(
    val id: Int,
    val kind: WidgetKind,
    val size: WidgetSize,
    /** `null` = board accent, then the kind's own hue. */
    val accent: Hue? = null,
    /** `null` = follow the board surface. */
    val style: WidgetStyle? = null,
)

data class WidgetBoardConfig(
    val widgets: List<WidgetInstance> = defaultWidgets(),
    val style: WidgetStyle = WidgetStyle.GLASS,
    val accent: Hue? = null,
    val corner: Float = 20f,
    val gap: Float = 12f,
    val jiggle: Jiggle = Jiggle.NORMAL,
    val fade: FadeSpeed = FadeSpeed.NORMAL,
    val showTitles: Boolean = true,
    val motion: MotionStyle = MotionStyle.LIVELY,
    val nextId: Int = widgets.maxOfOrNull { it.id }?.plus(1) ?: 1,
) {
    fun styleOf(w: WidgetInstance): WidgetStyle = w.style ?: style

    fun hueOf(w: WidgetInstance): Hue = w.accent ?: accent ?: w.kind.defaultHue

    fun sanitized(): WidgetBoardConfig {
        val unique = widgets.distinctBy { it.id }.take(MAX_WIDGETS)
        val maxId = unique.maxOfOrNull { it.id } ?: 0
        return copy(
            widgets = unique,
            corner = if (corner.isFinite()) corner.coerceIn(CORNER_MIN, CORNER_MAX) else 20f,
            gap = if (gap.isFinite()) gap.coerceIn(GAP_MIN, GAP_MAX) else 12f,
            nextId = maxOf(nextId, maxId + 1, 1),
        )
    }

    /** Adds [kind] at the end; returns the new board and the widget id (null when full). */
    fun add(kind: WidgetKind): Pair<WidgetBoardConfig, Int?> {
        if (widgets.size >= MAX_WIDGETS) return this to null
        val size = when (kind) {
            WidgetKind.CLIPBOARD, WidgetKind.HOTSPOT -> WidgetSize.SMALL
            else -> WidgetSize.MEDIUM
        }
        val id = nextId
        return copy(widgets = widgets + WidgetInstance(id, kind, size), nextId = id + 1) to id
    }

    fun remove(id: Int): WidgetBoardConfig = copy(widgets = widgets.filterNot { it.id == id })

    fun edit(id: Int, transform: (WidgetInstance) -> WidgetInstance): WidgetBoardConfig =
        copy(widgets = widgets.map { if (it.id == id) transform(it) else it })

    /** Reorders to match [ids]; unknown ids are ignored and missing widgets keep their place last. */
    fun reorder(ids: List<Int>): WidgetBoardConfig {
        val byId = widgets.associateBy { it.id }
        val ordered = ids.mapNotNull { byId[it] }
        val rest = widgets.filterNot { w -> ids.contains(w.id) }
        return copy(widgets = ordered + rest)
    }

    companion object {
        const val MAX_WIDGETS = 32
        const val CORNER_MIN = 8f
        const val CORNER_MAX = 30f
        const val GAP_MIN = 6f
        const val GAP_MAX = 24f

        fun defaultWidgets(): List<WidgetInstance> = listOf(
            WidgetKind.MESH to WidgetSize.MEDIUM,
            WidgetKind.CLIPBOARD to WidgetSize.SMALL,
            WidgetKind.HOTSPOT to WidgetSize.SMALL,
            WidgetKind.DEVICES to WidgetSize.LARGE,
            WidgetKind.CALLS to WidgetSize.LARGE,
            WidgetKind.ACTIONS to WidgetSize.MEDIUM,
            WidgetKind.MESSAGES to WidgetSize.MEDIUM,
            WidgetKind.NOTIFICATIONS to WidgetSize.EXTRA_LARGE,
            WidgetKind.FILES to WidgetSize.MEDIUM,
            WidgetKind.ACTIVITY to WidgetSize.MEDIUM,
        ).mapIndexed { i, (kind, size) -> WidgetInstance(i + 1, kind, size) }

        // --- Text encoding (versioned, line based, tolerant of unknown keys) --------------------

        private const val MAGIC = "MLW1"

        fun encode(b: WidgetBoardConfig): String = buildString {
            appendLine(MAGIC)
            appendLine("style=${b.style.name}")
            appendLine("accent=${b.accent?.name ?: "-"}")
            appendLine("corner=${b.corner}")
            appendLine("gap=${b.gap}")
            appendLine("jiggle=${b.jiggle.name}")
            appendLine("fade=${b.fade.name}")
            appendLine("titles=${if (b.showTitles) 1 else 0}")
            appendLine("motion=${b.motion.name}")
            appendLine("next=${b.nextId}")
            for (w in b.widgets) {
                appendLine("w=${w.id},${w.kind.name},${w.size.name},${w.accent?.name ?: "-"},${w.style?.name ?: "-"}")
            }
        }

        /** Parses [text]; returns null when it is not a board (wrong magic). */
        fun decode(text: String?): WidgetBoardConfig? {
            if (text == null) return null
            val lines = text.lines()
            if (lines.firstOrNull()?.trim() != MAGIC) return null
            var b = WidgetBoardConfig(widgets = emptyList(), nextId = 1)
            val widgets = mutableListOf<WidgetInstance>()
            for (raw in lines.drop(1)) {
                val line = raw.trim()
                val eq = line.indexOf('=')
                if (eq <= 0) continue
                val key = line.substring(0, eq)
                val value = line.substring(eq + 1)
                b = when (key) {
                    "style" -> enumOrNull<WidgetStyle>(value)?.let { b.copy(style = it) } ?: b
                    "accent" -> b.copy(accent = enumOrNull<Hue>(value))
                    "corner" -> value.toFloatOrNull()?.let { b.copy(corner = it) } ?: b
                    "gap" -> value.toFloatOrNull()?.let { b.copy(gap = it) } ?: b
                    "jiggle" -> enumOrNull<Jiggle>(value)?.let { b.copy(jiggle = it) } ?: b
                    "fade" -> enumOrNull<FadeSpeed>(value)?.let { b.copy(fade = it) } ?: b
                    "titles" -> b.copy(showTitles = value != "0")
                    "motion" -> b.copy(motion = MotionStyle.fromName(value))
                    "next" -> value.toIntOrNull()?.let { b.copy(nextId = it) } ?: b
                    "w" -> {
                        parseWidget(value)?.let { widgets += it }
                        b
                    }
                    else -> b
                }
            }
            return b.copy(widgets = widgets).sanitized()
        }

        private fun parseWidget(value: String): WidgetInstance? {
            val p = value.split(',')
            if (p.size < 3) return null
            val id = p[0].toIntOrNull() ?: return null
            val kind = enumOrNull<WidgetKind>(p[1]) ?: return null
            val size = enumOrNull<WidgetSize>(p[2]) ?: return null
            return WidgetInstance(
                id = id,
                kind = kind,
                size = size,
                accent = p.getOrNull(3)?.let { enumOrNull<Hue>(it) },
                style = p.getOrNull(4)?.let { enumOrNull<WidgetStyle>(it) },
            )
        }

        private inline fun <reified E : Enum<E>> enumOrNull(name: String): E? =
            enumValues<E>().firstOrNull { it.name == name }
    }
}

/**
 * First-fit packing of [spans] (`cols to rows` each, in order) onto a grid [cols] wide.
 * Returns each item's `(col, row)` and the number of rows used; later small items fill holes
 * left by earlier large ones (same algorithm as the desktop `board::pack`).
 */
fun packWidgets(spans: List<Pair<Int, Int>>, cols: Int): Pair<List<Pair<Int, Int>>, Int> {
    val width = cols.coerceAtLeast(1)
    val grid = mutableListOf<BooleanArray>()
    val out = ArrayList<Pair<Int, Int>>(spans.size)
    var rowsUsed = 0
    for ((spanC, spanR) in spans) {
        val sc = spanC.coerceIn(1, width)
        val sr = spanR.coerceAtLeast(1)
        var row = 0
        var col = -1
        while (col < 0) {
            while (grid.size < row + sr) grid += BooleanArray(width)
            val r0 = row
            col = (0..(width - sc)).firstOrNull { c ->
                (r0 until r0 + sr).all { r -> (c until c + sc).all { cc -> !grid[r][cc] } }
            } ?: -1
            if (col < 0) row++
        }
        for (r in row until row + sr) {
            for (c in col until col + sc) grid[r][c] = true
        }
        rowsUsed = maxOf(rowsUsed, row + sr)
        out += col to row
    }
    return out to rowsUsed
}

/** Holds the board for the UI process and persists every change. */
class WidgetBoardStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var board: WidgetBoardConfig by mutableStateOf(
        WidgetBoardConfig.decode(prefs.getString(KEY_BOARD, null)) ?: WidgetBoardConfig(),
    )
        private set

    /** Ids added this session that should pop in the next time they compose. */
    private val fresh = mutableSetOf<Int>()

    fun update(transform: (WidgetBoardConfig) -> WidgetBoardConfig) {
        val next = transform(board).sanitized()
        if (next == board) return
        board = next
        persist()
    }

    /** Changes the live board without writing it (slider drags); call [persist] when done. */
    fun preview(transform: (WidgetBoardConfig) -> WidgetBoardConfig) {
        board = transform(board).sanitized()
    }

    fun persist() {
        prefs.edit().putString(KEY_BOARD, WidgetBoardConfig.encode(board)).apply()
    }

    fun add(kind: WidgetKind): Int? {
        var newId: Int? = null
        update { b ->
            val (nb, id) = b.add(kind)
            newId = id
            nb
        }
        newId?.let { fresh += it }
        return newId
    }

    /** True once for a widget added by [add]. */
    fun consumeFresh(id: Int): Boolean = fresh.remove(id)

    companion object {
        const val PREFS_NAME = "meshlink_widgets"
        private const val KEY_BOARD = "board"
    }
}

val LocalWidgetBoard = staticCompositionLocalOf<WidgetBoardStore?> { null }
