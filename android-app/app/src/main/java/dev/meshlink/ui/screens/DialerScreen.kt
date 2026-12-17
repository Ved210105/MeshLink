package dev.meshlink.ui.screens

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.meshlink.ui.CallAlertUi
import dev.meshlink.ui.CallLogUi
import dev.meshlink.ui.ContactUi
import dev.meshlink.ui.MeshAppState
import dev.meshlink.ui.MeshUiActions
import dev.meshlink.ui.SmsAlertUi
import dev.meshlink.ui.theme.ContactMonogram
import dev.meshlink.ui.theme.EmptyStateCard
import dev.meshlink.ui.theme.LocalMeshPalette
import dev.meshlink.ui.theme.LocalReducedMotion
import dev.meshlink.ui.theme.MeshButton
import dev.meshlink.ui.theme.MeshButtonKind
import dev.meshlink.ui.theme.MeshCard
import dev.meshlink.ui.theme.MeshGroupedCard
import dev.meshlink.ui.theme.MeshHairline
import dev.meshlink.ui.theme.MeshIconButton
import dev.meshlink.ui.theme.MeshIcons
import dev.meshlink.ui.theme.MeshSearchField
import dev.meshlink.ui.theme.MeshSegmentedControl
import dev.meshlink.ui.theme.MeshTextField
import dev.meshlink.ui.theme.MeshTokens
import dev.meshlink.ui.theme.StatusPill
import dev.meshlink.ui.theme.formatDurationSec
import dev.meshlink.ui.theme.meshPressable
import dev.meshlink.ui.theme.relativeTimeLabel
import dev.meshlink.ui.theme.rememberBreathingPulse

private data class KeypadKey(
    val digit: String,
    val letters: String,
    val longPressValue: String? = null,
)

private val KEYPAD_ROWS: List<List<KeypadKey>> = listOf(
    listOf(KeypadKey("1", ""), KeypadKey("2", "ABC"), KeypadKey("3", "DEF")),
    listOf(KeypadKey("4", "GHI"), KeypadKey("5", "JKL"), KeypadKey("6", "MNO")),
    listOf(KeypadKey("7", "PQRS"), KeypadKey("8", "TUV"), KeypadKey("9", "WXYZ")),
    listOf(KeypadKey("*", ""), KeypadKey("0", "+", longPressValue = "+"), KeypadKey("#", "")),
)

internal data class DialSuggestion(
    val name: String,
    val number: String,
    val subtitle: String,
)

/** Formats common US/international phone inputs cleanly while preserving dialable characters. */
internal fun formatPhoneDisplay(raw: String): String {
    val cleaned = raw.trim()
    if (cleaned.isEmpty()) return ""
    val digits = cleaned.filter { it.isDigit() }
    val hasPlus = cleaned.startsWith("+")
    if (cleaned.any { it == '*' || it == '#' || it == ',' || it == ';' }) return cleaned
    return when {
        !hasPlus && digits.length == 10 ->
            "(${digits.substring(0, 3)}) ${digits.substring(3, 6)}-${digits.substring(6)}"
        !hasPlus && digits.length == 11 && digits.startsWith("1") ->
            "+1 (${digits.substring(1, 4)}) ${digits.substring(4, 7)}-${digits.substring(7)}"
        hasPlus && digits.length == 11 && digits.startsWith("1") ->
            "+1 (${digits.substring(1, 4)}) ${digits.substring(4, 7)}-${digits.substring(7)}"
        else -> cleaned
    }
}

