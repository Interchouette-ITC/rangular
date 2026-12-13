//! Native GPUI parity showcase for rangular AOT panels.
//!
//! Templates (HTML/SCSS) live in `demo-leptos/src/components/` and are compiled
//! here by `build.rs` (single source, no drift). Hosts live under `src/components/`.

mod app;
mod assets;
mod components;
mod decor;
mod demo_pipes;
mod demo_seed;
mod nav;
mod showcase;
mod shell_styles;
mod theme;

#[cfg(target_os = "linux")]
mod window_x11;

fn main() {
    app::root::run();
}
