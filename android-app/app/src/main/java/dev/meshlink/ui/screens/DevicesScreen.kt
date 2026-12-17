package dev.meshlink.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshDestination
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.PairedPeerUi
import dev.meshlink.ui.theme.DeviceAvatar
import dev.meshlink.ui.theme.EmptyStateCard
import dev.meshlink.ui.theme.GlassPanel
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshGroupedCard
import dev.meshlink.ui.theme.MeshHairline
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshKeyValueRow
import dev.meshlink.ui.theme.MeshTokens
import dev.meshlink.ui.theme.SectionHeader
import dev.meshlink.ui.theme.SoftIconWell
import dev.meshlink.ui.theme.StatusPill
import dev.meshlink.ui.theme.platformLabel

@Composable
fun DevicesScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
) {
    var pendingRemove by remember { mutableStateOf<PairedPeerUi?>(null) }
    var expandedPeers by remember { mutableStateOf<Set<String>>(emptySet()) }
    var ringingPeers by remember { mutableStateOf<Set<String>>(emptySet()) }

    val sortedPeers = remember(state.pairedPeers) {
        state.pairedPeers.sortedWith(
            compareByDescending<PairedPeerUi> { it.online }
                .thenBy { it.name.lowercase() }
        )
    }

    pendingRemove?.let { peer ->
        RemovePeerGlassDialog(
            peerName = peer.name,
            onDismiss = { pendingRemove = null },
            onConfirm = {
                actions.removePeer(peer.deviceId)
                ringingPeers = ringingPeers - peer.deviceId
                expandedPeers = expandedPeers - peer.deviceId
                pendingRemove = null
            },
        )
    }

    if (isTabletLayout) {
        Row(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            LazyColumn(
                modifier = Modifier
                    .weight(1.22f)
                    .fillMaxHeight(),
                contentPadding = PaddingValues(bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item {
                    ThisDeviceIdentityCard(state = state, actions = actions)
                }
                item {
                    SectionHeader(
                        title = "My Devices",
                        subtitle = if (sortedPeers.isEmpty()) {
                            "No paired devices yet"
                        } else {
                            "${state.onlinePeers.size} online · ${sortedPeers.size} paired"
                        },
                    )
                }
                if (sortedPeers.isEmpty()) {
                    item {
                        EmptyStateCard(
                            title = "No paired devices",
                            body = "Use the Pairing Studio on the right to scan a QR code from your Mac, Windows PC, or phone.",
                            icon = MeshIcons.QrCode,
                        ) {
                            MeshButton(
                                text = "Scan QR Code",
                                icon = MeshIcons.QrCode,
                                kind = MeshButtonKind.Primary,
                                onClick = { actions.scanQrCode() },
                            )
                        }
                    }
                } else {
                    items(sortedPeers, key = { it.deviceId }) { peer ->
                        ExpandablePeerCard(
                            peer = peer,
                            expanded = peer.deviceId in expandedPeers,
                            isRinging = peer.deviceId in ringingPeers,
                            onToggleExpand = {
                                expandedPeers = if (peer.deviceId in expandedPeers) {
                                    expandedPeers - peer.deviceId
                                } else {
                                    expandedPeers + peer.deviceId
                                }
                            },
                            onRingToggle = { start ->
                                actions.ringPeer(peer.deviceId, peer.name, start)
                                ringingPeers = if (start) ringingPeers + peer.deviceId else ringingPeers - peer.deviceId
                            },
                            onRequestScreen = {
                                actions.requestPeerScreen(peer.deviceId, peer.name)
                                actions.navigate(MeshDestination.SCREEN)
                            },
                            onSendFile = { actions.pickAndSendFiles(peer.deviceId) },
                            onOpenCalls = { actions.navigate(MeshDestination.CALLS) },
                            onDisconnect = { actions.disconnectPeer(peer.deviceId) },
                            onRemove = { pendingRemove = peer },
                            modifier = Modifier.animateItem(),
                        )
                    }
                }
            }

            Column(
                modifier = Modifier
                    .weight(0.85f)
                    .fillMaxHeight()
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                PairingStudioCard(state = state, actions = actions)
            }
        }
    } else {
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                PairingStudioCard(state = state, actions = actions)
            }
            item {
                ThisDeviceIdentityCard(state = state, actions = actions)
            }
            item {
                SectionHeader(
                    title = "My Devices",
                    subtitle = if (sortedPeers.isEmpty()) null else "${state.onlinePeers.size} online · ${sortedPeers.size} paired",
                )
            }
            if (sortedPeers.isEmpty()) {
                item {
                    EmptyStateCard(
                        title = "No paired devices yet",
                        body = "Open MeshLink on your Mac, Windows PC, or tablet and scan its pairing QR code.",
                        icon = MeshIcons.Devices,
                    )
                }
            } else {
                items(sortedPeers, key = { it.deviceId }) { peer ->
                    ExpandablePeerCard(
                        peer = peer,
                        expanded = peer.deviceId in expandedPeers,
                        isRinging = peer.deviceId in ringingPeers,
                        onToggleExpand = {
                            expandedPeers = if (peer.deviceId in expandedPeers) {
                                expandedPeers - peer.deviceId
                            } else {
                                expandedPeers + peer.deviceId
                            }
                        },
                        onRingToggle = { start ->
                            actions.ringPeer(peer.deviceId, peer.name, start)
                            ringingPeers = if (start) ringingPeers + peer.deviceId else ringingPeers - peer.deviceId
                        },
                        onRequestScreen = {
                            actions.requestPeerScreen(peer.deviceId, peer.name)
                            actions.navigate(MeshDestination.SCREEN)
                        },
                        onSendFile = { actions.pickAndSendFiles(peer.deviceId) },
                        onOpenCalls = { actions.navigate(MeshDestination.CALLS) },
                        onDisconnect = { actions.disconnectPeer(peer.deviceId) },
                        onRemove = { pendingRemove = peer },
                        modifier = Modifier.animateItem(),
                    )
                }
            }
        }
    }
}

