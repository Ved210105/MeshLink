package dev.meshlink.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.meshlink.ui.CallAlertUi
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshDestination
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.MirroredNotifUi
import dev.meshlink.ui.PairedPeerUi
import dev.meshlink.ui.theme.AppIconBadge
import dev.meshlink.ui.theme.AttentionBanner
import dev.meshlink.ui.theme.BannerTone
import dev.meshlink.ui.theme.ContactMonogram
import dev.meshlink.ui.theme.DeviceAvatar
import dev.meshlink.ui.theme.DeviceBadge
import dev.meshlink.ui.theme.EmptyStateCard
import dev.meshlink.ui.theme.IconWell
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshGroupedCard
import dev.meshlink.ui.theme.MeshHairline
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshProgressBar
import dev.meshlink.ui.theme.MeshTokens
import dev.meshlink.ui.theme.SectionHeader
import dev.meshlink.ui.theme.SoftIconWell
import dev.meshlink.ui.theme.formatDurationSec
import dev.meshlink.ui.theme.platformLabel
import dev.meshlink.ui.theme.relativeTimeLabel
import dev.meshlink.ui.theme.rememberBreathingPulse

@Composable
fun HomeScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
) {
    val pal = LocalMeshPalette.current

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        // 1. Live Attention Banners (Find My Device, Screen Consent, Active Call)
        item {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                AnimatedVisibility(
                    visible = state.ringingFrom.isNotEmpty(),
                    enter = fadeIn() + expandVertically(),
                    exit = fadeOut() + shrinkVertically(),
                ) {
                    AttentionBanner(
                        title = "This device is ringing",
                        subtitle = "${state.ringingFrom} triggered Find My Device.",
                        icon = MeshIcons.Speaker,
                        tone = BannerTone.Warning,
                    ) {
                        MeshButton(
                            text = "Stop Ringing",
                            kind = MeshButtonKind.Destructive,
                            onClick = { actions.stopLocalRinging() },
                        )
                    }
                }

                AnimatedVisibility(
                    visible = state.screen.requestFromId.isNotEmpty(),
                    enter = fadeIn() + expandVertically(),
                    exit = fadeOut() + shrinkVertically(),
                ) {
                    AttentionBanner(
                        title = "${state.screen.requestFromName.ifEmpty { "A paired device" }} wants to view your screen",
                        subtitle = "End-to-end encrypted over your local network only.",
                        icon = MeshIcons.ScreenShare,
                        tone = BannerTone.Warning,
                    ) {
                        MeshButton(
                            text = "Ignore",
                            kind = MeshButtonKind.Secondary,
                            onClick = { actions.dismissScreenRequest() },
                        )
                        MeshButton(
                            text = "Allow & Share",
                            kind = MeshButtonKind.Primary,
                            onClick = { actions.startScreenShare() },
                        )
                    }
                }

                state.activeCall?.takeIf { it.state != "ended" }?.let { call ->
                    HomeActiveCallBanner(call = call, actions = actions)
                }
            }
        }

        // 2. Hero Mesh Status Card
        item {
            HeroMeshCard(state = state, actions = actions, isTabletLayout = isTabletLayout)
        }

        // 2b. Customizable widget board (sizes, surfaces, colors, wiggle edit mode)
        item(key = "widgetBoard") {
            WidgetBoardSection(state = state, actions = actions)
        }

        // 3. Quick Actions Grid
        item {
            QuickActionsGrid(state = state, actions = actions, isTabletLayout = isTabletLayout)
        }

        // 4. Connected & Paired Devices
        item {
            DevicesOverviewSection(
                state = state,
                actions = actions,
                isTabletLayout = isTabletLayout,
            )
        }

        // 5. Recent Notifications & Recent Calls (2-column on Tablet, stacked on Phone)
        if (isTabletLayout) {
            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        RecentNotificationsSection(state = state, actions = actions)
                    }
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        RecentCallsSection(state = state, actions = actions)
                    }
                }
            }
            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        NowStatusSection(state = state, actions = actions)
                    }
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        RecentActivitySection(state = state, actions = actions)
                    }
                }
            }
        } else {
            item { RecentNotificationsSection(state = state, actions = actions) }
            item { RecentCallsSection(state = state, actions = actions) }
            item { NowStatusSection(state = state, actions = actions) }
            item { RecentActivitySection(state = state, actions = actions) }
        }

        // Subtle status footer if a recent action emitted feedback
        if (state.statusMessage.isNotEmpty()) {
            item {
                Text(
                    text = state.statusMessage,
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.accent,
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
            }
        }
    }
}

