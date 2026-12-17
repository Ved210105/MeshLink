//! Spring-based motion for the Hub (see `docs/design-system.md` §5).
//!
//! Springs are integrated per frame from `stable_dt` and stored in egui's temporary memory, so
//! they cost nothing once settled: a spring only requests a repaint while it is still moving.
//! When the OS asks to reduce motion every spring snaps to its target immediately.
//!
//! On top of the plain springs this module provides the "physical" layer of the motion system:
//!
//! * [`kick`] / [`wobble`] — impulse-driven jelly oscillation (drops, taps, toggles).
//! * [`stagger`] — staggered arrival so lists and grids cascade in instead of popping.
//! * [`Deform`] + [`deform_shapes`] — rotate and squash/stretch everything a widget painted
//!   (text included) by re-tessellating its shapes, for wiggle, tilt and squash effects.
//!
//! The user picks how lively all of this is with [`MotionStyle`] (Settings → Animations).
#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use egui::epaint::{ClippedShape, Mesh, Shape, Tessellator};
use egui::layers::ShapeIdx;
use egui::{Context, Id, LayerId, Pos2, Vec2};
use serde::{Deserialize, Serialize};

static REDUCED: AtomicBool = AtomicBool::new(false);
static STYLE: AtomicU8 = AtomicU8::new(MotionStyle::Lively as u8);

/// Refresh the cached OS "reduce motion" preference (called once per frame by the Hub).
pub fn refresh_reduced() {
    REDUCED.store(crate::platform::prefers_reduced_motion(), Ordering::Relaxed);
}

/// Whether the OS asked for reduced motion.
/// Tests: settle every spring instantly so one frame shows the final layout.
#[cfg(test)]
pub fn force_reduced(on: bool) {
    REDUCED.store(on, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// How playful the Hub's motion is. Persisted with the widget board (`widgets.bin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MotionStyle {
    /// No overshoot or wobble: everything glides to rest.
    Calm = 0,
    /// Default: soft overshoot on release, short jelly wobble on drops.
    #[default]
    Lively = 1,
    /// Exaggerated squash, stretch and wobble.
    Bouncy = 2,
}

impl MotionStyle {
    pub const ALL: [MotionStyle; 3] = [MotionStyle::Calm, MotionStyle::Lively, MotionStyle::Bouncy];

    pub fn label(self) -> &'static str {
        match self {
            MotionStyle::Calm => "Calm",
            MotionStyle::Lively => "Lively",
            MotionStyle::Bouncy => "Bouncy",
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            0 => MotionStyle::Calm,
            2 => MotionStyle::Bouncy,
            _ => MotionStyle::Lively,
        }
    }
}

/// Apply the user's motion style to every spring from now on.
pub fn set_style(style: MotionStyle) {
    STYLE.store(style as u8, Ordering::Relaxed);
}

pub fn style() -> MotionStyle {
    MotionStyle::from_u8(STYLE.load(Ordering::Relaxed))
}

/// Multiplier for squash, stretch, tilt and wobble amplitudes (0 when motion is reduced).
pub fn amp() -> f32 {
    if reduced() {
        return 0.0;
    }
    match style() {
        MotionStyle::Calm => 0.35,
        MotionStyle::Lively => 1.0,
        MotionStyle::Bouncy => 1.7,
    }
}

/// Spring tuning: angular frequency (rad/s) and damping ratio.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

/// ≈180 ms, crisp — press feedback, toggles, segmented thumbs.
pub const SNAPPY: Spring = Spring {
    omega: 26.0,
    zeta: 0.86,
};
/// ≈280 ms — selection indicators, page transitions, expansion.
pub const SMOOTH: Spring = Spring {
    omega: 19.0,
    zeta: 0.92,
};
/// ≈420 ms — status changes, arrivals.
pub const GENTLE: Spring = Spring {
    omega: 13.0,
    zeta: 1.0,
};
/// ≈350 ms with one visible overshoot — release after a press, pop-in of new items.
pub const BOUNCY: Spring = Spring {
    omega: 22.0,
    zeta: 0.5,
};
/// Jelly: wobbles two or three times before settling — drops, kicks, toggled knobs.
pub const JELLY: Spring = Spring {
    omega: 17.0,
    zeta: 0.28,
};
/// Opacity: fast, never overshoots (opacity must stay in 0..=1).
pub const FADE: Spring = Spring {
    omega: 22.0,
    zeta: 1.0,
};

/// `spec` adjusted for the user's [`MotionStyle`]: Calm removes overshoot, Bouncy adds more.
pub fn styled(spec: Spring) -> Spring {
    match style() {
        MotionStyle::Calm => Spring {
            omega: spec.omega,
            zeta: spec.zeta.max(0.9),
        },
        MotionStyle::Lively => spec,
        MotionStyle::Bouncy => Spring {
            omega: spec.omega * 0.92,
            zeta: (spec.zeta * 0.7).max(0.12),
        },
    }
}