@Composable
private fun ThisDeviceIdentityCard(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val role = if (state.isPhone) "android_phone" else "android_tablet"
    val paused = state.prefs.connectionsPaused

    MeshCard(contentPadding = 16.dp, verticalSpacing = 12.dp) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            DeviceAvatar(
                platform = role,
                online = !paused,
                size = 46.dp,
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "This ${if (state.isPhone) "Phone" else "Tablet"}",
                    style = MaterialTheme.typography.titleMedium,
                    color = pal.text,
                )
                Text(
                    text = "${platformLabel(role)} · ID ${state.localId.take(12).ifEmpty { "starting…" }} · Port ${state.listenPort}",
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            StatusPill(
                text = if (paused) "Paused" else "Discoverable",
                dotColor = if (paused) pal.orange else pal.green,
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "mDNS LAN discovery · Noise XXpsk3 / IK",
                style = MaterialTheme.typography.labelSmall,
                color = pal.textTertiary,
                modifier = Modifier.weight(1f),
            )
            MeshButton(
                text = if (paused) "Resume" else "Pause",
                icon = if (paused) MeshIcons.Play else MeshIcons.Pause,
                kind = MeshButtonKind.Secondary,
                onClick = { actions.setPaused(!paused) },
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ExpandablePeerCard(
    peer: PairedPeerUi,
    expanded: Boolean,
    isRinging: Boolean,
    onToggleExpand: () -> Unit,
    onRingToggle: (Boolean) -> Unit,
    onRequestScreen: () -> Unit,
    onSendFile: () -> Unit,
    onOpenCalls: () -> Unit,
    onDisconnect: () -> Unit,
    onRemove: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current

    MeshCard(
        modifier = modifier,
        contentPadding = 15.dp,
        verticalSpacing = 10.dp,
        onClick = onToggleExpand,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            DeviceAvatar(
                platform = peer.platform,
                online = peer.online,
                size = 42.dp,
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = peer.name,
                    style = MaterialTheme.typography.titleMedium,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val sub = buildString {
                    append(platformLabel(peer.platform))
                    append(" · ")
                    append(if (peer.online) "Connected" else "Offline")
                }
                Text(
                    text = sub,
                    style = MaterialTheme.typography.bodySmall,
                    color = if (peer.online) pal.green else pal.textSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (peer.online) {
                    MeshIconButton(
                        icon = MeshIcons.Speaker,
                        contentDescription = if (isRinging) "Stop ringing" else "Ring device",
                        tint = if (isRinging) pal.orange else pal.textSecondary,
                        containerColor = if (isRinging) pal.orangeSoft else pal.fill,
                        size = 36.dp,
                        onClick = { onRingToggle(!isRinging) },
                    )
                    // On narrow phones "View Screen" lives in the expanded details so names stay readable.
                    if (androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp >= 420) {
                        MeshIconButton(
                            icon = MeshIcons.ScreenShare,
                            contentDescription = "View screen",
                            size = 36.dp,
                            onClick = onRequestScreen,
                        )
                    }
                }
                MeshIconButton(
                    icon = if (expanded) MeshIcons.ChevronDown else MeshIcons.ChevronRight,
                    contentDescription = if (expanded) "Collapse details" else "Expand details",
                    size = 36.dp,
                    onClick = onToggleExpand,
                )
            }
        }

        AnimatedVisibility(
            visible = expanded,
            enter = fadeIn() + expandVertically(),
            exit = fadeOut() + shrinkVertically(),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                MeshHairline(insetStart = 0.dp)

                MeshGroupedCard {
                    MeshKeyValueRow(
                        label = "Network Address",
                        value = peer.lastAddr.ifEmpty { if (peer.online) "LAN Direct" else "—" },
                        monospace = true,
                    )
                    MeshHairline(insetStart = 0.dp)
                    MeshKeyValueRow(
                        label = "Device ID",
                        value = peer.deviceId.take(16),
                        monospace = true,
                    )
                }

                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (peer.online) {
                        MeshButton(
                            text = if (isRinging) "Stop Ringing" else "Ring",
                            icon = MeshIcons.Speaker,
                            kind = if (isRinging) MeshButtonKind.Tinted else MeshButtonKind.Secondary,
                            onClick = { onRingToggle(!isRinging) },
                        )
                        MeshButton(
                            text = "View Screen",
                            icon = MeshIcons.ScreenShare,
                            kind = MeshButtonKind.Secondary,
                            onClick = onRequestScreen,
                        )
                        MeshButton(
                            text = "Send Files",
                            icon = MeshIcons.Send,
                            kind = MeshButtonKind.Secondary,
                            onClick = onSendFile,
                        )
                        if (peer.platform == "android_phone") {
                            MeshButton(
                                text = "Calls & SMS",
                                icon = MeshIcons.Phone,
                                kind = MeshButtonKind.Tinted,
                                onClick = onOpenCalls,
                            )
                        }
                        MeshButton(
                            text = "Disconnect",
                            kind = MeshButtonKind.Secondary,
                            onClick = onDisconnect,
                        )
                    }
                    MeshButton(
                        text = "Remove…",
                        icon = MeshIcons.Trash,
                        kind = MeshButtonKind.DestructiveTinted,
                        onClick = onRemove,
                    )
                }
            }
        }
    }
}

@Composable
private fun PairingStudioCard(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current

    MeshCard(
        cornerRadius = MeshTokens.Radius.lg,
        contentPadding = 18.dp,
        verticalSpacing = 12.dp,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SoftIconWell(icon = MeshIcons.QrCode, color = pal.accent, size = 40.dp)
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "Pair a Device",
                    style = MaterialTheme.typography.titleMedium,
                    color = pal.text,
                )
                Text(
                    text = "Single-use Noise XXpsk3 QR handshake over your local Wi-Fi.",
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            MeshButton(
                text = "Scan QR",
                icon = MeshIcons.QrCode,
                kind = MeshButtonKind.Primary,
                large = true,
                modifier = Modifier.weight(1f),
                onClick = { actions.scanQrCode() },
            )
            MeshButton(
                text = if (state.pairingUri != null) "Refresh QR" else "Show My QR",
                icon = if (state.pairingUri != null) MeshIcons.Refresh else null,
                kind = MeshButtonKind.Secondary,
                large = true,
                modifier = Modifier.weight(1f),
                onClick = { actions.requestPairingQr() },
            )
        }

        if (state.statusMessage.isNotEmpty()) {
            Text(
                text = state.statusMessage,
                style = MaterialTheme.typography.bodySmall,
                color = pal.accent,
            )
        }

        AnimatedVisibility(
            visible = state.pairingUri != null,
            enter = fadeIn() + expandVertically(),
            exit = fadeOut() + shrinkVertically(),
        ) {
            val uri = state.pairingUri.orEmpty()
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                MeshHairline(insetStart = 0.dp)
                Spacer(Modifier.height(2.dp))
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = Color.White,
                    modifier = Modifier.shadow(4.dp, RoundedCornerShape(16.dp)),
                ) {
                    PairingQrCode(
                        text = uri,
                        modifier = Modifier
                            .size(220.dp)
                            .padding(14.dp),
                    )
                }
                Text(
                    text = "Scan with another MeshLink device · expires in 120s",
                    style = MaterialTheme.typography.labelMedium,
                    color = pal.textSecondary,
                    textAlign = TextAlign.Center,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    MeshButton(
                        text = "Copy Pairing Link",
                        icon = MeshIcons.Copy,
                        kind = MeshButtonKind.Secondary,
                        onClick = { actions.copyPlainText("Pairing link", uri) },
                    )
                    MeshButton(
                        text = "Hide",
                        kind = MeshButtonKind.Plain,
                        onClick = { actions.dismissPairingQr() },
                    )
                }
            }
        }
    }
}

