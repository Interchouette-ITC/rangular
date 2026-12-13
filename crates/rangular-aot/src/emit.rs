use rangular_parser::{Diagnostic, builtin_tag_io, classify_bindings, parse, parse_head_template};

use crate::error::{AotIssue, EmitResult, EmitTokens};
use crate::lower::{HeadComponentPaths, emit_for_backend};

pub use crate::lower::Backend;

/// Leptos component paths used to opt a generated head view into a document
/// integration's title, metadata, and link lifecycle.
///
/// The components receive `text` for titles, `head_key` for keyed entries, and
/// standard head attributes as props. The compiler does not depend on any
/// particular component library; callers provide paths from their integration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeadComponentAdapter {
    title: String,
    meta: String,
    link: String,
}

impl HeadComponentAdapter {
    /// Creates an adapter from three Rust component paths.
    #[must_use]
    pub fn new(title: impl Into<String>, meta: impl Into<String>, link: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            meta: meta.into(),
            link: link.into(),
        }
    }

    fn paths(&self) -> Result<HeadComponentPaths, AotIssue> {
        Ok(HeadComponentPaths {
            title: parse_component_path("title", &self.title)?,
            meta: parse_component_path("meta", &self.meta)?,
            link: parse_component_path("link", &self.link)?,
        })
    }
}

/// Compiles a template into a Leptos view function named `fn_name`.
#[must_use]
pub fn compile(source: &str, fn_name: &str) -> EmitResult {
    compile_named(source, "<template>", fn_name)
}

/// Compiles a template from `file` into a Leptos view function named `fn_name`.
#[must_use]
pub fn compile_named(source: &str, file: &str, fn_name: &str) -> EmitResult {
    compile_named_with_backend(source, file, fn_name, Backend::Leptos)
}

/// Compiles a template for the selected UI backend (`Leptos` or `Gpui`).
///
/// Prefer [`compile_named`] when targeting Leptos. Head templates must use
/// [`Backend::Leptos`]; GPUI returns `RANG410` for head mode.
#[must_use]
pub fn compile_named_with_backend(
    source: &str,
    file: &str,
    fn_name: &str,
    backend: Backend,
) -> EmitResult {
    compile_named_with_options(source, file, fn_name, false, None, backend, None)
}

/// Compiles a template for GPUI with an optional SCSS-derived style sheet.
#[must_use]
pub fn compile_named_gpui_with_styles(
    source: &str,
    file: &str,
    fn_name: &str,
    styles: Option<&rangular_css::GpuiStyleSheet>,
) -> EmitResult {
    compile_named_with_options(source, file, fn_name, false, None, Backend::Gpui, styles)
}

/// Compiles a Rangular document-head template with head-specific validation.
#[must_use]
pub fn compile_head(source: &str, fn_name: &str) -> EmitResult {
    compile_head_named(source, "<head-template>", fn_name)
}

/// Compiles a named Rangular document-head template with head-specific validation.
#[must_use]
pub fn compile_head_named(source: &str, file: &str, fn_name: &str) -> EmitResult {
    compile_named_with_mode(source, file, fn_name, true)
}

/// Compiles a named head template to caller-supplied Leptos lifecycle components.
///
/// In this mode, `head-key="..."` is consumed as a stable registry key on
/// `<title>`, `<meta>`, and `<link>` elements. Without an adapter,
/// [`compile_head_named`] continues to emit native Leptos HTML elements.
#[must_use]
pub fn compile_head_named_with_adapter(
    source: &str,
    file: &str,
    fn_name: &str,
    adapter: &HeadComponentAdapter,
) -> EmitResult {
    let adapter = match adapter.paths() {
        Ok(adapter) => adapter,
        Err(issue) => {
            return EmitResult {
                code: String::new(),
                issues: vec![issue],
            };
        }
    };
    compile_named_with_options(
        source,
        file,
        fn_name,
        true,
        Some(adapter),
        Backend::Leptos,
        None,
    )
}

/// Compiles a head template to caller-supplied Leptos lifecycle components.
#[must_use]
pub fn compile_head_with_adapter(
    source: &str,
    fn_name: &str,
    adapter: &HeadComponentAdapter,
) -> EmitResult {
    compile_head_named_with_adapter(source, "<head-template>", fn_name, adapter)
}

/// Compiles a head template to caller-supplied Leptos lifecycle components as Rust tokens.
#[must_use]
pub fn compile_head_tokens_with_adapter(
    source: &str,
    fn_name: &str,
    adapter: &HeadComponentAdapter,
) -> EmitTokens {
    compile_head_tokens_named_with_adapter(source, "<head-template>", fn_name, adapter)
}

/// Compiles a named head template to caller-supplied Leptos lifecycle components as Rust tokens.
#[must_use]
pub fn compile_head_tokens_named_with_adapter(
    source: &str,
    file: &str,
    fn_name: &str,
    adapter: &HeadComponentAdapter,
) -> EmitTokens {
    let adapter = match adapter.paths() {
        Ok(adapter) => adapter,
        Err(issue) => {
            return EmitTokens {
                tokens: proc_macro2::TokenStream::new(),
                issues: vec![issue],
            };
        }
    };
    compile_tokens_named_with_options(source, file, fn_name, true, Some(adapter), Backend::Leptos)
}

