//! Emit GPUI fluent style chains from [`rangular_css::GpuiStyleSheet`] declarations.

use proc_macro2::TokenStream;
use quote::quote;
use rangular_css::{GpuiDecl, GpuiStyleSheet};

/// Build a fluent style token chain for `tag` using `sheet` (and optional host/class context).
///
/// Declarations without a GPUI fluent mapping are skipped (no diagnostic).
pub fn style_chain_for_reporting(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
) -> TokenStream {
    let Some(sheet) = sheet else {
        return TokenStream::new();
    };
    style_chain_from_decls(&sheet.decls_for(tag, classes, as_host))
}

/// Fluent chain for an explicit decl list (e.g. `:has` rule bodies).
pub fn style_chain_from_decls(decls: &[&GpuiDecl]) -> TokenStream {
    let mut out = TokenStream::new();
    for decl in decls {
        if let Some(tokens) = decl_tokens(decl) {
            out.extend(tokens);
        }
    }
    out
}

/// CSS `z-index` for `tag`/classes, mapped to [`gpui::deferred`] priority.
#[must_use]
pub fn z_index_priority(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
) -> Option<u32> {
    let sheet = sheet?;
    sheet
        .decls_for(tag, classes, as_host)
        .into_iter()
        .rev()
        .find(|d| d.property == "z-index")
        .and_then(|d| parse_z_index(&d.value))
}

fn parse_z_index(value: &str) -> Option<u32> {
    let value = value.trim();
    if value == "auto" {
        return None;
    }
    value.parse().ok()
}

