package dev.meshlink.widget

import dev.meshlink.core.MeshIpc
import kotlin.math.max

// ================================================================================================
// Native home-screen widget model (`docs/design-system.md` §8 "Native widgets").
//
// Pure Kotlin, no Android types: the `:svc` provider and the UI-process setup screen both use it,
// and the unit tests run it on the JVM. Deliberately separate from `ui.board` (the in-app board),
// because that package pulls in Compose and `:svc` must never load Compose (AGENTS.md §4).
// ================================================================================================

/** What a widget shows. [openTab] is the app tab a tap on the widget body opens. */
enum class HomeKind(val label: String, val icon: HomeIcon, val defaultHue: HomeHue, val openTab: Int) {
    MESH("Mesh", HomeIcon.NETWORK, HomeHue.BLUE, MeshIpc.TAB_HOME),
    CLIPBOARD("Clipboard", HomeIcon.CLIPBOARD, HomeHue.PURPLE, MeshIpc.TAB_CLIPBOARD),
    DEVICES("Devices", HomeIcon.DEVICES, HomeHue.TEAL, MeshIpc.TAB_DEVICES),
    ALERTS("Alerts", HomeIcon.BELL, HomeHue.RED, MeshIpc.TAB_ALERTS),
    CALLS("Calls", HomeIcon.PHONE, HomeHue.GREEN, MeshIpc.TAB_CALLS),
    MESSAGES("Messages", HomeIcon.MESSAGE, HomeHue.INDIGO, MeshIpc.TAB_CALLS),
    HOTSPOT("Hotspot", HomeIcon.HOTSPOT, HomeHue.ORANGE, MeshIpc.TAB_HOTSPOT),
    TRANSFERS("Transfers", HomeIcon.FOLDER, HomeHue.PINK, MeshIpc.TAB_FILES),
    ACTIVITY("Activity", HomeIcon.ACTIVITY, HomeHue.GRAY, MeshIpc.TAB_ACTIVITY),
    SHORTCUTS("Shortcuts", HomeIcon.SPARKLE, HomeHue.BLUE, MeshIpc.TAB_HOME),
    ;

    companion object {
        fun fromName(name: String?): HomeKind? = entries.firstOrNull { it.name == name }
    }
}

/** Widget background, mirroring the in-app board's styles. */
enum class HomeSurface(val label: String) {
    GLASS("Glass"),
    SOLID("Solid"),
    TINTED("Tinted"),
    GRADIENT("Gradient"),
    ;

    companion object {
        fun fromName(name: String?): HomeSurface? = entries.firstOrNull { it.name == name }
    }
}

/** System palette colors (light, dark): the same values as `MeshTheme`'s palettes. */
enum class HomeHue(val light: Int, val dark: Int) {
    BLUE(0xFF0071E3.toInt(), 0xFF0A84FF.toInt()),
    GREEN(0xFF28A745.toInt(), 0xFF30D158.toInt()),
    ORANGE(0xFFE07B00.toInt(), 0xFFFF9F0A.toInt()),
    RED(0xFFFF3B30.toInt(), 0xFFFF453A.toInt()),
    PURPLE(0xFFAF52DE.toInt(), 0xFFBF5AF2.toInt()),
    TEAL(0xFF2CA6BC.toInt(), 0xFF40C8E0.toInt()),
    INDIGO(0xFF5856D6.toInt(), 0xFF5E5CE6.toInt()),
    PINK(0xFFFF2D55.toInt(), 0xFFFF375F.toInt()),
    GRAY(0xFF8E8E93.toInt(), 0xFF8E8E93.toInt()),
    ;

    fun color(night: Boolean): Int = if (night) dark else light

    val label: String get() = name.lowercase().replaceFirstChar { it.uppercase() }

    companion object {
        fun fromName(name: String?): HomeHue? = entries.firstOrNull { it.name == name }
    }
}

/** Glyphs available to the widget (white vector drawables, tinted at render time). */
enum class HomeIcon {
    NETWORK, DEVICES, CLIPBOARD, PHONE, MESSAGE, BELL, HOTSPOT, FOLDER, SPARKLE, ACTIVITY,
    SEND, PLAY, PAUSE, COPY, QRCODE, SPEAKER, WIDGETS,
}