fn compile_named_with_mode(source: &str, file: &str, fn_name: &str, head_mode: bool) -> EmitResult {
    compile_named_with_options(
        source,
        file,
        fn_name,
        head_mode,
        None,
        Backend::Leptos,
        None,
    )
}

fn compile_named_with_options(
    source: &str,
    file: &str,
    fn_name: &str,
    head_mode: bool,
    head_adapter: Option<HeadComponentPaths>,
    backend: Backend,
    styles: Option<&rangular_css::GpuiStyleSheet>,
) -> EmitResult {
    let mut parsed = if head_mode {
        parse_head_template(source, file)
    } else {
        parse(source, file)
    };
    let mut issues: Vec<AotIssue> = parsed
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(diag_issue)
        .collect();
    if !issues.is_empty() {
        return EmitResult {
            code: String::new(),
            issues,
        };
    }
    classify_bindings(&mut parsed.template, &builtin_tag_io());
    let mut out = match (backend, styles) {
        (Backend::Gpui, styles) => {
            crate::lower::emit_gpui_tokens_with_styles(&parsed.template, fn_name, styles)
        }
        (Backend::Leptos, _) => {
            emit_for_backend(&parsed.template, fn_name, backend, head_mode, head_adapter)
        }
    };
    let code = crate::print::tokens_to_rust_source(&out.tokens);
    issues.append(&mut out.issues);
    EmitResult { code, issues }
}

/// Compiles a template into Leptos view tokens named `fn_name`.
#[must_use]
pub fn compile_tokens(source: &str, fn_name: &str) -> EmitTokens {
    compile_tokens_named(source, "<template>", fn_name)
}

/// Compiles a template from `file` into Leptos view tokens named `fn_name`.
#[must_use]
pub fn compile_tokens_named(source: &str, file: &str, fn_name: &str) -> EmitTokens {
    compile_tokens_named_with_mode(source, file, fn_name, false)
}

/// Compiles a template to tokens for the selected UI backend.
#[must_use]
pub fn compile_tokens_named_with_backend(
    source: &str,
    file: &str,
    fn_name: &str,
    backend: Backend,
) -> EmitTokens {
    compile_tokens_named_with_options(source, file, fn_name, false, None, backend)
}

#[must_use]
pub fn compile_head_tokens(source: &str, fn_name: &str) -> EmitTokens {
    compile_head_tokens_named(source, "<head-template>", fn_name)
}

/// Compiles a named document-head template directly to Rust tokens.
#[must_use]
pub fn compile_head_tokens_named(source: &str, file: &str, fn_name: &str) -> EmitTokens {
    compile_tokens_named_with_mode(source, file, fn_name, true)
}

fn compile_tokens_named_with_mode(
    source: &str,
    file: &str,
    fn_name: &str,
    head_mode: bool,
) -> EmitTokens {
    compile_tokens_named_with_options(source, file, fn_name, head_mode, None, Backend::Leptos)
}

fn compile_tokens_named_with_options(
    source: &str,
    file: &str,
    fn_name: &str,
    head_mode: bool,
    head_adapter: Option<HeadComponentPaths>,
    backend: Backend,
) -> EmitTokens {
    let mut parsed = if head_mode {
        parse_head_template(source, file)
    } else {
        parse(source, file)
    };
    let issues: Vec<AotIssue> = parsed
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(diag_issue)
        .collect();
    if !issues.is_empty() {
        return EmitTokens {
            tokens: proc_macro2::TokenStream::new(),
            issues,
        };
    }
    classify_bindings(&mut parsed.template, &builtin_tag_io());
    emit_for_backend(&parsed.template, fn_name, backend, head_mode, head_adapter)
}

fn parse_component_path(kind: &str, path: &str) -> Result<proc_macro2::TokenStream, AotIssue> {
    if path.trim().is_empty() {
        return Err(AotIssue::error(
            "RANG404",
            format!("the {kind} head component path cannot be empty"),
        ));
    }

    let path = syn::parse_str::<syn::Path>(path).map_err(|error| {
        AotIssue::error(
            "RANG404",
            format!("invalid {kind} head component path `{path}`: {error}"),
        )
    })?;
    Ok(quote::quote! { #path })
}

fn diag_issue(d: &Diagnostic) -> AotIssue {
    AotIssue::error(d.code, d.message.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rangular_css::compile_scss_to_gpui;

    #[test]
    fn compile_named_gpui_with_styles_applies_sheet() {
        let sheet = compile_scss_to_gpui(":host { padding: 8px; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = compile_named_gpui_with_styles(
            "<div>Hi</div>",
            "styled.html",
            "styled_view",
            Some(&sheet),
        );
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("gpui::div"), "{}", out.code);
        assert!(out.code.contains("px"), "{}", out.code);
    }

    #[test]
    fn compile_tokens_named_with_backend_gpui() {
        let tokens =
            compile_tokens_named_with_backend("<span>x</span>", "t.html", "t_view", Backend::Gpui);
        assert!(tokens.ok(), "{:?}", tokens.issues);
        let src = crate::print::tokens_to_rust_source(&tokens.tokens);
        assert!(
            src.contains("IntoElement") || src.contains("gpui::div"),
            "{src}"
        );
    }
}
