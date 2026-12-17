package dev.meshlink.ui.screens

import android.os.SystemClock
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshDestination
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.board.FadeSpeed
import dev.meshlink.ui.board.Hue
import dev.meshlink.ui.board.Jiggle
import dev.meshlink.ui.board.LocalWidgetBoard
import dev.meshlink.ui.board.WidgetBoardConfig
import dev.meshlink.ui.board.WidgetBoardStore
import dev.meshlink.ui.board.WidgetInstance
import dev.meshlink.ui.board.WidgetKind
import dev.meshlink.ui.board.WidgetSize
import dev.meshlink.ui.board.WidgetStyle
import dev.meshlink.ui.board.packWidgets
import dev.meshlink.ui.theme.DeviceAvatar
import dev.meshlink.ui.theme.IconWell
import dev.meshlink.ui.theme.LocalCascade
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.LocalMotionStyle
import dev.meshlink.ui.theme.LocalReducedMotion
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshPalette
import dev.meshlink.ui.theme.MeshPhysics
import dev.meshlink.ui.theme.MeshProgressBar
import dev.meshlink.ui.theme.MeshSegmentedControl
import dev.meshlink.ui.theme.MeshSwitch
import dev.meshlink.ui.theme.MotionStyle
import dev.meshlink.ui.theme.formatDurationSec
import dev.meshlink.ui.theme.meshPressable
import dev.meshlink.ui.theme.physicsAmp
import dev.meshlink.ui.theme.platformLabel
import dev.meshlink.ui.theme.rememberJelly
import dev.meshlink.ui.theme.relativeTimeLabel
import dev.meshlink.ui.theme.wiggle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.ceil
import kotlin.math.min
import kotlin.math.roundToInt

// ================================================================================================
// Widget board (`docs/design-system.md` §8) — the Android twin of the desktop Hub's Widgets page.
//
// A packed grid (4 columns on phones, 6 on tablets) of live widgets in four sizes. Long-press any
// widget to enter edit mode: tiles wiggle, drag to reorder (others glide out of the way on
// springs), tap to select and restyle, "−" to fade one out, the size chip to cycle S → M → L → XL.
// New widgets pop in; everything settles and stops, so an idle board costs no frames.
// ================================================================================================

private fun kindIcon(kind: WidgetKind): ImageVector = when (kind) {
    WidgetKind.MESH -> MeshIcons.Network
    WidgetKind.DEVICES -> MeshIcons.Devices
    WidgetKind.CLIPBOARD -> MeshIcons.Clipboard
    WidgetKind.CALLS -> MeshIcons.Phone
    WidgetKind.MESSAGES -> MeshIcons.Message
    WidgetKind.NOTIFICATIONS -> MeshIcons.Bell
    WidgetKind.HOTSPOT -> MeshIcons.Hotspot
    WidgetKind.FILES -> MeshIcons.Folder
    WidgetKind.ACTIONS -> MeshIcons.Sparkle
    WidgetKind.ACTIVITY -> MeshIcons.Activity
}

/** Grid footprint a widget body is laid out for (after clamping to the grid width). */
private data class TileGeom(val cols: Int, val rows: Int) {
    val small: Boolean get() = cols == 1
    val tall: Boolean get() = rows >= 2
    val wide: Boolean get() = cols >= 4
}

/** Content colors for one surface. */
private data class Look(
    val fg: Color,
    val fg2: Color,
    val fg3: Color,
    val accent: Color,
    val chip: Color,
    val chipFg: Color,
    val wellBg: Color,
    val wellFg: Color,
    val track: Color,
)

private fun lookFor(style: WidgetStyle, hue: Color, pal: MeshPalette): Look = when (style) {
    WidgetStyle.GRADIENT -> Look(
        fg = Color.White,
        fg2 = Color.White.copy(alpha = 0.86f),
        fg3 = Color.White.copy(alpha = 0.66f),
        accent = Color.White,
        chip = Color.White.copy(alpha = 0.22f),
        chipFg = Color.White,
        wellBg = Color.White.copy(alpha = 0.24f),
        wellFg = Color.White,
        track = Color.White.copy(alpha = 0.26f),
    )
    WidgetStyle.TINTED -> Look(
        fg = pal.text,
        fg2 = pal.textSecondary,
        fg3 = pal.textTertiary,
        accent = hue,
        chip = hue.copy(alpha = 0.18f),
        chipFg = hue,
        wellBg = hue,
        wellFg = Color.White,
        track = hue.copy(alpha = 0.20f),
    )
    else -> Look(
        fg = pal.text,
        fg2 = pal.textSecondary,
        fg3 = pal.textTertiary,
        accent = hue,
        chip = pal.soft(hue),
        chipFg = hue,
        wellBg = hue,
        wellFg = Color.White,
        track = pal.fillStrong,
    )
}

private fun Modifier.widgetSurface(style: WidgetStyle, hue: Color, pal: MeshPalette, shape: Shape): Modifier =
    when (style) {
        WidgetStyle.GLASS -> background(pal.glassFloating)
            .background(
                Brush.verticalGradient(
                    0f to pal.glassHighlight.copy(alpha = pal.glassHighlight.alpha * 0.55f),
                    0.5f to Color.Transparent,
                ),
            )
            .border(0.8.dp, pal.stroke, shape)
        WidgetStyle.SOLID -> background(pal.surface).border(0.8.dp, pal.stroke, shape)
        WidgetStyle.TINTED -> background(pal.surface)
            .background(pal.soft(hue))
            .border(0.8.dp, hue.copy(alpha = 0.28f), shape)
        WidgetStyle.GRADIENT -> background(
            Brush.linearGradient(listOf(lerp(hue, Color.White, 0.10f), lerp(hue, Color.Black, 0.30f))),
        ).border(0.8.dp, Color.White.copy(alpha = 0.18f), shape)
    }

// --- Section -------------------------------------------------------------------------------------

