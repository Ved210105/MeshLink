package dev.meshlink.ui.theme

import android.os.SystemClock
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.StartOffset
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

// ================================================================================================
// Physics motion layer (`docs/design-system.md` §5 "Physics").
//
// Mirrors `desktop-agent/src/ui/motion.rs`: the same Calm / Lively / Bouncy style dial, the same
// spring tokens (stiffness = ω², damping ratio = ζ) and the same squash / jelly / wiggle / cascade
// vocabulary, so both apps feel like one product. Every effect is a spring that settles and stops:
// nothing here runs a frame clock while the UI is idle (AGENTS.md §1 wakeup rule), and every effect
// collapses to a snap when the OS "remove animations" setting is on.
// ================================================================================================

/** App-wide animation personality. Stored with the widget board (UI process only). */
enum class MotionStyle(val label: String) {
    CALM("Calm"),
    LIVELY("Lively"),
    BOUNCY("Bouncy"),
    ;

    companion object {
        fun fromName(name: String?): MotionStyle =
            entries.firstOrNull { it.name == name } ?: LIVELY
    }
}

val LocalMotionStyle = staticCompositionLocalOf { MotionStyle.LIVELY }

object MeshPhysics {
    /** Desktop `BOUNCY` (ω 22, ζ 0.5): arrivals and releases that overshoot once. */
    const val BOUNCY_STIFFNESS = 484f
    const val BOUNCY_DAMPING = 0.5f

    /** Desktop `JELLY` (ω 17, ζ 0.28): impulse-driven wobble that rings a few times. */
    const val JELLY_STIFFNESS = 289f
    const val JELLY_DAMPING = 0.28f

    /** Desktop `FADE` (ω 22, ζ 1): critically damped opacity. */
    const val FADE_STIFFNESS = 484f

    /** Effect amplitude for a style: Calm 0.35, Lively 1, Bouncy 1.7, and 0 with reduced motion. */
    fun amp(style: MotionStyle, reduced: Boolean): Float = when {
        reduced -> 0f
        style == MotionStyle.CALM -> 0.35f
        style == MotionStyle.BOUNCY -> 1.7f
        else -> 1f
    }

    /** Applies the style to a spring: Calm removes overshoot, Bouncy loosens it. */
    fun <T> styled(
        dampingRatio: Float,
        stiffness: Float,
        style: MotionStyle,
        reduced: Boolean,
        visibilityThreshold: T? = null,
    ): FiniteAnimationSpec<T> {
        if (reduced) return tween(durationMillis = 0)
        val (d, s) = when (style) {
            MotionStyle.CALM -> max(dampingRatio, 0.9f) to stiffness
            MotionStyle.BOUNCY -> max(dampingRatio * 0.7f, 0.12f) to stiffness * 0.846f
            MotionStyle.LIVELY -> dampingRatio to stiffness
        }
        return spring(dampingRatio = d, stiffness = s, visibilityThreshold = visibilityThreshold)
    }

    fun <T> bouncy(style: MotionStyle, reduced: Boolean): FiniteAnimationSpec<T> =
        styled(BOUNCY_DAMPING, BOUNCY_STIFFNESS, style, reduced)

    fun <T> jelly(style: MotionStyle, reduced: Boolean): FiniteAnimationSpec<T> =
        styled(JELLY_DAMPING, JELLY_STIFFNESS, style, reduced)

    fun <T> fade(reduced: Boolean): FiniteAnimationSpec<T> =
        if (reduced) tween(durationMillis = 0) else spring(dampingRatio = 1f, stiffness = FADE_STIFFNESS)

    /**
     * Squash-and-stretch factor from a velocity (units/s): positive values stretch along the
     * direction of travel. Zero at rest, capped at 0.3.
     */
    fun stretch(velocity: Float, strength: Float, amp: Float): Float =
        min(abs(velocity) * 0.035f * strength * amp, 0.3f)
}

/** Current effect amplitude (style × reduced motion). */
@Composable
fun physicsAmp(): Float = MeshPhysics.amp(LocalMotionStyle.current, LocalReducedMotion.current)

// --- Jelly press ---------------------------------------------------------------------------------

/**
 * Non-uniform press squash with a jelly release, driven by [interactionSource].
 *
 * Pressing squashes the element (more vertically than horizontally, like a soft key); releasing
 * springs it back past rest so it rings for a moment. A quick tap that never reached full depth
 * gets a velocity kick instead, so every tap visibly wobbles.
 */