// --- Per-widget configuration ----------------------------------------------------------------------

/**
 * One placed widget's look. [hue] null = the kind's own color. [hideContent] replaces clip
 * previews, message bodies and alert text with "Hidden" (the widget is visible to anyone who
 * sees the home screen).
 */
data class HomeWidgetConfig(
    val kind: HomeKind = HomeKind.MESH,
    val surface: HomeSurface = HomeSurface.GLASS,
    val hue: HomeHue? = null,
    val showTitle: Boolean = true,
    val hideContent: Boolean = false,
) {
    val resolvedHue: HomeHue get() = hue ?: kind.defaultHue

    /** `KIND|SURFACE|HUE|flags`, where HUE is `-` for automatic and flags are `t` and `h`. */
    fun encode(): String = buildString {
        append(kind.name).append('|').append(surface.name).append('|').append(hue?.name ?: "-").append('|')
        if (showTitle) append('t')
        if (hideContent) append('h')
    }

    companion object {
        fun decode(text: String): HomeWidgetConfig? {
            val parts = text.split('|')
            val kind = HomeKind.fromName(parts.getOrNull(0)) ?: return null
            val flags = parts.getOrNull(3).orEmpty()
            return HomeWidgetConfig(
                kind = kind,
                surface = HomeSurface.fromName(parts.getOrNull(1)) ?: HomeSurface.GLASS,
                hue = HomeHue.fromName(parts.getOrNull(2)),
                showTitle = parts.size < 4 || 't' in flags,
                hideContent = 'h' in flags,
            )
        }

        /** Store file format: a `MLHW1` header, then one `id=config` line per widget. */
        fun encodeAll(configs: Map<Int, HomeWidgetConfig>): String = buildString {
            append(HEADER).append('\n')
            configs.toSortedMap().forEach { (id, c) -> append(id).append('=').append(c.encode()).append('\n') }
        }

        fun decodeAll(text: String?): Map<Int, HomeWidgetConfig> {
            val lines = text?.lines() ?: return emptyMap()
            if (lines.firstOrNull()?.trim() != HEADER) return emptyMap()
            val out = LinkedHashMap<Int, HomeWidgetConfig>()
            for (line in lines.drop(1)) {
                val eq = line.indexOf('=')
                if (eq <= 0) continue
                val id = line.substring(0, eq).trim().toIntOrNull() ?: continue
                val cfg = decode(line.substring(eq + 1).trim()) ?: continue
                if (out.size < MAX_WIDGETS) out[id] = cfg
            }
            return out
        }

        const val HEADER = "MLHW1"
        const val MAX_WIDGETS = 64
    }
}

// --- Sizes -----------------------------------------------------------------------------------------

/** The six generated layouts. Row/action capacities match `res/layout/widget_*.xml`. */
enum class HomeLayout(val rowsPerColumn: Int, val columns: Int, val actions: Int) {
    S(0, 1, 0),
    M(0, 1, 1),
    L(2, 1, 2),
    LT(5, 1, 2),
    XL(2, 2, 4),
    XLT(4, 2, 4),
}

/**
 * One responsive breakpoint: a layout plus how much of it to fill at that size. The host picks
 * the largest spec whose [minW]×[minH] (dp) fits the widget, so content never clips.
 */