@Composable
fun WidgetBoardSection(
    state: MeshAppState,
    actions: MeshUiActions,
    modifier: Modifier = Modifier,
) {
    val store = LocalWidgetBoard.current ?: return
    val board = store.board
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    var editing by rememberSaveable { mutableStateOf(false) }
    var customizing by rememberSaveable { mutableStateOf(false) }
    var selectedId by rememberSaveable { mutableIntStateOf(-1) }
    val removing = remember { mutableStateListOf<Int>() }

    LaunchedEffect(editing) { if (!editing) selectedId = -1 }

    Column(modifier = modifier.fillMaxWidth()) {
        BoardHeader(
            editing = editing,
            customizing = customizing,
            onToggleEdit = { editing = !editing },
            onToggleCustomize = { customizing = !customizing },
        )
        AnimatedVisibility(
            visible = customizing,
            enter = expandVertically(
                MeshPhysics.styled(0.8f, 420f, style, reduced, IntSize.VisibilityThreshold),
                expandFrom = Alignment.Top,
            ) + fadeIn(tween(200)),
            exit = shrinkVertically(tween(220)) + fadeOut(tween(140)),
        ) {
            Box(Modifier.padding(top = 10.dp)) {
                CustomizePanel(store = store, board = board)
            }
        }
        val selected = if (editing) board.widgets.firstOrNull { it.id == selectedId } else null
        AnimatedContent(
            targetState = selected,
            contentKey = { it?.id ?: -1 },
            transitionSpec = {
                (fadeIn(tween(200)) + scaleIn(MeshPhysics.bouncy(style, reduced), initialScale = 0.94f))
                    .togetherWith(fadeOut(tween(110)))
                    .using(SizeTransform(clip = false))
            },
            label = "widgetEditor",
        ) { w ->
            if (w != null) {
                Box(Modifier.padding(top = 10.dp)) {
                    SelectedEditor(
                        store = store,
                        board = board,
                        w = w,
                        onRemove = { if (w.id !in removing) removing += w.id },
                    )
                }
            } else {
                Spacer(Modifier.fillMaxWidth())
            }
        }
        if (board.widgets.isEmpty()) {
            Box(Modifier.padding(top = 10.dp)) {
                MeshCard(contentPadding = 18.dp) {
                    Text(
                        text = "Your board is empty",
                        style = MaterialTheme.typography.titleSmall,
                        color = LocalMeshPalette.current.text,
                    )
                    Text(
                        text = "Add live widgets for your mesh, clipboard, calls, files and more.",
                        style = MaterialTheme.typography.bodySmall,
                        color = LocalMeshPalette.current.textSecondary,
                    )
                    MeshButton(
                        text = "Add Widgets",
                        icon = MeshIcons.Plus,
                        kind = MeshButtonKind.Primary,
                        onClick = { customizing = true },
                    )
                }
            }
        }
        Box(Modifier.padding(top = 12.dp)) {
            BoardGrid(
                state = state,
                actions = actions,
                store = store,
                board = board,
                editing = editing,
                selectedId = selectedId,
                removing = removing,
                onSelect = { selectedId = it },
                onEnterEdit = { id ->
                    editing = true
                    selectedId = id
                },
            )
        }
    }
}

@Composable
private fun BoardHeader(
    editing: Boolean,
    customizing: Boolean,
    onToggleEdit: () -> Unit,
    onToggleCustomize: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        IconWell(icon = MeshIcons.Widgets, color = pal.pink, size = 28.dp)
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "Widgets",
                style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold),
                color = pal.text,
            )
            AnimatedContent(
                targetState = editing,
                transitionSpec = { fadeIn(tween(180)).togetherWith(fadeOut(tween(100))) },
                label = "boardHint",
            ) { e ->
                Text(
                    text = if (e) "Drag to rearrange · tap to restyle · − to remove" else "Long-press a widget to edit",
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textTertiary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        MeshIconButton(
            icon = MeshIcons.Sparkle,
            contentDescription = "Customize widgets",
            onClick = onToggleCustomize,
            tint = if (customizing) pal.accent else pal.textSecondary,
            containerColor = if (customizing) pal.accentSoft else pal.fill,
        )
        Spacer(Modifier.width(8.dp))
        MeshButton(
            text = if (editing) "Done" else "Edit",
            kind = if (editing) MeshButtonKind.Primary else MeshButtonKind.Tinted,
            pill = true,
            onClick = onToggleEdit,
        )
    }
}

// --- Grid ----------------------------------------------------------------------------------------

private class TileEvents(
    val onTap: () -> Unit,
    val onLongPress: () -> Unit,
    val onDragStart: () -> Unit,
    val onDragMove: (center: Offset) -> Unit,
    val onDragEnd: () -> Unit,
    val onRemove: () -> Unit,
    val onRemoved: () -> Unit,
    val onCycleSize: () -> Unit,
)

@Composable
private fun BoardGrid(
    state: MeshAppState,
    actions: MeshUiActions,
    store: WidgetBoardStore,
    board: WidgetBoardConfig,
    editing: Boolean,
    selectedId: Int,
    removing: SnapshotStateList<Int>,
    onSelect: (Int) -> Unit,
    onEnterEdit: (Int) -> Unit,
) {
    val density = LocalDensity.current
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    var liveOrder by remember { mutableStateOf<List<Int>?>(null) }
    var dragId by remember { mutableIntStateOf(-1) }
    val lastReorder = remember { longArrayOf(0L) }

    BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
        val cols = when {
            maxWidth >= 720.dp -> 6
            maxWidth >= 260.dp -> 4
            else -> 2
        }
        val gap = board.gap.dp
        val unit = (maxWidth - gap * (cols - 1)) / cols
        val rowH = unit.coerceIn(84.dp, 150.dp)

        val byId = board.widgets.associateBy { it.id }
        val order = liveOrder?.let { ids ->
            ids.mapNotNull { byId[it] } + board.widgets.filter { it.id !in ids }
        } ?: board.widgets
        val (cells, rows) = packWidgets(order.map { it.size.span(cols) }, cols)
        val unitPx = with(density) { unit.toPx() }
        val rowPx = with(density) { rowH.toPx() }
        val gapPx = with(density) { gap.toPx() }
        val rects = order.mapIndexed { i, w ->
            val (c, r) = cells[i]
            val (sc, sr) = w.size.span(cols)
            val left = c * (unitPx + gapPx)
            val top = r * (rowPx + gapPx)
            Rect(left, top, left + sc * unitPx + (sc - 1) * gapPx, top + sr * rowPx + (sr - 1) * gapPx)
        }
        val totalH = if (rows == 0) 0.dp else rowH * rows + gap * (rows - 1)
        val animH by animateDpAsState(
            targetValue = totalH,
            animationSpec = MeshPhysics.styled(0.8f, 380f, style, reduced, Dp.VisibilityThreshold),
            label = "boardHeight",
        )

        // Moves the dragged widget into the slot whose core (inner 60 %) holds the finger.
        fun dragMove(center: Offset) {
            val ids = liveOrder ?: return
            val now = SystemClock.uptimeMillis()
            if (now - lastReorder[0] < 120) return
            for ((j, other) in order.withIndex()) {
                if (other.id == dragId) continue
                val r = rects[j]
                val core = Rect(
                    r.left + r.width * 0.2f,
                    r.top + r.height * 0.2f,
                    r.right - r.width * 0.2f,
                    r.bottom - r.height * 0.2f,
                )
                if (core.contains(center)) {
                    val from = ids.indexOf(dragId)
                    val to = ids.indexOf(other.id)
                    if (from < 0 || to < 0) return
                    val next = ids.toMutableList()
                    next.removeAt(from)
                    next.add(to, dragId)
                    liveOrder = next
                    lastReorder[0] = now
                    return
                }
            }
        }

        Box(modifier = Modifier.fillMaxWidth().height(animH)) {
            order.forEachIndexed { i, w ->
                key(w.id) {
                    val rect = rects[i]
                    val (sc, sr) = w.size.span(cols)
                    WidgetTile(
                        w = w,
                        board = board,
                        store = store,
                        state = state,
                        actions = actions,
                        target = rect.topLeft,
                        tileW = with(density) { rect.width.toDp() },
                        tileH = with(density) { rect.height.toDp() },
                        gridCols = cols,
                        editing = editing,
                        selected = editing && w.id == selectedId,
                        dragging = dragId == w.id,
                        removing = w.id in removing,
                        events = TileEvents(
                            onTap = {
                                when {
                                    editing -> onSelect(if (selectedId == w.id) -1 else w.id)
                                    w.kind != WidgetKind.ACTIONS -> actions.navigate(w.kind.destination)
                                }
                            },
                            onLongPress = { onEnterEdit(w.id) },
                            onDragStart = {
                                dragId = w.id
                                liveOrder = order.map { it.id }
                                onSelect(w.id)
                            },
                            onDragMove = { center -> dragMove(center) },
                            onDragEnd = {
                                liveOrder?.let { ids -> store.update { it.reorder(ids) } }
                                liveOrder = null
                                dragId = -1
                            },
                            onRemove = { if (w.id !in removing) removing += w.id },
                            onRemoved = {
                                removing -= w.id
                                store.update { it.remove(w.id) }
                                if (selectedId == w.id) onSelect(-1)
                            },
                            onCycleSize = { store.update { b -> b.edit(w.id) { it.copy(size = it.size.next()) } } },
                        ),
                    )
                }
            }
        }
    }
}