/** Filters contacts and recent calls live as the user enters digits on the keypad. */
internal fun findDialSuggestions(
    rawInput: String,
    contacts: List<ContactUi>,
    callLog: List<CallLogUi>,
    limit: Int = 5,
): List<DialSuggestion> {
    val digitsOnly = rawInput.filter { it.isDigit() }
    val query = rawInput.trim().lowercase()
    if (digitsOnly.isEmpty() && query.isEmpty()) return emptyList()

    val out = ArrayList<DialSuggestion>(limit)
    val seenNumbers = HashSet<String>()

    fun matches(name: String, number: String): Boolean {
        val numDigits = number.filter { it.isDigit() }
        if (digitsOnly.isNotEmpty() && numDigits.contains(digitsOnly)) return true
        if (query.isNotEmpty() && name.lowercase().contains(query)) return true
        if (digitsOnly.length >= 2 && nameMatchesT9(name, digitsOnly)) return true
        return false
    }

    for (c in contacts) {
        if (out.size >= limit) break
        if (matches(c.name, c.number)) {
            val norm = c.number.filter { it.isDigit() || it == '+' }
            if (seenNumbers.add(norm)) {
                out.add(
                    DialSuggestion(
                        name = c.name,
                        number = c.number,
                        subtitle = c.label.ifEmpty { "Contact" },
                    )
                )
            }
        }
    }
    for (entry in callLog) {
        if (out.size >= limit) break
        val display = entry.name.ifBlank { entry.number }
        if (matches(display, entry.number)) {
            val norm = entry.number.filter { it.isDigit() || it == '+' }
            if (seenNumbers.add(norm)) {
                out.add(
                    DialSuggestion(
                        name = display,
                        number = entry.number,
                        subtitle = "Recent · ${entry.kind}",
                    )
                )
            }
        }
    }
    return out
}

internal fun nameMatchesT9(name: String, digits: String): Boolean {
    if (digits.isEmpty()) return false
    val mapped = buildString(name.length) {
        for (ch in name.lowercase()) {
            when (ch) {
                in 'a'..'c' -> append('2')
                in 'd'..'f' -> append('3')
                in 'g'..'i' -> append('4')
                in 'j'..'l' -> append('5')
                in 'm'..'o' -> append('6')
                in 'p'..'s' -> append('7')
                in 't'..'v' -> append('8')
                in 'w'..'z' -> append('9')
                in '0'..'9' -> append(ch)
            }
        }
    }
    return mapped.contains(digits)
}

