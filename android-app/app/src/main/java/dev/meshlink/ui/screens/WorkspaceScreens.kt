package dev.meshlink.ui.screens

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.meshlink.ui.ClipRowUi
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.TransferUi
import dev.meshlink.ui.theme.AttentionBanner
import dev.meshlink.ui.theme.BannerTone
import dev.meshlink.ui.theme.DeviceAvatar
import dev.meshlink.ui.theme.DeviceBadge
import dev.meshlink.ui.theme.EmptyStateCard
import dev.meshlink.ui.theme.GlassPanel
import dev.meshlink.ui.theme.IconWell
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshFilterPill
import dev.meshlink.ui.theme.MeshGroupRow
import dev.meshlink.ui.theme.MeshGroupedCard
import dev.meshlink.ui.theme.MeshHairline
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshKeyValueRow
import dev.meshlink.ui.theme.MeshProgressBar
import dev.meshlink.ui.theme.MeshSwitch
import dev.meshlink.ui.theme.MeshTokens
import dev.meshlink.ui.theme.SectionHeader
import dev.meshlink.ui.theme.SoftIconWell
import dev.meshlink.ui.theme.StatusPill
import dev.meshlink.ui.theme.humanBytes
import dev.meshlink.ui.theme.platformLabel
import dev.meshlink.ui.theme.relativeTimeLabel
import dev.meshlink.ui.theme.rememberBreathingPulse

// ================================================================================================
// 1. Screen Sharing Workspace (with Floating Liquid Glass Viewer HUD)
// ================================================================================================

