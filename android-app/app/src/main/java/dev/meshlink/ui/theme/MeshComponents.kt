package dev.meshlink.ui.theme

import android.graphics.BitmapFactory
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import kotlin.math.abs
import kotlin.math.min

// ================================================================================================
// 1. Tactile Spring Press Modifier
// ================================================================================================

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Modifier.meshPressable(
    enabled: Boolean = true,
    pressedScale: Float = 0.97f,
    hapticTap: Boolean = false,
    role: Role? = Role.Button,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
): Modifier {
    val interactionSource = remember { MutableInteractionSource() }
    val haptic = LocalHapticFeedback.current
    // `pressedScale` keeps its old meaning as "how soft is this control": 0.97 → strength 1.
    val strength = ((1f - pressedScale) / 0.03f).coerceIn(0.3f, 2.4f)
    return this
        .jellyPress(interactionSource, enabled = enabled, strength = strength)
        .combinedClickable(
            interactionSource = interactionSource,
            indication = null,
            enabled = enabled,
            role = role,
            onClick = {
                if (hapticTap) {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                }
                onClick()
            },
            onLongClick = onLongClick?.let { cb ->
                {
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    cb()
                }
            },
        )
}

/** Slow 0.625 Hz breathing pulse (1600 ms period — well below the 2 Hz wakeup limit in AGENTS.md). */
@Composable
fun rememberBreathingPulse(active: Boolean): Float {
    val reduced = LocalReducedMotion.current
    if (!active || reduced) return 1f
    val transition = rememberInfiniteTransition(label = "meshPulse")
    val value by transition.animateFloat(
        initialValue = 0.35f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 800, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse,
        ),
        label = "pulseAlpha",
    )
    return value
}

// ================================================================================================
// 2. Liquid Glass & Opaque Surface Containers
// ================================================================================================

/**
 * Translucent Liquid Glass panel reserved for navigation bars, floating toolbars, HUDs, and sheets.
 * Draws a subtle 1dp top lit-edge highlight (`glassHighlight`) and crisp hairline border.
 */
@Composable
fun GlassPanel(
    modifier: Modifier = Modifier,
    shape: Shape = RoundedCornerShape(MeshTokens.Radius.lg),
    containerColor: Color = LocalMeshPalette.current.glassFloating,
    elevation: Dp = 8.dp,
    contentPadding: PaddingValues = PaddingValues(0.dp),
    content: @Composable BoxScope.() -> Unit,
) {
    val pal = LocalMeshPalette.current
    val litColor = pal.glassHighlight
    Surface(
        modifier = modifier
            .shadow(
                elevation = elevation,
                shape = shape,
                ambientColor = Color.Black.copy(alpha = if (pal.isDark) 0.45f else 0.14f),
                spotColor = Color.Black.copy(alpha = if (pal.isDark) 0.55f else 0.16f),
            ),
        shape = shape,
        color = containerColor,
        border = BorderStroke(0.8.dp, pal.stroke),
    ) {
        Box(
            modifier = Modifier
                .drawWithContent {
                    drawContent()
                    // 1px top lit-edge highlight ("Liquid Glass" rim)
                    drawLine(
                        color = litColor,
                        start = Offset(12.dp.toPx(), 0.75.dp.toPx()),
                        end = Offset((size.width - 12.dp.toPx()).coerceAtLeast(12.dp.toPx()), 0.75.dp.toPx()),
                        strokeWidth = 1.dp.toPx(),
                    )
                }
                .padding(contentPadding),
            content = content,
        )
    }
}

/**
 * Primary opaque content card (`surface` role for maximum legibility — never blurred).
 */