/// Release spring: the bounce-back after a press, adjusted for the motion style.
pub fn rebound() -> Spring {
    styled(BOUNCY)
}

#[derive(Clone, Copy, Debug)]
struct SpringState {
    value: f32,
    velocity: f32,
    target: f32,
}

/// Animate `id` towards `target` with a critically/under-damped spring. Returns the current value.
///
/// The first call for an id starts at `target` (no animation on first appearance) unless
/// [`spring_from`] is used.
pub fn spring(ctx: &Context, id: Id, target: f32, spec: Spring) -> f32 {
    spring_inner(ctx, id, target, spec, None).value
}

/// Like [`spring`] but the very first value is `initial` (used for arrival animations).
pub fn spring_from(ctx: &Context, id: Id, initial: f32, target: f32, spec: Spring) -> f32 {
    spring_inner(ctx, id, target, spec, Some(initial)).value
}

/// Like [`spring`] but also returns the current velocity (units per second), which drives
/// squash-and-stretch and tilt.
pub fn spring_vel(ctx: &Context, id: Id, target: f32, spec: Spring) -> (f32, f32) {
    let st = spring_inner(ctx, id, target, spec, None);
    (st.value, st.velocity)
}

/// Two independent springs for a point. Returns `(position, velocity)`.
pub fn spring_vec2(ctx: &Context, id: Id, target: Vec2, spec: Spring) -> (Vec2, Vec2) {
    let x = spring_inner(ctx, id.with("x"), target.x, spec, None);
    let y = spring_inner(ctx, id.with("y"), target.y, spec, None);
    (
        Vec2::new(x.value, y.value),
        Vec2::new(x.velocity, y.velocity),
    )
}

/// Jump a spring to `value` with no velocity (e.g. when a dragged item is picked up).
pub fn snap(ctx: &Context, id: Id, value: f32) {
    let id = id.with("ml_spring");
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            SpringState {
                value,
                velocity: 0.0,
                target: value,
            },
        )
    });
}

fn spring_inner(
    ctx: &Context,
    id: Id,
    target: f32,
    spec: Spring,
    initial: Option<f32>,
) -> SpringState {
    let id = id.with("ml_spring");
    if reduced() {
        let st = SpringState {
            value: target,
            velocity: 0.0,
            target,
        };
        ctx.data_mut(|d| d.insert_temp(id, st));
        return st;
    }
    let dt = ctx.input(|i| i.stable_dt).clamp(1.0 / 240.0, 1.0 / 20.0);
    let mut st = ctx.data_mut(|d| {
        *d.get_temp_mut_or_insert_with(id, || SpringState {
            value: initial.unwrap_or(target),
            velocity: 0.0,
            target,
        })
    });
    st.target = target;
    // Semi-implicit Euler, sub-stepped so stiff or low-damped springs stay stable even when a
    // frame takes 50 ms.
    let steps = ((dt * spec.omega * 4.0).ceil() as usize).clamp(2, 12);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let force = -spec.omega * spec.omega * (st.value - st.target)
            - 2.0 * spec.zeta * spec.omega * st.velocity;
        st.velocity += force * h;
        st.value += st.velocity * h;
    }
    // Settle thresholds scale with the distance travelled so pixel-sized springs (hundreds of
    // points) and unit springs (0..1) both stop promptly without a visible snap.
    let scale = st.target.abs().max(1.0);
    let settled = (st.value - st.target).abs() < 0.0008 * scale && st.velocity.abs() < 0.01 * scale;
    if settled {
        st.value = st.target;
        st.velocity = 0.0;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
    st
}

/// Spring a boolean to 0.0 / 1.0.
pub fn spring_bool(ctx: &Context, id: Id, on: bool, spec: Spring) -> f32 {
    spring(ctx, id, if on { 1.0 } else { 0.0 }, spec)
}

/// Press-feedback scale: 1.0 at rest, ~0.96 while held, with a springy overshoot on release.
pub fn press_scale(ctx: &Context, id: Id, pressed: bool) -> f32 {
    press_squash(ctx, id, pressed).x
}

/// Non-uniform press feedback: squashes a little more vertically than horizontally while held
/// (like pressing a soft key), then rebounds past 1.0 on release. Returns `(scale_x, scale_y)`.
pub fn press_squash(ctx: &Context, id: Id, pressed: bool) -> Vec2 {
    let spec = if pressed { SNAPPY } else { rebound() };
    let p = spring(ctx, id.with("press"), if pressed { 1.0 } else { 0.0 }, spec);
    let a = amp().max(0.4);
    Vec2::new(1.0 - 0.035 * a * p, 1.0 - 0.055 * a * p)
}