@Composable
private fun HomeActiveCallBanner(
    call: CallAlertUi,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val who = call.contactName?.takeIf { it.isNotBlank() }
        ?: call.number?.takeIf { it.isNotBlank() }?.let { formatPhoneDisplay(it) }
        ?: "Incoming call"
    val tone = when (call.state) {
        "ringing", "offhook" -> pal.green
        else -> pal.accent
    }
    val pulse = rememberBreathingPulse(call.state == "ringing" || call.state == "answering")

    MeshCard(
        cornerRadius = MeshTokens.Radius.lg,
        borderColor = tone.copy(alpha = 0.5f),
        contentPadding = 16.dp,
        onClick = { actions.navigate(MeshDestination.CALLS) },
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Box(
                    modifier = Modifier
                        .size(48.dp)
                        .clip(CircleShape)
                        .background(tone.copy(alpha = 0.16f * pulse)),
                )
                ContactMonogram(name = who, size = 40.dp)
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = when (call.state) {
                        "ringing" -> "Incoming Call"
                        "answering" -> "Answering…"
                        "dialing" -> "Calling…"
                        "offhook" -> "Connected"
                        else -> "Live Call"
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = tone,
                )
                Text(
                    text = who,
                    style = MaterialTheme.typography.titleMedium,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (call.state == "ringing") {
                MeshButton(
                    text = "Decline",
                    kind = MeshButtonKind.Destructive,
                    pill = true,
                    onClick = { actions.sendCallCommand(call, "decline") },
                )
                MeshButton(
                    text = "Answer",
                    kind = MeshButtonKind.Success,
                    icon = MeshIcons.Phone,
                    pill = true,
                    onClick = { actions.sendCallCommand(call, "answer") },
                )
            } else {
                MeshButton(
                    text = "Open",
                    kind = MeshButtonKind.Tinted,
                    pill = true,
                    onClick = { actions.navigate(MeshDestination.CALLS) },
                )
            }
        }
    }
}

