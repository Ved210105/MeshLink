package dev.meshlink.ui.theme

import android.provider.Settings
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.meshlink.core.MeshPrefs
import java.util.Locale

/**
 * MeshLink "Glass" Design System tokens for Android Phone & Tablet (`docs/design-system.md`).
 *
 * Every spacing step, corner radius, semantic color, typography style, and spring curve
 * lives here so screens never hard-code raw values.
 */
object MeshTokens {
    object Space {
        val xxs: Dp = 2.dp
        val xs: Dp = 4.dp
        val sm: Dp = 8.dp
        val md: Dp = 12.dp
        val lg: Dp = 16.dp
        val xl: Dp = 20.dp
        val xxl: Dp = 24.dp
        val xxxl: Dp = 32.dp
        val phoneGutter: Dp = 16.dp
        val tabletGutter: Dp = 24.dp
    }

    object Radius {
        val xs: Dp = 6.dp
        val sm: Dp = 8.dp
        val md: Dp = 12.dp
        val lg: Dp = 18.dp
        val xl: Dp = 22.dp
        val pill: Dp = 999.dp
    }
}

/**
 * Spring-based motion tokens (`docs/design-system.md` §5).
 * Automatically snaps or shortens transitions when Android's system "Remove animations" is enabled.
 */
object MeshMotion {
    fun <T> snappy(reduced: Boolean): FiniteAnimationSpec<T> =
        if (reduced) tween(durationMillis = 0)
        else spring(dampingRatio = 0.86f, stiffness = 700f)

    fun <T> smooth(reduced: Boolean): FiniteAnimationSpec<T> =
        if (reduced) tween(durationMillis = 0)
        else spring(dampingRatio = 0.92f, stiffness = 380f)

    fun <T> gentle(reduced: Boolean): FiniteAnimationSpec<T> =
        if (reduced) tween(durationMillis = 0)
        else spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = 200f)

    fun colorSpec(reduced: Boolean): FiniteAnimationSpec<Color> =
        if (reduced) tween(durationMillis = 90)
        else tween(durationMillis = 240)
}

val LocalReducedMotion = staticCompositionLocalOf { false }

/**
 * Semantic Light / Dark Liquid Glass palette (`docs/design-system.md` §1).
 */
@Immutable
data class MeshPalette(
    val isDark: Boolean,
    val canvas: Color,
    val glassSidebar: Color,
    val glassFloating: Color,
    val glassHighlight: Color,
    val surface: Color,
    val surfaceRaised: Color,
    val fill: Color,
    val fillStrong: Color,
    val field: Color,
    val separator: Color,
    val stroke: Color,
    val text: Color,
    val textSecondary: Color,
    val textTertiary: Color,
    val textOnAccent: Color,
    val accent: Color,
    val accentSoft: Color,
    val green: Color,
    val greenSoft: Color,
    val orange: Color,
    val orangeSoft: Color,
    val red: Color,
    val redSoft: Color,
    val purple: Color,
    val teal: Color,
    val indigo: Color,
    val pink: Color,
    val gray: Color,
) {
    /** Soft tint well background (12% light / 18% dark) for any semantic hue. */
    fun soft(hue: Color): Color = hue.copy(alpha = if (isDark) 0.18f else 0.12f)

    /** Deterministic avatar hue matching `desktop-agent/src/ui/theme.rs` (FNV-1a). */
    fun avatarHue(seed: String): Color {
        val swatches = listOf(accent, indigo, purple, pink, orange, green, teal, red)
        var hash = 2_166_136_261L
        for (ch in seed) {
            hash = hash xor (ch.code and 0xFF).toLong()
            hash = (hash * 16_777_619L) and 0xFFFF_FFFFL
        }
        val idx = ((hash and 0x7FFF_FFFFL) % swatches.size).toInt()
        return swatches[idx]
    }
}

val LightMeshPalette = MeshPalette(
    isDark = false,
    canvas = Color(0xFFF5F5F7),
    glassSidebar = Color(0xD6ECECEF),
    glassFloating = Color(0xE0F7F7FA),
    glassHighlight = Color(0xB3FFFFFF),
    surface = Color(0xFFFFFFFF),
    surfaceRaised = Color(0xFFFFFFFF),
    fill = Color(0x0D000000),
    fillStrong = Color(0x18000000),
    field = Color(0x0C000000),
    separator = Color(0x14000000),
    stroke = Color(0x1A000000),
    text = Color(0xFF1D1D1F),
    textSecondary = Color(0xFF6E6E73),
    textTertiary = Color(0xFF8E8E93),
    textOnAccent = Color(0xFFFFFFFF),
    accent = Color(0xFF0071E3),
    accentSoft = Color(0x1F0071E3),
    green = Color(0xFF28A745),
    greenSoft = Color(0x1F28A745),
    orange = Color(0xFFE07B00),
    orangeSoft = Color(0x1FFF9500),
    red = Color(0xFFFF3B30),
    redSoft = Color(0x1FFF3B30),
    purple = Color(0xFFAF52DE),
    teal = Color(0xFF2CA6BC),
    indigo = Color(0xFF5856D6),
    pink = Color(0xFFFF2D55),
    gray = Color(0xFF8E8E93),
)

