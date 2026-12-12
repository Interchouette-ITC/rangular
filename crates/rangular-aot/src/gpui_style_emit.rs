//! Emit GPUI fluent style chains from [`rangular_css::GpuiStyleSheet`] declarations.

use proc_macro2::TokenStream;
use quote::quote;
use rangular_css::{GpuiDecl, GpuiStyleSheet};

use crate::error::AotIssue;

/// Build a fluent style token chain for `tag` using `sheet` (and optional host/class context).
///
/// Unmapped declarations append `RANG324` issues.
pub fn style_chain_for_reporting(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    issues: &mut Vec<AotIssue>,
) -> TokenStream {
    let Some(sheet) = sheet else {
        return TokenStream::new();
    };
    let decls = sheet.decls_for(tag, classes, as_host);
    let mut out = TokenStream::new();
    for decl in decls {
        if let Some(tokens) = decl_tokens(decl) {
            out.extend(tokens);
        } else {
            issues.push(AotIssue::error(
                "RANG324",
                format!(
                    "GPUI style: no mapping for `{}: {}`",
                    decl.property, decl.value
                ),
            ));
        }
    }
    out
}

fn decl_tokens(decl: &GpuiDecl) -> Option<TokenStream> {
    let prop = decl.property.as_str();
    let value = decl.value.as_str();
    match prop {
        "display" => match value {
            "flex" | "block" | "grid" => Some(quote! { .flex() }),
            "none" => Some(quote! { .hidden() }),
            _ => None,
        },
        "flex-direction" => match value {
            "column" => Some(quote! { .flex_col() }),
            "column-reverse" => Some(quote! { .flex_col_reverse() }),
            "row" => Some(quote! { .flex_row() }),
            "row-reverse" => Some(quote! { .flex_row_reverse() }),
            _ => None,
        },
        "align-items" => match value {
            "center" => Some(quote! { .items_center() }),
            "flex-start" | "start" => Some(quote! { .items_start() }),
            "flex-end" | "end" => Some(quote! { .items_end() }),
            "stretch" => Some(quote! { .items_stretch() }),
            _ => None,
        },
        "justify-content" => match value {
            "center" => Some(quote! { .justify_center() }),
            "flex-start" | "start" => Some(quote! { .justify_start() }),
            "flex-end" | "end" => Some(quote! { .justify_end() }),
            "space-between" => Some(quote! { .justify_between() }),
            _ => None,
        },
        "gap" => length_method("gap", value),
        "width" => length_method("w", value),
        "height" => length_method("h", value),
        "min-width" => length_method("min_w", value),
        "min-height" => length_method("min_h", value),
        "max-width" => length_method("max_w", value),
        "max-height" => length_method("max_h", value),
        "padding" => length_method("p", value),
        "padding-top" => length_method("pt", value),
        "padding-right" => length_method("pr", value),
        "padding-bottom" => length_method("pb", value),
        "padding-left" => length_method("pl", value),
        "margin" => length_method("m", value),
        "margin-top" => length_method("mt", value),
        "margin-right" => length_method("mr", value),
        "margin-bottom" => length_method("mb", value),
        "margin-left" => length_method("ml", value),
        "background" | "background-color" => color_method("bg", value),
        "color" => color_method("text_color", value),
        "opacity" => {
            let n: f32 = value.parse().ok()?;
            Some(quote! { .opacity(#n) })
        }
        "border-radius" => {
            length_method("rounded", value).or_else(|| Some(quote! { .rounded_md() }))
        }
        "border-width" => border_width_tokens(value),
        "border" => border_shorthand_tokens(value),
        "border-color" => color_method("border_color", value),
        "font-size" => Some(parse_px(value).map_or_else(
            || quote! { .text_base() },
            |px| quote! { .text_size(gpui::px(#px)) },
        )),
        "font-weight" => {
            let weight = match value {
                "bold" | "700" => quote! { gpui::FontWeight::BOLD },
                "600" => quote! { gpui::FontWeight::SEMIBOLD },
                "500" => quote! { gpui::FontWeight::MEDIUM },
                _ => quote! { gpui::FontWeight::NORMAL },
            };
            Some(quote! { .font_weight(#weight) })
        }
        "text-align" => match value {
            "center" => Some(quote! { .text_center() }),
            "left" | "start" => Some(quote! { .text_left() }),
            "right" | "end" => Some(quote! { .text_right() }),
            _ => None,
        },
        "cursor" => match value {
            "pointer" => Some(quote! { .cursor_pointer() }),
            "default" => Some(quote! { .cursor_default() }),
            _ => None,
        },
        _ => None,
    }
}

fn border_width_tokens(value: &str) -> Option<TokenStream> {
    let px = parse_px(value)?;
    if px == 0.0 {
        return Some(quote! { .border_0() });
    }
    if (px - 1.0).abs() < f32::EPSILON {
        return Some(quote! { .border_1() });
    }
    if (px - 2.0).abs() < f32::EPSILON {
        return Some(quote! { .border_2() });
    }
    if (px - 4.0).abs() < f32::EPSILON {
        return Some(quote! { .border_4() });
    }
    Some(quote! { .border(gpui::px(#px)) })
}

fn border_shorthand_tokens(value: &str) -> Option<TokenStream> {
    let value = value.trim();
    if value == "none" {
        return Some(quote! { .border_0() });
    }
    // Bare width only. Multi-token shorthands (`2px solid #f00`) drop style/color
    // if mapped partially; return `None` so `RANG324` reports them.
    if value.split_whitespace().nth(1).is_some() {
        return None;
    }
    border_width_tokens(value)
}

fn length_method(method: &str, value: &str) -> Option<TokenStream> {
    let ident = syn::Ident::new(method, proc_macro2::Span::call_site());
    if let Some(px) = parse_px(value) {
        return Some(quote! { .#ident(gpui::px(#px)) });
    }
    if value == "100%" || value == "100vw" || value == "100vh" {
        return Some(quote! { .#ident(gpui::relative(1.0)) });
    }
    None
}

fn color_method(method: &str, value: &str) -> Option<TokenStream> {
    let ident = syn::Ident::new(method, proc_macro2::Span::call_site());
    let rgb = parse_hex_color(value)?;
    // Clippy `unreadable_literal`: 0xHHH_HHHH style (8 hex digits + underscore).
    let hex: TokenStream = format!("0x{:04x}_{:04x}", (rgb >> 16) & 0xffff, rgb & 0xffff)
        .parse()
        .ok()?;
    Some(quote! { .#ident(gpui::rgb(#hex)) })
}

fn parse_px(value: &str) -> Option<f32> {
    let value = value.trim();
    if let Some(num) = value.strip_suffix("px") {
        return num.trim().parse().ok();
    }
    if value.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return value.parse().ok();
    }
    None
}

fn parse_hex_color(value: &str) -> Option<u32> {
    let value = value.trim();
    let hex = value.strip_prefix('#')?;
    match hex.len() {
        3 => {
            let mut out = 0u32;
            for c in hex.chars() {
                let n = c.to_digit(16)?;
                out = (out << 8) | (n * 17);
            }
            Some(out)
        }
        6 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rangular_css::{GpuiDecl, compile_scss_to_gpui};

    #[test]
    fn emits_padding_and_color_from_sheet() {
        let sheet = compile_scss_to_gpui(":host { padding: 12px; color: #ffffff; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let mut issues = Vec::new();
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], true, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        let src = tokens.to_string();
        assert!(src.contains("px"), "{src}");
        assert!(src.contains("rgb"), "{src}");
        assert!(
            src.contains("0x00ff_ffff") || src.contains("0xffff"),
            "{src}"
        );
    }

    #[test]
    fn empty_sheet_emits_nothing() {
        let mut issues = Vec::new();
        assert!(style_chain_for_reporting(None, "div", &[], true, &mut issues).is_empty());
        assert_eq!(issues, []);
    }

    #[test]
    fn maps_layout_paint_and_text_decls() {
        let decls = [
            ("display", "flex"),
            ("display", "none"),
            ("display", "grid"),
            ("display", "contents"),
            ("flex-direction", "column"),
            ("flex-direction", "column-reverse"),
            ("flex-direction", "row"),
            ("flex-direction", "row-reverse"),
            ("flex-direction", "weird"),
            ("border-width", "0"),
            ("border-width", "0px"),
            ("border-width", "2px"),
            ("border-width", "4px"),
            ("border-width", "3px"),
            ("border", "none"),
            ("border", "2px solid #000"),
            ("border", "1px"),
            ("align-items", "center"),
            ("align-items", "flex-start"),
            ("align-items", "flex-end"),
            ("align-items", "stretch"),
            ("align-items", "baseline"),
            ("justify-content", "space-between"),
            ("justify-content", "center"),
            ("justify-content", "flex-start"),
            ("justify-content", "flex-end"),
            ("justify-content", "space-around"),
            ("gap", "8px"),
            ("width", "100%"),
            ("height", "40px"),
            ("min-width", "10px"),
            ("min-height", "10"),
            ("max-width", "100%"),
            ("max-height", "100vh"),
            ("padding-top", "1px"),
            ("padding-right", "2px"),
            ("padding-bottom", "3px"),
            ("padding-left", "4px"),
            ("margin", "5px"),
            ("margin-top", "1px"),
            ("margin-right", "2px"),
            ("margin-bottom", "3px"),
            ("margin-left", "4px"),
            ("opacity", "0.5"),
            ("border-radius", "4px"),
            ("border-width", "1px"),
            ("border-color", "#112233"),
            ("font-size", "14px"),
            ("font-size", "medium"),
            ("font-weight", "700"),
            ("font-weight", "600"),
            ("font-weight", "500"),
            ("font-weight", "400"),
            ("text-align", "center"),
            ("text-align", "left"),
            ("text-align", "right"),
            ("text-align", "justify"),
            ("cursor", "pointer"),
            ("cursor", "default"),
            ("cursor", "wait"),
            ("background-color", "#abc"),
            ("width", "auto"),
            ("color", "#notahex"),
        ];
        for (property, value) in decls {
            let _ = decl_tokens(&GpuiDecl {
                property: property.into(),
                value: value.into(),
            });
        }
        assert!(
            decl_tokens(&GpuiDecl {
                property: "nope".into(),
                value: "1".into(),
            })
            .is_none()
        );
        assert_eq!(parse_px("12px"), Some(12.0));
        assert_eq!(parse_px("3.5"), Some(3.5));
        assert!(parse_px("em").is_none());
        assert_eq!(parse_hex_color("#abc"), Some(0x00aa_bbcc));
        assert_eq!(parse_hex_color("#112233"), Some(0x0011_2233));
        assert!(parse_hex_color("#12").is_none());
    }

    #[test]
    fn class_target_applies_on_matching_element() {
        let sheet = compile_scss_to_gpui(".primary { font-weight: 700; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let mut issues = Vec::new();
        let hit =
            style_chain_for_reporting(Some(&sheet), "button", &["primary"], false, &mut issues)
                .to_string();
        assert!(issues.is_empty(), "{issues:?}");
        assert!(hit.contains("FontWeight"), "{hit}");
        let miss = style_chain_for_reporting(Some(&sheet), "button", &[], false, &mut issues);
        assert!(miss.is_empty(), "{miss}");
    }

    #[test]
    fn reports_decls_without_gpui_mapping() {
        let sheet = compile_scss_to_gpui("div { line-height: 1.5; display: contents; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let mut issues = Vec::new();
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], false, &mut issues);
        assert!(tokens.is_empty(), "{tokens}");
        assert!(issues.iter().any(|i| i.code == "RANG324"), "{issues:?}");
        assert!(
            decl_tokens(&GpuiDecl {
                property: "display".into(),
                value: "contents".into(),
            })
            .is_none()
        );
    }

    #[test]
    fn multi_token_border_shorthand_is_unsupported() {
        assert!(
            decl_tokens(&GpuiDecl {
                property: "border".into(),
                value: "2px solid #ff0000".into(),
            })
            .is_none()
        );
        assert!(
            decl_tokens(&GpuiDecl {
                property: "border".into(),
                value: "1px".into(),
            })
            .is_some()
        );
        let sheet = compile_scss_to_gpui("div { border: 2px solid #ff0000; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let mut issues = Vec::new();
        let _ = style_chain_for_reporting(Some(&sheet), "div", &[], false, &mut issues);
        assert!(issues.iter().any(|i| i.code == "RANG324"), "{issues:?}");
    }
}