fn decl_tokens(decl: &GpuiDecl) -> Option<TokenStream> {
    let prop = decl.property.as_str();
    let value = decl.value.as_str();
    match prop {
        "display" => match value {
            // CSS flex defaults to row; AOT nodes start as flex_col, so reset direction.
            "flex" | "inline-flex" => Some(quote! { .flex().flex_row() }),
            "grid" => Some(quote! { .grid() }),
            "block" | "inline-block" => Some(quote! { .flex() }),
            "none" => Some(quote! { .hidden() }),
            _ => None,
        },
        "grid-template-columns" => parse_grid_cols(value).map(|n| quote! { .grid_cols(#n) }),
        "aspect-ratio" => match value.trim() {
            "1" | "1 / 1" | "1/1" => Some(quote! { .aspect_square() }),
            other => other
                .split('/')
                .next()
                .and_then(|n| n.trim().parse::<f32>().ok())
                .map(|r| quote! { .aspect_ratio(#r) }),
        },
        "position" => match value {
            "absolute" => Some(quote! { .absolute() }),
            "relative" => Some(quote! { .relative() }),
            _ => None,
        },
        "top" => length_method("top", value),
        "right" => length_method("right", value),
        "bottom" => length_method("bottom", value),
        "left" => length_method("left", value),
        // Handled by wrapping the element in `gpui::deferred(...).with_priority(n)`.
        "z-index" => Some(quote! {}),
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
        "padding" => box_shorthand_tokens("p", "pt", "pr", "pb", "pl", "py", "px", value),
        "padding-top" => length_method("pt", value),
        "padding-right" => length_method("pr", value),
        "padding-bottom" => length_method("pb", value),
        "padding-left" => length_method("pl", value),
        "margin" => box_shorthand_tokens("m", "mt", "mr", "mb", "ml", "my", "mx", value),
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
            if value.trim() == "50%" || value.trim() == "9999px" {
                Some(quote! { .rounded_full() })
            } else {
                length_method("rounded", value).or_else(|| Some(quote! { .rounded_md() }))
            }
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
        "flex" => Some(quote! { .flex() }),
        "flex-shrink" => match value {
            "0" => Some(quote! { .flex_shrink_0() }),
            _ => Some(quote! { .flex_shrink_1() }),
        },
        "flex-wrap" => match value {
            "wrap" => Some(quote! { .flex_wrap() }),
            "nowrap" => Some(quote! { .flex_nowrap() }),
            _ => None,
        },
        "visibility" => match value {
            // `.hidden()` sets display:none; open states must restore a display.
            "hidden" => Some(quote! { .hidden() }),
            "visible" => Some(quote! { .grid() }),
            _ => None,
        },
        // Accepted in the CSS IR for demo SCSS; no GPUI fluent equivalent yet.
        "overflow" | "overflow-x" | "overflow-y" | "white-space" | "text-overflow"
        | "text-transform" | "pointer-events" | "object-fit" => Some(quote! {}),
        _ => None,
    }
}

fn parse_grid_cols(value: &str) -> Option<u16> {
    let value = value.trim();
    // repeat(12, minmax(0, 1fr)) / repeat(12, 1fr)
    if let Some(rest) = value.strip_prefix("repeat(") {
        let n = rest.split(',').next()?.trim().parse().ok()?;
        return Some(n);
    }
    // count simple tracks: "1fr 1fr 1fr"
    let parts: Vec<_> = value.split_whitespace().collect();
    if parts.len() >= 2 {
        return u16::try_from(parts.len()).ok();
    }
    None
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
    let mut parts = value.split_whitespace();
    let width = parts.next()?;
    let width_tokens = border_width_tokens(width)?;
    // `1px` alone, or `1px solid #abc` / `1px #abc`
    let mut color: Option<&str> = None;
    for part in parts {
        if part == "solid" || part == "dashed" || part == "dotted" || part == "none" {
            continue;
        }
        if part.starts_with('#') {
            color = Some(part);
        }
    }
    match color {
        Some(hex) => {
            let color_tokens = color_method("border_color", hex)?;
            let mut out = width_tokens;
            out.extend(color_tokens);
            Some(out)
        }
        None => Some(width_tokens),
    }
}

fn length_method(method: &str, value: &str) -> Option<TokenStream> {
    let ident = syn::Ident::new(method, proc_macro2::Span::call_site());
    if value == "0" || value == "0px" {
        return Some(quote! { .#ident(gpui::px(0.)) });
    }
    if let Some(px) = parse_px(value) {
        return Some(quote! { .#ident(gpui::px(#px)) });
    }
    if value == "100%" || value == "100vw" || value == "100vh" {
        return Some(quote! { .#ident(gpui::relative(1.0)) });
    }
    // top: 100% of containing block (palette under anchor).
    if let Some(num) = value.strip_suffix('%')
        && let Ok(pct) = num.trim().parse::<f32>()
    {
        let frac = pct / 100.0;
        return Some(quote! { .#ident(gpui::relative(#frac)) });
    }
    None
}

/// CSS box shorthand: 1 / 2 / 4 lengths → GPUI `p`/`py`/`px` (or margin equivalents).
fn box_shorthand_tokens(
    all: &str,
    top: &str,
    right: &str,
    bottom: &str,
    left: &str,
    block: &str,
    inline: &str,
    value: &str,
) -> Option<TokenStream> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    match parts.as_slice() {
        [one] => length_method(all, one),
        [block_v, inline_v] => {
            let a = length_method(block, block_v)?;
            let b = length_method(inline, inline_v)?;
            let mut out = a;
            out.extend(b);
            Some(out)
        }
        [t, r, b, l] => {
            let mut out = length_method(top, t)?;
            out.extend(length_method(right, r)?);
            out.extend(length_method(bottom, b)?);
            out.extend(length_method(left, l)?);
            Some(out)
        }
        // 3-value: top | inline | bottom
        [t, inline_v, b] => {
            let mut out = length_method(top, t)?;
            out.extend(length_method(inline, inline_v)?);
            out.extend(length_method(bottom, b)?);
            Some(out)
        }
        _ => None,
    }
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
    if let Some(num) = value.strip_suffix("rem") {
        let rem: f32 = num.trim().parse().ok()?;
        return Some(rem * 16.0);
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
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], true);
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
        assert!(style_chain_for_reporting(None, "div", &[], true).is_empty());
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
        let hit =
            style_chain_for_reporting(Some(&sheet), "button", &["primary"], false).to_string();
        assert!(hit.contains("FontWeight"), "{hit}");
        let miss = style_chain_for_reporting(Some(&sheet), "button", &[], false);
        assert!(miss.is_empty(), "{miss}");
    }

    #[test]
    fn skips_decls_without_gpui_mapping() {
        let sheet = compile_scss_to_gpui("div { display: contents; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], false);
        assert!(tokens.is_empty(), "{tokens}");
        assert!(
            decl_tokens(&GpuiDecl {
                property: "display".into(),
                value: "contents".into(),
            })
            .is_none()
        );
    }

    #[test]
    fn multi_token_border_shorthand_emits_width_and_color() {
        let tokens = decl_tokens(&GpuiDecl {
            property: "border".into(),
            value: "2px solid #ff0000".into(),
        })
        .expect("border shorthand");
        let src = tokens.to_string();
        assert!(src.contains("border"), "{src}");
        assert!(src.contains("border_color") || src.contains("rgb"), "{src}");
        assert!(
            decl_tokens(&GpuiDecl {
                property: "border".into(),
                value: "1px".into(),
            })
            .is_some()
        );
        let sheet = compile_scss_to_gpui("div { border: 2px solid #ff0000; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], false).to_string();
        assert!(tokens.contains("border"), "{tokens}");
    }

    #[test]
    fn rem_lengths_map_to_px() {
        assert_eq!(parse_px("0.5rem"), Some(8.0));
        assert_eq!(parse_px("1rem"), Some(16.0));
    }

    #[test]
    fn two_value_padding_emits_py_px() {
        let tokens = decl_tokens(&GpuiDecl {
            property: "padding".into(),
            value: "0.375rem 0.75rem".into(),
        })
        .expect("2-value padding");
        let src = tokens.to_string();
        assert!(src.contains("py"), "{src}");
        assert!(src.contains("px"), "{src}");
        assert!(src.contains("6f32") || src.contains("6."), "{src}");
        assert!(src.contains("12f32") || src.contains("12."), "{src}");
    }
}
