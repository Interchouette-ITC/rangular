//! Background crabs / marks (parity with `demo-leptos` decor + CSS slide/float).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{div, ease_in_out, hsla, img, prelude::*, px, Animation, AnimationExt, BoxShadow};

use crate::assets::LOGO_PATH;
use crate::demo_seed::seed_to_tick;
use crate::shell_styles;

const CRAB_COUNT: usize = 7;
const MARK_COUNT: usize = 6;

type Pose = (f32, f32, f32);

struct DecorSlideState {
    tick: u32,
    crab_from: [Pose; CRAB_COUNT],
    crab_to: [Pose; CRAB_COUNT],
    mark_from: [Pose; MARK_COUNT],
    mark_to: [Pose; MARK_COUNT],
}

impl DecorSlideState {
    const fn new() -> Self {
        Self {
            tick: u32::MAX,
            crab_from: [(0., 0., 1.); CRAB_COUNT],
            crab_to: [(0., 0., 1.); CRAB_COUNT],
            mark_from: [(0., 0., 1.); MARK_COUNT],
            mark_to: [(0., 0., 1.); MARK_COUNT],
        }
    }
}

static SLIDE: Mutex<DecorSlideState> = Mutex::new(DecorSlideState::new());

#[must_use]
pub fn demo_decor(seed: &str) -> impl IntoElement {
    let tick = seed_to_tick(seed);

    let (crab_from, crab_to, mark_from, mark_to) = {
        let mut s = SLIDE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if s.tick != tick {
            s.crab_from = s.crab_to;
            s.mark_from = s.mark_to;
            for (i, slot) in s.crab_to.iter_mut().enumerate() {
                *slot = decor_pose(decor_hash(tick, u32::try_from(i).unwrap_or(0), 0), 0, false);
            }
            for (i, slot) in s.mark_to.iter_mut().enumerate() {
                let i = u32::try_from(i).unwrap_or(0);
                let hash = if tick == 0 {
                    decor_hash(0, i, 1)
                } else {
                    mark_shuffle_hash(tick, i)
                };
                *slot = decor_pose(hash, 1, tick == 0);
            }
            if s.tick == u32::MAX {
                // First paint: no slide from origin.
                s.crab_from = s.crab_to;
                s.mark_from = s.mark_to;
            }
            s.tick = tick;
        }
        (s.crab_from, s.crab_to, s.mark_from, s.mark_to)
    };

    let crabs = (0..CRAB_COUNT).map(move |index| {
        let from = crab_from[index];
        let to = crab_to[index];
        let delay = if index % 2 == 1 { 0.37 } else { 0.0 };
        let float_ms = if index % 3 == 0 { 4600u64 } else { 3800 };
        let glyph = crab_glyph().with_animation(
            format!("decor-crab-float-{index}"),
            Animation::new(Duration::from_millis(float_ms))
                .repeat()
                .with_easing(ease_in_out),
            move |el, delta| {
                let phase = (delta + delay).rem_euclid(1.0);
                el.mt(px(float_bob(phase)))
            },
        );
        // No `.id()`: leptos decor uses pointer-events: none; GPUI ids create hitboxes
        // that steal clicks from panel buttons (Go / break / Generate).
        div().absolute().child(glyph).with_animation(
            format!("decor-crab-slide-{index}-{tick}"),
            Animation::new(Duration::from_millis(500)).with_easing(ease_in_out),
            move |el, d| {
                el.left(px(lerp(from.0, to.0, d)))
                    .top(px(lerp(from.1, to.1, d)))
                    .text_size(px(lerp(32. * from.2, 32. * to.2, d)))
            },
        )
    });

    let marks = (0..MARK_COUNT).map(move |index| {
        let from = mark_from[index];
        let to = mark_to[index];
        let delay = if index % 2 == 1 { 0.44 } else { 0.0 };
        let float_ms = if index % 3 == 0 { 5400u64 } else { 5000 };
        let logo = div()
            .size_full()
            .child(img(PathBuf::from(LOGO_PATH)).rounded(px(4.)).size_full())
            .with_animation(
                format!("decor-mark-float-{index}"),
                Animation::new(Duration::from_millis(float_ms))
                    .repeat()
                    .with_easing(ease_in_out),
                move |el, delta| {
                    let phase = (delta + delay).rem_euclid(1.0);
                    el.mt(px(float_bob(phase)))
                },
            );
        div().absolute().child(logo).with_animation(
            format!("decor-mark-slide-{index}-{tick}"),
            Animation::new(Duration::from_millis(500)).with_easing(ease_in_out),
            move |el, d| {
                let size = lerp(28. * from.2, 28. * to.2, d);
                el.left(px(lerp(from.0, to.0, d)))
                    .top(px(lerp(from.1, to.1, d)))
                    .w(px(size))
                    .h(px(size))
            },
        )
    });

    shell_styles::demo_decor()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children(crabs)
        .children(marks)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    (b - a).mul_add(t, a)
}

fn float_bob(phase: f32) -> f32 {
    -7.0 * (1.0 - 2.0f32.mul_add(phase, -1.0).abs())
}

/// `main.css`: `drop-shadow(0 2px 6px rgb(229 57 53 / 40%))` (glyph stays default 🦀).
/// GPUI has no glyph drop-shadow; a tight shadow-only layer under the emoji approximates the glow.
fn crab_glyph() -> gpui::Div {
    let glow = hsla(0.01, 0.76, 0.55, 0.4);
    shell_styles::demo_decor_crab()
        .relative()
        .child(
            div()
                .absolute()
                .left(px(5.))
                .top(px(16.))
                .w(px(22.))
                .h(px(6.))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(2.), glow).blur_radius(px(6.)),
                    BoxShadow::new(px(0.), px(4.), hsla(0.01, 0.76, 0.55, 0.22))
                        .blur_radius(px(12.)),
                ]),
        )
        .child("🦀")
}

const fn decor_hash(seed: u32, index: u32, kind: u32) -> u32 {
    seed.wrapping_mul(0x9E37_79B9)
        .wrapping_add(index.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(kind.wrapping_mul(0xC2B2_AE35))
}

const fn mark_shuffle_hash(tick: u32, index: u32) -> u32 {
    tick.wrapping_mul(0x9E37_79B9)
        .wrapping_add(index.wrapping_mul(0x517C_C911))
        .wrapping_add(0xC2B2_AE35)
}

fn decor_pose(h: u32, kind: u32, mark_load: bool) -> Pose {
    // Approximate the leptos % layout on a ~1280x860 window.
    let u = |n: u32| f32::from(u8::try_from(n).unwrap_or(0));
    let (left_pct, top_pct) = if kind == 0 {
        (u(h % 86) + 4.0, u((h >> 8) % 80) + 6.0)
    } else if mark_load {
        (u((h >> 3) % 86) + 4.0, u((h >> 11) % 80) + 6.0)
    } else {
        (u((h >> 2) % 86) + 4.0, u((h >> 10) % 80) + 6.0)
    };
    let scale = if kind == 0 {
        0.85 + u((h >> 24) % 30) / 100.0
    } else {
        0.65 + u((h >> 24) % 35) / 100.0
    };
    (left_pct * 12.8, top_pct * 8.6, scale)
}
