package dev.meshlink.ui.screens

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import dev.meshlink.BuildConfig
import dev.meshlink.core.MeshPrefs
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.board.LocalWidgetBoard
import dev.meshlink.ui.theme.DarkMeshPalette
import dev.meshlink.ui.theme.EmptyStateCard
import dev.meshlink.ui.theme.IconWell
import dev.meshlink.ui.theme.LightMeshPalette
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.LocalReducedMotion
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshGroupRow
import dev.meshlink.ui.theme.MeshGroupedCard
import dev.meshlink.ui.theme.MeshHairline
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshKeyValueRow
import dev.meshlink.ui.theme.MeshMotion
import dev.meshlink.ui.theme.MeshPalette
import dev.meshlink.ui.theme.MeshSearchField
import dev.meshlink.ui.theme.MeshSegmentedControl
import dev.meshlink.ui.theme.MeshSwitch
import dev.meshlink.ui.theme.MotionStyle
import dev.meshlink.ui.theme.SectionHeader
import dev.meshlink.ui.theme.StatusPill

private enum class PermState {
    ENABLED,
    REQUIRED,
    UNAVAILABLE,
}

private data class PermRowModel(
    val title: String,
    val detail: String,
    val icon: ImageVector,
    val hueSelector: (MeshPalette) -> Color,
    val status: PermState,
    val actionLabel: String? = null,
    val onAction: (() -> Unit)? = null,
)

private enum class SettingsCategory(
    val label: String,
    val icon: ImageVector,
    val hueSelector: (MeshPalette) -> Color,
) {
    GENERAL("General & Sync", MeshIcons.Settings, { it.accent }),
    APPEARANCE("Appearance", MeshIcons.Appearance, { it.indigo }),
    PERMISSIONS("Permissions", MeshIcons.Shield, { it.green }),
    ADVANCED("Background Capture", MeshIcons.Clipboard, { it.orange }),
    ABOUT("About", MeshIcons.Info, { it.gray }),
}

@Composable
fun SettingsScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLandscape: Boolean = false,
) {
    val context = LocalContext.current
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current
    var searchQuery by rememberSaveable { mutableStateOf("") }
    var selectedCatIdx by rememberSaveable { mutableIntStateOf(0) }

    val perms = remember(context, state.isPhone, state.silentStatus, state.statusMessage) {
        buildPermissionRows(context, state.isPhone, actions)
    }

    val normalizedQuery = searchQuery.trim().lowercase()
    val isSearching = normalizedQuery.isNotEmpty()

    if (isTabletLandscape) {
        // macOS / iPadOS System Settings 2-pane layout
        Row(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(24.dp),
        ) {
            Column(
                modifier = Modifier
                    .width(224.dp)
                    .fillMaxHeight(),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                MeshSearchField(
                    value = searchQuery,
                    onValueChange = { searchQuery = it },
                    placeholder = "Search settings",
                )
                Spacer(Modifier.height(8.dp))

                SettingsCategory.entries.forEachIndexed { idx, cat ->
                    val active = !isSearching && selectedCatIdx == idx
                    val bg by animateColorAsState(
                        targetValue = if (active) {
                            if (pal.isDark) Color.White.copy(alpha = 0.11f) else Color.Black.copy(alpha = 0.07f)
                        } else Color.Transparent,
                        animationSpec = MeshMotion.colorSpec(reduced),
                        label = "setCatBg",
                    )
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(40.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .background(bg)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                            ) {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                searchQuery = ""
                                selectedCatIdx = idx
                            }
                            .padding(horizontal = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        IconWell(
                            icon = cat.icon,
                            color = cat.hueSelector(pal),
                            size = 24.dp,
                        )
                        Text(
                            text = cat.label,
                            style = MaterialTheme.typography.bodyMedium.copy(
                                fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                            ),
                            color = if (isSearching) pal.textSecondary else pal.text,
                        )
                    }
                }
            }

            LazyColumn(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight(),
                contentPadding = PaddingValues(bottom = 20.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                val categoriesToRender = if (isSearching) {
                    SettingsCategory.entries
                } else {
                    listOf(SettingsCategory.entries[selectedCatIdx.coerceIn(0, SettingsCategory.entries.lastIndex)])
                }
                var anyMatch = false
                categoriesToRender.forEach { cat ->
                    if (categoryMatches(cat, normalizedQuery, perms)) {
                        anyMatch = true
                        item(key = cat.name) {
                            RenderSettingsCategory(
                                category = cat,
                                query = normalizedQuery,
                                state = state,
                                perms = perms,
                                context = context,
                                actions = actions,
                            )
                        }
                    }
                }
                if (!anyMatch) {
                    item {
                        EmptyStateCard(
                            title = "No matching settings",
                            body = "Try searching for \"theme\", \"clipboard\", \"notifications\", or \"battery\".",
                            icon = MeshIcons.Search,
                        )
                    }
                }
            }
        }
    } else {
        // Phone & Tablet Portrait: Searchable grouped System Settings stack
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = 6.dp),
            contentPadding = PaddingValues(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            item {
                MeshSearchField(
                    value = searchQuery,
                    onValueChange = { searchQuery = it },
                    placeholder = "Search settings",
                )
            }

            val matching = SettingsCategory.entries.filter {
                categoryMatches(it, normalizedQuery, perms)
            }

            if (matching.isEmpty()) {
                item {
                    EmptyStateCard(
                        title = "No matching settings",
                        body = "Try searching for \"theme\", \"clipboard\", \"notifications\", or \"battery\".",
                        icon = MeshIcons.Search,
                    )
                }
            } else {
                matching.forEach { cat ->
                    item(key = cat.name) {
                        RenderSettingsCategory(
                            category = cat,
                            query = normalizedQuery,
                            state = state,
                            perms = perms,
                            context = context,
                            actions = actions,
                        )
                    }
                }
            }
        }
    }
}