@Composable
fun MeshCard(
    modifier: Modifier = Modifier,
    containerColor: Color = LocalMeshPalette.current.surface,
    borderColor: Color = LocalMeshPalette.current.stroke,
    cornerRadius: Dp = MeshTokens.Radius.md,
    elevation: Dp = 1.5.dp,
    contentPadding: Dp = 16.dp,
    verticalSpacing: Dp = 10.dp,
    onClick: (() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val pal = LocalMeshPalette.current
    val shape = RoundedCornerShape(cornerRadius)
    val pressMod = if (onClick != null) {
        Modifier.meshPressable(pressedScale = 0.985f, onClick = onClick)
    } else {
        Modifier
    }
    Surface(
        modifier = modifier
            .cascadeIn()
            .fillMaxWidth()
            .then(pressMod)
            .shadow(
                elevation = if (pal.isDark) 0.dp else elevation,
                shape = shape,
                ambientColor = Color.Black.copy(alpha = 0.08f),
                spotColor = Color.Black.copy(alpha = 0.10f),
            ),
        shape = shape,
        color = containerColor,
        border = BorderStroke(0.8.dp, borderColor),
    ) {
        Column(
            modifier = Modifier.padding(contentPadding),
            verticalArrangement = Arrangement.spacedBy(verticalSpacing),
            content = content,
        )
    }
}

/**
 * macOS / iOS System Settings–style grouped rows container.
 */
@Composable
fun MeshGroupedCard(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val pal = LocalMeshPalette.current
    val shape = RoundedCornerShape(MeshTokens.Radius.md)
    Surface(
        modifier = modifier
            .cascadeIn()
            .fillMaxWidth()
            .shadow(
                elevation = if (pal.isDark) 0.dp else 1.5.dp,
                shape = shape,
                ambientColor = Color.Black.copy(alpha = 0.07f),
                spotColor = Color.Black.copy(alpha = 0.09f),
            ),
        shape = shape,
        color = pal.surface,
        border = BorderStroke(0.8.dp, pal.stroke),
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 2.dp),
            content = content,
        )
    }
}

@Composable
fun MeshHairline(insetStart: Dp = 42.dp) {
    val pal = LocalMeshPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = insetStart)
            .height(0.8.dp)
            .background(pal.separator),
    )
}

/**
 * Single row inside [MeshGroupedCard]: optional rounded colored [IconWell], title, subtitle,
 * and right-aligned control or value.
 */
@Composable
fun MeshGroupRow(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    icon: ImageVector? = null,
    iconTint: Color = LocalMeshPalette.current.accent,
    onClick: (() -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val pal = LocalMeshPalette.current
    val clickMod = if (onClick != null) {
        Modifier.clickable(onClick = onClick)
    } else {
        Modifier
    }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .then(clickMod)
            .padding(vertical = if (subtitle != null) 11.dp else 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (icon != null) {
            IconWell(icon = icon, color = iconTint, size = 30.dp)
        }
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyLarge,
                color = pal.text,
            )
            if (!subtitle.isNullOrEmpty()) {
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                )
            }
        }
        if (trailing != null) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                content = trailing,
            )
        }
    }
}

@Composable
fun MeshKeyValueRow(
    label: String,
    value: String,
    monospace: Boolean = false,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val pal = LocalMeshPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = pal.textSecondary,
        )
        Spacer(Modifier.width(12.dp))
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = value,
                style = MaterialTheme.typography.bodyMedium.copy(
                    fontFamily = if (monospace) FontFamily.Monospace else FontFamily.Default,
                    fontWeight = FontWeight.Medium,
                ),
                color = pal.text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            trailing?.invoke(this)
        }
    }
}

// ================================================================================================
// 3. Page & Section Typography Headers
// ================================================================================================

@Composable
fun PageHeader(
    title: String,
    subtitle: String? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val pal = LocalMeshPalette.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.headlineSmall,
                color = pal.text,
            )
            if (!subtitle.isNullOrEmpty()) {
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodyMedium,
                    color = pal.textSecondary,
                )
            }
        }
        if (trailing != null) {
            Spacer(Modifier.width(12.dp))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                content = trailing,
            )
        }
    }
}