@Composable
fun ScreenSharingScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean = false,
) {
    val pal = LocalMeshPalette.current
    val screen = state.screen
    val online = state.onlinePeers
    var zoomScale by remember(screen.viewingFromId) { mutableFloatStateOf(1f) }
    var panOffset by remember(screen.viewingFromId) { mutableStateOf(Offset.Zero) }
    val viewingActive = screen.viewingFromId.isNotEmpty() || screen.frameBitmap != null

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (screen.requestFromId.isNotEmpty()) {
            AttentionBanner(
                title = "${screen.requestFromName.ifEmpty { "A paired device" }} wants to view your screen",
                subtitle = "Your screen is streamed end-to-end encrypted over your local network only.",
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

        // Live Viewer Stage first when active so it gets pride of place (especially on Tablet)
        if (viewingActive) {
            val bmp = screen.frameBitmap
            val stageMinHeight = if (isTabletLayout) 400.dp else 260.dp

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = stageMinHeight, max = if (isTabletLayout) 580.dp else 400.dp)
                    .clip(RoundedCornerShape(MeshTokens.Radius.lg))
                    .background(Color(0xFF0C0C0E))
                    .pointerInput(screen.viewingFromId) {
                        detectTransformGestures { _, pan, zoom, _ ->
                            val nextScale = (zoomScale * zoom).coerceIn(1f, 4f)
                            zoomScale = nextScale
                            panOffset = if (nextScale <= 1.01f) {
                                Offset.Zero
                            } else {
                                Offset(panOffset.x + pan.x, panOffset.y + pan.y)
                            }
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                if (bmp != null) {
                    val ratio = if (screen.frameWidth > 0 && screen.frameHeight > 0) {
                        screen.frameWidth.toFloat() / screen.frameHeight.toFloat()
                    } else {
                        bmp.width.toFloat() / bmp.height.coerceAtLeast(1).toFloat()
                    }
                    Image(
                        bitmap = bmp,
                        contentDescription = "Live peer screen",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxWidth()
                            .aspectRatio(ratio, matchHeightConstraintsFirst = false)
                            .graphicsLayer(
                                scaleX = zoomScale,
                                scaleY = zoomScale,
                                translationX = panOffset.x,
                                translationY = panOffset.y,
                            ),
                    )
                } else {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.padding(32.dp),
                    ) {
                        SoftIconWell(
                            icon = MeshIcons.ScreenShare,
                            color = pal.teal,
                            size = 44.dp,
                        )
                        Text(
                            text = "Waiting for first frame from ${screen.viewingFromName.ifEmpty { "peer" }}…",
                            style = MaterialTheme.typography.bodyMedium,
                            color = Color(0xFFA1A1A6),
                            textAlign = TextAlign.Center,
                        )
                    }
                }

                // Floating Liquid Glass HUD Bar
                GlassPanel(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(14.dp)
                        .widthIn(max = 440.dp),
                    shape = CircleShape,
                    containerColor = Color(0xD9242429),
                    elevation = 12.dp,
                    contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(8.dp)
                                .clip(CircleShape)
                                .background(pal.green),
                        )
                        val dims = if (screen.frameWidth > 0 && screen.frameHeight > 0) {
                            " · ${screen.frameWidth}×${screen.frameHeight}"
                        } else ""
                        Text(
                            text = "${screen.viewingFromName.ifEmpty { "Peer" }}$dims",
                            style = MaterialTheme.typography.labelLarge,
                            color = Color.White,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (zoomScale > 1.05f) {
                            MeshButton(
                                text = "Reset",
                                kind = MeshButtonKind.Secondary,
                                pill = true,
                                onClick = {
                                    zoomScale = 1f
                                    panOffset = Offset.Zero
                                },
                            )
                        }
                        MeshButton(
                            text = "Stop",
                            kind = MeshButtonKind.Destructive,
                            pill = true,
                            onClick = { actions.stopViewingScreen() },
                        )
                    }
                }
            }
        }

        // Share This Screen Card
        val sharePulse = rememberBreathingPulse(screen.isSharing)
        val shareColor = if (screen.isSharing) pal.green else pal.teal

        SectionHeader(title = "Share This ${if (state.isPhone) "Phone" else "Tablet"}")
        MeshCard(contentPadding = 18.dp) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Box(
                    modifier = Modifier.size(48.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .background(shareColor.copy(alpha = 0.20f * sharePulse)),
                    )
                    Icon(
                        imageVector = MeshIcons.ScreenShare,
                        contentDescription = null,
                        tint = shareColor,
                        modifier = Modifier.size(22.dp),
                    )
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (screen.isSharing) "Sharing your screen" else "Ready to share",
                        style = MaterialTheme.typography.titleMedium,
                        color = pal.text,
                    )
                    Text(
                        text = if (screen.isSharing) {
                            "Paired devices on your Wi-Fi can view this screen."
                        } else {
                            "Stream your screen over local Wi-Fi with zero cloud relay."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = pal.textSecondary,
                    )
                }
                if (screen.isSharing) {
                    MeshButton(
                        text = "Stop",
                        kind = MeshButtonKind.Destructive,
                        onClick = { actions.stopScreenShare() },
                    )
                } else {
                    MeshButton(
                        text = "Share Screen",
                        icon = MeshIcons.ScreenShare,
                        kind = MeshButtonKind.Primary,
                        onClick = { actions.startScreenShare() },
                    )
                }
            }
        }

        // View Another Device Roster
        SectionHeader(
            title = "View Another Device",
            subtitle = "Pinch to zoom once viewing",
        )
        MeshGroupedCard {
            if (online.isEmpty()) {
                MeshGroupRow(
                    title = "No devices online",
                    subtitle = "Connected devices on your local network appear here.",
                    icon = MeshIcons.Devices,
                    iconTint = pal.gray,
                )
            } else {
                online.forEachIndexed { idx, peer ->
                    if (idx > 0) MeshHairline(insetStart = 50.dp)
                    val isViewingPeer = screen.viewingFromId == peer.deviceId
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 11.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        DeviceAvatar(
                            platform = peer.platform,
                            online = true,
                            size = 38.dp,
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = peer.name,
                                style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
                                color = pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = platformLabel(peer.platform),
                                style = MaterialTheme.typography.bodySmall,
                                color = pal.textSecondary,
                            )
                        }
                        if (isViewingPeer) {
                            StatusPill(text = "Viewing", dotColor = pal.green)
                        } else {
                            MeshButton(
                                text = "Request",
                                kind = MeshButtonKind.Tinted,
                                pill = true,
                                onClick = { actions.requestPeerScreen(peer.deviceId, peer.name) },
                            )
                        }
                    }
                }
            }
        }
    }
}