private fun matchesWords(query: String, vararg words: String): Boolean =
    query.isEmpty() || words.any { it.lowercase().contains(query) }

private fun categoryMatches(
    category: SettingsCategory,
    query: String,
    perms: List<PermRowModel>,
): Boolean {
    if (query.isEmpty()) return true
    return when (category) {
        SettingsCategory.APPEARANCE ->
            matchesWords(
                query, "appearance", "theme", "dark", "light", "system", "auto", "mode",
                "animation", "animations", "motion", "bouncy", "calm", "lively", "physics", "jiggle",
            )
        SettingsCategory.GENERAL ->
            matchesWords(
                query,
                "general", "sync", "pause", "mesh", "connections", "clipboard",
                "mirror", "notifications", "sound", "ring", "find my device",
            )
        SettingsCategory.PERMISSIONS ->
            matchesWords(query, "permission", "access") ||
                perms.any { matchesWords(query, it.title, it.detail) }
        SettingsCategory.ADVANCED ->
            matchesWords(query, "adb", "silent", "background", "clipboard", "logcat", "overlay")
        SettingsCategory.ABOUT ->
            matchesWords(query, "about", "version", "node", "id", "port", "noise", "encryption")
    }
}

@Composable
private fun RenderSettingsCategory(
    category: SettingsCategory,
    query: String,
    state: MeshAppState,
    perms: List<PermRowModel>,
    context: Context,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val prefs = state.prefs

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when (category) {
            SettingsCategory.APPEARANCE -> {
                SectionHeader(
                    title = "Appearance",
                    subtitle = "Changes apply smoothly and persist across restarts",
                )
                MeshGroupedCard {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        val modes = listOf(
                            MeshPrefs.THEME_SYSTEM to "Auto",
                            MeshPrefs.THEME_LIGHT to "Light",
                            MeshPrefs.THEME_DARK to "Dark",
                        )
                        val selIdx = modes.indexOfFirst { it.first == prefs.themeMode }.coerceAtLeast(0)

                        MeshSegmentedControl(
                            options = modes.map { it.second },
                            selectedIndex = selIdx,
                            onSelect = { i ->
                                actions.updatePrefs { it.copy(themeMode = modes[i].first) }
                            },
                        )

                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            modes.forEach { (key, label) ->
                                ThemePreviewTile(
                                    mode = key,
                                    label = label,
                                    selected = prefs.themeMode == key,
                                    onClick = {
                                        actions.updatePrefs { it.copy(themeMode = key) }
                                    },
                                    modifier = Modifier.weight(1f),
                                )
                            }
                        }
                    }
                }
                LocalWidgetBoard.current?.let { store ->
                    MeshGroupedCard {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                IconWell(icon = MeshIcons.Sparkle, color = pal.pink, size = 28.dp)
                                Spacer(Modifier.width(10.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = "Animations",
                                        style = MaterialTheme.typography.titleSmall,
                                        color = pal.text,
                                    )
                                    Text(
                                        text = "Spring physics, jelly presses and cascading pages",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = pal.textSecondary,
                                    )
                                }
                            }
                            MeshSegmentedControl(
                                options = MotionStyle.entries.map { it.label },
                                selectedIndex = store.board.motion.ordinal,
                                onSelect = { i -> store.update { it.copy(motion = MotionStyle.entries[i]) } },
                            )
                        }
                    }
                }
                Text(
                    text = "Auto follows Android system appearance. Calm removes overshoot, Bouncy adds more. Animations always honor Android's Remove Animations accessibility setting.",
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textTertiary,
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
            }

            SettingsCategory.GENERAL -> {
                SectionHeader(
                    title = "Mesh & Sync",
                    subtitle = "Controls live background service behavior",
                )
                MeshGroupedCard {
                    var rendered = 0
                    if (matchesWords(query, "pause", "mesh", "connections", "general")) {
                        rendered++
                        MeshGroupRow(
                            title = "Pause Connections",
                            subtitle = "Temporarily stop LAN discovery and disconnect peers",
                            icon = MeshIcons.Pause,
                            iconTint = pal.orange,
                        ) {
                            MeshSwitch(
                                checked = prefs.connectionsPaused,
                                onCheckedChange = { actions.setPaused(it) },
                            )
                        }
                    }
                    if (matchesWords(query, "clipboard", "sync", "copy", "paste", "general")) {
                        if (rendered++ > 0) MeshHairline(insetStart = 42.dp)
                        MeshGroupRow(
                            title = "Sync Clipboard",
                            subtitle = "Automatically share copied text and screenshots",
                            icon = MeshIcons.Clipboard,
                            iconTint = pal.orange,
                        ) {
                            MeshSwitch(
                                checked = prefs.syncClipboard,
                                onCheckedChange = { enabled ->
                                    actions.updatePrefs { it.copy(syncClipboard = enabled) }
                                },
                            )
                        }
                    }
                    if (matchesWords(query, "mirror", "notifications", "alerts", "sync", "general")) {
                        if (rendered++ > 0) MeshHairline(insetStart = 42.dp)
                        MeshGroupRow(
                            title = "Mirror Notifications",
                            subtitle = if (state.isPhone) {
                                "Forward phone notifications, app icons, OTPs, and reply actions"
                            } else {
                                "Show mirrored notifications in the system notification shade"
                            },
                            icon = MeshIcons.Bell,
                            iconTint = pal.red,
                        ) {
                            MeshSwitch(
                                checked = prefs.mirrorNotifications,
                                onCheckedChange = { enabled ->
                                    actions.updatePrefs { it.copy(mirrorNotifications = enabled) }
                                },
                            )
                        }
                    }
                    if (matchesWords(query, "sound", "ring", "find my device", "alarm", "general")) {
                        if (rendered > 0) MeshHairline(insetStart = 42.dp)
                        MeshGroupRow(
                            title = "Find My Device Sound",
                            subtitle = "Play an audible tone when rung remotely (disable for flashlight only)",
                            icon = MeshIcons.Speaker,
                            iconTint = pal.green,
                        ) {
                            MeshSwitch(
                                checked = prefs.playRingSound,
                                onCheckedChange = { enabled ->
                                    actions.updatePrefs { it.copy(playRingSound = enabled) }
                                },
                            )
                        }
                    }
                }
            }

            SettingsCategory.PERMISSIONS -> {
                val filteredPerms = if (query.isEmpty() || matchesWords(query, "permission", "access")) {
                    perms
                } else {
                    perms.filter { matchesWords(query, it.title, it.detail) }
                }
                SectionHeader(
                    title = "Permissions & System Access",
                    subtitle = "Contextual status of Android capabilities",
                    action = {
                        MeshButton(
                            text = "Grant Core",
                            kind = MeshButtonKind.Tinted,
                            pill = true,
                            onClick = { actions.requestCorePermissions() },
                        )
                    },
                )
                MeshGroupedCard {
                    filteredPerms.forEachIndexed { idx, row ->
                        if (idx > 0) MeshHairline(insetStart = 42.dp)
                        val (pillLabel, pillColor) = when (row.status) {
                            PermState.ENABLED -> "Allowed" to pal.green
                            PermState.REQUIRED -> "Required" to pal.orange
                            PermState.UNAVAILABLE -> "N/A" to pal.textTertiary
                        }
                        MeshGroupRow(
                            title = row.title,
                            subtitle = row.detail,
                            icon = row.icon,
                            iconTint = row.hueSelector(pal),
                        ) {
                            if (row.status == PermState.REQUIRED && row.actionLabel != null && row.onAction != null) {
                                MeshButton(
                                    text = row.actionLabel,
                                    kind = MeshButtonKind.Secondary,
                                    onClick = row.onAction,
                                )
                            } else {
                                StatusPill(text = pillLabel, dotColor = pillColor)
                            }
                        }
                    }
                }
            }

            SettingsCategory.ADVANCED -> {
                val hasReadLogs = context.checkSelfPermission(Manifest.permission.READ_LOGS) ==
                    PackageManager.PERMISSION_GRANTED
                val hasOverlay = Settings.canDrawOverlays(context)
                val adbCmd = "adb shell pm grant ${context.packageName} android.permission.READ_LOGS"

                SectionHeader(
                    title = "Silent Background Clipboard (ADB)",
                    subtitle = "Optional power-user mode for zero-tap background copy sync",
                )
                MeshCard(contentPadding = 16.dp, verticalSpacing = 10.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "Capture Status",
                            style = MaterialTheme.typography.titleSmall,
                            color = pal.text,
                        )
                        StatusPill(
                            text = when {
                                state.silentStatus.startsWith("Active") -> "Active"
                                hasReadLogs && hasOverlay -> "Consent Needed"
                                else -> "Optional"
                            },
                            dotColor = when {
                                state.silentStatus.startsWith("Active") -> pal.green
                                hasReadLogs && hasOverlay -> pal.orange
                                else -> pal.textTertiary
                            },
                        )
                    }
                    Text(
                        text = state.silentStatus.ifEmpty {
                            "Quick Settings tile and Share Sheet work out of the box without ADB."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = pal.textSecondary,
                    )
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(pal.field)
                            .padding(10.dp),
                    ) {
                        Text(
                            text = adbCmd,
                            style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                            color = pal.accent,
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        MeshButton(
                            text = "Copy ADB Command",
                            icon = MeshIcons.Copy,
                            kind = MeshButtonKind.Secondary,
                            onClick = { actions.copyPlainText("ADB command", adbCmd) },
                        )
                    }
                }
            }

            SettingsCategory.ABOUT -> {
                SectionHeader(title = "About MeshLink")
                MeshCard(contentPadding = 20.dp) {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        IconWell(
                            icon = MeshIcons.Network,
                            color = pal.accent,
                            size = 52.dp,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = "MeshLink",
                            style = MaterialTheme.typography.titleLarge,
                            color = pal.text,
                        )
                        Text(
                            text = "Version ${BuildConfig.VERSION_NAME} (${BuildConfig.FLAVOR}) · Zero-cloud LAN ecosystem",
                            style = MaterialTheme.typography.bodySmall,
                            color = pal.textSecondary,
                        )
                    }
                }
                MeshGroupedCard {
                    MeshKeyValueRow(
                        label = "Local Node ID",
                        value = state.localId.take(16).ifEmpty { "starting…" },
                        monospace = true,
                    )
                    MeshHairline(insetStart = 0.dp)
                    MeshKeyValueRow(
                        label = "LAN Listen Port",
                        value = "${state.listenPort}",
                        monospace = true,
                    )
                    MeshHairline(insetStart = 0.dp)
                    MeshKeyValueRow(
                        label = "Encryption",
                        value = "Noise · X25519 · AES-256-GCM",
                    )
                }
            }
        }
    }
}

