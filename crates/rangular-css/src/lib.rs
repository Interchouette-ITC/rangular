//! Component SCSS: compile, `:host` rewrite, and emulated encapsulation.

#![forbid(unsafe_code)]

mod encapsulate;
mod error;
mod globals;
mod gpui_style;

pub use encapsulate::{ScopeAttrs, compile_scss, encapsulate, encapsulate_css};
pub use error::{CssIssue, CssResult};
pub use globals::is_global_selector;
pub use gpui_style::{
    GpuiDecl, GpuiPseudo, GpuiRule, GpuiStyleSheet, GpuiTarget, compile_scss_to_gpui,
    compile_scss_to_gpui_best_effort, is_supported_property, parse_flat_css_to_gpui,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