data class HomeSpec(
    val layout: HomeLayout,
    val minW: Float,
    val minH: Float,
    /** Rows shown per column (≤ the layout's capacity). */
    val rows: Int = 0,
    /** Small only: drop the icon/title header and shrink the hero so a 1×1 cell fits. */
    val tiny: Boolean = false,
    /** Small: show the caption. Medium: show the hero line (compact Medium hides it). */
    val secondLine: Boolean = true,
) {
    val area: Float get() = minW * minH

    companion object {
        /**
         * The breakpoint table (15 entries; Android allows at most 16 size-mapped layouts).
         * Heights add text measured at [fontScale] (1 = default size), so large text still fits.
         */
        fun table(fontScale: Float = 1f): List<HomeSpec> {
            val fs = fontScale.coerceIn(0.85f, 2f)
            val row = 7f + 28f * fs
            val lBase = 64f + 30.4f * fs
            val xlBase = 64f + max(28f, 29f * fs)
            return listOf(
                HomeSpec(HomeLayout.S, 40f, 40f, tiny = true, secondLine = false),
                HomeSpec(HomeLayout.S, 40f, 18f + 39f * fs, tiny = true),
                HomeSpec(HomeLayout.S, 40f, 50f + 41f * fs),
                HomeSpec(HomeLayout.M, 170f, 40f, secondLine = false),
                HomeSpec(HomeLayout.M, 170f, 52f + 26f * fs),
                HomeSpec(HomeLayout.L, 110f, lBase, rows = 0),
                HomeSpec(HomeLayout.L, 110f, lBase + row, rows = 1),
                HomeSpec(HomeLayout.L, 110f, lBase + 2 * row, rows = 2),
                HomeSpec(HomeLayout.LT, 110f, lBase + 3 * row, rows = 3),
                HomeSpec(HomeLayout.LT, 110f, lBase + 4 * row, rows = 4),
                HomeSpec(HomeLayout.XL, 250f, xlBase, rows = 0),
                HomeSpec(HomeLayout.XL, 250f, xlBase + row, rows = 1),
                HomeSpec(HomeLayout.XL, 250f, xlBase + 2 * row, rows = 2),
                HomeSpec(HomeLayout.XLT, 250f, xlBase + 3 * row, rows = 3),
                HomeSpec(HomeLayout.XLT, 250f, xlBase + 4 * row, rows = 4),
            )
        }

        /**
         * Same rule the launcher applies to a size map: the largest-area spec that fits
         * [wDp]×[hDp], or the smallest spec when nothing fits.
         */
        fun pick(specs: List<HomeSpec>, wDp: Float, hDp: Float): HomeSpec =
            specs.filter { it.minW <= wDp && it.minH <= hDp }.maxByOrNull { it.area }
                ?: specs.minBy { it.area }
    }
}

// --- Content ---------------------------------------------------------------------------------------

/** What a tap does. Everything except [Open] and [SendClipboard] goes to `MeshService`. */
sealed interface HomeTarget {
    data class Open(val tab: Int) : HomeTarget
    data object SendClipboard : HomeTarget
    data object SendFiles : HomeTarget
    data class SetPaused(val paused: Boolean) : HomeTarget
    data object HotspotStart : HomeTarget
    data object HotspotStop : HomeTarget
    data class Ring(val deviceId: String) : HomeTarget
    data class Recopy(val index: Int, val hash: Int) : HomeTarget

    /** The code travels only inside the PendingIntent; the widget never displays it. */
    data class CopyOtp(val code: String) : HomeTarget {
        override fun toString(): String = "CopyOtp(•••)"
    }

    data object ClearAlerts : HomeTarget
}

data class HomeAction(val label: String, val icon: HomeIcon, val target: HomeTarget)

data class HomeRow(
    val title: String,
    val subtitle: String = "",
    val trailing: String = "",
    val dot: HomeHue? = null,
    val target: HomeTarget? = null,
)

/** Everything one widget displays; the renderer maps it onto whichever layout fits. */
data class HomeContent(
    val title: String,
    val icon: HomeIcon,
    val hero: String,
    val caption: String,
    /** Medium layout's one-liner beside the hero. */
    val summary: String,
    val rows: List<HomeRow> = emptyList(),
    val actions: List<HomeAction> = emptyList(),
    val empty: String = "",
    /** Tap on the widget body. */
    val target: HomeTarget,
    /** Overrides the configured color (e.g. orange while paused). */
    val hue: HomeHue? = null,
)

// --- Data snapshot (built by MeshService on its main thread) --------------------------------------

data class HomePeer(
    val id: String,
    val name: String,
    val platform: String,
    val online: Boolean,
    val battery: Int?,
)

data class HomeClip(val preview: String, val origin: String, val isImage: Boolean, val hash: Int)

data class HomeNotif(
    val app: String,
    val title: String,
    val body: String,
    val device: String,
    val atMs: Long,
    val otp: String?,
)

data class HomeCall(val name: String, val kind: String, val atMs: Long, val durationS: Int)

data class HomeSms(val from: String, val body: String, val atMs: Long)