@Composable
fun Modifier.jellyPress(
    interactionSource: InteractionSource,
    enabled: Boolean = true,
    strength: Float = 1f,
): Modifier {
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val amp = MeshPhysics.amp(style, reduced)
    val sx = remember { Animatable(1f) }
    val sy = remember { Animatable(1f) }
    LaunchedEffect(interactionSource, enabled, amp, strength) {
        if (!enabled || amp == 0f) {
            sx.snapTo(1f)
            sy.snapTo(1f)
            return@LaunchedEffect
        }
        val depthX = min(0.035f * amp * strength, 0.10f)
        val depthY = min(0.055f * amp * strength, 0.14f)
        val pressSpec = MeshMotion.snappy<Float>(false)
        val jelly = MeshPhysics.jelly<Float>(style, false)
        interactionSource.interactions.collect { interaction ->
            when (interaction) {
                is PressInteraction.Press -> {
                    launch { sx.animateTo(1f - depthX, pressSpec) }
                    launch { sy.animateTo(1f - depthY, pressSpec) }
                }
                is PressInteraction.Release, is PressInteraction.Cancel -> {
                    // Missing depth → downward kick (ω ≈ 17) so short taps still squish.
                    val missingX = (depthX - (1f - sx.value)).coerceAtLeast(0f)
                    val missingY = (depthY - (1f - sy.value)).coerceAtLeast(0f)
                    launch { sx.animateTo(1f, jelly, initialVelocity = -missingX * 17f) }
                    launch { sy.animateTo(1f, jelly, initialVelocity = -missingY * 17f) }
                }
            }
        }
    }
    return graphicsLayer {
        scaleX = sx.value
        scaleY = sy.value
    }
}

// --- Jelly impulse -------------------------------------------------------------------------------

/**
 * A wobble that rests at 0 and rings after a [kick]. Read [value] in a graphics layer, e.g.
 * `scaleX = 1 + j.value; scaleY = 1 - j.value`.
 */
class Jelly internal constructor(
    private val anim: Animatable<Float, *>,
    private val spec: FiniteAnimationSpec<Float>,
    private val amp: Float,
) {
    val value: Float get() = anim.value

    suspend fun kick(velocity: Float) {
        if (amp == 0f) return
        anim.animateTo(0f, spec, initialVelocity = anim.velocity + velocity * amp)
    }
}

@Composable
fun rememberJelly(): Jelly {
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val anim = remember { Animatable(0f) }
    return remember(style, reduced) {
        Jelly(anim, MeshPhysics.jelly(style, reduced), MeshPhysics.amp(style, reduced))
    }
}

// --- Edit-mode wiggle ----------------------------------------------------------------------------

/**
 * iOS-style edit-mode rocking. Each [seed] gets its own phase and a slightly different period
 * (≈2.1–2.5 Hz) so a board of tiles never rocks in lockstep. Only runs while [active].
 */
@Composable
fun Modifier.wiggle(active: Boolean, seed: Int, strength: Float = 1f): Modifier {
    val amp = physicsAmp() * strength
    if (!active || amp == 0f) return this
    val period = 200 + (abs(seed) % 5) * 9
    val transition = rememberInfiniteTransition(label = "wiggle")
    val phase by transition.animateFloat(
        initialValue = -1f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = period, easing = FastOutSlowInEasing),
            repeatMode = RepeatMode.Reverse,
            initialStartOffset = StartOffset((abs(seed) * 73) % period),
        ),
        label = "wigglePhase",
    )
    val bob = with(LocalDensity.current) { 0.6f * density }
    return graphicsLayer {
        rotationZ = phase * 1.4f * amp
        translationY = phase * bob * amp * if (seed % 2 == 0) 1f else -1f
    }
}

// --- Page-wide cascade ---------------------------------------------------------------------------

/**
 * Per-destination arrival counter. Cards composed in the first [WINDOW_MS] after a page appears
 * take a ticket and pop in one after another; anything composed later (scrolling, live updates)
 * appears immediately so the cascade never replays.
 */
class CascadeState(private val startedAt: Long = SystemClock.uptimeMillis()) {
    private var next = 0

    /** Returns this element's slot, or -1 when the arrival window is over. */
    fun ticket(): Int {
        if (SystemClock.uptimeMillis() - startedAt > WINDOW_MS) return -1
        return next++
    }

    companion object {
        const val WINDOW_MS = 700L
        const val STEP_MS = 35L
        const val MAX_SLOT = 12
    }
}

val LocalCascade = staticCompositionLocalOf<CascadeState?> { null }

/**
 * Staggered pop-in: fade + 14 dp rise + 0.965→1 scale on the bouncy spring. A no-op outside a
 * [LocalCascade] provider, after the arrival window, or with reduced motion.
 */
@Composable
fun Modifier.cascadeIn(): Modifier {
    val cascade = LocalCascade.current
    val style = LocalMotionStyle.current
    val reduced = LocalReducedMotion.current
    val slot = remember { if (reduced) -1 else cascade?.ticket() ?: -1 }
    if (slot < 0) return this
    val t = remember { Animatable(0f) }
    val rise = with(LocalDensity.current) { 14f * density }
    LaunchedEffect(Unit) {
        delay(min(slot, CascadeState.MAX_SLOT) * CascadeState.STEP_MS)
        t.animateTo(1f, MeshPhysics.bouncy(style, false))
    }
    return graphicsLayer {
        val v = t.value
        alpha = v.coerceIn(0f, 1f)
        translationY = (1f - v) * rise
        val s = 0.965f + 0.035f * v
        scaleX = s
        scaleY = s
    }
}