@Composable
private fun WidgetTile(
    w: WidgetInstance,
    board: WidgetBoardConfig,
    store: WidgetBoardStore,
    state: MeshAppState,
    actions: MeshUiActions,
    target: Offset,
    tileW: Dp,
    tileH: Dp,
    gridCols: Int,
    editing: Boolean,
    selected: Boolean,
    dragging: Boolean,
    removing: Boolean,
    events: TileEvents,
) {
    val pal = LocalMeshPalette.current
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val amp = physicsAmp()
    val scope = rememberCoroutineScope()
    val ev by rememberUpdatedState(events)
    val fade = board.fade.factor

    // Position: glides to its packed slot; follows the finger while dragged.
    val pos = remember { Animatable(target, Offset.VectorConverter) }
    val dragPos = remember { mutableStateOf(Offset.Zero) }
    val dropFrom = remember { mutableStateOf<Offset?>(null) }
    val jelly = rememberJelly()
    LaunchedEffect(target, dragging, style, reduced) {
        if (dragging) return@LaunchedEffect
        dropFrom.value?.let { from ->
            pos.snapTo(from)
            dropFrom.value = null
            launch { jelly.kick(1.6f) }
        }
        pos.animateTo(target, MeshPhysics.styled(0.72f, 380f, style, reduced, Offset.VisibilityThreshold))
    }
    val sizeSpec = MeshPhysics.styled(0.74f, 420f, style, reduced, Dp.VisibilityThreshold)
    val width by animateDpAsState(tileW, sizeSpec, label = "tileW")
    val height by animateDpAsState(tileH, sizeSpec, label = "tileH")

    // Arrival: page-wide cascade on first show, immediate pop for freshly added widgets.
    val cascade = LocalCascade.current
    val slot = remember {
        when {
            reduced -> -1
            store.consumeFresh(w.id) -> 0
            else -> cascade?.ticket() ?: -1
        }
    }
    val appear = remember { Animatable(if (slot >= 0) 0f else 1f) }
    LaunchedEffect(Unit) {
        if (slot >= 0) {
            delay(min(slot, 12) * 35L)
            appear.animateTo(1f, MeshPhysics.styled(0.5f, 484f * fade * fade, style, false))
        }
    }

    // Removal: fade + shrink, then drop it from the board.
    val gone = remember { Animatable(0f) }
    LaunchedEffect(removing) {
        if (removing) {
            gone.animateTo(
                1f,
                if (reduced) tween(0) else spring(dampingRatio = 1f, stiffness = 484f * fade * fade),
            )
            ev.onRemoved()
        }
    }

    // Size change: jelly kick (stretch when growing, squash when shrinking).
    val lastSize = remember { mutableStateOf(w.size) }
    LaunchedEffect(w.size) {
        if (lastSize.value != w.size) {
            val grew = w.size.ordinal > lastSize.value.ordinal
            lastSize.value = w.size
            jelly.kick(if (grew) 1.8f else -1.8f)
        }
    }

    val lift by animateFloatAsState(
        targetValue = if (dragging) 1f else 0f,
        animationSpec = MeshPhysics.styled(0.6f, 520f, style, reduced),
        label = "tileLift",
    )
    val outline by animateFloatAsState(
        targetValue = if (selected) 1f else 0f,
        animationSpec = MeshPhysics.bouncy(style, reduced),
        label = "tileOutline",
    )
    val tilt = remember { Animatable(0f) }
    val jellySpec = MeshPhysics.jelly<Float>(style, reduced)
    val tiltParams by rememberUpdatedState(jellySpec to amp)

    val hue = board.hueOf(w).color(pal)
    val surface = board.styleOf(w)
    val look = lookFor(surface, hue, pal)
    val shape = RoundedCornerShape(board.corner.dp)
    val sizePx = with(LocalDensity.current) { Size(tileW.toPx(), tileH.toPx()) }
    val currentSize by rememberUpdatedState(sizePx)

    Box(
        modifier = Modifier
            .offset {
                val p = if (dragging) dragPos.value else dropFrom.value ?: pos.value
                IntOffset(p.x.roundToInt(), p.y.roundToInt())
            }
            .zIndex(if (dragging) 2f else if (removing) 0f else 1f)
            .size(width, height)
            .wiggle(editing && !dragging && !removing, seed = w.id, strength = board.jiggle.factor)
            .graphicsLayer {
                val a = appear.value
                val g = gone.value
                alpha = (a.coerceIn(0f, 1f) * (1f - g)).coerceIn(0f, 1f)
                val base = (0.82f + 0.18f * a) * (1f - 0.35f * g) * (1f + 0.06f * lift)
                scaleX = base * (1f + jelly.value)
                scaleY = base * (1f - jelly.value)
                rotationZ = tilt.value
            }
            .then(
                if (!editing) {
                    Modifier.meshPressable(
                        pressedScale = 0.975f,
                        onLongClick = { ev.onLongPress() },
                        onClick = { ev.onTap() },
                    )
                } else {
                    Modifier
                },
            )
            .shadow(
                elevation = (if (pal.isDark) 0.dp else 2.dp) + 16.dp * lift,
                shape = shape,
                ambientColor = Color.Black.copy(alpha = 0.10f),
                spotColor = Color.Black.copy(alpha = 0.16f),
            )
            .clip(shape)
            .widgetSurface(surface, hue, pal, shape)
            .then(
                if (outline > 0.01f) {
                    Modifier.border(2.dp, pal.accent.copy(alpha = outline.coerceIn(0f, 1f)), shape)
                } else {
                    Modifier
                },
            ),
    ) {
        AnimatedContent(
            targetState = w.size,
            transitionSpec = {
                fadeIn(tween(durationMillis = 220, delayMillis = 60))
                    .togetherWith(fadeOut(tween(90)))
                    .using(SizeTransform(clip = false))
            },
            contentAlignment = Alignment.TopStart,
            modifier = Modifier.fillMaxSize(),
            label = "tileContent",
        ) { s ->
            val (c, r) = s.span(gridCols)
            TileBody(
                kind = w.kind,
                g = TileGeom(c, r),
                look = look,
                showTitles = board.showTitles,
                state = state,
                actions = actions,
                enabled = !editing,
            )
        }

        if (editing) {
            // Edit-mode gesture layer: sits above the content so its buttons don't fire.
            Box(
                modifier = Modifier
                    .matchParentSize()
                    .pointerInput(w.id) {
                        detectTapGestures(onTap = { ev.onTap() })
                    }
                    .pointerInput(w.id) {
                        detectDragGestures(
                            onDragStart = {
                                dragPos.value = pos.value
                                ev.onDragStart()
                            },
                            onDragEnd = {
                                dropFrom.value = dragPos.value
                                ev.onDragEnd()
                            },
                            onDragCancel = {
                                dropFrom.value = dragPos.value
                                ev.onDragEnd()
                            },
                            onDrag = { change, amount ->
                                change.consume()
                                dragPos.value += amount
                                val (spec, a) = tiltParams
                                if (a > 0f) {
                                    scope.launch {
                                        tilt.animateTo(0f, spec, initialVelocity = tilt.velocity + amount.x / density * 3f * a)
                                    }
                                }
                                val sz = currentSize
                                ev.onDragMove(dragPos.value + Offset(sz.width / 2f, sz.height / 2f))
                            },
                        )
                    },
            )
        }

        AnimatedVisibility(
            visible = editing && !removing,
            modifier = Modifier.align(Alignment.TopStart).padding(6.dp),
            enter = scaleIn(MeshPhysics.bouncy(style, reduced)) + fadeIn(tween(120)),
            exit = scaleOut(tween(120)) + fadeOut(tween(100)),
        ) {
            EditBadge(
                icon = MeshIcons.Minus,
                background = pal.red,
                contentDescription = "Remove ${w.kind.label}",
                onClick = { ev.onRemove() },
            )
        }
        AnimatedVisibility(
            visible = editing && !removing,
            modifier = Modifier.align(Alignment.BottomEnd).padding(6.dp),
            enter = scaleIn(MeshPhysics.bouncy(style, reduced)) + fadeIn(tween(120)),
            exit = scaleOut(tween(120)) + fadeOut(tween(100)),
        ) {
            SizeBadge(size = w.size, onClick = { ev.onCycleSize() })
        }
    }
}