@Composable
fun SectionHeader(
    title: String,
    subtitle: String? = null,
    action: (@Composable () -> Unit)? = null,
) {
    val pal = LocalMeshPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 4.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleSmall,
                color = pal.text,
            )
            if (!subtitle.isNullOrEmpty()) {
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = pal.textSecondary,
                )
            }
        }
        if (action != null) {
            action()
        }
    }
}

// ================================================================================================
// 4. Tactile Buttons, Switches, Segmented Controls & Filter Pills
// ================================================================================================

enum class MeshButtonKind {
    Primary,
    Secondary,
    Tinted,
    Plain,
    Success,
    Destructive,
    DestructiveTinted,
}

@Composable
fun MeshButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    kind: MeshButtonKind = MeshButtonKind.Secondary,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    large: Boolean = false,
    pill: Boolean = false,
) {
    val pal = LocalMeshPalette.current
    val (bg, fg) = when (kind) {
        MeshButtonKind.Primary -> pal.accent to pal.textOnAccent
        MeshButtonKind.Secondary -> pal.fillStrong to pal.text
        MeshButtonKind.Tinted -> pal.accentSoft to pal.accent
        MeshButtonKind.Plain -> Color.Transparent to pal.accent
        MeshButtonKind.Success -> pal.green to Color.White
        MeshButtonKind.Destructive -> pal.red to Color.White
        MeshButtonKind.DestructiveTinted -> pal.redSoft to pal.red
    }
    val alpha = if (enabled) 1f else 0.42f
    val height = if (large) 48.dp else 38.dp
    val hPad = when {
        kind == MeshButtonKind.Plain -> 8.dp
        large -> 20.dp
        else -> 14.dp
    }
    val shape = when {
        pill -> CircleShape
        large -> RoundedCornerShape(12.dp)
        else -> RoundedCornerShape(MeshTokens.Radius.sm)
    }
    val hasTopHighlight = kind == MeshButtonKind.Primary ||
        kind == MeshButtonKind.Success ||
        kind == MeshButtonKind.Destructive

    Box(
        modifier = modifier
            // Press first so the whole button (fill included) squashes and jiggles.
            .meshPressable(enabled = enabled, hapticTap = true, onClick = onClick)
            .height(height)
            .clip(shape)
            .background(bg.copy(alpha = bg.alpha * alpha))
            .then(
                if (hasTopHighlight && enabled) {
                    Modifier.border(0.8.dp, Color.White.copy(alpha = 0.16f), shape)
                } else {
                    Modifier
                }
            )
            .padding(horizontal = hPad),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (icon != null) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = fg.copy(alpha = alpha),
                    modifier = Modifier.size(if (large) 18.dp else 16.dp),
                )
            }
            if (text.isNotEmpty()) {
                Text(
                    text = text,
                    style = if (large) MaterialTheme.typography.titleSmall else MaterialTheme.typography.labelLarge,
                    color = fg.copy(alpha = alpha),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
fun MeshIconButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = LocalMeshPalette.current.textSecondary,
    containerColor: Color = LocalMeshPalette.current.fill,
    size: Dp = 38.dp,
    enabled: Boolean = true,
) {
    val alpha = if (enabled) 1f else 0.38f
    Box(
        modifier = modifier
            .meshPressable(enabled = enabled, pressedScale = 0.92f, hapticTap = true, onClick = onClick)
            .size(size.coerceAtLeast(36.dp))
            .clip(CircleShape)
            .background(containerColor.copy(alpha = containerColor.alpha * alpha)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            tint = tint.copy(alpha = alpha),
            modifier = Modifier.size(size * 0.50f),
        )
    }
}

/**
 * Spring-animated Apple/Android hybrid toggle switch.
 */
@Composable
fun MeshSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current

    val trackColor by animateColorAsState(
        targetValue = if (checked) pal.accent else pal.fillStrong,
        animationSpec = MeshMotion.colorSpec(reduced),
        label = "switchTrack",
    )
    // Knob travels on an under-damped spring, stretches along its travel and squishes vertically
    // (desktop `toggle`, ω 24 ζ 0.62), then settles and stops.
    val style = LocalMotionStyle.current
    val amp = MeshPhysics.amp(style, reduced)
    val progress = remember { Animatable(if (checked) 1f else 0f) }
    LaunchedEffect(checked, reduced, style) {
        progress.animateTo(
            if (checked) 1f else 0f,
            MeshPhysics.styled(0.62f, 576f, style, reduced),
        )
    }

    Box(
        modifier = modifier
            .width(46.dp)
            .height(28.dp)
            .clip(CircleShape)
            .background(trackColor.copy(alpha = if (enabled) trackColor.alpha else 0.4f))
            .clickable(
                enabled = enabled,
                role = Role.Switch,
                indication = null,
                interactionSource = remember { MutableInteractionSource() },
            ) {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onCheckedChange(!checked)
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(
            modifier = Modifier
                .graphicsLayer {
                    val p = progress.value
                    translationX = (2f + 18f * p) * density
                    val st = MeshPhysics.stretch(progress.velocity, 1f, amp)
                    scaleX = 1f + st
                    scaleY = 1f - st * 0.45f
                }
                .size(24.dp)
                .shadow(2.dp, CircleShape)
                .clip(CircleShape)
                .background(Color.White),
        )
    }
}

/**
 * Spring-sliding segmented control (`docs/design-system.md` §5).
 */
@Composable
fun MeshSegmentedControl(
    options: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    if (options.isEmpty()) return
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current
    val clamped = selectedIndex.coerceIn(0, options.lastIndex)

    BoxWithConstraints(
        modifier = modifier
            .fillMaxWidth()
            .height(38.dp)
            .clip(RoundedCornerShape(10.dp))
            .background(pal.fillStrong)
            .padding(3.dp),
    ) {
        val segWidth = maxWidth / options.size
        val style = LocalMotionStyle.current
        val amp = MeshPhysics.amp(style, reduced)
        // Thumb position in segments; it stretches toward where it is going and slims while moving.
        val pos = remember { Animatable(clamped.toFloat()) }
        LaunchedEffect(clamped, reduced, style) {
            pos.animateTo(clamped.toFloat(), MeshPhysics.styled(0.7f, 400f, style, reduced))
        }
        val thumbColor = if (pal.isDark) Color(0xFF424247) else Color.White

        Box(
            modifier = Modifier
                .graphicsLayer {
                    val v = pos.velocity
                    translationX = segWidth.toPx() * pos.value
                    val st = min(abs(v) * 0.05f * amp, 0.28f)
                    transformOrigin = TransformOrigin(if (v >= 0f) 0f else 1f, 0.5f)
                    scaleX = 1f + st
                    scaleY = 1f - st * 0.25f
                }
                .width(segWidth)
                .fillMaxHeight()
                .shadow(if (pal.isDark) 0.dp else 2.dp, RoundedCornerShape(8.dp))
                .clip(RoundedCornerShape(8.dp))
                .background(thumbColor),
        )

        Row(modifier = Modifier.fillMaxSize()) {
            options.forEachIndexed { idx, label ->
                val active = idx == clamped
                val textColor by animateColorAsState(
                    targetValue = if (active) pal.text else pal.textSecondary,
                    animationSpec = MeshMotion.colorSpec(reduced),
                    label = "segText",
                )
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                        ) {
                            if (idx != clamped) {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onSelect(idx)
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        style = MaterialTheme.typography.labelMedium.copy(
                            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                        ),
                        color = textColor,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(horizontal = 4.dp),
                    )
                }
            }
        }
    }
}