data class HomeTransfer(
    val name: String,
    val peer: String,
    val done: Long,
    val total: Long,
    val incoming: Boolean,
    val state: String,
    val atMs: Long,
)

data class HomeLog(val category: String, val summary: String, val atMs: Long)

data class HomeWidgetData(
    val running: Boolean,
    val paused: Boolean = false,
    val isPhone: Boolean = true,
    val peers: List<HomePeer> = emptyList(),
    val clips: List<HomeClip> = emptyList(),
    val notifs: List<HomeNotif> = emptyList(),
    val calls: List<HomeCall> = emptyList(),
    val sms: List<HomeSms> = emptyList(),
    val transfers: List<HomeTransfer> = emptyList(),
    val activity: List<HomeLog> = emptyList(),
    val hotspotStatus: String = "Idle",
    val hotspotSsid: String? = null,
) {
    val online: List<HomePeer> get() = peers.filter { it.online }

    /** A start is in flight ("Starting…", "Scanning…", "Joining…"); errors and "Idle" are not. */
    val hotspotStarting: Boolean get() = hotspotSsid == null && hotspotStatus.endsWith("…")

    companion object {
        val OFF = HomeWidgetData(running = false)

        /** Placeholder data for the setup screen's live preview. */
        fun sample(now: Long): HomeWidgetData = HomeWidgetData(
            running = true,
            peers = listOf(
                HomePeer("a", "MacBook Pro", "macos", true, 82),
                HomePeer("b", "Desktop PC", "windows", true, null),
                HomePeer("c", "Galaxy Tab", "android_tablet", false, 64),
            ),
            clips = listOf(
                HomeClip("Meeting notes: ship the widget board on Friday", "MacBook Pro", false, 1),
                HomeClip("Screenshot 2560×1600", "Desktop PC", true, 2),
                HomeClip("https://example.com/design", "This phone", false, 3),
            ),
            notifs = listOf(
                HomeNotif("Messages", "Alex", "Running 5 min late", "Galaxy Tab", now - 60_000, null),
                HomeNotif("Calendar", "Design review", "Starts in 15 minutes", "MacBook Pro", now - 600_000, null),
            ),
            calls = listOf(
                HomeCall("Sam Rivera", "missed", now - 300_000, 0),
                HomeCall("Mom", "incoming", now - 3_600_000, 421),
            ),
            sms = listOf(HomeSms("Alex", "Running 5 min late", now - 60_000)),
            transfers = listOf(
                HomeTransfer("holiday.mov", "MacBook Pro", 42, 100, false, "active", now),
                HomeTransfer("slides.pdf", "Desktop PC", 100, 100, true, "done", now - 900_000),
            ),
            activity = listOf(
                HomeLog("Clipboard", "Sent text to 2 devices", now - 30_000),
                HomeLog("Devices", "MacBook Pro connected", now - 120_000),
            ),
        )
    }
}

// --- Builder ----------------------------------------------------------------------------------------

/** Turns a data snapshot into what one widget kind shows. Pure: same inputs, same content. */
object HomeContentBuilder {
    private const val HIDDEN = "Hidden"