@Composable
private fun ThemePreviewTile(
    mode: String,
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val shape = RoundedCornerShape(10.dp)
    val borderColor = if (selected) pal.accent else pal.stroke
    val borderWidth = if (selected) 2.dp else 1.dp

    Column(
        modifier = modifier
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            ),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(58.dp)
                .clip(shape)
                .border(borderWidth, borderColor, shape),
        ) {
            fun drawHalf(left: Float, width: Float, p: MeshPalette) {
                drawRect(
                    color = p.canvas,
                    topLeft = Offset(left, 0f),
                    size = Size(width, size.height),
                )
                val sideW = width * 0.30f
                drawRect(
                    color = p.glassSidebar,
                    topLeft = Offset(left, 0f),
                    size = Size(sideW, size.height),
                )
                drawRoundRect(
                    color = p.surface,
                    topLeft = Offset(left + sideW + 6.dp.toPx(), 10.dp.toPx()),
                    size = Size((width - sideW - 12.dp.toPx()).coerceAtLeast(8f), 16.dp.toPx()),
                    cornerRadius = CornerRadius(4.dp.toPx(), 4.dp.toPx()),
                )
                drawRoundRect(
                    color = p.accent.copy(alpha = 0.85f),
                    topLeft = Offset(left + sideW + 6.dp.toPx(), 32.dp.toPx()),
                    size = Size((width * 0.35f).coerceAtLeast(6f), 8.dp.toPx()),
                    cornerRadius = CornerRadius(4.dp.toPx(), 4.dp.toPx()),
                )
            }

            when (mode) {
                MeshPrefs.THEME_LIGHT -> drawHalf(0f, size.width, LightMeshPalette)
                MeshPrefs.THEME_DARK -> drawHalf(0f, size.width, DarkMeshPalette)
                else -> {
                    val half = size.width / 2f
                    drawHalf(0f, half, LightMeshPalette)
                    drawHalf(half, half, DarkMeshPalette)
                }
            }
        }
        Text(
            text = label,
            style = MaterialTheme.typography.labelMedium.copy(
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            ),
            color = if (selected) pal.accent else pal.textSecondary,
        )
    }
}