@Composable
fun MeshFilterPill(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val bg by animateColorAsState(
        targetValue = if (selected) pal.accent else pal.fillStrong,
        animationSpec = MeshMotion.colorSpec(reduced),
        label = "pillBg",
    )
    val fg by animateColorAsState(
        targetValue = if (selected) pal.textOnAccent else pal.textSecondary,
        animationSpec = MeshMotion.colorSpec(reduced),
        label = "pillFg",
    )
    Row(
        modifier = modifier
            .height(34.dp)
            .clip(CircleShape)
            .background(bg)
            .meshPressable(pressedScale = 0.96f, hapticTap = true, onClick = onClick)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (icon != null) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = fg,
                modifier = Modifier.size(15.dp),
            )
        }
        Text(
            text = label,
            style = MaterialTheme.typography.labelMedium,
            color = fg,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

// ================================================================================================
// 5. Search & Text Inputs
// ================================================================================================

@Composable
fun MeshSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val interactionSource = remember { MutableInteractionSource() }
    val focused by interactionSource.collectIsFocusedAsState()
    val shape = RoundedCornerShape(10.dp)
    val borderColor = if (focused) pal.accent.copy(alpha = 0.55f) else Color.Transparent

    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(40.dp)
            .clip(shape)
            .background(pal.field)
            .border(1.5.dp, borderColor, shape)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            imageVector = MeshIcons.Search,
            contentDescription = null,
            tint = pal.textTertiary,
            modifier = Modifier.size(17.dp),
        )
        Box(
            modifier = Modifier.weight(1f),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (value.isEmpty()) {
                Text(
                    text = placeholder,
                    style = MaterialTheme.typography.bodyMedium,
                    color = pal.textTertiary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                interactionSource = interactionSource,
                textStyle = MaterialTheme.typography.bodyMedium.copy(color = pal.text),
                cursorBrush = SolidColor(pal.accent),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (value.isNotEmpty()) {
            Box(
                modifier = Modifier
                    .size(20.dp)
                    .clip(CircleShape)
                    .background(pal.fillStrong)
                    .clickable { onValueChange("") },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = MeshIcons.Close,
                    contentDescription = "Clear search",
                    tint = pal.textSecondary,
                    modifier = Modifier.size(12.dp),
                )
            }
        }
    }
}

