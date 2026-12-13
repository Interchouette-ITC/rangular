//! Shell tokens mirrored from `demo-leptos/style/main.css` + `showcase.css`.

use gpui::{hsla, Hsla};

pub const BG: u32 = 0x0013_1722;
pub const SURFACE: u32 = 0x001e_222d;
pub const SURFACE_ELEVATED: u32 = 0x002a_2e39;
pub const SURFACE_HOVER: u32 = 0x0036_3a45;
pub const BORDER: u32 = 0x0043_4651;
pub const TEXT: u32 = 0x00d1_d4dc;
pub const TEXT_MUTED: u32 = 0x0078_7b86;
pub const TEXT_WHITE: u32 = 0x00ff_ffff;
pub const ACCENT: u32 = 0x00ce_422b;
pub const ACCENT_SOFT: u32 = 0x00f0_a090;
pub const LIVE_DOT: u32 = 0x003d_d68c;

/// Showcase glass: rgba(14, 17, 26, 0.92)
pub fn showcase_glass() -> Hsla {
    hsla(220. / 360., 0.30, 0.08, 0.92)
}

/// Showcase border: rgba(255, 255, 255, 0.09)
pub const fn showcase_border() -> Hsla {
    hsla(0., 0., 1., 0.09)
}

pub fn accent_tab_bg() -> Hsla {
    hsla(8. / 360., 0.70, 0.49, 0.14)
}

pub fn accent_tab_border() -> Hsla {
    hsla(8. / 360., 0.70, 0.49, 0.45)
}

pub fn accent_badge_bg() -> Hsla {
    hsla(8. / 360., 0.70, 0.49, 0.12)
}

pub fn accent_badge_border() -> Hsla {
    hsla(8. / 360., 0.70, 0.49, 0.35)
}
