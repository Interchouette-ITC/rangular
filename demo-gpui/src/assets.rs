//! Shared demo asset paths.

pub const LOGO_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/assets/logo-256.png");

/// Matches `.demo { max-width: 42rem }` in `demo-leptos/style/main.css`.
pub const DEMO_MAX_W: f32 = 672.;

/// Matches `--showcase-rail: 2.75rem`.
pub const RAIL_STRIP_W: f32 = 44.;

/// Matches `min(30rem, 36vw)` at a typical desktop width.
pub const RAIL_PANEL_W: f32 = 480.;