@Composable
fun MeshTextField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    singleLine: Boolean = true,
    maxLines: Int = if (singleLine) 1 else 4,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
) {
    val pal = LocalMeshPalette.current
    val interactionSource = remember { MutableInteractionSource() }
    val focused by interactionSource.collectIsFocusedAsState()
    val shape = RoundedCornerShape(10.dp)
    val borderColor = if (focused) pal.accent.copy(alpha = 0.55f) else pal.separator

    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(pal.field)
            .border(1.2.dp, borderColor, shape)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (value.isEmpty()) {
            Text(
                text = placeholder,
                style = MaterialTheme.typography.bodyMedium,
                color = pal.textTertiary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = singleLine,
            maxLines = maxLines,
            interactionSource = interactionSource,
            keyboardOptions = keyboardOptions,
            keyboardActions = keyboardActions,
            textStyle = MaterialTheme.typography.bodyMedium.copy(color = pal.text),
            cursorBrush = SolidColor(pal.accent),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

// ================================================================================================
// 6. Icon Wells, Device Avatars, Badges & Progress
// ================================================================================================

/** System Settings–style filled rounded icon well with a white glyph. */
@Composable
fun IconWell(
    icon: ImageVector,
    color: Color,
    size: Dp = 30.dp,
    modifier: Modifier = Modifier,
) {
    val shape = RoundedCornerShape(size * 0.26f)
    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(color)
            .border(0.8.dp, Color.White.copy(alpha = 0.22f), shape),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = Color.White,
            modifier = Modifier.size(size * 0.58f),
        )
    }
}

/** Tinted circular/rounded well with a semantic-colored glyph. */
@Composable
fun SoftIconWell(
    icon: ImageVector,
    color: Color,
    size: Dp = 36.dp,
    circular: Boolean = true,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val shape = if (circular) CircleShape else RoundedCornerShape(size * 0.28f)
    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(pal.soft(color)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = color,
            modifier = Modifier.size(size * 0.52f),
        )
    }
}