@Composable
fun DialerScreen(
    state: MeshAppState,
    actions: MeshUiActions,
    isTabletLayout: Boolean,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    var dialInput by rememberSaveable { mutableStateOf("") }
    var contactSearch by rememberSaveable { mutableStateOf("") }
    var phoneSubTab by rememberSaveable { mutableIntStateOf(0) } // 0=Keypad, 1=Recents, 2=Contacts, 3=Messages
    var tabletRightTab by rememberSaveable { mutableIntStateOf(0) } // 0=Contacts, 1=Recents, 2=Messages
    var smsToInput by rememberSaveable { mutableStateOf("") }
    var smsBodyInput by rememberSaveable { mutableStateOf("") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = 6.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        AnimatedVisibility(
            visible = state.activeCall != null,
            enter = fadeIn() + expandVertically(),
            exit = fadeOut() + shrinkVertically(),
        ) {
            state.activeCall?.let { call ->
                ActiveCallCard(
                    call = call,
                    isPhone = state.isPhone,
                    actions = actions,
                )
            }
        }

        if (!state.isPhone) {
            val phonePeer = state.connectedPhonePeer
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(if (phonePeer != null) pal.greenSoft else pal.fillStrong)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = MeshIcons.PhoneDevice,
                    contentDescription = null,
                    tint = if (phonePeer != null) pal.green else pal.textSecondary,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    text = if (phonePeer != null) {
                        "Connected to ${phonePeer.name} · Calls start hands-free on speakerphone unless a headset is connected."
                    } else {
                        "Connect your paired Android Phone on LAN to place or answer calls hands-free from this tablet."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.text,
                    modifier = Modifier.weight(1f),
                )
            }
        }

        if (isTabletLayout) {
            // Dedicated side-by-side Tablet Dialer & Directory split. In portrait the keypad
            // narrows so the directory keeps enough width for names and actions.
            val roomy = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp >= 900
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                MeshCard(
                    modifier = Modifier
                        .width(if (roomy) 344.dp else 300.dp)
                        .fillMaxHeight(),
                    cornerRadius = MeshTokens.Radius.lg,
                    contentPadding = 18.dp,
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .verticalScroll(rememberScrollState()),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.SpaceBetween,
                    ) {
                        TactileKeypadPane(
                            state = state,
                            dialInput = dialInput,
                            onDialInputChange = { dialInput = it },
                            actions = actions,
                            keySize = if (roomy) 64.dp else 60.dp,
                        )
                    }
                }

                Column(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        // Counts only when they fit; each pane already has its own sync button.
                        MeshSegmentedControl(
                            options = if (roomy) {
                                listOf(
                                    "Contacts (${state.contacts.size})",
                                    "Recents (${state.callLog.size})",
                                    "Messages (${state.recentSms.size})",
                                )
                            } else {
                                listOf("Contacts", "Recents", "Messages")
                            },
                            selectedIndex = tabletRightTab,
                            onSelect = { tabletRightTab = it },
                            modifier = Modifier.weight(1f),
                        )
                    }

                    AnimatedContent(
                        targetState = tabletRightTab,
                        transitionSpec = {
                            fadeIn(tween(if (reduced) 60 else 160)) togetherWith
                                fadeOut(tween(if (reduced) 60 else 100))
                        },
                        modifier = Modifier.weight(1f),
                        label = "tabletCallsPane",
                    ) { tab ->
                        when (tab) {
                            0 -> ContactsDirectoryPane(
                                contacts = state.contacts,
                                query = contactSearch,
                                onQueryChange = { contactSearch = it },
                                canDial = state.isPhone || state.connectedPhonePeer != null,
                                onPickNumber = { dialInput = it },
                                onDial = { actions.dialNumber(it) },
                                onTextNumber = {
                                    smsToInput = it
                                    tabletRightTab = 2
                                },
                                onSync = { actions.syncPhoneData() },
                            )
                            1 -> RecentCallsPane(
                                callLog = state.callLog,
                                canDial = state.isPhone || state.connectedPhonePeer != null,
                                onPickNumber = { dialInput = it },
                                onDial = { actions.dialNumber(it) },
                                onTextNumber = {
                                    smsToInput = it
                                    tabletRightTab = 2
                                },
                                onSync = { actions.syncPhoneData() },
                            )
                            else -> MessagesThreadPane(
                                state = state,
                                smsTo = smsToInput,
                                onSmsToChange = { smsToInput = it },
                                smsBody = smsBodyInput,
                                onSmsBodyChange = { smsBodyInput = it },
                                actions = actions,
                            )
                        }
                    }
                }
            }
        } else {
            // Phone layout: Sliding Segmented Control + crisp full-height pane
            MeshSegmentedControl(
                options = listOf("Keypad", "Recents", "Contacts", "Messages"),
                selectedIndex = phoneSubTab,
                onSelect = { phoneSubTab = it },
            )

            AnimatedContent(
                targetState = phoneSubTab,
                transitionSpec = {
                    fadeIn(tween(if (reduced) 60 else 160)) togetherWith
                        fadeOut(tween(if (reduced) 60 else 100))
                },
                modifier = Modifier.weight(1f),
                label = "phoneCallsPane",
            ) { tab ->
                when (tab) {
                    0 -> Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .verticalScroll(rememberScrollState()),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        TactileKeypadPane(
                            state = state,
                            dialInput = dialInput,
                            onDialInputChange = { dialInput = it },
                            actions = actions,
                            keySize = 68.dp,
                        )
                    }
                    1 -> RecentCallsPane(
                        callLog = state.callLog,
                        canDial = state.isPhone || state.connectedPhonePeer != null,
                        onPickNumber = {
                            dialInput = it
                            phoneSubTab = 0
                        },
                        onDial = { actions.dialNumber(it) },
                        onTextNumber = {
                            smsToInput = it
                            phoneSubTab = 3
                        },
                        onSync = { actions.syncPhoneData() },
                    )
                    2 -> ContactsDirectoryPane(
                        contacts = state.contacts,
                        query = contactSearch,
                        onQueryChange = { contactSearch = it },
                        canDial = state.isPhone || state.connectedPhonePeer != null,
                        onPickNumber = {
                            dialInput = it
                            phoneSubTab = 0
                        },
                        onDial = { actions.dialNumber(it) },
                        onTextNumber = {
                            smsToInput = it
                            phoneSubTab = 3
                        },
                        onSync = { actions.syncPhoneData() },
                    )
                    else -> MessagesThreadPane(
                        state = state,
                        smsTo = smsToInput,
                        onSmsToChange = { smsToInput = it },
                        smsBody = smsBodyInput,
                        onSmsBodyChange = { smsBodyInput = it },
                        actions = actions,
                    )
                }
            }
        }
    }
}

// ================================================================================================
// True Tactile Circular Phone Keypad
// ================================================================================================

