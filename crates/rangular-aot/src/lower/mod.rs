//! Template lowering backends: Leptos (default) and GPUI.

mod gpui;
mod leptos;

pub use gpui::{emit_gpui, emit_gpui_tokens, emit_gpui_tokens_with_styles, emit_gpui_with_styles};
pub use leptos::{emit_rust, emit_rust_tokens};

pub use leptos::{HeadComponentPaths, emit_rust_tokens_with_head_mode};

/// Compile-time UI backend selected by the AOT emitter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Backend {
    /// Emit Leptos `view!` / `IntoView` factories (default).
    #[default]
    Leptos,
    /// Emit GPUI element builders for native GPU hosts.
    Gpui,
}

/// Lowers `template` for `backend`. Head mode and head adapters apply only to Leptos.
#[must_use]
pub fn emit_for_backend(
    template: &rangular_parser::Template,
    fn_name: &str,
    backend: Backend,
    head_mode: bool,
    head_adapter: Option<HeadComponentPaths>,
) -> crate::error::EmitTokens {
    match backend {
        Backend::Leptos => {
            emit_rust_tokens_with_head_mode(template, fn_name, head_mode, head_adapter)
        }
        Backend::Gpui => {
            if head_mode {
                return crate::error::EmitTokens {
                    tokens: proc_macro2::TokenStream::new(),
                    issues: vec![crate::error::AotIssue::error(
                        "RANG410",
                        "GPUI backend does not emit document-head templates; use the Leptos backend for <head>",
                    )],
                };
            }
            emit_gpui_tokens(template, fn_name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rangular_parser::parse;

    #[test]
    fn gpui_backend_rejects_head_mode() {
        let parsed = parse("<div></div>", "x.html");
        let out = emit_for_backend(&parsed.template, "x_view", Backend::Gpui, true, None);
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG410"));
    }

    #[test]
    fn leptos_backend_still_emits_into_view() {
        let parsed = parse("<p>hi</p>", "x.html");
        let out = emit_for_backend(&parsed.template, "x_view", Backend::Leptos, false, None);
        assert!(out.ok(), "{:?}", out.issues);
        let src = crate::print::tokens_to_rust_source(&out.tokens);
        assert!(src.contains("IntoView"));
    }

    #[test]
    fn gpui_backend_emits_without_head_mode() {
        let parsed = parse("<p>hi</p>", "x.html");
        let out = emit_for_backend(&parsed.template, "x_view", Backend::Gpui, false, None);
        assert!(out.ok(), "{:?}", out.issues);
        let src = crate::print::tokens_to_rust_source(&out.tokens);
        assert!(src.contains("gpui::div"));
        assert!(!src.contains("IntoView"));
    }
}
