//! Public Clippy gate for generated GPUI factories.
//!
//! Pedantic Clippy on `pub mod` includes catches `must_use_candidate` and
//! `similar_names` that private test modules miss.

/// Digit-adjacent selects (`123` / `n123` / `n123_2`); positional params are `slot_N`.
pub mod colliding_numeric {
    use gpui::prelude::*;
    include!(concat!(
        env!("OUT_DIR"),
        "/rangular/slot_edge_colliding_numeric_view.rs"
    ));
}

/// Bare `[style.width]` factory (must carry `#[must_use]`).
pub mod bare_width {
    use gpui::prelude::*;
    include!(concat!(
        env!("OUT_DIR"),
        "/rangular/slot_edge_bare_width_view.rs"
    ));
}