@Composable
private fun TactileKeypadPane(
    state: MeshAppState,
    dialInput: String,
    onDialInputChange: (String) -> Unit,
    actions: MeshUiActions,
    keySize: Dp,
) {
    val pal = LocalMeshPalette.current
    val canDial = (state.isPhone || state.connectedPhonePeer != null) && dialInput.any { it.isDigit() }
    val suggestions = remember(dialInput, state.contacts, state.callLog) {
        findDialSuggestions(dialInput, state.contacts, state.callLog, limit = 3)
    }
    val formatted = remember(dialInput) { formatPhoneDisplay(dialInput) }
    val topMatch = suggestions.firstOrNull()

    Column(
        modifier = Modifier
            .widthIn(max = 312.dp)
            .fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier.height(6.dp))

        // Large clean phone number display (tap to copy when populated)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(52.dp)
                .then(
                    if (dialInput.isNotEmpty()) {
                        Modifier.clickable { actions.copyPlainText("Phone number", dialInput) }
                    } else {
                        Modifier
                    }
                ),
            contentAlignment = Alignment.Center,
        ) {
            if (formatted.isEmpty()) {
                Text(
                    text = if (state.isPhone) "Enter a number" else "Dial via Phone",
                    fontSize = 20.sp,
                    color = pal.textTertiary,
                    textAlign = TextAlign.Center,
                )
            } else {
                val fontSize = when {
                    formatted.length > 16 -> 22.sp
                    formatted.length > 12 -> 26.sp
                    else -> 32.sp
                }
                Text(
                    text = formatted,
                    fontSize = fontSize,
                    fontWeight = FontWeight.Medium,
                    letterSpacing = 0.5.sp,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )
            }
        }

        // Animated top contact / T9 suggestion pill directly beneath the number
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(34.dp),
            contentAlignment = Alignment.Center,
        ) {
            androidx.compose.animation.AnimatedVisibility(
                visible = topMatch != null,
                enter = fadeIn(),
                exit = fadeOut(),
            ) {
                topMatch?.let { match ->
                    Row(
                        modifier = Modifier
                            .clip(CircleShape)
                            .background(pal.accentSoft)
                            .clickable { onDialInputChange(match.number) }
                            .padding(horizontal = 12.dp, vertical = 5.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = match.name,
                            style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
                            color = pal.accent,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = "· ${formatPhoneDisplay(match.number)}",
                            style = MaterialTheme.typography.labelSmall,
                            color = pal.accent.copy(alpha = 0.85f),
                            maxLines = 1,
                        )
                    }
                }
            }
        }

        Spacer(Modifier.height(10.dp))

        // 3×4 Circular Keypad Grid
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            KEYPAD_ROWS.forEach { row ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    row.forEach { key ->
                        CircularDialKey(
                            key = key,
                            size = keySize,
                            onTap = { onDialInputChange((dialInput + key.digit).take(32)) },
                            onLongPress = key.longPressValue?.let { lp ->
                                { onDialInputChange((dialInput + lp).take(32)) }
                            },
                        )
                    }
                }
            }

            Spacer(Modifier.height(4.dp))

            // Action Row: Paste · Prominent Green Call · Backspace (hold to clear)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                // Left: Paste from clipboard
                Box(
                    modifier = Modifier.size(keySize),
                    contentAlignment = Alignment.Center,
                ) {
                    MeshIconButton(
                        icon = MeshIcons.Clipboard,
                        contentDescription = "Paste number",
                        size = 46.dp,
                        onClick = {
                            val pasted = actions.readClipboardText().orEmpty()
                                .filter { it.isDigit() || it in "+*# -()," }
                                .trim()
                            if (pasted.isNotEmpty()) {
                                onDialInputChange((dialInput + pasted).take(32))
                            }
                        },
                    )
                }

                // Center: Tactile Circular Green Call Button
                val callAlpha = if (canDial) 1f else 0.42f
                Box(
                    modifier = Modifier
                        .size(keySize)
                        .clip(CircleShape)
                        .background(pal.green.copy(alpha = callAlpha))
                        .border(1.dp, Color.White.copy(alpha = 0.22f * callAlpha), CircleShape)
                        .meshPressable(
                            enabled = canDial,
                            pressedScale = 0.92f,
                            hapticTap = true,
                            onClick = {
                                val trimmed = dialInput.trim()
                                if (trimmed.any { it.isDigit() }) {
                                    actions.dialNumber(trimmed)
                                }
                            },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = MeshIcons.Phone,
                        contentDescription = if (state.isPhone) "Call" else "Call via Phone",
                        tint = Color.White.copy(alpha = callAlpha),
                        modifier = Modifier.size(28.dp),
                    )
                }

                // Right: Backspace (tap = delete 1, hold = clear all)
                Box(
                    modifier = Modifier.size(keySize),
                    contentAlignment = Alignment.Center,
                ) {
                    if (dialInput.isNotEmpty()) {
                        Box(
                            modifier = Modifier
                                .size(46.dp)
                                .clip(CircleShape)
                                .background(pal.fill)
                                .meshPressable(
                                    pressedScale = 0.90f,
                                    hapticTap = true,
                                    onLongClick = { onDialInputChange("") },
                                    onClick = {
                                        if (dialInput.isNotEmpty()) {
                                            onDialInputChange(dialInput.dropLast(1))
                                        }
                                    },
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = MeshIcons.Backspace,
                                contentDescription = "Backspace (hold to clear)",
                                tint = pal.textSecondary,
                                modifier = Modifier.size(22.dp),
                            )
                        }
                    }
                }
            }
        }

        // Additional matching contacts if more than 1
        if (suggestions.size > 1) {
            Spacer(Modifier.height(14.dp))
            MeshGroupedCard {
                suggestions.drop(1).forEachIndexed { idx, s ->
                    if (idx > 0) MeshHairline(insetStart = 44.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { onDialInputChange(s.number) }
                            .padding(vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        ContactMonogram(name = s.name, size = 32.dp)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = s.name,
                                style = MaterialTheme.typography.bodyMedium,
                                color = pal.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${formatPhoneDisplay(s.number)} · ${s.subtitle}",
                                style = MaterialTheme.typography.bodySmall,
                                color = pal.textSecondary,
                                maxLines = 1,
                            )
                        }
                        if (state.isPhone || state.connectedPhonePeer != null) {
                            MeshIconButton(
                                icon = MeshIcons.Phone,
                                contentDescription = "Call ${s.name}",
                                tint = pal.green,
                                containerColor = pal.greenSoft,
                                size = 36.dp,
                                onClick = { actions.dialNumber(s.number) },
                            )
                        }
                    }
                }
            }
        }

        Spacer(Modifier.height(8.dp))
        Text(
            text = "Hold 0 for + · Hold backspace to clear · Tap number to copy",
            style = MaterialTheme.typography.labelSmall,
            color = pal.textTertiary,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun CircularDialKey(
    key: KeypadKey,
    size: Dp,
    onTap: () -> Unit,
    onLongPress: (() -> Unit)?,
) {
    val pal = LocalMeshPalette.current
    val keyFill = if (pal.isDark) Color(0xFF2E2E32) else Color(0xFFE9E9EE)

    Box(
        modifier = Modifier
            .size(size)
            .clip(CircleShape)
            .background(keyFill)
            .meshPressable(
                pressedScale = 0.92f,
                hapticTap = true,
                onLongClick = onLongPress,
                onClick = onTap,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Text(
                text = key.digit,
                fontSize = if (key.digit == "*") 28.sp else 26.sp,
                lineHeight = 28.sp,
                fontWeight = FontWeight.Normal,
                color = pal.text,
            )
            if (key.letters.isNotEmpty()) {
                Text(
                    text = key.letters,
                    fontSize = 9.5.sp,
                    lineHeight = 11.sp,
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = 1.4.sp,
                    color = pal.textSecondary,
                )
            }
        }
    }
}

// ================================================================================================
// Active Call Card with Floating Circular Call Controls
// ================================================================================================

@Composable
private fun ActiveCallCard(
    call: CallAlertUi,
    isPhone: Boolean,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val who = call.contactName?.takeIf { it.isNotBlank() }
        ?: call.number?.takeIf { it.isNotBlank() }?.let { formatPhoneDisplay(it) }
        ?: "Unknown caller"

    val (badgeLabel, tone) = when (call.state) {
        "ringing" -> "Incoming Call" to pal.green
        "answering" -> "Answering…" to pal.accent
        "dialing" -> "Calling…" to pal.accent
        "offhook" -> "Connected" to pal.green
        "ended" -> "Call Ended" to pal.gray
        else -> call.state.replaceFirstChar { it.uppercase() } to pal.accent
    }
    val pulse = rememberBreathingPulse(
        call.state == "ringing" || call.state == "answering" || call.state == "dialing"
    )

    MeshCard(
        cornerRadius = MeshTokens.Radius.lg,
        borderColor = tone.copy(alpha = 0.55f),
        contentPadding = 18.dp,
        verticalSpacing = 14.dp,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Box(
                    modifier = Modifier
                        .size(56.dp)
                        .clip(CircleShape)
                        .background(tone.copy(alpha = 0.18f * pulse)),
                )
                ContactMonogram(name = who, size = 46.dp)
            }
            Column(modifier = Modifier.weight(1f)) {
                StatusPill(
                    text = badgeLabel,
                    dotColor = tone,
                    pulsing = call.state == "ringing",
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = who,
                    style = MaterialTheme.typography.titleLarge,
                    color = pal.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!call.contactName.isNullOrBlank() && !call.number.isNullOrBlank()) {
                    Text(
                        text = formatPhoneDisplay(call.number),
                        style = MaterialTheme.typography.bodySmall,
                        color = pal.textSecondary,
                    )
                }
            }
        }

        if (!isPhone && (call.state == "answering" || call.state == "offhook" || call.state == "dialing")) {
            Text(
                text = if (call.speakerOn) {
                    "Hands-free speakerphone is active on your phone · Use Mute or Speaker below anytime."
                } else {
                    "Audio is on your phone or its headset · Tap Speaker for hands-free room audio."
                },
                style = MaterialTheme.typography.bodySmall,
                color = pal.textSecondary,
            )
        }

        when (call.state) {
            "ringing" -> {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RoundCallControl(
                        icon = MeshIcons.Message,
                        label = "Busy SMS",
                        containerColor = pal.fillStrong,
                        contentColor = pal.text,
                        onClick = {
                            actions.sendCallCommand(
                                call,
                                "decline_sms",
                                "Can't talk right now, I'll call you back.",
                            )
                        },
                    )
                    RoundCallControl(
                        icon = MeshIcons.CallEnd,
                        label = "Decline",
                        containerColor = pal.red,
                        contentColor = Color.White,
                        onClick = { actions.sendCallCommand(call, "decline") },
                    )
                    RoundCallControl(
                        icon = MeshIcons.Phone,
                        label = "Answer",
                        containerColor = pal.green,
                        contentColor = Color.White,
                        onClick = { actions.sendCallCommand(call, "answer") },
                    )
                }
            }
            "answering" -> {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(18.dp),
                        strokeWidth = 2.dp,
                        color = pal.accent,
                    )
                    Text(
                        text = "Waiting for phone confirmation…",
                        style = MaterialTheme.typography.bodySmall,
                        color = pal.textSecondary,
                        modifier = Modifier.weight(1f),
                    )
                    MeshButton(
                        text = "End",
                        icon = MeshIcons.CallEnd,
                        kind = MeshButtonKind.Destructive,
                        pill = true,
                        onClick = { actions.sendCallCommand(call, "decline") },
                    )
                }
            }
            "offhook", "dialing" -> {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RoundCallControl(
                        icon = if (call.muted) MeshIcons.MicOff else MeshIcons.Mic,
                        label = if (call.muted) "Unmute" else "Mute",
                        containerColor = if (call.muted) pal.text else pal.fillStrong,
                        contentColor = if (call.muted) pal.surface else pal.text,
                        onClick = {
                            actions.sendCallCommand(call, if (call.muted) "mute_off" else "mute_on")
                        },
                    )
                    RoundCallControl(
                        icon = MeshIcons.CallEnd,
                        label = "End Call",
                        containerColor = pal.red,
                        contentColor = Color.White,
                        onClick = { actions.sendCallCommand(call, "hangup") },
                    )
                    RoundCallControl(
                        icon = MeshIcons.Speaker,
                        label = if (call.speakerOn) "Speaker On" else "Speaker",
                        containerColor = if (call.speakerOn) pal.accent else pal.fillStrong,
                        contentColor = if (call.speakerOn) Color.White else pal.text,
                        onClick = {
                            actions.sendCallCommand(
                                call,
                                if (call.speakerOn) "speaker_off" else "speaker_on",
                            )
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun RoundCallControl(
    icon: ImageVector,
    label: String,
    containerColor: Color,
    contentColor: Color,
    onClick: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Box(
            modifier = Modifier
                .size(52.dp)
                .clip(CircleShape)
                .background(containerColor)
                .meshPressable(pressedScale = 0.92f, hapticTap = true, onClick = onClick),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = label,
                tint = contentColor,
                modifier = Modifier.size(22.dp),
            )
        }
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = pal.textSecondary,
        )
    }
}

