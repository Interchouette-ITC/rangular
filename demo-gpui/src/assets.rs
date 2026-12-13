//! Shared demo asset paths.

pub const LOGO_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/assets/logo-256.png");

/// Matches `--showcase-rail: 2.75rem`.
pub const RAIL_STRIP_W: f32 = 44.;

/// Matches `min(30rem, 36vw)` at a typical desktop width.
pub const RAIL_PANEL_W: f32 = 480.;

/// Un-maximize restore size (also used as `WindowBounds::Maximized` restore).
pub const WINDOW_RESTORE_W: f32 = 1280.;
pub const WINDOW_RESTORE_H: f32 = 860.;