private fun buildPermissionRows(
    context: Context,
    isPhone: Boolean,
    actions: MeshUiActions,
): List<PermRowModel> {
    fun granted(p: String): Boolean =
        context.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    val declared = runCatching {
        @Suppress("DEPRECATION")
        context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS)
            .requestedPermissions?.toSet().orEmpty()
    }.getOrDefault(emptySet())

    val rows = mutableListOf<PermRowModel>()

    val nearbyGranted = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
        granted(Manifest.permission.NEARBY_WIFI_DEVICES)
    rows += PermRowModel(
        title = "Nearby Wi-Fi / LAN",
        detail = "Required for local mDNS discovery and Wi-Fi Direct hotspot",
        icon = MeshIcons.Network,
        hueSelector = { it.accent },
        status = if (nearbyGranted) PermState.ENABLED else PermState.REQUIRED,
        actionLabel = "Grant",
        onAction = { actions.requestCorePermissions() },
    )

    val postNotifGranted = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
        granted(Manifest.permission.POST_NOTIFICATIONS)
    rows += PermRowModel(
        title = "Notifications",
        detail = "Displays mirrored alerts, incoming calls, and foreground mesh status",
        icon = MeshIcons.Bell,
        hueSelector = { it.red },
        status = if (postNotifGranted) PermState.ENABLED else PermState.REQUIRED,
        actionLabel = "Grant",
        onAction = { actions.requestCorePermissions() },
    )

    val hasBle = context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)
    val bleGranted = if (!hasBle) {
        false
    } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        granted(Manifest.permission.BLUETOOTH_SCAN) &&
            granted(Manifest.permission.BLUETOOTH_CONNECT) &&
            granted(Manifest.permission.BLUETOOTH_ADVERTISE)
    } else {
        true
    }
    rows += PermRowModel(
        title = "Bluetooth LE Wake",
        detail = if (hasBle) "Wakes your phone hotspot when away from Wi-Fi" else "Bluetooth LE unavailable",
        icon = MeshIcons.Bluetooth,
        hueSelector = { it.indigo },
        status = when {
            !hasBle -> PermState.UNAVAILABLE
            bleGranted -> PermState.ENABLED
            else -> PermState.REQUIRED
        },
        actionLabel = "Grant",
        onAction = { actions.requestCorePermissions() },
    )

    val callGranted = isPhone &&
        granted(Manifest.permission.READ_PHONE_STATE) &&
        granted(Manifest.permission.ANSWER_PHONE_CALLS) &&
        granted(Manifest.permission.CALL_PHONE)
    rows += PermRowModel(
        title = "Phone & Call Control",
        detail = if (isPhone) {
            "Detects incoming calls and places or answers calls remotely"
        } else {
            "Tablets route calls through your paired Android Phone"
        },
        icon = MeshIcons.Phone,
        hueSelector = { it.green },
        status = when {
            !isPhone -> PermState.UNAVAILABLE
            callGranted -> PermState.ENABLED
            else -> PermState.REQUIRED
        },
        actionLabel = "Grant",
        onAction = { actions.requestCorePermissions() },
    )

    val contactsGranted = isPhone && granted(Manifest.permission.READ_CONTACTS)
    rows += PermRowModel(
        title = "Contacts",
        detail = if (isPhone) "Resolves caller names and syncs your address book" else "Synced from paired Phone",
        icon = MeshIcons.Contacts,
        hueSelector = { it.gray },
        status = when {
            !isPhone -> PermState.UNAVAILABLE
            contactsGranted -> PermState.ENABLED
            else -> PermState.REQUIRED
        },
        actionLabel = "Grant",
        onAction = { actions.requestCorePermissions() },
    )

    val callLogDeclared = Manifest.permission.READ_CALL_LOG in declared &&
        Manifest.permission.SEND_SMS in declared
    val callLogSmsGranted = callLogDeclared &&
        granted(Manifest.permission.READ_CALL_LOG) &&
        granted(Manifest.permission.SEND_SMS)
    rows += PermRowModel(
        title = "Call Log & Direct SMS",
        detail = when {
            !isPhone -> "Requires cellular phone hardware"
            !callLogDeclared -> "Available in the Full sideload flavor"
            else -> "Syncs recent calls and sends direct SMS replies"
        },
        icon = MeshIcons.Message,
        hueSelector = { it.green },
        status = when {
            !isPhone || !callLogDeclared -> PermState.UNAVAILABLE
            callLogSmsGranted -> PermState.ENABLED
            else -> PermState.REQUIRED
        },
        actionLabel = "Grant",
        onAction = { actions.requestCorePermissions() },
    )

    val notifAccess = NotificationManagerCompat.getEnabledListenerPackages(context)
        .contains(context.packageName)
    rows += PermRowModel(
        title = "Notification Listener",
        detail = "Mirrors notifications with real app icons, inline replies, and CallStyle controls",
        icon = MeshIcons.Bell,
        hueSelector = { it.purple },
        status = if (notifAccess) PermState.ENABLED else PermState.REQUIRED,
        actionLabel = "Open",
        onAction = { actions.openNotificationListenerSettings() },
    )

    val overlayGranted = Settings.canDrawOverlays(context)
    rows += PermRowModel(
        title = "Display Over Other Apps",
        detail = "Used only for invisible 1×1 focus grab in ADB clipboard mode",
        icon = MeshIcons.ScreenShare,
        hueSelector = { it.teal },
        status = if (overlayGranted) PermState.ENABLED else PermState.REQUIRED,
        actionLabel = "Open",
        onAction = { actions.openOverlaySettings() },
    )

    val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
    val batteryUnrestricted = pm?.isIgnoringBatteryOptimizations(context.packageName) == true
    rows += PermRowModel(
        title = "Unrestricted Battery",
        detail = "Prevents Doze from pausing LAN connections while the screen is off",
        icon = MeshIcons.Shield,
        hueSelector = { it.green },
        status = if (batteryUnrestricted) PermState.ENABLED else PermState.REQUIRED,
        actionLabel = "Allow",
        onAction = { actions.openBatteryOptimizationSettings() },
    )

    return rows
}