@Composable
fun DeviceAvatar(
    platform: String,
    online: Boolean,
    size: Dp = 42.dp,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val hue = when (platform) {
        "macos" -> pal.indigo
        "windows" -> pal.accent
        "android_phone" -> pal.green
        "android_tablet" -> pal.teal
        else -> pal.purple
    }
    val dotColor by animateColorAsState(
        targetValue = if (online) pal.green else pal.textTertiary.copy(alpha = 0.55f),
        animationSpec = MeshMotion.colorSpec(reduced),
        label = "devDot",
    )

    Box(modifier = modifier.size(size)) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .clip(RoundedCornerShape(size * 0.28f))
                .background(pal.soft(if (online) hue else pal.gray)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = MeshIcons.platformIcon(platform),
                contentDescription = platformLabel(platform),
                tint = if (online) hue else pal.textSecondary,
                modifier = Modifier.size(size * 0.52f),
            )
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .offset(x = 2.dp, y = 2.dp)
                .size(12.dp)
                .clip(CircleShape)
                .background(pal.surface)
                .padding(2.dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .clip(CircleShape)
                    .background(dotColor),
            )
        }
    }
}

@Composable
fun ContactMonogram(
    name: String,
    size: Dp = 38.dp,
    roundedSquare: Boolean = false,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val hue = pal.avatarHue(name.ifBlank { "?" })
    // Initials from words that start with a letter ("2107 Ved Suthar" -> "VS"), else the first glyph.
    val words = name.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    val initials = words.filter { it.first().isLetter() }
        .take(2)
        .joinToString("") { it.first().uppercase() }
        .ifEmpty { words.firstOrNull()?.first()?.uppercase() ?: "#" }
    val shape = if (roundedSquare) RoundedCornerShape(size * 0.26f) else CircleShape

    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(pal.soft(hue)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = initials,
            style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
            color = hue,
        )
    }
}

@Composable
fun AppIconBadge(
    iconPath: String?,
    appName: String,
    appPackage: String,
    size: Dp = 38.dp,
    modifier: Modifier = Modifier,
) {
    val fileStamp = remember(iconPath) {
        if (iconPath.isNullOrEmpty()) 0L else runCatching { File(iconPath).lastModified() }.getOrDefault(0L)
    }
    val bmp: ImageBitmap? = remember(iconPath, fileStamp) {
        if (iconPath.isNullOrEmpty()) {
            null
        } else {
            runCatching {
                val f = File(iconPath)
                if (f.exists()) BitmapFactory.decodeFile(iconPath)?.asImageBitmap() else null
            }.getOrNull()
        }
    }

    if (bmp != null) {
        Image(
            bitmap = bmp,
            contentDescription = appName.ifBlank { appPackage },
            contentScale = ContentScale.Fit,
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(size * 0.24f)),
        )
    } else {
        ContactMonogram(
            name = appName.ifBlank { appPackage.substringAfterLast('.') },
            size = size,
            roundedSquare = true,
            modifier = modifier,
        )
    }
}