// ================================================================================================
// 2. File Transfers Workspace
// ================================================================================================

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FilesScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean = false,
) {
    val pal = LocalMeshPalette.current
    var targetId by rememberSaveable { mutableStateOf<String?>(null) }
    val online = state.onlinePeers
    val effectiveTarget = if (targetId != null && online.none { it.deviceId == targetId }) null else targetId
    if (state.browse.deviceId.isNotEmpty()) {
        BrowseScreen(state, actions)
        return
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            SectionHeader(
                title = "Send To",
                subtitle = if (online.isEmpty()) "Connect a paired device on LAN to send files" else null,
            )
            Spacer(Modifier.height(6.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                MeshFilterPill(
                    label = "All Connected (${online.size})",
                    selected = effectiveTarget == null,
                    icon = MeshIcons.Devices,
                    onClick = { targetId = null },
                )
                online.forEach { peer ->
                    MeshFilterPill(
                        label = peer.name,
                        selected = effectiveTarget == peer.deviceId,
                        icon = MeshIcons.platformIcon(peer.platform),
                        onClick = { targetId = peer.deviceId },
                    )
                }
            }
        }

        item {
            MeshCard(
                cornerRadius = MeshTokens.Radius.lg,
                contentPadding = if (isTabletLayout) 26.dp else 22.dp,
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    SoftIconWell(
                        icon = MeshIcons.ArrowUp,
                        color = pal.accent,
                        size = 52.dp,
                    )
                    Text(
                        text = "Send Files Over LAN",
                        style = MaterialTheme.typography.titleMedium,
                        color = pal.text,
                    )
                    Text(
                        text = "Encrypted peer-to-peer streaming, verified with SHA-256. Received files save to Downloads/MeshLink.",
                        style = MaterialTheme.typography.bodySmall,
                        color = pal.textSecondary,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.padding(horizontal = 12.dp),
                    )
                    Spacer(Modifier.height(2.dp))
                    MeshButton(
                        text = "Choose Files…",
                        icon = MeshIcons.Folder,
                        kind = MeshButtonKind.Primary,
                        large = true,
                        enabled = online.isNotEmpty(),
                        onClick = { actions.pickAndSendFiles(effectiveTarget) },
                    )
                }
            }
        }

        item {
            SectionHeader(title = "Browse Files & Photos")
            Spacer(Modifier.height(6.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                online.forEach { peer ->
                    MeshButton(
                        text = peer.name,
                        icon = MeshIcons.Folder,
                        onClick = { actions.browse(peer.deviceId, emptyList()) },
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            MeshCard {
                MeshGroupRow(
                    title = "Share My Files",
                    subtitle = "Let your paired devices view and download from this device",
                    icon = MeshIcons.Folder,
                ) {
                    MeshSwitch(
                        checked = state.prefs.shareFiles,
                        onCheckedChange = { actions.setShareFiles(it) },
                    )
                }
            }
        }

        item {
            SectionHeader(
                title = "Transfers",
                subtitle = if (state.transfers.isEmpty()) null else "${state.transfers.size} in session",
            )
        }

        if (state.transfers.isEmpty()) {
            item {
                EmptyStateCard(
                    title = "No transfers yet",
                    body = "Choose files above or use Android's Share Sheet → Send to MeshLink devices.",
                    icon = MeshIcons.Folder,
                )
            }
        } else {
            items(state.transfers, key = { it.key }) { transfer: TransferUi ->
                val (label, hue, icon) = when (transfer.state) {
                    "done" -> Triple("Done", pal.green, MeshIcons.Check)
                    "failed" -> Triple("Failed", pal.red, MeshIcons.Warning)
                    else -> Triple(
                        if (transfer.incoming) "Receiving" else "Sending",
                        pal.accent,
                        if (transfer.incoming) MeshIcons.ArrowDown else MeshIcons.ArrowUp,
                    )
                }
                val progress = if (transfer.total > 0L) {
                    (transfer.done.toFloat() / transfer.total.toFloat()).coerceIn(0f, 1f)
                } else 0f

                MeshCard(
                    contentPadding = 14.dp,
                    verticalSpacing = 8.dp,
                    modifier = Modifier.animateItem(),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        SoftIconWell(icon = icon, color = hue, size = 36.dp)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = transfer.name,
                                style = MaterialTheme.typography.titleSmall,
                                color = pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            val dir = if (transfer.incoming) "From" else "To"
                            Text(
                                text = "$dir ${transfer.peerName} · ${humanBytes(transfer.done)} / ${humanBytes(transfer.total)}",
                                style = MaterialTheme.typography.bodySmall,
                                color = pal.textSecondary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        StatusPill(
                            text = label,
                            dotColor = hue,
                            pulsing = transfer.state == "active",
                        )
                    }

                    if (transfer.state == "active" && transfer.total > 0L) {
                        MeshProgressBar(progress = progress, color = hue)
                    }

                    if (transfer.reason.isNotEmpty()) {
                        Text(
                            text = transfer.reason,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (transfer.state == "failed") pal.red else pal.textSecondary,
                        )
                    }
                }
            }
        }
    }
}

// ================================================================================================
// 3. Shared Clipboard Workspace
// ================================================================================================

@Composable
fun ClipboardScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean = false,
) {
    val pal = LocalMeshPalette.current

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            MeshGroupedCard {
                MeshGroupRow(
                    title = "Automatic Clipboard Sync",
                    subtitle = "Sync text and images across paired devices (sensitive copies are skipped)",
                    icon = MeshIcons.Clipboard,
                    iconTint = pal.orange,
                ) {
                    MeshSwitch(
                        checked = state.prefs.syncClipboard,
                        onCheckedChange = { enabled ->
                            actions.updatePrefs { it.copy(syncClipboard = enabled) }
                        },
                    )
                }
                MeshHairline(insetStart = 42.dp)
                MeshGroupRow(
                    title = "Push Current Clipboard",
                    subtitle = state.silentStatus.ifEmpty { "Send primary clipboard to all connected devices" },
                    icon = MeshIcons.Send,
                    iconTint = pal.accent,
                ) {
                    MeshButton(
                        text = "Send Now",
                        kind = MeshButtonKind.Primary,
                        onClick = { actions.sendClipboardNow() },
                    )
                }
            }
        }

        item {
            SectionHeader(
                title = "History (${state.clips.size})",
                action = {
                    if (state.clips.isNotEmpty()) {
                        MeshButton(
                            text = "Clear",
                            kind = MeshButtonKind.Plain,
                            onClick = { actions.clearClipHistory() },
                        )
                    }
                },
            )
        }

        if (state.clips.isEmpty()) {
            item {
                EmptyStateCard(
                    title = "Nothing copied yet",
                    body = "Copy text or an image on any paired device, or tap Send Now above to push your current clipboard.",
                    icon = MeshIcons.Clipboard,
                )
            }
        } else {
            items(state.clips.size) { idx ->
                val item: ClipRowUi = state.clips[idx]
                MeshCard(
                    contentPadding = if (isTabletLayout) 15.dp else 13.dp,
                    verticalSpacing = 0.dp,
                    onClick = { actions.recopyClip(idx) },
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        if (item.isImage && !item.imagePath.isNullOrEmpty()) {
                            val bmp = remember(item.imagePath) {
                                runCatching {
                                    val opts = BitmapFactory.Options().apply { inSampleSize = 4 }
                                    BitmapFactory.decodeFile(item.imagePath, opts)?.asImageBitmap()
                                }.getOrNull()
                            }
                            if (bmp != null) {
                                Image(
                                    bitmap = bmp,
                                    contentDescription = "Clipboard image",
                                    contentScale = ContentScale.Crop,
                                    modifier = Modifier
                                        .size(48.dp)
                                        .clip(RoundedCornerShape(10.dp)),
                                )
                            } else {
                                SoftIconWell(
                                    icon = MeshIcons.Image,
                                    color = pal.purple,
                                    size = 44.dp,
                                    circular = false,
                                )
                            }
                        } else {
                            SoftIconWell(
                                icon = if (item.isImage) MeshIcons.Image else MeshIcons.Text,
                                color = if (item.isImage) pal.purple else pal.orange,
                                size = 42.dp,
                                circular = false,
                            )
                        }

                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(3.dp),
                        ) {
                            DeviceBadge(deviceName = "From ${item.originName}")
                            Text(
                                text = item.preview,
                                style = MaterialTheme.typography.bodyMedium,
                                color = pal.text,
                                maxLines = 3,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }

                        MeshButton(
                            text = "Copy",
                            icon = MeshIcons.Copy,
                            kind = MeshButtonKind.Secondary,
                            onClick = { actions.recopyClip(idx) },
                        )
                    }
                }
            }
        }
    }
}

