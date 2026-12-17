package dev.meshlink.ui.screens

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.MirroredNotifUi
import dev.meshlink.ui.theme.AppIconBadge
import dev.meshlink.ui.theme.AttentionBanner
import dev.meshlink.ui.theme.BannerTone
import dev.meshlink.ui.theme.DeviceBadge
import dev.meshlink.ui.theme.EmptyStateCard
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.LocalReducedMotion
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshFilterPill
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshMotion
import dev.meshlink.ui.theme.MeshTextField
import dev.meshlink.ui.theme.SectionHeader
import dev.meshlink.ui.theme.platformShortLabel
import dev.meshlink.ui.theme.relativeTimeLabel

@Composable
fun NotificationsScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean = false,
) {
    var selectedDeviceId by rememberSaveable { mutableStateOf<String?>(null) }
    var replyDrafts by remember { mutableStateOf<Map<String, String>>(emptyMap()) }
    var expandedKeys by remember { mutableStateOf<Set<String>>(emptySet()) }

    val sourceDevices = remember(state.mirroredNotifs) {
        state.mirroredNotifs
            .map { it.fromDeviceId to it.fromName.ifBlank { "Paired device" } }
            .distinctBy { it.first }
    }
    val effectiveFilter = if (selectedDeviceId != null && sourceDevices.none { it.first == selectedDeviceId }) {
        null
    } else {
        selectedDeviceId
    }
    val filtered = remember(state.mirroredNotifs, effectiveFilter) {
        if (effectiveFilter == null) state.mirroredNotifs
        else state.mirroredNotifs.filter { it.fromDeviceId == effectiveFilter }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = 6.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        SectionHeader(
            title = if (filtered.isEmpty()) "Notification Center" else "${filtered.size} Active Notification${if (filtered.size == 1) "" else "s"}",
            subtitle = "Real-time app icons, one-tap verification codes, and inline replies",
            action = {
                if (state.mirroredNotifs.isNotEmpty()) {
                    MeshButton(
                        text = "Clear All",
                        kind = MeshButtonKind.Secondary,
                        onClick = { actions.clearAllNotifs() },
                    )
                }
            },
        )

        if (!state.prefs.mirrorNotifications) {
            AttentionBanner(
                title = "Notification mirroring is turned off",
                subtitle = "Enable mirroring to sync phone alerts across your MeshLink devices.",
                icon = MeshIcons.Bell,
                tone = BannerTone.Warning,
            ) {
                MeshButton(
                    text = "Turn On",
                    kind = MeshButtonKind.Primary,
                    onClick = { actions.updatePrefs { it.copy(mirrorNotifications = true) } },
                )
            }
        }

        if (sourceDevices.size > 1) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                item {
                    MeshFilterPill(
                        label = "All Devices (${state.mirroredNotifs.size})",
                        selected = effectiveFilter == null,
                        onClick = { selectedDeviceId = null },
                    )
                }
                items(sourceDevices, key = { it.first }) { (id, name) ->
                    val count = state.mirroredNotifs.count { it.fromDeviceId == id }
                    MeshFilterPill(
                        label = "$name ($count)",
                        selected = effectiveFilter == id,
                        onClick = { selectedDeviceId = if (effectiveFilter == id) null else id },
                    )
                }
            }
        }

        if (filtered.isEmpty()) {
            EmptyStateCard(
                title = "You're all caught up",
                body = if (state.isPhone) {
                    "Enable Notification Listener in Settings to forward this phone's notifications, OTPs, and reply actions to your Mac, PC, and Tablet."
                } else {
                    "Mirrored notifications from your paired Android Phone appear here in real time with app icons, verification codes, and inline replies."
                },
                icon = MeshIcons.Bell,
            )
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(filtered, key = { "${it.fromDeviceId}|${it.key}" }) { notif ->
                    val draftKey = "${notif.fromDeviceId}|${notif.key}"
                    val isExpanded = draftKey in expandedKeys
                    NotificationCenterCard(
                        notif = notif,
                        expanded = isExpanded,
                        onToggleExpand = {
                            expandedKeys = if (isExpanded) expandedKeys - draftKey else expandedKeys + draftKey
                        },
                        replyDraft = replyDrafts[draftKey].orEmpty(),
                        onReplyDraftChange = { next ->
                            replyDrafts = replyDrafts + (draftKey to next)
                        },
                        onClearReplyDraft = {
                            replyDrafts = replyDrafts - draftKey
                        },
                        actions = actions,
                        isTabletLayout = isTabletLayout,
                        modifier = Modifier.animateItem(),
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NotificationCenterCard(
    notif: MirroredNotifUi,
    expanded: Boolean,
    onToggleExpand: () -> Unit,
    replyDraft: String,
    onReplyDraftChange: (String) -> Unit,
    onClearReplyDraft: () -> Unit,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val longBody = notif.body.length > 140

    MeshCard(
        modifier = modifier.animateContentSize(animationSpec = MeshMotion.smooth(reduced)),
        contentPadding = if (isTabletLayout) 16.dp else 14.dp,
        verticalSpacing = 10.dp,
        onClick = if (longBody) onToggleExpand else null,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Top,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            AppIconBadge(
                iconPath = notif.iconPath,
                appName = notif.appName,
                appPackage = notif.appPackage,
                size = 40.dp,
            )

            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = notif.appName.ifBlank { notif.appPackage }.uppercase(),
                        style = MaterialTheme.typography.labelSmall,
                        color = pal.textSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val deviceLabel = buildString {
                        append(notif.fromName.ifBlank { "Paired device" })
                        if (notif.fromPlatform.isNotEmpty() && notif.fromPlatform != "unknown") {
                            append(" · ")
                            append(platformShortLabel(notif.fromPlatform))
                        }
                    }
                    DeviceBadge(deviceName = deviceLabel)
                    val relTime = relativeTimeLabel(notif.timestampMs)
                    if (relTime.isNotEmpty()) {
                        Text(
                            text = relTime,
                            style = MaterialTheme.typography.labelSmall,
                            color = pal.textTertiary,
                        )
                    }
                }

                if (notif.title.isNotEmpty()) {
                    Text(
                        text = notif.title,
                        style = MaterialTheme.typography.titleSmall,
                        color = pal.text,
                    )
                }
                if (notif.body.isNotEmpty()) {
                    Text(
                        text = notif.body,
                        style = MaterialTheme.typography.bodyMedium,
                        color = pal.textSecondary,
                        maxLines = if (expanded || !longBody) Int.MAX_VALUE else 3,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            MeshIconButton(
                icon = MeshIcons.Close,
                contentDescription = "Dismiss notification",
                size = 32.dp,
                onClick = { actions.dismissNotif(notif.fromDeviceId, notif.key) },
            )
        }

        val nonReplyActions = notif.actions.mapIndexedNotNull { idx, act ->
            if (!act.isReply && act.title.isNotBlank()) idx to act.title else null
        }

        if (!notif.otp.isNullOrEmpty() || nonReplyActions.isNotEmpty()) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!notif.otp.isNullOrEmpty()) {
                    MeshButton(
                        text = "Copy Code  ${notif.otp}",
                        icon = MeshIcons.Copy,
                        kind = MeshButtonKind.Tinted,
                        pill = true,
                        onClick = { actions.copyOtp(notif.otp) },
                    )
                }
                nonReplyActions.forEach { (idx, label) ->
                    MeshButton(
                        text = label,
                        kind = MeshButtonKind.Secondary,
                        onClick = {
                            actions.sendNotifAction(notif.fromDeviceId, notif.key, idx, null)
                        },
                    )
                }
            }
        }

        val replyIdx = notif.actions.indexOfFirst { it.isReply }
        if (replyIdx >= 0) {
            val replyLabel = notif.actions[replyIdx].title.ifBlank { "Reply…" }
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                MeshTextField(
                    value = replyDraft,
                    onValueChange = onReplyDraftChange,
                    placeholder = replyLabel,
                    modifier = Modifier.weight(1f),
                )
                MeshIconButton(
                    icon = MeshIcons.Send,
                    contentDescription = "Send reply",
                    tint = Color.White,
                    containerColor = pal.accent,
                    enabled = replyDraft.isNotBlank(),
                    size = 40.dp,
                    onClick = {
                        val trimmed = replyDraft.trim()
                        if (trimmed.isNotEmpty()) {
                            actions.sendNotifAction(notif.fromDeviceId, notif.key, replyIdx, trimmed)
                            onClearReplyDraft()
                        }
                    },
                )
            }
        }
    }
}