// ============================================================================================
// Jelly: impulses and wobble
// ============================================================================================

/// Give the wobble spring `id` a push of `velocity` (units/s). Read it back with [`wobble`].
pub fn kick(ctx: &Context, id: Id, velocity: f32) {
    if reduced() {
        return;
    }
    let key = id.with("ml_spring");
    ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_insert_with(key, || SpringState {
            value: 0.0,
            velocity: 0.0,
            target: 0.0,
        });
        st.velocity += velocity;
    });
    ctx.request_repaint();
}

/// Current displacement of a wobble spring that always rests at 0. Use with [`kick`].
pub fn wobble(ctx: &Context, id: Id, spec: Spring) -> f32 {
    spring(ctx, id, 0.0, styled(spec))
}

/// Volume-preserving squash and stretch for something moving at `vel` points/s:
/// it stretches along the dominant direction of motion and narrows across it.
pub fn stretch_from_velocity(vel: Vec2, strength: f32) -> Vec2 {
    let k = 0.00009 * strength * amp();
    let sx = (vel.x.abs() * k).min(0.14);
    let sy = (vel.y.abs() * k).min(0.14);
    Vec2::new(1.0 + sx - sy * 0.6, 1.0 + sy - sx * 0.6)
}

/// Edit-mode wiggle angle (radians) for item `seed`: a ~2.3 Hz rock while visible. This is the
/// only continuously running animation in the Hub and it runs only while the user is arranging
/// widgets with the window open (never in the idle agent).
pub fn wiggle(ctx: &Context, seed: u32, strength: f32) -> f32 {
    let a = amp() * strength;
    if a <= 0.0 {
        return 0.0;
    }
    ctx.request_repaint();
    let t = ctx.input(|i| i.time) as f32;
    let phase = (seed.wrapping_mul(2_654_435_761) % 1000) as f32 / 1000.0 * std::f32::consts::TAU;
    let speed = 2.1 + (seed % 7) as f32 * 0.07;
    0.024 * a * (t * std::f32::consts::TAU * speed + phase).sin()
}

// ============================================================================================
// Arrival, presence and fades
// ============================================================================================

/// Delay between consecutive items of a staggered arrival.
const STAGGER_STEP_S: f64 = 0.035;
/// Items past this index arrive together (long lists must not take seconds to appear).
const STAGGER_MAX_INDEX: usize = 12;

/// Staggered arrival: 0 → 1 for item `index` of a group, starting `index × 35 ms` after the group
/// was first drawn. `group` should change when the content is replaced (e.g. a new page).
pub fn stagger(ctx: &Context, group: Id, index: usize, spec: Spring) -> f32 {
    if reduced() {
        return 1.0;
    }
    let now = ctx.input(|i| i.time);
    let start_key = group.with("stagger_t0");
    let t0: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(start_key, || now));
    let delay = index.min(STAGGER_MAX_INDEX) as f64 * STAGGER_STEP_S;
    let id = group.with(("stagger", index));
    if now - t0 < delay {
        // Not started yet: hold at 0 and wake up when it is this item's turn.
        snap(ctx, id, 0.0);
        let wait = (delay - (now - t0)).max(0.0);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        return 0.0;
    }
    spring_from(ctx, id, 0.0, 1.0, spec)
}

/// Slow breathing pulse (period 1.6 s, well under the 2 Hz wake-up ceiling) for "connecting"
/// states. Returns 0..=1. Schedules the next frame only while visible.
pub fn pulse(ctx: &Context) -> f32 {
    if reduced() {
        return 1.0;
    }
    let t = ctx.input(|i| i.time) as f32;
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
    0.5 + 0.5 * (t * std::f32::consts::TAU / 1.6).sin()
}

// ============================================================================================
// Deform: rotate / squash / stretch already-painted shapes
// ============================================================================================

/// An affine "body" transform for a painted block: scale about `pivot`, rotate by `angle`
/// (radians, clockwise on screen), then move by `offset`.
#[derive(Debug, Clone, Copy)]
pub struct Deform {
    pub pivot: Pos2,
    pub offset: Vec2,
    pub scale: Vec2,
    pub angle: f32,
}

impl Deform {
    pub fn new(pivot: Pos2) -> Self {
        Self {
            pivot,
            offset: Vec2::ZERO,
            scale: Vec2::splat(1.0),
            angle: 0.0,
        }
    }

    pub fn is_identity(&self) -> bool {
        self.offset.length_sq() < 0.0004
            && (self.scale.x - 1.0).abs() < 0.0005
            && (self.scale.y - 1.0).abs() < 0.0005
            && self.angle.abs() < 0.0002
    }

