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
mod theme;

fn main() {
    app::root::run();
}