// ================================================================================================
// Contacts, Recents & Messages Directory Panes
// ================================================================================================

@Composable
private fun ContactsDirectoryPane(
    contacts: List<ContactUi>,
    query: String,
    onQueryChange: (String) -> Unit,
    canDial: Boolean,
    onPickNumber: (String) -> Unit,
    onDial: (String) -> Unit,
    onTextNumber: (String) -> Unit,
    onSync: () -> Unit,
) {
    val pal = LocalMeshPalette.current
    val filtered = remember(contacts, query) {
        val q = query.trim().lowercase()
        val list = if (q.isEmpty()) contacts
        else contacts.filter {
            it.name.lowercase().contains(q) ||
                it.number.lowercase().contains(q) ||
                it.label.lowercase().contains(q)
        }
        list.sortedBy { it.name.lowercase() }
    }

    Column(
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            MeshSearchField(
                value = query,
                onValueChange = onQueryChange,
                placeholder = if (contacts.isEmpty()) "Search contacts" else "Search ${contacts.size} contacts",
                modifier = Modifier.weight(1f),
            )
            MeshIconButton(
                icon = MeshIcons.Refresh,
                contentDescription = "Sync contacts",
                onClick = onSync,
            )
        }

        if (filtered.isEmpty()) {
            EmptyStateCard(
                title = if (contacts.isEmpty()) "No contacts synced yet" else "No matching contacts",
                body = if (contacts.isEmpty()) {
                    "Grant Contacts permission on your Android Phone and tap Sync."
                } else {
                    "Try searching by a different name or phone number."
                },
                icon = MeshIcons.Contacts,
            ) {
                if (contacts.isEmpty()) {
                    MeshButton(
                        text = "Sync Contacts",
                        icon = MeshIcons.Refresh,
                        kind = MeshButtonKind.Primary,
                        onClick = onSync,
                    )
                }
            }
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(filtered, key = { "${it.name}|${it.number}" }) { c ->
                    MeshCard(
                        contentPadding = 12.dp,
                        verticalSpacing = 0.dp,
                        onClick = { onPickNumber(c.number) },
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            ContactMonogram(name = c.name, size = 38.dp)
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = c.name,
                                    style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
                                    color = pal.text,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = if (c.label.isNotEmpty()) {
                                        "${formatPhoneDisplay(c.number)} · ${c.label}"
                                    } else {
                                        formatPhoneDisplay(c.number)
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = pal.textSecondary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                MeshIconButton(
                                    icon = MeshIcons.Message,
                                    contentDescription = "Message ${c.name}",
                                    size = 36.dp,
                                    onClick = { onTextNumber(c.number) },
                                )
                                MeshIconButton(
                                    icon = MeshIcons.Phone,
                                    contentDescription = "Call ${c.name}",
                                    tint = pal.green,
                                    containerColor = pal.greenSoft,
                                    enabled = canDial,
                                    size = 36.dp,
                                    onClick = { onDial(c.number) },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RecentCallsPane(
    callLog: List<CallLogUi>,
    canDial: Boolean,
    onPickNumber: (String) -> Unit,
    onDial: (String) -> Unit,
    onTextNumber: (String) -> Unit,
    onSync: () -> Unit,
) {
    val pal = LocalMeshPalette.current

    Column(
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = "Recent Calls (${callLog.size})",
                style = MaterialTheme.typography.titleSmall,
                color = pal.text,
            )
            MeshButton(
                text = "Refresh",
                icon = MeshIcons.Refresh,
                kind = MeshButtonKind.Secondary,
                onClick = onSync,
            )
        }

        if (callLog.isEmpty()) {
            EmptyStateCard(
                title = "No recent calls",
                body = "Call history syncs from your Android Phone when Call Log permission is granted (Full build).",
                icon = MeshIcons.Phone,
            )
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(callLog.size) { idx ->
                    val entry = callLog[idx]
                    val who = entry.name.ifBlank { formatPhoneDisplay(entry.number) }
                    val isMissed = entry.kind == "missed" || entry.kind == "rejected"
                    val dirIcon = when (entry.kind) {
                        "outgoing" -> MeshIcons.ArrowUp
                        else -> MeshIcons.ArrowDown
                    }
                    val dirColor = when (entry.kind) {
                        "missed", "rejected" -> pal.red
                        "outgoing" -> pal.accent
                        else -> pal.green
                    }

                    MeshCard(
                        contentPadding = 12.dp,
                        verticalSpacing = 0.dp,
                        onClick = { onPickNumber(entry.number) },
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            ContactMonogram(name = who, size = 38.dp)
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = who,
                                    style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
                                    color = if (isMissed) pal.red else pal.text,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Icon(
                                        imageVector = dirIcon,
                                        contentDescription = null,
                                        tint = dirColor,
                                        modifier = Modifier.size(13.dp),
                                    )
                                    Text(
                                        text = "${entry.kind.replaceFirstChar { it.uppercase() }} · ${formatPhoneDisplay(entry.number)} · ${formatDurationSec(entry.durationSec)}",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = pal.textSecondary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                MeshIconButton(
                                    icon = MeshIcons.Message,
                                    contentDescription = "Text $who",
                                    size = 36.dp,
                                    onClick = { onTextNumber(entry.number) },
                                )
                                MeshIconButton(
                                    icon = MeshIcons.Phone,
                                    contentDescription = "Call $who",
                                    tint = pal.green,
                                    containerColor = pal.greenSoft,
                                    enabled = canDial,
                                    size = 36.dp,
                                    onClick = { onDial(entry.number) },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun MessagesThreadPane(
    state: MeshAppState,
    smsTo: String,
    onSmsToChange: (String) -> Unit,
    smsBody: String,
    onSmsBodyChange: (String) -> Unit,
    actions: MeshUiActions,
) {
    val pal = LocalMeshPalette.current
    val targetDeviceId = if (state.isPhone) state.localId else state.connectedPhonePeer?.deviceId.orEmpty()
    val canSend = (state.isPhone || state.connectedPhonePeer != null) &&
        smsTo.isNotBlank() && smsBody.isNotBlank()

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            MeshCard(contentPadding = 16.dp, verticalSpacing = 10.dp) {
                Text(
                    text = "New Message",
                    style = MaterialTheme.typography.titleSmall,
                    color = pal.text,
                )
                MeshTextField(
                    value = smsTo,
                    onValueChange = onSmsToChange,
                    placeholder = "To: phone number",
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Phone),
                )
                MeshTextField(
                    value = smsBody,
                    onValueChange = onSmsBodyChange,
                    placeholder = if (state.isPhone) "Text message…" else "Text via paired phone…",
                    singleLine = false,
                    maxLines = 4,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    MeshButton(
                        text = if (state.isPhone) "Send SMS" else "Send via Phone",
                        icon = MeshIcons.Send,
                        kind = MeshButtonKind.Primary,
                        enabled = canSend,
                        onClick = {
                            actions.sendSms(targetDeviceId, smsTo.trim(), smsBody.trim())
                            onSmsBodyChange("")
                        },
                    )
                }
            }
        }

        if (state.recentSms.isEmpty()) {
            item {
                EmptyStateCard(
                    title = "No messages in this session",
                    body = "Incoming SMS alerts appear here, and RCS/chat app replies are available directly in Notifications.",
                    icon = MeshIcons.Message,
                )
            }
        } else {
            items(state.recentSms) { sms: SmsAlertUi ->
                val who = sms.contactName?.takeIf { it.isNotBlank() } ?: formatPhoneDisplay(sms.address)
                MeshCard(contentPadding = 14.dp, verticalSpacing = 8.dp) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        ContactMonogram(name = who, size = 34.dp)
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = who,
                                style = MaterialTheme.typography.titleSmall,
                                color = pal.text,
                            )
                            Text(
                                text = relativeTimeLabel(sms.timestampMs),
                                style = MaterialTheme.typography.labelSmall,
                                color = pal.textTertiary,
                            )
                        }
                        MeshButton(
                            text = "Reply",
                            kind = MeshButtonKind.Tinted,
                            pill = true,
                            onClick = { onSmsToChange(sms.address) },
                        )
                    }
                    Text(
                        text = sms.body,
                        style = MaterialTheme.typography.bodyMedium,
                        color = pal.text,
                    )
                }
            }
        }
    }
}
