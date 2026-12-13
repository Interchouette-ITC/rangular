//! Tokens for root background/text and the code showcase rail (`showcase.css`).
//! Panel/hero chrome comes from generated `shell_styles` + `main.css`.

use gpui::{Hsla, Rgba, hsla};

pub const BG: u32 = 0x0013_1722;
pub const TEXT: u32 = 0x00d1_d4dc;
pub const TEXT_MUTED: u32 = 0x0078_7b86;
pub const TEXT_WHITE: u32 = 0x00ff_ffff;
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

/// Parse `#rrggbb` / `rrggbb` into GPUI `Hsla` (kit `ColorPicker` + accent sync).
#[must_use]
pub fn hex_to_hsla(hex: &str) -> Hsla {
    let rgb = rangular::aot::hex_to_gpui_rgb(hex);
    Rgba {
        r: byte_channel(rgb >> 16),
        g: byte_channel(rgb >> 8),
        b: byte_channel(rgb),
        a: 1.,
    }
    .into()
}

fn byte_channel(bits: u32) -> f32 {
    f32::from(u8::try_from(bits & 0xff).unwrap_or(0)) / 255.
}

/// Format GPUI color as `#rrggbb` for host accent state.
#[must_use]
pub fn hsla_to_hex(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    format!(
        "#{:02x}{:02x}{:02x}",
        unit_to_u8(rgba.r),
        unit_to_u8(rgba.g),
        unit_to_u8(rgba.b)
    )
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn unit_to_u8(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}