val DarkMeshPalette = MeshPalette(
    isDark = true,
    canvas = Color(0xFF161618),
    glassSidebar = Color(0xCC222226),
    glassFloating = Color(0xD928282D),
    glassHighlight = Color(0x1AFFFFFF),
    surface = Color(0xFF232325),
    surfaceRaised = Color(0xFF2C2C2E),
    fill = Color(0x12FFFFFF),
    fillStrong = Color(0x21FFFFFF),
    field = Color(0x14FFFFFF),
    separator = Color(0x14FFFFFF),
    stroke = Color(0x1CFFFFFF),
    text = Color(0xFFF5F5F7),
    textSecondary = Color(0xFFA1A1A6),
    textTertiary = Color(0xFF76767B),
    textOnAccent = Color(0xFFFFFFFF),
    accent = Color(0xFF0A84FF),
    accentSoft = Color(0x2E0A84FF),
    green = Color(0xFF30D158),
    greenSoft = Color(0x2E30D158),
    orange = Color(0xFFFF9F0A),
    orangeSoft = Color(0x2EFF9F0A),
    red = Color(0xFFFF453A),
    redSoft = Color(0x2EFF453A),
    purple = Color(0xFFBF5AF2),
    teal = Color(0xFF40C8E0),
    indigo = Color(0xFF5E5CE6),
    pink = Color(0xFFFF375F),
    gray = Color(0xFF8E8E93),
)

val LocalMeshPalette = staticCompositionLocalOf { DarkMeshPalette }

private val MultilingualLineHeightStyle = LineHeightStyle(
    alignment = LineHeightStyle.Alignment.Center,
    trim = LineHeightStyle.Trim.None,
)

/**
 * Refined typography scale (`docs/design-system.md` §2).
 * Uses Android's full HarfBuzz + Noto / One UI multilingual fallback stack with untrimmed line
 * heights so tall Indic (Gujarati, Hindi, Tamil, Telugu), Arabic, Thai, CJK, and Emoji glyphs
 * never clip vertically.
 */