@Composable
private fun EditBadge(icon: ImageVector, background: Color, contentDescription: String, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .meshPressable(pressedScale = 0.88f, hapticTap = true, onClick = onClick)
            .size(24.dp)
            .shadow(3.dp, CircleShape)
            .clip(CircleShape)
            .background(background)
            .semantics { this.contentDescription = contentDescription },
        contentAlignment = Alignment.Center,
    ) {
        Icon(imageVector = icon, contentDescription = null, tint = Color.White, modifier = Modifier.size(14.dp))
    }
}

@Composable
private fun SizeBadge(size: WidgetSize, onClick: () -> Unit) {
    val pal = LocalMeshPalette.current
    Row(
        modifier = Modifier
            .meshPressable(pressedScale = 0.9f, hapticTap = true, onClick = onClick)
            .height(24.dp)
            .shadow(3.dp, CircleShape)
            .clip(CircleShape)
            .background(pal.surfaceRaised)
            .padding(horizontal = 8.dp)
            .semantics { contentDescription = "Size ${size.label}, tap to change" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Icon(imageVector = MeshIcons.Resize, contentDescription = null, tint = pal.accent, modifier = Modifier.size(12.dp))
        AnimatedContent(
            targetState = size.short,
            transitionSpec = { (fadeIn(tween(140)) + scaleIn(initialScale = 0.6f)).togetherWith(fadeOut(tween(80))) },
            label = "sizeBadge",
        ) { t ->
            Text(text = t, fontSize = 11.sp, lineHeight = 13.4.sp, fontWeight = FontWeight.Bold, color = pal.text)
        }
    }
}

// --- Customize panel -----------------------------------------------------------------------------

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CustomizePanel(store: WidgetBoardStore, board: WidgetBoardConfig) {
    val pal = LocalMeshPalette.current
    MeshCard(contentPadding = 14.dp, verticalSpacing = 12.dp) {
        PanelLabel("Add widgets")
        val full = board.widgets.size >= WidgetBoardConfig.MAX_WIDGETS
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            WidgetKind.entries.forEach { kind ->
                val hue = kind.defaultHue.color(pal)
                Row(
                    modifier = Modifier
                        .meshPressable(enabled = !full, pressedScale = 0.93f, hapticTap = true, onClick = { store.add(kind) })
                        .height(32.dp)
                        .clip(CircleShape)
                        .background(pal.soft(hue))
                        .padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(imageVector = kindIcon(kind), contentDescription = null, tint = hue, modifier = Modifier.size(15.dp))
                    Text(text = kind.label, fontSize = 12.sp, lineHeight = 14.6.sp, fontWeight = FontWeight.Medium, color = pal.text, maxLines = 1)
                    Icon(imageVector = MeshIcons.Plus, contentDescription = null, tint = pal.textTertiary, modifier = Modifier.size(12.dp))
                }
            }
        }

        PanelLabel("Surface")
        MeshSegmentedControl(
            options = WidgetStyle.entries.map { it.label },
            selectedIndex = board.style.ordinal,
            onSelect = { i -> store.update { it.copy(style = WidgetStyle.entries[i]) } },
        )

        PanelLabel("Color")
        Swatches(selected = board.accent, onPick = { h -> store.update { it.copy(accent = h) } })

        LabeledSlider(
            label = "Corners",
            value = board.corner,
            range = WidgetBoardConfig.CORNER_MIN..WidgetBoardConfig.CORNER_MAX,
            onChange = { v -> store.preview { it.copy(corner = v) } },
            onDone = { store.persist() },
        )
        LabeledSlider(
            label = "Spacing",
            value = board.gap,
            range = WidgetBoardConfig.GAP_MIN..WidgetBoardConfig.GAP_MAX,
            onChange = { v -> store.preview { it.copy(gap = v) } },
            onDone = { store.persist() },
        )
        Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "Show titles",
                style = MaterialTheme.typography.bodyMedium,
                color = pal.text,
                modifier = Modifier.weight(1f),
            )
            MeshSwitch(
                checked = board.showTitles,
                onCheckedChange = { on -> store.update { it.copy(showTitles = on) } },
            )
        }

        PanelLabel("Wiggle in edit mode")
        MeshSegmentedControl(
            options = Jiggle.entries.map { it.label },
            selectedIndex = board.jiggle.ordinal,
            onSelect = { i -> store.update { it.copy(jiggle = Jiggle.entries[i]) } },
        )
        PanelLabel("Fade in & out")
        MeshSegmentedControl(
            options = FadeSpeed.entries.map { it.label },
            selectedIndex = board.fade.ordinal,
            onSelect = { i -> store.update { it.copy(fade = FadeSpeed.entries[i]) } },
        )
        PanelLabel("Animations · whole app")
        MeshSegmentedControl(
            options = MotionStyle.entries.map { it.label },
            selectedIndex = board.motion.ordinal,
            onSelect = { i -> store.update { it.copy(motion = MotionStyle.entries[i]) } },
        )
        MeshButton(
            text = "Reset Board",
            icon = MeshIcons.Refresh,
            kind = MeshButtonKind.DestructiveTinted,
            onClick = { store.update { WidgetBoardConfig(motion = it.motion) } },
        )
    }
}