@Composable
private fun HeroMeshCard(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
) {
    val pal = LocalMeshPalette.current
    val paused = state.prefs.connectionsPaused
    val online = state.onlinePeers.size
    val paired = state.pairedPeers.size

    val (headline, tone) = when {
        paused -> "Paused" to pal.orange
        online > 0 -> "Connected" to pal.green
        else -> "Listening" to pal.accent
    }
    val detail = when {
        paused -> "Discovery and encrypted LAN links are paused until you resume."
        paired == 0 -> "Ready to pair with your Mac, Windows PC, phone, or tablet on local Wi-Fi."
        else -> "$online of $paired device${if (paired == 1) "" else "s"} online · Noise encrypted LAN port ${state.listenPort}"
    }
    val pulse = rememberBreathingPulse(!paused && online == 0)

    Box {
        MeshCard(
            cornerRadius = MeshTokens.Radius.lg,
            borderColor = tone.copy(alpha = 0.28f),
            elevation = 3.dp,
            contentPadding = if (isTabletLayout) 22.dp else 18.dp,
            verticalSpacing = 14.dp,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                // Status Orb (matching desktop Home hero)
                Box(
                    modifier = Modifier.size(52.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(52.dp)
                            .clip(CircleShape)
                            .background(tone.copy(alpha = (if (pal.isDark) 0.20f else 0.14f) * pulse)),
                    )
                    Box(
                        modifier = Modifier
                            .size(34.dp)
                            .clip(CircleShape)
                            .background(tone.copy(alpha = if (pal.isDark) 0.28f else 0.20f)),
                    )
                    Icon(
                        imageVector = MeshIcons.Network,
                        contentDescription = null,
                        tint = tone,
                        modifier = Modifier.size(20.dp),
                    )
                }

                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = headline,
                        style = MaterialTheme.typography.displaySmall,
                        color = pal.text,
                    )
                    Text(
                        text = detail,
                        style = MaterialTheme.typography.bodyMedium,
                        color = pal.textSecondary,
                    )
                }

                if (isTabletLayout) {
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        MeshButton(
                            text = if (paused) "Resume" else "Pause",
                            icon = if (paused) MeshIcons.Play else MeshIcons.Pause,
                            kind = MeshButtonKind.Secondary,
                            large = true,
                            onClick = { actions.setPaused(!paused) },
                        )
                        MeshButton(
                            text = "Pair QR",
                            icon = MeshIcons.QrCode,
                            kind = MeshButtonKind.Primary,
                            large = true,
                            onClick = { actions.scanQrCode() },
                        )
                    }
                }
            }

            if (!isTabletLayout) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    MeshButton(
                        text = "Scan QR to Pair",
                        icon = MeshIcons.QrCode,
                        kind = MeshButtonKind.Primary,
                        modifier = Modifier.weight(1f),
                        onClick = { actions.scanQrCode() },
                    )
                    MeshButton(
                        text = "My QR",
                        kind = MeshButtonKind.Secondary,
                        onClick = {
                            actions.requestPairingQr()
                            actions.navigate(MeshDestination.DEVICES)
                        },
                    )
                }
            }
        }

        // Subtle ambient corner wash (lightweight radial gradient)
        Canvas(
            modifier = Modifier
                .matchParentSize()
                .clip(androidx.compose.foundation.shape.RoundedCornerShape(MeshTokens.Radius.lg)),
        ) {
            val center = Offset(size.width - 36.dp.toPx(), 18.dp.toPx())
            val r = 140.dp.toPx()
            drawCircle(
                brush = Brush.radialGradient(
                    colors = listOf(
                        tone.copy(alpha = if (pal.isDark) 0.14f else 0.08f),
                        Color.Transparent,
                    ),
                    center = center,
                    radius = r,
                ),
                radius = r,
                center = center,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun QuickActionsGrid(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
) {
    val pal = LocalMeshPalette.current
    val hotspotLive = state.hotspot.ssid.isNotEmpty() || state.hotspot.status != "Idle"

    data class ActionSpec(
        val title: String,
        val subtitle: String,
        val icon: ImageVector,
        val color: Color,
        val onClick: () -> Unit,
    )

    val specs = listOf(
        ActionSpec(
            title = "Send Clipboard",
            subtitle = "Push your copy",
            icon = MeshIcons.Clipboard,
            color = pal.orange,
            onClick = { actions.sendClipboardNow() },
        ),
        ActionSpec(
            title = "Send Files",
            subtitle = "To any device",
            icon = MeshIcons.Folder,
            color = pal.accent,
            onClick = { actions.navigate(MeshDestination.FILES) },
        ),
        ActionSpec(
            title = "Screen Sharing",
            subtitle = if (state.screen.isSharing) "Sharing live" else "Share or view",
            icon = MeshIcons.ScreenShare,
            color = pal.teal,
            onClick = { actions.navigate(MeshDestination.SCREEN) },
        ),
        ActionSpec(
            title = if (state.isPhone) "Host Hotspot" else "Phone Hotspot",
            subtitle = if (hotspotLive) "Active" else "Wi-Fi link",
            icon = MeshIcons.Hotspot,
            color = pal.green,
            onClick = { actions.navigate(MeshDestination.HOTSPOT) },
        ),
    )

    // Four across only when there is real room (tablet landscape); otherwise two, never truncated.
    val wideEnough = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp >= 900
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            maxItemsInEachRow = if (isTabletLayout && wideEnough) 4 else 2,
        ) {
            specs.forEach { spec ->
                MeshCard(
                    modifier = Modifier.weight(1f),
                    contentPadding = 13.dp,
                    verticalSpacing = 0.dp,
                    onClick = spec.onClick,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        IconWell(icon = spec.icon, color = spec.color, size = 32.dp)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = spec.title,
                                style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                                color = pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = spec.subtitle,
                                style = MaterialTheme.typography.bodySmall,
                                color = pal.textSecondary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }

        if (!isTabletLayout) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                MeshButton(
                    text = "Clipboard (${state.clips.size})",
                    icon = MeshIcons.Copy,
                    kind = MeshButtonKind.Secondary,
                    modifier = Modifier.weight(1f),
                    onClick = { actions.navigate(MeshDestination.CLIPBOARD) },
                )
                MeshButton(
                    text = "Activity (${state.activityLog.size})",
                    icon = MeshIcons.Activity,
                    kind = MeshButtonKind.Secondary,
                    modifier = Modifier.weight(1f),
                    onClick = { actions.navigate(MeshDestination.ACTIVITY) },
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DevicesOverviewSection(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
) {
    val sorted = state.pairedPeers.sortedWith(
        compareByDescending<PairedPeerUi> { it.online }.thenBy { it.name.lowercase() }
    )

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        SectionHeader(
            title = "Devices",
            subtitle = if (sorted.isEmpty()) null else "${state.onlinePeers.size} online · ${sorted.size} paired",
            action = {
                MeshButton(
                    text = "Show All",
                    kind = MeshButtonKind.Plain,
                    onClick = { actions.navigate(MeshDestination.DEVICES) },
                )
            },
        )

        if (sorted.isEmpty()) {
            EmptyStateCard(
                title = "No paired devices yet",
                body = "Pair your Mac, Windows PC, phone, or tablet over local Wi-Fi to share clipboard, calls, notifications, and files.",
                icon = MeshIcons.Devices,
            ) {
                MeshButton(
                    text = "Pair a Device",
                    icon = MeshIcons.QrCode,
                    kind = MeshButtonKind.Primary,
                    onClick = { actions.scanQrCode() },
                )
            }
        } else if (isTabletLayout) {
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                maxItemsInEachRow = 3,
            ) {
                sorted.take(6).forEach { peer ->
                    HomePeerCard(
                        peer = peer,
                        actions = actions,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        } else {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                items(sorted, key = { it.deviceId }) { peer ->
                    HomePeerCard(
                        peer = peer,
                        actions = actions,
                        modifier = Modifier.width(226.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun HomePeerCard(
    peer: PairedPeerUi,
    actions: MeshUiActions,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    MeshCard(
        modifier = modifier,
        contentPadding = 14.dp,
        verticalSpacing = 10.dp,
        onClick = { actions.navigate(MeshDestination.DEVICES) },
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            DeviceAvatar(
                platform = peer.platform,
                online = peer.online,
                size = 40.dp,
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = peer.name,
                    style = MaterialTheme.typography.titleSmall,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = platformLabel(peer.platform),
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = if (peer.online) "Connected" else "Offline",
                style = MaterialTheme.typography.labelSmall,
                color = if (peer.online) pal.green else pal.textTertiary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (peer.online) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    MeshIconButton(
                        icon = MeshIcons.Speaker,
                        contentDescription = "Ring ${peer.name}",
                        onClick = { actions.ringPeer(peer.deviceId, peer.name, true) },
                        size = 36.dp,
                    )
                    MeshIconButton(
                        icon = MeshIcons.ScreenShare,
                        contentDescription = "View ${peer.name} screen",
                        onClick = {
                            actions.requestPeerScreen(peer.deviceId, peer.name)
                            actions.navigate(MeshDestination.SCREEN)
                        },
                        size = 36.dp,
                    )
                    MeshIconButton(
                        icon = MeshIcons.Send,
                        contentDescription = "Send file to ${peer.name}",
                        onClick = { actions.pickAndSendFiles(peer.deviceId) },
                        size = 36.dp,
                    )
                }
            }
        }
    }
}

@Composable
private fun RecentNotificationsSection(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        SectionHeader(
            title = "Notifications",
            action = {
                if (state.mirroredNotifs.isNotEmpty()) {
                    MeshButton(
                        text = "Show All",
                        kind = MeshButtonKind.Plain,
                        onClick = { actions.navigate(MeshDestination.ALERTS) },
                    )
                }
            },
        )
        MeshGroupedCard {
            if (state.mirroredNotifs.isEmpty()) {
                QuietSectionRow(
                    icon = MeshIcons.Bell,
                    title = "No notifications",
                    subtitle = "Mirrored alerts from paired devices appear here.",
                )
            } else {
                state.mirroredNotifs.take(3).forEachIndexed { idx, n: MirroredNotifUi ->
                    if (idx > 0) MeshHairline(insetStart = 46.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { actions.navigate(MeshDestination.ALERTS) }
                            .padding(vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        AppIconBadge(
                            iconPath = n.iconPath,
                            appName = n.appName,
                            appPackage = n.appPackage,
                            size = 34.dp,
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = n.appName.ifBlank { n.appPackage },
                                    style = MaterialTheme.typography.labelSmall,
                                    color = pal.textSecondary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                DeviceBadge(deviceName = n.fromName)
                                val rel = relativeTimeLabel(n.timestampMs)
                                if (rel.isNotEmpty()) {
                                    Text(
                                        text = rel,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = pal.textTertiary,
                                    )
                                }
                            }
                            Text(
                                text = n.title.ifEmpty { n.body },
                                style = MaterialTheme.typography.bodyMedium,
                                color = pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (!n.otp.isNullOrEmpty()) {
                            MeshButton(
                                text = n.otp,
                                icon = MeshIcons.Copy,
                                kind = MeshButtonKind.Tinted,
                                pill = true,
                                onClick = { actions.copyOtp(n.otp) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RecentCallsSection(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val canCall = state.isPhone || state.connectedPhonePeer != null

    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        SectionHeader(
            title = "Recent Calls",
            action = {
                MeshButton(
                    text = "Open Dialer",
                    kind = MeshButtonKind.Plain,
                    onClick = { actions.navigate(MeshDestination.CALLS) },
                )
            },
        )
        MeshGroupedCard {
            if (state.callLog.isEmpty()) {
                QuietSectionRow(
                    icon = MeshIcons.Phone,
                    title = "No recent calls",
                    subtitle = if (state.isPhone) {
                        "Grant Call Log permission to display recent calls."
                    } else {
                        "Connect your Android Phone to sync recent calls."
                    },
                )
            } else {
                state.callLog.take(3).forEachIndexed { idx, entry ->
                    if (idx > 0) MeshHairline(insetStart = 46.dp)
                    val who = entry.name.ifBlank { formatPhoneDisplay(entry.number) }
                    val isMissed = entry.kind == "missed"
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { actions.navigate(MeshDestination.CALLS) }
                            .padding(vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        ContactMonogram(name = who, size = 34.dp)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = who,
                                style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                                color = if (isMissed) pal.red else pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${entry.kind.replaceFirstChar { it.uppercase() }} · ${formatDurationSec(entry.durationSec)}",
                                style = MaterialTheme.typography.labelSmall,
                                color = pal.textSecondary,
                            )
                        }
                        if (canCall) {
                            MeshIconButton(
                                icon = MeshIcons.Phone,
                                contentDescription = "Call $who",
                                tint = pal.green,
                                containerColor = pal.greenSoft,
                                size = 36.dp,
                                onClick = { actions.dialNumber(entry.number) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun NowStatusSection(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val activeTransfers = state.transfers.filter { it.state == "active" }

    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        SectionHeader(title = "Now")
        MeshGroupedCard {
            // Screen status row
            val (scrLabel, scrColor) = when {
                state.screen.isSharing -> "Sharing this screen" to pal.green
                state.screen.viewingFromId.isNotEmpty() ->
                    "Viewing ${state.screen.viewingFromName.ifEmpty { "peer" }}" to pal.teal
                else -> "Screen sharing idle" to pal.textTertiary
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { actions.navigate(MeshDestination.SCREEN) }
                    .padding(vertical = 11.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                SoftIconWell(icon = MeshIcons.ScreenShare, color = scrColor, size = 30.dp)
                Text(
                    text = scrLabel,
                    style = MaterialTheme.typography.bodyMedium,
                    color = pal.text,
                    modifier = Modifier.weight(1f),
                )
                Icon(
                    imageVector = MeshIcons.ChevronRight,
                    contentDescription = null,
                    tint = pal.textTertiary,
                    modifier = Modifier.size(18.dp),
                )
            }

            MeshHairline(insetStart = 40.dp)

            // Active transfers or summary
            if (activeTransfers.isEmpty()) {
                val summary = state.transfers.firstOrNull()?.let { "Last transfer: ${it.name}" }
                    ?: "No transfers in progress"
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable { actions.navigate(MeshDestination.FILES) }
                        .padding(vertical = 11.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    SoftIconWell(icon = MeshIcons.Folder, color = pal.textTertiary, size = 30.dp)
                    Text(
                        text = summary,
                        style = MaterialTheme.typography.bodyMedium,
                        color = pal.text,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Icon(
                        imageVector = MeshIcons.ChevronRight,
                        contentDescription = null,
                        tint = pal.textTertiary,
                        modifier = Modifier.size(18.dp),
                    )
                }
            } else {
                activeTransfers.take(2).forEach { tr ->
                    val frac = if (tr.total > 0L) tr.done.toFloat() / tr.total.toFloat() else 0f
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { actions.navigate(MeshDestination.FILES) }
                            .padding(vertical = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = tr.name,
                                style = MaterialTheme.typography.bodyMedium,
                                color = pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Spacer(Modifier.width(8.dp))
                            Text(
                                text = "${(frac * 100).toInt()}%",
                                style = MaterialTheme.typography.labelSmall,
                                color = pal.accent,
                            )
                        }
                        MeshProgressBar(progress = frac, color = pal.accent)
                    }
                }
            }
        }
    }
}

@Composable
private fun RecentActivitySection(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        SectionHeader(
            title = "Activity",
            action = {
                if (state.activityLog.isNotEmpty()) {
                    MeshButton(
                        text = "Show All",
                        kind = MeshButtonKind.Plain,
                        onClick = { actions.navigate(MeshDestination.ACTIVITY) },
                    )
                }
            },
        )
        MeshGroupedCard {
            if (state.activityLog.isEmpty()) {
                QuietSectionRow(
                    icon = MeshIcons.Activity,
                    title = "No recent activity",
                    subtitle = "Connections, syncs, and transfers are recorded locally.",
                )
            } else {
                state.activityLog.take(4).forEachIndexed { idx, item ->
                    if (idx > 0) MeshHairline(insetStart = 20.dp)
                    val dotColor = when (item.category.lowercase()) {
                        "call", "sms" -> pal.green
                        "clip", "clipboard" -> pal.orange
                        "notif", "notification" -> pal.red
                        "screen" -> pal.teal
                        "device" -> pal.indigo
                        else -> pal.accent
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(8.dp)
                                .clip(CircleShape)
                                .background(dotColor),
                        )
                        Text(
                            text = item.summary,
                            style = MaterialTheme.typography.bodyMedium,
                            color = pal.text,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            text = relativeTimeLabel(item.timestampMs),
                            style = MaterialTheme.typography.labelSmall,
                            color = pal.textTertiary,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun QuietSectionRow(
    icon: ImageVector,
    title: String,
    subtitle: String,
) {
    val pal = LocalMeshPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        SoftIconWell(icon = icon, color = pal.textTertiary, size = 32.dp)
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                color = pal.textSecondary,
            )
            Text(
                text = subtitle,
                style = MaterialTheme.typography.bodySmall,
                color = pal.textTertiary,
            )
        }
    }
}