val MeshTypography = Typography(
    displaySmall = TextStyle(
        fontSize = 30.sp,
        lineHeight = 38.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.4).sp,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    headlineSmall = TextStyle(
        fontSize = 22.sp,
        lineHeight = 29.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.2).sp,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    titleLarge = TextStyle(
        fontSize = 20.sp,
        lineHeight = 26.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.15).sp,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    titleMedium = TextStyle(
        fontSize = 17.sp,
        lineHeight = 23.sp,
        fontWeight = FontWeight.SemiBold,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    titleSmall = TextStyle(
        fontSize = 15.sp,
        lineHeight = 21.sp,
        fontWeight = FontWeight.SemiBold,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    bodyLarge = TextStyle(
        fontSize = 15.sp,
        lineHeight = 22.sp,
        fontWeight = FontWeight.Normal,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    bodyMedium = TextStyle(
        fontSize = 14.sp,
        lineHeight = 20.sp,
        fontWeight = FontWeight.Normal,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    bodySmall = TextStyle(
        fontSize = 12.sp,
        lineHeight = 17.sp,
        fontWeight = FontWeight.Normal,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    labelLarge = TextStyle(
        fontSize = 14.sp,
        lineHeight = 19.sp,
        fontWeight = FontWeight.Medium,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    labelMedium = TextStyle(
        fontSize = 12.sp,
        lineHeight = 17.sp,
        fontWeight = FontWeight.Medium,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
    labelSmall = TextStyle(
        fontSize = 11.sp,
        lineHeight = 15.sp,
        fontWeight = FontWeight.Medium,
        letterSpacing = 0.2.sp,
        lineHeightStyle = MultilingualLineHeightStyle,
    ),
)

@Composable
fun rememberSystemReducedMotion(): Boolean {
    val context = LocalContext.current
    return remember(context) {
        runCatching {
            val scale = Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            )
            scale <= 0.01f
        }.getOrDefault(false)
    }
}

@Composable
fun MeshTheme(
    themeMode: String = MeshPrefs.THEME_SYSTEM,
    motionStyle: MotionStyle = MotionStyle.LIVELY,
    content: @Composable () -> Unit,
) {
    val systemDark = isSystemInDarkTheme()
    val useDark = when (themeMode) {
        MeshPrefs.THEME_LIGHT -> false
        MeshPrefs.THEME_DARK -> true
        else -> systemDark
    }
    val reducedMotion = rememberSystemReducedMotion()
    val target = if (useDark) DarkMeshPalette else LightMeshPalette
    val cSpec = MeshMotion.colorSpec(reducedMotion)

    // Smoothly interpolate primary surfaces & text so theme changes glide seamlessly.
    val canvas by animateColorAsState(target.canvas, cSpec, label = "canvas")
    val glassSidebar by animateColorAsState(target.glassSidebar, cSpec, label = "glassSidebar")
    val glassFloating by animateColorAsState(target.glassFloating, cSpec, label = "glassFloating")
    val surface by animateColorAsState(target.surface, cSpec, label = "surface")
    val surfaceRaised by animateColorAsState(target.surfaceRaised, cSpec, label = "surfaceRaised")
    val text by animateColorAsState(target.text, cSpec, label = "text")
    val textSecondary by animateColorAsState(target.textSecondary, cSpec, label = "textSec")
    val accent by animateColorAsState(target.accent, cSpec, label = "accent")

    val animatedPalette = target.copy(
        canvas = canvas,
        glassSidebar = glassSidebar,
        glassFloating = glassFloating,
        surface = surface,
        surfaceRaised = surfaceRaised,
        text = text,
        textSecondary = textSecondary,
        accent = accent,
    )

    val m3Colors = if (useDark) {
        darkColorScheme(
            primary = animatedPalette.accent,
            onPrimary = Color.White,
            primaryContainer = animatedPalette.accentSoft,
            onPrimaryContainer = animatedPalette.text,
            secondary = animatedPalette.indigo,
            onSecondary = Color.White,
            secondaryContainer = animatedPalette.surfaceRaised,
            onSecondaryContainer = animatedPalette.text,
            tertiary = animatedPalette.green,
            onTertiary = Color.White,
            background = animatedPalette.canvas,
            onBackground = animatedPalette.text,
            surface = animatedPalette.surface,
            onSurface = animatedPalette.text,
            surfaceVariant = animatedPalette.surfaceRaised,
            onSurfaceVariant = animatedPalette.textSecondary,
            outline = animatedPalette.stroke,
            outlineVariant = animatedPalette.separator,
            error = animatedPalette.red,
            onError = Color.White,
        )
    } else {
        lightColorScheme(
            primary = animatedPalette.accent,
            onPrimary = Color.White,
            primaryContainer = animatedPalette.accentSoft,
            onPrimaryContainer = animatedPalette.accent,
            secondary = animatedPalette.indigo,
            onSecondary = Color.White,
            secondaryContainer = animatedPalette.fillStrong,
            onSecondaryContainer = animatedPalette.text,
            tertiary = animatedPalette.green,
            onTertiary = Color.White,
            background = animatedPalette.canvas,
            onBackground = animatedPalette.text,
            surface = animatedPalette.surface,
            onSurface = animatedPalette.text,
            surfaceVariant = animatedPalette.canvas,
            onSurfaceVariant = animatedPalette.textSecondary,
            outline = animatedPalette.stroke,
            outlineVariant = animatedPalette.separator,
            error = animatedPalette.red,
            onError = Color.White,
        )
    }

    CompositionLocalProvider(
        LocalMeshPalette provides animatedPalette,
        LocalReducedMotion provides reducedMotion,
        LocalMotionStyle provides motionStyle,
    ) {
        MaterialTheme(
            colorScheme = m3Colors,
            typography = MeshTypography,
            content = content,
        )
    }
}

// --- Shared formatting helpers ------------------------------------------------------------------

fun platformLabel(platform: String): String = when (platform) {
    "macos" -> "macOS"
    "windows" -> "Windows 11"
    "android_phone" -> "Android Phone"
    "android_tablet" -> "Android Tablet"
    "linux" -> "Linux"
    else -> platform.replace('_', ' ').replaceFirstChar { it.uppercase() }.ifEmpty { "Device" }
}

fun platformShortLabel(platform: String): String = when (platform) {
    "macos" -> "Mac"
    "windows" -> "Windows"
    "android_phone" -> "Phone"
    "android_tablet" -> "Tablet"
    "linux" -> "Linux"
    else -> platformLabel(platform)
}

fun relativeTimeLabel(timestampMs: Long, nowMs: Long = System.currentTimeMillis()): String {
    if (timestampMs <= 0L) return ""
    val diffSec = ((nowMs - timestampMs).coerceAtLeast(0L)) / 1000L
    return when {
        diffSec < 45L -> "Just now"
        diffSec < 3600L -> "${diffSec / 60L}m ago"
        diffSec < 86_400L -> "${diffSec / 3600L}h ago"
        else -> "${diffSec / 86_400L}d ago"
    }
}

fun humanBytes(bytes: Long): String {
    val b = bytes.coerceAtLeast(0L).toDouble()
    return when {
        b >= 1_073_741_824.0 -> String.format(Locale.US, "%.1f GB", b / 1_073_741_824.0)
        b >= 1_048_576.0 -> String.format(Locale.US, "%.1f MB", b / 1_048_576.0)
        b >= 1024.0 -> String.format(Locale.US, "%.0f KB", b / 1024.0)
        else -> "${bytes.coerceAtLeast(0L)} B"
    }
}

fun formatDurationSec(secs: Long): String {
    val s = secs.coerceAtLeast(0L)
    return when {
        s >= 3600L -> "${s / 3600L}h ${(s % 3600L) / 60L}m"
        s >= 60L -> "${s / 60L}m ${s % 60L}s"
        else -> "${s}s"
    }
}