@Composable
private fun RemovePeerGlassDialog(
    peerName: String,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    Dialog(onDismissRequest = onDismiss) {
        GlassPanel(
            modifier = Modifier
                .widthIn(max = 360.dp)
                .fillMaxWidth(),
            shape = RoundedCornerShape(22.dp),
            containerColor = pal.surfaceRaised,
            elevation = 20.dp,
            contentPadding = PaddingValues(24.dp),
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                SoftIconWell(
                    icon = MeshIcons.Trash,
                    color = pal.red,
                    size = 48.dp,
                )
                Text(
                    text = "Remove $peerName?",
                    style = MaterialTheme.typography.titleMedium,
                    color = pal.text,
                    textAlign = TextAlign.Center,
                )
                Text(
                    text = "This device will be disconnected and forgotten. You can pair it again anytime with a QR code.",
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(6.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    MeshButton(
                        text = "Cancel",
                        kind = MeshButtonKind.Secondary,
                        large = true,
                        modifier = Modifier.weight(1f),
                        onClick = onDismiss,
                    )
                    MeshButton(
                        text = "Remove",
                        kind = MeshButtonKind.Destructive,
                        large = true,
                        modifier = Modifier.weight(1f),
                        onClick = onConfirm,
                    )
                }
            }
        }
    }
}

/** Pairing QR drawn cleanly from the Rust UniFFI encoder (zero external QR library). */
@Composable
private fun PairingQrCode(
    text: String,
    modifier: Modifier = Modifier,
) {
    val modules = remember(text) {
        runCatching { uniffi.meshlink_ffi.qrCodeModules(text) }.getOrNull()
    } ?: return
    if (modules.isEmpty()) return
    val n = (modules[0].toInt() and 0xFF).coerceAtLeast(1)
    Canvas(modifier = modifier.clip(RoundedCornerShape(8.dp))) {
        val cell = size.minDimension / n
        for (y in 0 until n) {
            for (x in 0 until n) {
                val idx = 1 + y * n + x
                if (idx < modules.size && modules[idx].toInt() == 1) {
                    drawRect(
                        color = Color.Black,
                        topLeft = Offset(x * cell, y * cell),
                        size = Size(cell + 0.5f, cell + 0.5f),
                    )
                }
            }
        }
    }
}