@Composable
private fun SelectedEditor(
    store: WidgetBoardStore,
    board: WidgetBoardConfig,
    w: WidgetInstance,
    onRemove: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    val hue = board.hueOf(w).color(pal)
    MeshCard(contentPadding = 14.dp, verticalSpacing = 12.dp) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconWell(icon = kindIcon(w.kind), color = hue, size = 32.dp)
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = w.kind.label,
                    style = MaterialTheme.typography.titleSmall,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = "${w.size.label} · ${board.styleOf(w).label}",
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                    maxLines = 1,
                )
            }
            MeshButton(
                text = "Remove",
                icon = MeshIcons.Trash,
                kind = MeshButtonKind.DestructiveTinted,
                onClick = onRemove,
            )
        }
        PanelLabel("Size")
        MeshSegmentedControl(
            options = listOf("Small", "Medium", "Large", "XL"),
            selectedIndex = w.size.ordinal,
            onSelect = { i -> store.update { b -> b.edit(w.id) { it.copy(size = WidgetSize.entries[i]) } } },
        )
        PanelLabel("Surface")
        val surfaces = listOf<WidgetStyle?>(null) + WidgetStyle.entries
        MeshSegmentedControl(
            options = surfaces.map { it?.label ?: "Board" },
            selectedIndex = surfaces.indexOf(w.style).coerceAtLeast(0),
            onSelect = { i -> store.update { b -> b.edit(w.id) { it.copy(style = surfaces[i]) } } },
        )
        PanelLabel("Color")
        Swatches(selected = w.accent, onPick = { h -> store.update { b -> b.edit(w.id) { it.copy(accent = h) } } })
    }
}

@Composable
internal fun PanelLabel(text: String) {
    Text(
        text = text.uppercase(),
        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold, letterSpacing = 0.6.sp),
        color = LocalMeshPalette.current.textTertiary,
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Swatches(selected: Hue?, onPick: (Hue?) -> Unit) {
    val pal = LocalMeshPalette.current
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Swatch(color = null, label = "Automatic", selected = selected == null, onClick = { onPick(null) })
        Hue.entries.forEach { h ->
            Swatch(
                color = h.color(pal),
                label = h.name.lowercase().replaceFirstChar { it.uppercase() },
                selected = selected == h,
                onClick = { onPick(h) },
            )
        }
    }
}

@Composable
internal fun Swatch(color: Color?, label: String, selected: Boolean, onClick: () -> Unit) {
    val pal = LocalMeshPalette.current
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val ring by animateFloatAsState(
        targetValue = if (selected) 1f else 0f,
        animationSpec = MeshPhysics.bouncy(style, reduced),
        label = "swatchRing",
    )
    val auto = remember(pal) {
        Brush.sweepGradient(listOf(pal.red, pal.orange, pal.green, pal.teal, pal.accent, pal.purple, pal.pink, pal.red))
    }
    Canvas(
        modifier = Modifier
            .meshPressable(pressedScale = 0.88f, hapticTap = true, onClick = onClick)
            .size(30.dp)
            .semantics { contentDescription = if (selected) "$label, selected" else label },
    ) {
        val r = size.minDimension / 2f
        val inner = r * (1f - 0.26f * ring.coerceIn(0f, 1.2f))
        if (color != null) drawCircle(color, inner) else drawCircle(auto, inner)
        if (ring > 0.01f) {
            drawCircle(
                color = color ?: pal.text,
                radius = r - 1.dp.toPx(),
                alpha = ring.coerceIn(0f, 1f),
                style = Stroke(width = 2.dp.toPx()),
            )
        }
    }
}

@Composable
private fun LabeledSlider(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    onChange: (Float) -> Unit,
    onDone: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    Column {
        Row(modifier = Modifier.fillMaxWidth()) {
            Text(text = label, style = MaterialTheme.typography.bodyMedium, color = pal.text, modifier = Modifier.weight(1f))
            Text(text = "${value.roundToInt()} dp", style = MaterialTheme.typography.bodySmall, color = pal.textSecondary)
        }
        Slider(
            value = value,
            onValueChange = onChange,
            onValueChangeFinished = onDone,
            valueRange = range,
            colors = SliderDefaults.colors(
                thumbColor = Color.White,
                activeTrackColor = pal.accent,
                inactiveTrackColor = pal.fillStrong,
            ),
        )
    }
}

// --- Widget bodies -------------------------------------------------------------------------------

@Composable
private fun TileBody(
    kind: WidgetKind,
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    when (kind) {
        WidgetKind.MESH -> MeshBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.DEVICES -> DevicesBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.CLIPBOARD -> ClipboardBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.CALLS -> CallsBody(g, look, showTitles, state)
        WidgetKind.MESSAGES -> MessagesBody(g, look, showTitles, state)
        WidgetKind.NOTIFICATIONS -> NotificationsBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.HOTSPOT -> HotspotBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.FILES -> FilesBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.ACTIONS -> ActionsBody(g, look, showTitles, state, actions, enabled)
        WidgetKind.ACTIVITY -> ActivityBody(g, look, showTitles, state)
    }
}

@Composable
private fun TileScaffold(
    kind: WidgetKind,
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    trailing: (@Composable () -> Unit)? = null,
    body: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(if (g.tall) 12.dp else 10.dp),
        verticalArrangement = Arrangement.spacedBy(if (g.tall) 6.dp else 2.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TileIcon(kind, look)
            if (showTitles && !g.small) {
                Spacer(Modifier.width(8.dp))
                Text(
                    text = kind.label,
                    fontSize = 13.sp,
                    lineHeight = 15.9.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = look.fg2,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
            } else {
                Spacer(Modifier.weight(1f))
            }
            trailing?.invoke()
        }
        body()
    }
}

@Composable
private fun TileIcon(kind: WidgetKind, look: Look) {
    Box(
        modifier = Modifier
            .size(22.dp)
            .clip(RoundedCornerShape(6.dp))
            .background(look.wellBg),
        contentAlignment = Alignment.Center,
    ) {
        Icon(imageVector = kindIcon(kind), contentDescription = null, tint = look.wellFg, modifier = Modifier.size(13.dp))
    }
}