    /// Only a translation and/or uniform scale: cheap, no re-tessellation needed.
    fn is_similarity(&self) -> bool {
        self.angle.abs() < 0.0002 && (self.scale.x - self.scale.y).abs() < 0.0005
    }

    pub fn apply(&self, p: Pos2) -> Pos2 {
        let v = p - self.pivot;
        let v = Vec2::new(v.x * self.scale.x, v.y * self.scale.y);
        let (s, c) = self.angle.sin_cos();
        self.pivot + Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c) + self.offset
    }
}

/// Index of the next shape `painter` will add on its layer: record it before drawing a block
/// and pass it to [`deform_shapes`] afterwards.
pub fn shape_cursor(ctx: &Context, layer: LayerId) -> ShapeIdx {
    ctx.graphics_mut(|g| g.entry(layer).next_idx())
}

/// Apply `d` to every shape painted on `layer` from `start` up to now. Translation and uniform
/// scale move the shapes directly; rotation or non-uniform scale re-tessellates them into
/// meshes and transforms the vertices, so text, icons and shadows all bend together.
pub fn deform_shapes(ctx: &Context, layer: LayerId, start: ShapeIdx, d: Deform) {
    if d.is_identity() {
        return;
    }
    if d.is_similarity() {
        // pos' = pivot + s·(pos − pivot) + offset  ==  s·pos + (pivot·(1 − s) + offset)
        let s = d.scale.x;
        let t = d.pivot.to_vec2() * (1.0 - s) + d.offset;
        let xf = egui::emath::TSTransform::new(t, s);
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let end = list.next_idx();
            for i in start.0..end.0 {
                list.mutate_shape(ShapeIdx(i), |cs: &mut ClippedShape| cs.shape.transform(xf));
            }
        });
        return;
    }
    let ppp = ctx.pixels_per_point();
    let options = ctx.tessellation_options(|o| *o);
    let (tex_size, discs) = ctx.fonts(|f| {
        (
            f.font_image_size(),
            f.texture_atlas().lock().prepared_discs(),
        )
    });
    let mut tess = Tessellator::new(ppp, options, tex_size, discs);
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx();
        for i in start.0..end.0 {
            list.mutate_shape(ShapeIdx(i), |cs: &mut ClippedShape| {
                let shape = std::mem::replace(&mut cs.shape, Shape::Noop);
                cs.shape = deform_shape(&mut tess, shape, &d);
            });
        }
    });
}

fn deform_shape(tess: &mut Tessellator, shape: Shape, d: &Deform) -> Shape {
    match shape {
        Shape::Noop => Shape::Noop,
        // GPU callbacks paint themselves; leave them untouched.
        Shape::Callback(_) => shape,
        // Each leaf gets its own mesh so shapes with different textures never merge.
        Shape::Vec(shapes) => Shape::Vec(
            shapes
                .into_iter()
                .map(|s| deform_shape(tess, s, d))
                .collect(),
        ),
        other => {
            let mut mesh = Mesh::default();
            tess.tessellate_shape(other, &mut mesh);
            for v in &mut mesh.vertices {
                v.pos = d.apply(v.pos);
            }
            Shape::mesh(mesh)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deform_identity_and_rotation() {
        let d = Deform::new(Pos2::new(10.0, 10.0));
        assert!(d.is_identity());
        let mut r = d;
        r.angle = std::f32::consts::FRAC_PI_2;
        let p = r.apply(Pos2::new(20.0, 10.0));
        assert!((p.x - 10.0).abs() < 1e-4 && (p.y - 20.0).abs() < 1e-4);
        let mut s = d;
        s.scale = Vec2::new(2.0, 0.5);
        let q = s.apply(Pos2::new(12.0, 14.0));
        assert!((q.x - 14.0).abs() < 1e-4 && (q.y - 12.0).abs() < 1e-4);
    }

    #[test]
    fn stretch_preserves_rest_and_is_bounded() {
        set_style(MotionStyle::Lively);
        let rest = stretch_from_velocity(Vec2::ZERO, 1.0);
        assert!((rest.x - 1.0).abs() < 1e-6 && (rest.y - 1.0).abs() < 1e-6);
        let fast = stretch_from_velocity(Vec2::new(1e6, 0.0), 1.0);
        assert!(fast.x <= 1.15 && fast.y >= 0.9);
    }

    #[test]
    fn calm_style_removes_overshoot() {
        set_style(MotionStyle::Calm);
        assert!(styled(JELLY).zeta >= 0.9);
        set_style(MotionStyle::Bouncy);
        assert!(styled(BOUNCY).zeta < BOUNCY.zeta);
        set_style(MotionStyle::Lively);
    }
}