    fun build(cfg: HomeWidgetConfig, d: HomeWidgetData, fmt: HomeTimeFormat): HomeContent {
        val kind = cfg.kind
        if (!d.running) {
            return HomeContent(
                title = kind.label,
                icon = kind.icon,
                hero = "Off",
                caption = "Tap to open",
                summary = "MeshLink isn't running",
                empty = "MeshLink isn't running. Tap to open it.",
                actions = listOf(HomeAction("Open", HomeIcon.WIDGETS, HomeTarget.Open(MeshIpc.TAB_HOME))),
                target = HomeTarget.Open(MeshIpc.TAB_HOME),
                hue = HomeHue.GRAY,
            )
        }
        val hide = cfg.hideContent
        val open = HomeTarget.Open(kind.openTab)
        val openAction = HomeAction("Open", HomeIcon.WIDGETS, open)
        return when (kind) {
            HomeKind.MESH -> {
                val online = d.online
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = if (d.paused) "Paused" else "${online.size}/${d.peers.size}",
                    caption = if (d.paused) "Connections off" else "online",
                    summary = when {
                        d.paused -> "Connections paused"
                        online.isEmpty() -> "No devices online"
                        else -> online.joinToString(", ") { it.name }
                    },
                    rows = peerRows(d.peers),
                    actions = listOf(
                        pauseAction(d.paused),
                        HomeAction("Send", HomeIcon.SEND, HomeTarget.SendClipboard),
                        hotspotAction(d),
                        openAction,
                    ),
                    empty = "No paired devices yet. Open MeshLink to pair one.",
                    target = open,
                    hue = if (d.paused) HomeHue.ORANGE else null,
                )
            }
            HomeKind.CLIPBOARD -> {
                val latest = d.clips.firstOrNull()
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = d.clips.size.toString(),
                    caption = if (d.clips.size == 1) "clip" else "clips",
                    summary = latest?.let { clipText(it, hide) } ?: "Nothing copied yet",
                    rows = d.clips.mapIndexed { i, c ->
                        HomeRow(
                            title = clipText(c, hide),
                            subtitle = if (c.isImage) "Image · ${c.origin}" else c.origin,
                            target = HomeTarget.Recopy(i, c.hash),
                        )
                    },
                    actions = buildList {
                        add(HomeAction("Send", HomeIcon.SEND, HomeTarget.SendClipboard))
                        latest?.let { add(HomeAction("Copy", HomeIcon.COPY, HomeTarget.Recopy(0, it.hash))) }
                        add(HomeAction("Files", HomeIcon.FOLDER, HomeTarget.SendFiles))
                        add(openAction)
                    },
                    empty = "Nothing copied yet. Copy on any device and it shows up here.",
                    target = open,
                )
            }
            HomeKind.DEVICES -> {
                val online = d.online
                val ringable = online.firstOrNull()
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = online.size.toString(),
                    caption = "of ${d.peers.size} online",
                    summary = online.joinToString(", ") { it.name }.ifEmpty { "No devices online" },
                    rows = peerRows(d.peers),
                    actions = buildList {
                        ringable?.let { add(HomeAction("Ring ${firstWord(it.name)}", HomeIcon.SPEAKER, HomeTarget.Ring(it.id))) }
                        add(HomeAction("Send", HomeIcon.SEND, HomeTarget.SendClipboard))
                        add(pauseAction(d.paused))
                        add(openAction)
                    },
                    empty = "No paired devices yet. Open MeshLink to pair one.",
                    target = open,
                )
            }
            HomeKind.ALERTS -> {
                val newest = d.notifs.firstOrNull()
                val otp = d.notifs.firstOrNull { !it.otp.isNullOrEmpty() }?.otp
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = d.notifs.size.toString(),
                    caption = if (d.notifs.isEmpty()) "all clear" else if (d.notifs.size == 1) "alert" else "alerts",
                    summary = newest?.let { "${it.app}: ${if (hide) HIDDEN else it.title}" } ?: "You're all caught up",
                    rows = d.notifs.map {
                        HomeRow(
                            title = if (hide) it.app else "${it.app} · ${it.title}",
                            subtitle = if (hide) "From ${it.device}" else it.body.ifBlank { it.device },
                            trailing = fmt.time(it.atMs),
                            dot = cfg.resolvedHue,
                            target = open,
                        )
                    },
                    actions = buildList {
                        otp?.let { add(HomeAction("Copy code", HomeIcon.COPY, HomeTarget.CopyOtp(it))) }
                        if (d.notifs.isNotEmpty()) add(HomeAction("Clear", HomeIcon.BELL, HomeTarget.ClearAlerts))
                        add(openAction)
                    },
                    empty = "You're all caught up.",
                    target = open,
                )
            }
            HomeKind.CALLS -> {
                val missed = d.calls.count { it.kind == "missed" }
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = missed.toString(),
                    caption = "missed",
                    summary = d.calls.firstOrNull()?.let { "${callLabel(it.kind)}: ${it.name}" } ?: "No recent calls",
                    rows = d.calls.map {
                        HomeRow(
                            title = it.name,
                            subtitle = callLabel(it.kind) + if (it.durationS > 0) " · ${duration(it.durationS)}" else "",
                            trailing = fmt.time(it.atMs),
                            dot = when (it.kind) {
                                "missed", "rejected" -> HomeHue.RED
                                "outgoing" -> HomeHue.BLUE
                                else -> HomeHue.GREEN
                            },
                            target = open,
                        )
                    },
                    actions = listOf(openAction),
                    empty = "No recent calls.",
                    target = open,
                )
            }
            HomeKind.MESSAGES -> HomeContent(
                title = kind.label,
                icon = kind.icon,
                hero = d.sms.size.toString(),
                caption = if (d.sms.size == 1) "message" else "messages",
                summary = d.sms.firstOrNull()?.let { "${it.from}: ${if (hide) HIDDEN else it.body}" } ?: "No new messages",
                rows = d.sms.map {
                    HomeRow(
                        title = it.from,
                        subtitle = if (hide) HIDDEN else it.body,
                        trailing = fmt.time(it.atMs),
                        dot = cfg.resolvedHue,
                        target = open,
                    )
                },
                actions = listOf(openAction),
                empty = "No new messages.",
                target = open,
            )
            HomeKind.HOTSPOT -> {
                val active = d.hotspotSsid != null
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = if (active) "On" else if (d.hotspotStarting) "…" else "Off",
                    caption = d.hotspotSsid ?: d.hotspotStatus,
                    summary = d.hotspotSsid?.let { "Sharing $it" } ?: d.hotspotStatus,
                    rows = buildList {
                        add(HomeRow("Status", d.hotspotStatus, dot = if (active) HomeHue.GREEN else HomeHue.GRAY, target = open))
                        d.hotspotSsid?.let { add(HomeRow("Network", it, target = open)) }
                    },
                    actions = listOf(hotspotAction(d), openAction),
                    target = open,
                    hue = if (active) HomeHue.GREEN else null,
                )
            }
            HomeKind.TRANSFERS -> {
                val active = d.transfers.count { it.state == "active" }
                HomeContent(
                    title = kind.label,
                    icon = kind.icon,
                    hero = if (active > 0) active.toString() else d.transfers.size.toString(),
                    caption = if (active > 0) "in progress" else "recent",
                    summary = d.transfers.firstOrNull()?.let { "${it.name} · ${transferState(it)}" } ?: "No transfers yet",
                    rows = d.transfers.map {
                        HomeRow(
                            title = it.name,
                            subtitle = (if (it.incoming) "From " else "To ") + it.peer + " · " + transferState(it),
                            trailing = if (it.state == "active") "" else fmt.time(it.atMs),
                            dot = when (it.state) {
                                "active" -> HomeHue.BLUE
                                "failed" -> HomeHue.RED
                                else -> HomeHue.GREEN
                            },
                            target = open,
                        )
                    },
                    actions = listOf(HomeAction("Send files", HomeIcon.FOLDER, HomeTarget.SendFiles), openAction),
                    empty = "No transfers yet. Share a file to a MeshLink device.",
                    target = open,
                )
            }
            HomeKind.ACTIVITY -> HomeContent(
                title = kind.label,
                icon = kind.icon,
                hero = d.activity.size.toString(),
                caption = "events",
                summary = d.activity.firstOrNull()?.summary ?: "Nothing yet",
                rows = d.activity.map {
                    HomeRow(it.summary, it.category, fmt.time(it.atMs), target = open)
                },
                actions = listOf(openAction),
                empty = "Nothing has happened yet.",
                target = open,
            )
            HomeKind.SHORTCUTS -> {
                val latestClip = d.clips.firstOrNull()
                val newest = d.notifs.firstOrNull()
                HomeContent(
                    title = "Send clipboard",
                    icon = HomeIcon.SEND,
                    hero = if (d.paused) "Paused" else d.online.size.toString(),
                    caption = if (d.paused) "tap to open" else "devices online",
                    summary = if (d.paused) "Connections paused" else "Tap to send what you copied",
                    rows = listOf(
                        HomeRow(
                            "Last clip",
                            latestClip?.let { clipText(it, hide) } ?: "Nothing copied yet",
                            target = latestClip?.let { HomeTarget.Recopy(0, it.hash) } ?: HomeTarget.Open(MeshIpc.TAB_CLIPBOARD),
                        ),
                        HomeRow(
                            "Last alert",
                            newest?.let { if (hide) it.app else "${it.app} · ${it.title}" } ?: "All caught up",
                            target = HomeTarget.Open(MeshIpc.TAB_ALERTS),
                        ),
                        HomeRow(
                            "Hotspot",
                            d.hotspotSsid ?: d.hotspotStatus,
                            dot = if (d.hotspotSsid != null) HomeHue.GREEN else HomeHue.GRAY,
                            target = HomeTarget.Open(MeshIpc.TAB_HOTSPOT),
                        ),
                        HomeRow(
                            "Devices",
                            "${d.online.size} of ${d.peers.size} online",
                            dot = if (d.online.isNotEmpty()) HomeHue.GREEN else HomeHue.GRAY,
                            target = HomeTarget.Open(MeshIpc.TAB_DEVICES),
                        ),
                    ),
                    actions = listOf(
                        HomeAction("Send", HomeIcon.SEND, HomeTarget.SendClipboard),
                        pauseAction(d.paused),
                        hotspotAction(d),
                        HomeAction("Files", HomeIcon.FOLDER, HomeTarget.SendFiles),
                    ),
                    target = if (d.paused) HomeTarget.Open(MeshIpc.TAB_HOME) else HomeTarget.SendClipboard,
                    hue = if (d.paused) HomeHue.ORANGE else null,
                )
            }
        }
    }

    private fun peerRows(peers: List<HomePeer>): List<HomeRow> =
        peers.sortedByDescending { it.online }.map { p ->
            HomeRow(
                title = p.name,
                subtitle = platformLabel(p.platform) + if (p.online) "" else " · offline",
                trailing = p.battery?.let { "$it%" }.orEmpty(),
                dot = if (p.online) HomeHue.GREEN else HomeHue.GRAY,
                target = HomeTarget.Open(MeshIpc.TAB_DEVICES),
            )
        }

    private fun pauseAction(paused: Boolean) =
        if (paused) {
            HomeAction("Resume", HomeIcon.PLAY, HomeTarget.SetPaused(false))
        } else {
            HomeAction("Pause", HomeIcon.PAUSE, HomeTarget.SetPaused(true))
        }

    private fun hotspotAction(d: HomeWidgetData) =
        if (d.hotspotSsid != null || d.hotspotStarting) {
            HomeAction("Stop", HomeIcon.HOTSPOT, HomeTarget.HotspotStop)
        } else {
            HomeAction("Hotspot", HomeIcon.HOTSPOT, HomeTarget.HotspotStart)
        }

    private fun clipText(c: HomeClip, hide: Boolean): String = when {
        hide -> HIDDEN
        c.isImage -> c.preview.ifBlank { "Image" }
        else -> c.preview.lineSequence().firstOrNull { it.isNotBlank() }?.trim().orEmpty().ifEmpty { "Text" }
    }

    private fun firstWord(name: String): String = name.trim().substringBefore(' ').ifEmpty { name }.take(12)

    fun platformLabel(platform: String): String = when (platform) {
        "macos" -> "Mac"
        "windows" -> "Windows PC"
        "android_phone" -> "Android phone"
        "android_tablet" -> "Android tablet"
        else -> platform.replace('_', ' ').replaceFirstChar { it.uppercase() }
    }

    fun callLabel(kind: String): String = when (kind) {
        "missed" -> "Missed"
        "incoming" -> "Incoming"
        "outgoing" -> "Outgoing"
        "rejected" -> "Declined"
        else -> kind.replaceFirstChar { it.uppercase() }
    }

    fun duration(s: Int): String = if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)

    fun transferState(t: HomeTransfer): String = when (t.state) {
        "active" -> if (t.total > 0) "${(t.done * 100 / t.total).coerceIn(0, 100)}%" else "Starting…"
        "failed" -> "Failed"
        else -> "Done"
    }
}

/**
 * Absolute time labels ("14:05", "Mon", "3 Dec"). Relative labels ("5m ago") would go stale,
 * because the widget redraws only when something changes (no periodic updates).
 */
fun interface HomeTimeFormat {
    fun time(epochMs: Long): String
}