@Composable
private fun HeroStat(value: String, caption: String?, look: Look, big: Boolean = false) {
    Column {
        Text(
            text = value,
            fontSize = if (big) 30.sp else 20.sp,
            lineHeight = if (big) 34.sp else 24.sp,
            fontWeight = FontWeight.Bold,
            color = look.fg,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (caption != null) {
            Text(text = caption, fontSize = 11.sp, lineHeight = 13.4.sp, color = look.fg3, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun ChipButton(
    text: String,
    look: Look,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .meshPressable(enabled = enabled, pressedScale = 0.93f, hapticTap = true, onClick = onClick)
            .height(28.dp)
            .clip(CircleShape)
            .background(look.chip)
            .padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        if (icon != null) {
            Icon(imageVector = icon, contentDescription = null, tint = look.chipFg, modifier = Modifier.size(13.dp))
        }
        Text(text = text, fontSize = 12.sp, lineHeight = 14.6.sp, fontWeight = FontWeight.SemiBold, color = look.chipFg, maxLines = 1)
    }
}

@Composable
private fun MiniRow(
    title: String,
    subtitle: String?,
    look: Look,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        leading?.invoke()
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                fontSize = 13.sp,
                lineHeight = 15.9.sp,
                fontWeight = FontWeight.Medium,
                color = look.fg,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle != null) {
                Text(text = subtitle, fontSize = 11.sp, lineHeight = 13.4.sp, color = look.fg3, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing?.invoke()
    }
}

@Composable
private fun Dot(color: Color, size: Dp = 8.dp) {
    Box(
        modifier = Modifier
            .size(size)
            .clip(CircleShape)
            .background(color),
    )
}

@Composable
private fun EmptyLine(text: String, look: Look) {
    Text(text = text, fontSize = 12.sp, lineHeight = 14.6.sp, color = look.fg3, maxLines = 2, overflow = TextOverflow.Ellipsis)
}

/** Lays rows out in [columns] balanced columns, as many as fit the available height. */
@Composable
private fun <T> FitList(
    items: List<T>,
    modifier: Modifier = Modifier,
    columns: Int = 1,
    rowHeight: Dp = 34.dp,
    spacing: Dp = 4.dp,
    row: @Composable (T) -> Unit,
) {
    BoxWithConstraints(modifier = modifier) {
        val perCol = if (maxHeight == Dp.Infinity) {
            3
        } else {
            ((maxHeight + spacing) / (rowHeight + spacing)).toInt().coerceAtLeast(1)
        }
        val shown = items.take(perCol * columns)
        val used = ceil(shown.size / columns.toFloat()).toInt().coerceAtLeast(1)
        Row(modifier = Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            for (c in 0 until columns) {
                val chunk = shown.drop(c * used).take(used)
                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(spacing)) {
                    chunk.forEach { item ->
                        Box(
                            modifier = Modifier.height(rowHeight).fillMaxWidth(),
                            contentAlignment = Alignment.CenterStart,
                        ) { row(item) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Ring(
    fraction: Float,
    look: Look,
    size: Dp,
    stroke: Dp = 7.dp,
    content: @Composable BoxScope.() -> Unit,
) {
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val f by animateFloatAsState(
        targetValue = fraction.coerceIn(0f, 1f),
        animationSpec = MeshPhysics.bouncy(style, reduced),
        label = "ring",
    )
    Box(modifier = Modifier.size(size), contentAlignment = Alignment.Center) {
        Canvas(modifier = Modifier.matchParentSize()) {
            val sw = stroke.toPx()
            val inset = sw / 2f
            val arcSize = Size(this.size.width - sw, this.size.height - sw)
            drawArc(
                color = look.track,
                startAngle = 0f,
                sweepAngle = 360f,
                useCenter = false,
                topLeft = Offset(inset, inset),
                size = arcSize,
                style = Stroke(width = sw),
            )
            if (f > 0.001f) {
                drawArc(
                    color = look.accent,
                    startAngle = -90f,
                    sweepAngle = 360f * f,
                    useCenter = false,
                    topLeft = Offset(inset, inset),
                    size = arcSize,
                    style = Stroke(width = sw, cap = StrokeCap.Round),
                )
            }
        }
        content()
    }
}

// --- Per-kind bodies -----------------------------------------------------------------------------

@Composable
private fun MeshBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val pal = LocalMeshPalette.current
    val online = state.onlinePeers.size
    val total = state.pairedPeers.size
    val paused = state.prefs.connectionsPaused
    val status = when {
        paused -> "Paused"
        online > 0 -> "Connected"
        total == 0 -> "Not paired"
        else -> "Searching"
    }
    val statusColor = when {
        paused -> pal.orange
        online > 0 -> pal.green
        else -> look.fg3
    }
    val fraction = if (total == 0) 0f else online / total.toFloat()
    TileScaffold(WidgetKind.MESH, g, look, showTitles) {
        when {
            g.small -> {
                HeroStat(if (total == 0) "0" else "$online/$total", null, look)
                Text(text = status, fontSize = 11.sp, lineHeight = 13.4.sp, color = statusColor, maxLines = 1)
            }
            !g.tall -> Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.weight(1f)) {
                    HeroStat("$online", "of $total online · $status", look)
                }
                Ring(fraction, look, size = 36.dp, stroke = 5.dp) {}
            }
            else -> Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Ring(fraction, look, size = 64.dp) {
                        Text(text = "$online", fontSize = 18.sp, lineHeight = 22.0.sp, fontWeight = FontWeight.Bold, color = look.fg)
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Dot(statusColor)
                            Text(text = status, fontSize = 14.sp, lineHeight = 17.1.sp, fontWeight = FontWeight.SemiBold, color = look.fg, maxLines = 1)
                        }
                        Text(text = "$online of $total devices online", fontSize = 11.sp, lineHeight = 13.4.sp, color = look.fg3, maxLines = 1)
                        if (g.wide) {
                            Spacer(Modifier.height(6.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                ChipButton(
                                    text = if (paused) "Resume" else "Pause",
                                    look = look,
                                    icon = if (paused) MeshIcons.Play else MeshIcons.Pause,
                                    enabled = enabled,
                                    onClick = { actions.setPaused(!paused) },
                                )
                                ChipButton(
                                    text = "Pair",
                                    look = look,
                                    icon = MeshIcons.QrCode,
                                    enabled = enabled,
                                    onClick = { actions.requestPairingQr() },
                                )
                            }
                        }
                    }
                }
                FitList(
                    items = state.pairedPeers,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                    rowHeight = 22.dp,
                ) { p ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Dot(if (p.online) pal.green else look.fg3.copy(alpha = 0.5f), 7.dp)
                        Text(text = p.name, fontSize = 12.sp, lineHeight = 14.6.sp, color = look.fg2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

@Composable
private fun DevicesBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val peers = state.pairedPeers.sortedByDescending { it.online }
    TileScaffold(WidgetKind.DEVICES, g, look, showTitles) {
        when {
            peers.isEmpty() -> {
                if (g.small) {
                    HeroStat("0", "paired", look)
                } else {
                    EmptyLine("No paired devices yet", look)
                    if (g.tall) {
                        ChipButton("Pair a device", look, MeshIcons.QrCode, enabled) { actions.requestPairingQr() }
                    }
                }
            }
            g.small -> HeroStat("${state.onlinePeers.size}", "online", look)
            !g.tall -> Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                peers.take(if (g.wide) 6 else 3).forEach { p ->
                    DeviceAvatar(platform = p.platform, online = p.online, size = 32.dp)
                }
                if (peers.size > 3 && !g.wide) {
                    Text(text = "+${peers.size - 3}", fontSize = 12.sp, lineHeight = 14.6.sp, color = look.fg3)
                }
            }
            else -> FitList(
                items = peers,
                modifier = Modifier.weight(1f).fillMaxWidth(),
                columns = if (g.wide) 2 else 1,
                rowHeight = 36.dp,
            ) { p ->
                MiniRow(
                    title = p.name,
                    subtitle = (if (p.online) "Online · " else "Offline · ") + platformLabel(p.platform),
                    look = look,
                    leading = { DeviceAvatar(platform = p.platform, online = p.online, size = 30.dp) },
                )
            }
        }
    }
}

@Composable
private fun ClipboardBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val clips = state.clips
    TileScaffold(WidgetKind.CLIPBOARD, g, look, showTitles) {
        when {
            g.small -> HeroStat("${clips.size}", "clips", look)
            !g.tall -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val c = clips.firstOrNull()
                Text(
                    text = when {
                        c == null -> "Nothing synced yet"
                        c.isImage -> "Image from ${c.originName}"
                        else -> c.preview
                    },
                    fontSize = 13.sp,
                    lineHeight = 15.9.sp,
                    color = if (c == null) look.fg3 else look.fg,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                ChipButton("Send", look, MeshIcons.Send, enabled) { actions.sendClipboardNow() }
            }
            else -> {
                if (clips.isEmpty()) EmptyLine("Copy something on any device — it shows up here.", look)
                FitList(
                    items = clips.withIndex().toList(),
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                ) { (i, c) ->
                    MiniRow(
                        title = if (c.isImage) "Image" else c.preview,
                        subtitle = "from ${c.originName}",
                        look = look,
                        leading = {
                            Icon(
                                imageVector = if (c.isImage) MeshIcons.Image else MeshIcons.Text,
                                contentDescription = null,
                                tint = look.accent,
                                modifier = Modifier.size(16.dp),
                            )
                        },
                        trailing = {
                            ChipButton("Copy", look, null, enabled) { actions.recopyClip(i) }
                        },
                    )
                }
                ChipButton("Send clipboard", look, MeshIcons.Send, enabled) { actions.sendClipboardNow() }
            }
        }
    }
}

@Composable
private fun CallsBody(g: TileGeom, look: Look, showTitles: Boolean, state: MeshAppState) {
    val pal = LocalMeshPalette.current
    val log = state.callLog
    val missed = log.count { it.kind == "missed" }
    val active = state.activeCall?.takeIf { it.state != "ended" }
    TileScaffold(WidgetKind.CALLS, g, look, showTitles) {
        when {
            g.small -> HeroStat("$missed", "missed", look)
            active != null && !g.tall -> MiniRow(
                title = active.contactName ?: active.number ?: "Call",
                subtitle = active.state.replaceFirstChar { it.uppercase() },
                look = look,
                leading = { Dot(pal.green, 9.dp) },
            )
            !g.tall -> {
                val c = log.firstOrNull()
                if (c == null) {
                    EmptyLine("No recent calls", look)
                } else {
                    MiniRow(
                        title = c.name.ifBlank { c.number },
                        subtitle = callSubtitle(c.kind, c.durationSec),
                        look = look,
                        leading = { CallGlyph(c.kind, look) },
                    )
                }
            }
            else -> {
                if (log.isEmpty()) EmptyLine("No recent calls", look)
                FitList(
                    items = log,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                ) { c ->
                    MiniRow(
                        title = c.name.ifBlank { c.number },
                        subtitle = callSubtitle(c.kind, c.durationSec),
                        look = look,
                        leading = { CallGlyph(c.kind, look) },
                    )
                }
            }
        }
    }
}

private fun callSubtitle(kind: String, durationSec: Long): String {
    val k = kind.replaceFirstChar { it.uppercase() }
    return if (durationSec > 0) "$k · ${formatDurationSec(durationSec)}" else k
}

@Composable
private fun CallGlyph(kind: String, look: Look) {
    val pal = LocalMeshPalette.current
    Icon(
        imageVector = if (kind == "missed") MeshIcons.CallEnd else MeshIcons.Phone,
        contentDescription = null,
        tint = if (kind == "missed") pal.red else look.accent,
        modifier = Modifier.size(16.dp),
    )
}

@Composable
private fun MessagesBody(g: TileGeom, look: Look, showTitles: Boolean, state: MeshAppState) {
    val sms = state.recentSms
    TileScaffold(WidgetKind.MESSAGES, g, look, showTitles) {
        when {
            g.small -> HeroStat("${sms.size}", "recent", look)
            !g.tall -> {
                val m = sms.firstOrNull()
                if (m == null) {
                    EmptyLine("No recent messages", look)
                } else {
                    MiniRow(title = m.contactName ?: m.address, subtitle = m.body, look = look)
                }
            }
            else -> {
                if (sms.isEmpty()) EmptyLine("No recent messages", look)
                FitList(
                    items = sms,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                ) { m ->
                    MiniRow(
                        title = m.contactName ?: m.address,
                        subtitle = m.body,
                        look = look,
                        trailing = { Text(relativeTimeLabel(m.timestampMs), fontSize = 10.sp, lineHeight = 12.2.sp, color = look.fg3) },
                    )
                }
            }
        }
    }
}

@Composable
private fun NotificationsBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val notifs = state.mirroredNotifs
    TileScaffold(WidgetKind.NOTIFICATIONS, g, look, showTitles) {
        when {
            g.small -> HeroStat("${notifs.size}", "alerts", look)
            !g.tall -> {
                val n = notifs.firstOrNull()
                if (n == null) {
                    EmptyLine("You're all caught up", look)
                } else {
                    MiniRow(
                        title = n.title.ifBlank { n.appName },
                        subtitle = "${n.appName} · ${n.fromName}",
                        look = look,
                        trailing = n.otp?.let { otp ->
                            @Composable { ChipButton(otp, look, MeshIcons.Copy, enabled) { actions.copyOtp(otp) } }
                        },
                    )
                }
            }
            else -> {
                if (notifs.isEmpty()) EmptyLine("You're all caught up", look)
                FitList(
                    items = notifs,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                ) { n ->
                    MiniRow(
                        title = n.title.ifBlank { n.appName },
                        subtitle = n.body.ifBlank { "${n.appName} · ${n.fromName}" },
                        look = look,
                        trailing = n.otp?.let { otp ->
                            @Composable { ChipButton(otp, look, MeshIcons.Copy, enabled) { actions.copyOtp(otp) } }
                        } ?: @Composable { Text(relativeTimeLabel(n.timestampMs), fontSize = 10.sp, lineHeight = 12.2.sp, color = look.fg3) },
                    )
                }
            }
        }
    }
}

@Composable
private fun HotspotBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val pal = LocalMeshPalette.current
    val h = state.hotspot
    val idle = h.status.isBlank() || h.status.equals("Idle", ignoreCase = true) ||
        h.status.equals("Stopped", ignoreCase = true)
    TileScaffold(
        WidgetKind.HOTSPOT,
        g,
        look,
        showTitles,
        trailing = if (g.small) {
            @Composable { Dot(if (idle) look.fg3.copy(alpha = 0.5f) else pal.green) }
        } else {
            null
        },
    ) {
        when {
            g.small -> {
                Text(text = if (idle) "Off" else "On", fontSize = 20.sp, lineHeight = 24.4.sp, fontWeight = FontWeight.Bold, color = look.fg)
                Text(text = h.status.ifBlank { "Idle" }, fontSize = 11.sp, lineHeight = 13.4.sp, color = look.fg3, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            else -> {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = h.status.ifBlank { "Idle" },
                            fontSize = 15.sp,
                            lineHeight = 18.3.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = look.fg,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = if (h.ssid.isNotBlank()) h.ssid else "Share this phone's connection",
                            fontSize = 11.sp,
                            lineHeight = 13.4.sp,
                            color = look.fg3,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    ChipButton(
                        text = if (idle) "Start" else "Stop",
                        look = look,
                        icon = if (idle) MeshIcons.Play else MeshIcons.Pause,
                        enabled = enabled,
                        onClick = { if (idle) actions.startHotspot() else actions.stopHotspot() },
                    )
                }
                if (g.tall && !idle && h.goIp.isNotBlank()) {
                    MiniRow(title = "${h.goIp}:${h.port}", subtitle = "Group owner address", look = look)
                }
            }
        }
    }
}

@Composable
private fun FilesBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val transfers = state.transfers
    val active = transfers.count { it.state == "active" }
    TileScaffold(WidgetKind.FILES, g, look, showTitles) {
        when {
            g.small -> HeroStat("$active", "active", look)
            !g.tall -> {
                val t = transfers.firstOrNull()
                if (t == null) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        EmptyLine("No transfers", look)
                        Spacer(Modifier.weight(1f))
                        ChipButton("Send", look, MeshIcons.Send, enabled) { actions.pickAndSendFiles(null) }
                    }
                } else {
                    TransferRow(t.name, t.done, t.total, t.state, look)
                }
            }
            else -> {
                if (transfers.isEmpty()) EmptyLine("Send files to any paired device.", look)
                FitList(
                    items = transfers,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                    rowHeight = 32.dp,
                ) { t -> TransferRow(t.name, t.done, t.total, t.state, look) }
                ChipButton("Send files", look, MeshIcons.Send, enabled) { actions.pickAndSendFiles(null) }
            }
        }
    }
}

@Composable
private fun TransferRow(name: String, done: Long, total: Long, state: String, look: Look) {
    val pal = LocalMeshPalette.current
    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = name,
                fontSize = 13.sp,
                lineHeight = 15.9.sp,
                fontWeight = FontWeight.Medium,
                color = look.fg,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = when (state) {
                    "done" -> "Done"
                    "failed" -> "Failed"
                    else -> if (total > 0) "${(done * 100 / total)}%" else "…"
                },
                fontSize = 11.sp,
                lineHeight = 13.4.sp,
                color = if (state == "failed") pal.red else look.fg3,
            )
        }
        MeshProgressBar(
            progress = if (state == "done") 1f else if (total > 0) done / total.toFloat() else 0f,
            color = if (state == "failed") pal.red else look.accent,
        )
    }
}

private class QuickAction(
    val label: String,
    val icon: ImageVector,
    val hue: Hue,
    val enabled: Boolean = true,
    val onClick: () -> Unit,
)

@Composable
private fun ActionsBody(
    g: TileGeom,
    look: Look,
    showTitles: Boolean,
    state: MeshAppState,
    actions: MeshUiActions,
    enabled: Boolean,
) {
    val pal = LocalMeshPalette.current
    val paused = state.prefs.connectionsPaused
    val firstOnline = state.onlinePeers.firstOrNull()
    val hotspotIdle = state.hotspot.status.isBlank() || state.hotspot.status.equals("Idle", ignoreCase = true)
    val all = listOf(
        QuickAction("Send Clipboard", MeshIcons.Clipboard, Hue.ORANGE) { actions.sendClipboardNow() },
        QuickAction("Send Files", MeshIcons.Folder, Hue.PURPLE) { actions.pickAndSendFiles(null) },
        QuickAction("Find Device", MeshIcons.Speaker, Hue.PINK, enabled = firstOnline != null) {
            firstOnline?.let { actions.ringPeer(it.deviceId, it.name, true) }
        },
        QuickAction(if (hotspotIdle) "Hotspot" else "Stop Hotspot", MeshIcons.Hotspot, Hue.INDIGO) {
            if (hotspotIdle) actions.startHotspot() else actions.stopHotspot()
        },
        QuickAction(if (paused) "Resume" else "Pause", if (paused) MeshIcons.Play else MeshIcons.Pause, Hue.GREEN) {
            actions.setPaused(!paused)
        },
        QuickAction("Pair", MeshIcons.QrCode, Hue.BLUE) { actions.requestPairingQr() },
        QuickAction("Screen", MeshIcons.ScreenShare, Hue.TEAL) { actions.navigate(MeshDestination.SCREEN) },
        QuickAction("Sync Phone", MeshIcons.Refresh, Hue.RED) { actions.syncPhoneData() },
    )
    val (perRow, rowsN) = when {
        g.small -> 1 to 1
        g.wide && g.tall -> 4 to 2
        g.wide -> 4 to 1
        g.tall -> 2 to 2
        else -> 3 to 1
    }
    val shown = all.take(perRow * rowsN)
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(if (g.small) 8.dp else 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (showTitles && g.tall) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TileIcon(WidgetKind.ACTIONS, look)
                Spacer(Modifier.width(8.dp))
                Text(text = WidgetKind.ACTIONS.label, fontSize = 13.sp, lineHeight = 15.9.sp, fontWeight = FontWeight.SemiBold, color = look.fg2)
            }
        }
        for (r in 0 until rowsN) {
            Row(modifier = Modifier.weight(1f).fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (c in 0 until perRow) {
                    val a = shown.getOrNull(r * perRow + c)
                    if (a == null) {
                        Spacer(Modifier.weight(1f))
                    } else {
                        ActionCell(a, look, pal, showLabel = !g.small, enabled = enabled && a.enabled, modifier = Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

@Composable
private fun ActionCell(a: QuickAction, look: Look, pal: MeshPalette, showLabel: Boolean, enabled: Boolean, modifier: Modifier) {
    val hue = a.hue.color(pal)
    Column(
        modifier = modifier
            .meshPressable(enabled = enabled, pressedScale = 0.92f, hapticTap = true, onClick = a.onClick)
            .fillMaxHeight()
            .clip(RoundedCornerShape(12.dp))
            .background(if (look.accent == Color.White) Color.White.copy(alpha = 0.16f) else pal.soft(hue))
            .semantics { contentDescription = a.label },
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            imageVector = a.icon,
            contentDescription = null,
            tint = (if (look.accent == Color.White) Color.White else hue).copy(alpha = if (enabled) 1f else 0.4f),
            modifier = Modifier.size(20.dp),
        )
        if (showLabel) {
            Spacer(Modifier.height(3.dp))
            Text(
                text = a.label,
                fontSize = 10.sp,
                lineHeight = 12.2.sp,
                fontWeight = FontWeight.Medium,
                color = look.fg2.copy(alpha = if (enabled) 1f else 0.4f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 4.dp),
            )
        }
    }
}

@Composable
private fun ActivityBody(g: TileGeom, look: Look, showTitles: Boolean, state: MeshAppState) {
    val log = state.activityLog
    TileScaffold(WidgetKind.ACTIVITY, g, look, showTitles) {
        when {
            g.small -> HeroStat("${log.size}", "events", look)
            !g.tall -> {
                val a = log.firstOrNull()
                if (a == null) {
                    EmptyLine("Nothing yet", look)
                } else {
                    MiniRow(title = a.summary, subtitle = "${a.category} · ${relativeTimeLabel(a.timestampMs)}", look = look)
                }
            }
            else -> {
                if (log.isEmpty()) EmptyLine("Nothing yet", look)
                FitList(
                    items = log,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    columns = if (g.wide) 2 else 1,
                ) { a ->
                    MiniRow(
                        title = a.summary,
                        subtitle = a.category,
                        look = look,
                        leading = { Dot(look.accent, 7.dp) },
                        trailing = { Text(relativeTimeLabel(a.timestampMs), fontSize = 10.sp, lineHeight = 12.2.sp, color = look.fg3) },
                    )
                }
            }
        }
    }
}