// ================================================================================================
// 4. Remote Hotspot Workspace
// ================================================================================================

@Composable
fun HotspotScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean = false,
) {
    val pal = LocalMeshPalette.current
    val hotspot = state.hotspot
    val active = hotspot.ssid.isNotEmpty()
    val busy = !active && hotspot.status != "Idle" && hotspot.status.isNotEmpty()
    val pulse = rememberBreathingPulse(busy)
    val orbColor = if (active) pal.green else pal.accent
    var revealPass by rememberSaveable { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        MeshCard(
            cornerRadius = MeshTokens.Radius.lg,
            contentPadding = if (isTabletLayout) 28.dp else 22.dp,
        ) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Box(
                    modifier = Modifier.size(80.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(80.dp)
                            .clip(CircleShape)
                            .background(orbColor.copy(alpha = 0.16f * pulse)),
                    )
                    Box(
                        modifier = Modifier
                            .size(54.dp)
                            .clip(CircleShape)
                            .background(orbColor.copy(alpha = 0.24f)),
                    )
                    Icon(
                        imageVector = MeshIcons.Hotspot,
                        contentDescription = null,
                        tint = orbColor,
                        modifier = Modifier.size(28.dp),
                    )
                }

                Text(
                    text = when {
                        active -> "Hotspot On"
                        busy -> "Starting Hotspot…"
                        else -> "Hotspot Off"
                    },
                    style = MaterialTheme.typography.titleLarge,
                    color = pal.text,
                )

                Text(
                    text = hotspot.status.ifEmpty {
                        if (state.isPhone) {
                            "Host a deterministic Wi-Fi Direct group so your laptops and tablet can link anywhere."
                        } else {
                            "Wake your paired phone over LAN or Bluetooth LE and join its Wi-Fi Direct group."
                        }
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = pal.textSecondary,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(horizontal = 12.dp),
                )

                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    MeshButton(
                        text = if (state.isPhone) "Start Wi-Fi Direct Hotspot" else "Turn On Phone Hotspot",
                        icon = MeshIcons.Hotspot,
                        kind = MeshButtonKind.Primary,
                        large = true,
                        onClick = { actions.startHotspot() },
                    )
                    if (active || busy) {
                        MeshButton(
                            text = "Turn Off",
                            kind = MeshButtonKind.DestructiveTinted,
                            large = true,
                            onClick = { actions.stopHotspot() },
                        )
                    }
                }
            }
        }

        if (hotspot.ssid.isNotEmpty()) {
            SectionHeader(title = "Network Credentials")
            MeshGroupedCard {
                MeshKeyValueRow(
                    label = "Network Name (SSID)",
                    value = hotspot.ssid,
                    monospace = true,
                ) {
                    MeshIconButton(
                        icon = MeshIcons.Copy,
                        contentDescription = "Copy SSID",
                        size = 34.dp,
                        onClick = { actions.copyPlainText("Hotspot SSID", hotspot.ssid) },
                    )
                }

                if (hotspot.passphrase.isNotEmpty()) {
                    MeshHairline(insetStart = 0.dp)
                    val shownPass = if (revealPass) {
                        hotspot.passphrase
                    } else {
                        "•".repeat(hotspot.passphrase.length.coerceAtMost(16))
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = "Password",
                            style = MaterialTheme.typography.bodyMedium,
                            color = pal.textSecondary,
                        )
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = shownPass,
                                style = MaterialTheme.typography.bodyMedium.copy(
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = FontWeight.Medium,
                                ),
                                color = pal.text,
                            )
                            MeshIconButton(
                                icon = if (revealPass) MeshIcons.EyeOff else MeshIcons.Eye,
                                contentDescription = if (revealPass) "Hide password" else "Show password",
                                size = 34.dp,
                                onClick = { revealPass = !revealPass },
                            )
                            MeshIconButton(
                                icon = MeshIcons.Copy,
                                contentDescription = "Copy password",
                                size = 34.dp,
                                onClick = { actions.copyPlainText("Hotspot password", hotspot.passphrase) },
                            )
                        }
                    }
                }

                if (hotspot.goIp.isNotEmpty()) {
                    MeshHairline(insetStart = 0.dp)
                    MeshKeyValueRow(
                        label = "Gateway Address",
                        value = "${hotspot.goIp}${if (hotspot.port > 0) ":${hotspot.port}" else ""}",
                        monospace = true,
                    )
                }
            }
        }

        Text(
            text = "Wi-Fi Direct creates a private encrypted LAN link between your MeshLink devices when no router is available.",
            style = MaterialTheme.typography.bodySmall,
            color = pal.textTertiary,
            modifier = Modifier.padding(horizontal = 6.dp),
        )
    }
}