@Composable
fun StatusPill(
    text: String,
    dotColor: Color,
    modifier: Modifier = Modifier,
    pulsing: Boolean = false,
) {
    val pal = LocalMeshPalette.current
    val pulse = rememberBreathingPulse(pulsing)
    Surface(
        modifier = modifier,
        shape = CircleShape,
        color = pal.soft(dotColor),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(dotColor.copy(alpha = dotColor.alpha * pulse)),
            )
            Text(
                text = text,
                style = MaterialTheme.typography.labelSmall,
                color = dotColor,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun DeviceBadge(
    deviceName: String,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    Surface(
        modifier = modifier,
        shape = CircleShape,
        color = pal.fillStrong,
    ) {
        Text(
            text = deviceName.ifBlank { "Paired device" },
            style = MaterialTheme.typography.labelSmall,
            color = pal.textSecondary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
        )
    }
}

@Composable
fun CountBadge(
    text: String,
    emphasized: Boolean = false,
    modifier: Modifier = Modifier,
) {
    val pal = LocalMeshPalette.current
    val bg = if (emphasized) pal.accent else pal.fillStrong
    val fg = if (emphasized) Color.White else pal.textSecondary
    // Pops with a jelly wobble whenever the count changes (not on first composition).
    val jelly = rememberJelly()
    val first = remember { mutableStateOf(true) }
    LaunchedEffect(text) {
        if (first.value) first.value = false else jelly.kick(3.2f)
    }
    Box(
        modifier = modifier
            .graphicsLayer {
                scaleX = 1f + jelly.value
                scaleY = 1f + jelly.value * 1.25f
            }
            .widthIn(min = 20.dp)
            .height(19.dp)
            .clip(CircleShape)
            .background(bg)
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            color = fg,
            maxLines = 1,
        )
    }
}

@Composable
fun MeshProgressBar(
    progress: Float,
    modifier: Modifier = Modifier,
    color: Color = LocalMeshPalette.current.accent,
) {
    val pal = LocalMeshPalette.current
    val reduced = LocalReducedMotion.current
    val animProgress by animateFloatAsState(
        targetValue = progress.coerceIn(0f, 1f),
        animationSpec = MeshMotion.smooth(reduced),
        label = "meshProgress",
    )
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(6.dp)
            .clip(CircleShape)
            .background(pal.fillStrong),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth(animProgress)
                .fillMaxHeight()
                .clip(CircleShape)
                .background(color),
        )
    }
}

// ================================================================================================
// 7. Attention Banners & Empty States
// ================================================================================================

enum class BannerTone { Info, Warning, Success, Danger }

@Composable
fun AttentionBanner(
    title: String,
    subtitle: String? = null,
    icon: ImageVector = MeshIcons.Info,
    tone: BannerTone = BannerTone.Warning,
    modifier: Modifier = Modifier,
    actions: (@Composable RowScope.() -> Unit)? = null,
) {
    val pal = LocalMeshPalette.current
    val hue = when (tone) {
        BannerTone.Info -> pal.accent
        BannerTone.Warning -> pal.orange
        BannerTone.Success -> pal.green
        BannerTone.Danger -> pal.red
    }
    MeshCard(
        modifier = modifier,
        containerColor = pal.surface,
        borderColor = hue.copy(alpha = 0.45f),
        contentPadding = 14.dp,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SoftIconWell(icon = icon, color = hue, size = 38.dp)
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    color = pal.text,
                )
                if (!subtitle.isNullOrEmpty()) {
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = pal.textSecondary,
                    )
                }
            }
        }
        if (actions != null) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
                content = actions,
            )
        }
    }
}

@Composable
fun EmptyStateCard(
    title: String,
    body: String,
    modifier: Modifier = Modifier,
    icon: ImageVector = MeshIcons.Devices,
    action: (@Composable () -> Unit)? = null,
) {
    val pal = LocalMeshPalette.current
    MeshCard(
        modifier = modifier,
        contentPadding = 24.dp,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SoftIconWell(
                icon = icon,
                color = pal.textTertiary,
                size = 46.dp,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = title,
                style = MaterialTheme.typography.titleSmall,
                color = pal.text,
                textAlign = TextAlign.Center,
            )
            Text(
                text = body,
                style = MaterialTheme.typography.bodySmall,
                color = pal.textSecondary,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(horizontal = 12.dp),
            )
            if (action != null) {
                Spacer(Modifier.height(4.dp))
                action()
            }
        }
    }
}