// ================================================================================================
// 5. Activity Timeline
// ================================================================================================

@Composable
fun ActivityScreen(
    state: MeshAppState,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    var selectedCategory by rememberSaveable { mutableStateOf("All") }
    val categories = remember(state.activityLog) {
        listOf("All") + state.activityLog.map { it.category }.distinct().sorted()
    }
    val effectiveCat = if (selectedCategory in categories) selectedCategory else "All"
    val filtered = remember(state.activityLog, effectiveCat) {
        if (effectiveCat == "All") state.activityLog
        else state.activityLog.filter { it.category == effectiveCat }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = 6.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        SectionHeader(
            title = "Activity (${filtered.size})",
            subtitle = "Kept on this device only · message text and phone numbers are never logged",
            action = {
                if (state.activityLog.isNotEmpty()) {
                    MeshButton(
                        text = "Clear",
                        kind = MeshButtonKind.Secondary,
                        onClick = { actions.clearActivity() },
                    )
                }
            },
        )

        if (categories.size > 1) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(categories) { cat ->
                    MeshFilterPill(
                        label = cat,
                        selected = effectiveCat == cat,
                        onClick = { selectedCategory = cat },
                    )
                }
            }
        }

        if (filtered.isEmpty()) {
            EmptyStateCard(
                title = "No activity yet",
                body = "Connections, clipboard syncs, transfers, and call alerts will be listed here.",
                icon = MeshIcons.Activity,
            )
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(bottom = 16.dp),
            ) {
                item {
                    MeshGroupedCard {
                        filtered.forEachIndexed { idx, item ->
                            if (idx > 0) MeshHairline(insetStart = 38.dp)
                            val (icon, hue) = when (item.category.lowercase()) {
                                "call" -> MeshIcons.Phone to pal.green
                                "sms" -> MeshIcons.Message to pal.green
                                "clip", "clipboard" -> MeshIcons.Clipboard to pal.orange
                                "notif", "notification" -> MeshIcons.Bell to pal.red
                                "file", "transfer" -> MeshIcons.Folder to pal.accent
                                "screen" -> MeshIcons.ScreenShare to pal.teal
                                "hotspot" -> MeshIcons.Hotspot to pal.green
                                "device" -> MeshIcons.Devices to pal.indigo
                                else -> MeshIcons.Network to pal.accent
                            }
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                IconWell(icon = icon, color = hue, size = 26.dp)
                                Text(
                                    text = item.summary,
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = pal.text,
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
    }
}

/** Folders and files another device shares. */
@Composable
private fun BrowseScreen(state: MeshAppState, actions: MeshUiActions) {
    val pal = LocalMeshPalette.current
    val b = state.browse
    val up = {
        if (b.stack.isEmpty()) actions.closeBrowse() else actions.browse(b.deviceId, b.stack.dropLast(1))
    }
    androidx.activity.compose.BackHandler(onBack = up)
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item {
            SectionHeader(
                title = b.stack.lastOrNull()?.second
                    ?: state.pairedPeers.firstOrNull { it.deviceId == b.deviceId }?.name
                    ?: "Files",
                action = { MeshButton(text = "Back", onClick = up) },
            )
        }
        val note = when {
            b.loading -> "Loading…"
            b.message.isNotEmpty() -> b.message
            b.entries.isEmpty() -> "This folder is empty."
            else -> ""
        }
        if (note.isNotEmpty()) {
            item {
                Text(text = note, style = MaterialTheme.typography.bodyMedium, color = pal.textSecondary)
            }
        }
        items(b.entries, key = { it.path }) { e ->
            MeshCard(contentPadding = 4.dp) {
                MeshGroupRow(
                    title = e.name,
                    subtitle = if (e.isDir) "Folder" else humanBytes(e.size) + " · tap to download",
                    icon = if (e.isDir) MeshIcons.Folder else MeshIcons.ArrowDown,
                    onClick = {
                        if (e.isDir) {
                            actions.browse(b.deviceId, b.stack + (e.path to e.name))
                        } else {
                            actions.downloadShared(e.path)
                        }
                    },
                )
            }
        }
        if (b.more && !b.loading) {
            item {
                MeshButton(
                    text = "Show More",
                    onClick = { actions.browse(b.deviceId, b.stack, append = true) },
                )
            }
        }
    }
}
