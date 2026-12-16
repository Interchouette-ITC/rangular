//! Emit GPUI fluent style chains from [`rangular_css::GpuiStyleSheet`] declarations.

use proc_macro2::TokenStream;
use quote::quote;
use rangular_css::{GpuiDecl, GpuiPseudo, GpuiStyleSheet};

/// Build a fluent style token chain for `tag` using `sheet` (and optional host/class context).
///
/// Unmapped declarations are skipped here; callers that need diagnostics use
/// [`report_unmapped_decls`] (strict sheets) before emitting.
#[must_use]
pub fn style_chain_for_reporting(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
) -> TokenStream {
    style_chain_for_element(sheet, tag, classes, as_host, None)
}

/// Like [`style_chain_for_reporting`], with optional `input type` for typed rules.
#[must_use]
pub fn style_chain_for_element(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
) -> TokenStream {
    let base = style_chain_for_element_with_tracks(sheet, tag, classes, as_host, input_type).0;
    let interactions =
        interaction_style_chain_for_element(sheet, tag, classes, as_host, input_type);
    quote! { #base #interactions }
}

/// Style chain and optional flex-emulated grid tracks for mixed templates.
#[must_use]
pub fn style_chain_for_element_with_tracks(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
) -> (TokenStream, Option<Vec<GridTrack>>) {
    let Some(sheet) = sheet else {
        return (TokenStream::new(), None);
    };
    style_chain_and_flex_tracks(&sheet.decls_for_element(tag, classes, as_host, input_type))
}

/// Interaction refinements for matching `:hover`, `:active` and `:focus` rules.
#[must_use]
pub fn interaction_style_chain_for_element(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
) -> TokenStream {
    let Some(sheet) = sheet else {
        return TokenStream::new();
    };
    let mut out = TokenStream::new();
    for (pseudo, method) in [
        (GpuiPseudo::Hover, "hover"),
        (GpuiPseudo::Active, "active"),
        (GpuiPseudo::Focus, "focus"),
    ] {
        let decls = sheet.decls_for_element_pseudo(tag, classes, as_host, input_type, pseudo);
        if decls.is_empty() {
            continue;
        }
        let style = style_chain_from_decls(&decls);
        if style.is_empty() {
            continue;
        }
        let method = syn::Ident::new(method, proc_macro2::Span::call_site());
        out.extend(quote! {
            .#method(|style| {
                style #style
            })
        });
    }
    out
}

/// Fluent chain for an explicit decl list (e.g. `:has` rule bodies).
#[must_use]
pub fn style_chain_from_decls(decls: &[&GpuiDecl]) -> TokenStream {
    style_chain_and_flex_tracks(decls).0
}

/// Style chain plus optional flex-track list when CSS grid tracks cannot map to
/// equal `grid_cols` (GPUI has no per-track `minmax` / `auto` template API).
#[must_use]
pub fn style_chain_and_flex_tracks(decls: &[&GpuiDecl]) -> (TokenStream, Option<Vec<GridTrack>>) {
    let tracks = decls
        .iter()
        .rev()
        .find(|d| d.property == "grid-template-columns")
        .and_then(|d| parse_grid_tracks(&d.value));
    let flex_tracks = tracks.filter(|t| grid_tracks_need_flex(t));
    let flex_direction = decls
        .iter()
        .find(|d| d.property == "flex-direction")
        .map(|d| d.value.as_str());
    let mut out = TokenStream::new();
    if flex_tracks.is_some() {
        // Replace display:grid + template with a row flex; children get track wraps.
        out.extend(quote! { .flex_row() });
    }
    for decl in decls {
        if flex_tracks.is_some()
            && (decl.property == "grid-template-columns"
                || (decl.property == "display" && decl.value == "grid"))
        {
            continue;
        }
        if decl.property == "display" && (decl.value == "flex" || decl.value == "inline-flex") {
            // CSS flex defaults to row; do not force row when `flex-direction: column` is set.
            if flex_direction.is_some_and(|dir| dir == "column" || dir == "column-reverse") {
                out.extend(quote! { .flex() });
            } else {
                out.extend(quote! { .flex().flex_row() });
            }
            continue;
        }
        if let Some(tokens) = decl_tokens(decl) {
            out.extend(tokens);
        }
    }
    (out, flex_tracks)
}

/// One CSS grid track, for flex-row emulation under GPUI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridTrack {
    /// `auto` / `max-content`-like: size to child, no shrink.
    Auto,
    /// `1fr` / `minmax(0, 1fr)`: take remaining space.
    Flex,
    /// `minmax(min, max)` lengths (px).
    Fixed { min_px: f32, max_px: f32 },
}

/// Wrap a child so it participates as one flex-emulated grid track.
#[must_use]
pub fn wrap_child_for_track(track: &GridTrack, child: &TokenStream) -> TokenStream {
    match track {
        GridTrack::Auto => quote! {
            gpui::div().flex_shrink_0().child(#child)
        },
        GridTrack::Flex => quote! {
            gpui::div()
                .flex_1()
                .min_w(gpui::px(0.))
                .overflow_hidden()
                .child(#child)
        },
        GridTrack::Fixed { min_px, max_px } => quote! {
            gpui::div()
                .w(gpui::px(#max_px))
                .min_w(gpui::px(#min_px))
                .max_w(gpui::px(#max_px))
                .flex_shrink_0()
                .child(#child)
        },
    }
}

/// CSS `z-index` for `tag`/classes, mapped to `gpui::deferred` priority.
#[must_use]
pub fn z_index_priority(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
) -> Option<u32> {
    let sheet = sheet?;
    sheet
        .decls_for_element(tag, classes, as_host, None)
        .into_iter()
        .rev()
        .find(|d| d.property == "z-index")
        .and_then(|d| parse_z_index(&d.value))
}

/// True when SCSS sets `width: 100%` (text fields should fill the grid track).
#[must_use]
pub fn width_is_full(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
) -> bool {
    let Some(sheet) = sheet else {
        return false;
    };
    sheet
        .decls_for_element(tag, classes, as_host, input_type)
        .iter()
        .any(|d| d.property == "width" && (d.value == "100%" || d.value == "100vw"))
}

/// True when SCSS sets padding (skip AOT baseline `px_2`/`py_1` so height matches DOM).
#[must_use]
pub fn style_has_padding(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
) -> bool {
    let Some(sheet) = sheet else {
        return false;
    };
    sheet
        .decls_for_element(tag, classes, as_host, input_type)
        .iter()
        .any(|d| {
            matches!(
                d.property.as_str(),
                "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left"
            )
        })
}

/// SCSS `font-size` in px when present (for line-height parity with `normal` ≈ 1.45×).
#[must_use]
pub fn style_font_size_px(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
) -> Option<f32> {
    let sheet = sheet?;
    sheet
        .decls_for_element(tag, classes, as_host, input_type)
        .iter()
        .rev()
        .find(|d| d.property == "font-size")
        .and_then(|d| parse_px(&d.value))
}

fn parse_z_index(value: &str) -> Option<u32> {
    let value = value.trim();
    if value == "auto" {
        return None;
    }
    value.parse().ok()
}

/// Push `RANG324` for declarations with no GPUI fluent mapping (strict builds).
pub fn report_unmapped_decls(decls: &[&GpuiDecl], issues: &mut Vec<crate::error::AotIssue>) {
    for decl in decls {
        if decl_tokens(decl).is_none() {
            issues.push(crate::error::AotIssue::error(
                "RANG324",
                format!(
                    "GPUI style: no mapping for `{}: {}`",
                    decl.property, decl.value
                ),
            ));
        }
    }
}

/// Like [`report_unmapped_decls`] for `:hover` / `:active` / `:focus` bodies.
///
/// Pseudo `z-index` is rejected: base `z-index` uses `gpui::deferred`, which
/// interaction refinements cannot express yet.
pub fn report_unmapped_interaction_decls(
    decls: &[&GpuiDecl],
    issues: &mut Vec<crate::error::AotIssue>,
) {
    for decl in decls {
        if decl.property == "z-index" {
            issues.push(crate::error::AotIssue::error(
                "RANG324",
                format!(
                    "GPUI style: no mapping for `{}: {}` on :hover/:active/:focus",
                    decl.property, decl.value
                ),
            ));
            continue;
        }
        // `z-index` returns `Some(empty)` from `decl_tokens` and is handled above.
        match decl_tokens(decl) {
            None => issues.push(crate::error::AotIssue::error(
                "RANG324",
                format!(
                    "GPUI style: no mapping for `{}: {}`",
                    decl.property, decl.value
                ),
            )),
            Some(_) => {}
        }
    }
}

fn decl_tokens(decl: &GpuiDecl) -> Option<TokenStream> {
    let prop = decl.property.as_str();
    let value = decl.value.as_str();
    decl_tokens_layout(prop, value)
        .or_else(|| decl_tokens_box(prop, value))
        .or_else(|| decl_tokens_paint(prop, value))
}

fn decl_tokens_layout(prop: &str, value: &str) -> Option<TokenStream> {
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
            "baseline" => Some(quote! { .items_baseline() }),
            _ => None,
        },
        "justify-content" => match value {
            "center" => Some(quote! { .justify_center() }),
            "flex-start" | "start" => Some(quote! { .justify_start() }),
            "flex-end" | "end" => Some(quote! { .justify_end() }),
            "space-between" => Some(quote! { .justify_between() }),
            _ => None,
        },
        // CSS `gap: row-gap column-gap` → GPUI `gap_y` / `gap_x`.
        "gap" => {
            let parts: Vec<&str> = value.split_whitespace().collect();
            match parts.as_slice() {
                [one] => length_method("gap", one),
                [row, col] => {
                    let mut out = TokenStream::new();
                    out.extend(length_method("gap_y", row)?);
                    out.extend(length_method("gap_x", col)?);
                    Some(out)
                }
                _ => None,
            }
        }
        "row-gap" => length_method("gap_y", value),
        "column-gap" => length_method("gap_x", value),
        "width" => length_method("w", value),
        "height" => length_method("h", value),
        "min-width" => length_method("min_w", value),
        "min-height" => length_method("min_h", value),
        "max-width" => length_method("max_w", value),
        "max-height" => length_method("max_h", value),
        "flex" => match value.trim() {
            "1" | "1 1 0%" | "1 1 0" => Some(quote! { .flex_1() }),
            "none" => Some(quote! { .flex_none() }),
            "auto" | "1 1 auto" => Some(quote! { .flex_auto() }),
            "initial" => Some(quote! { .flex_initial() }),
            _ => None,
        },
        "flex-shrink" => match value {
            "0" => Some(quote! { .flex_shrink_0() }),
            _ => Some(quote! { .flex_shrink_1() }),
        },
        "flex-wrap" => match value {
            "wrap" => Some(quote! { .flex_wrap() }),
            "nowrap" => Some(quote! { .flex_nowrap() }),
            _ => None,
        },
        _ => None,
    }
}

fn decl_tokens_box(prop: &str, value: &str) -> Option<TokenStream> {
    match prop {
        "padding" => box_shorthand_tokens(
            &BoxMethodNames {
                all: "p",
                top: "pt",
                right: "pr",
                bottom: "pb",
                left: "pl",
                block: "py",
                inline: "px",
            },
            value,
        ),
        "padding-top" => length_method("pt", value),
        "padding-right" => length_method("pr", value),
        "padding-bottom" => length_method("pb", value),
        "padding-left" => length_method("pl", value),
        "margin" => box_shorthand_tokens(
            &BoxMethodNames {
                all: "m",
                top: "mt",
                right: "mr",
                bottom: "mb",
                left: "ml",
                block: "my",
                inline: "mx",
            },
            value,
        ),
        "margin-top" => length_method("mt", value),
        "margin-right" => length_method("mr", value),
        "margin-bottom" => length_method("mb", value),
        "margin-left" => length_method("ml", value),
        _ => None,
    }
}

fn decl_tokens_paint(prop: &str, value: &str) -> Option<TokenStream> {
    match prop {
        "background" | "background-color" => color_method("bg", value),
        "color" => color_method("text_color", value),
        "opacity" => {
            let n: f32 = value.parse().ok()?;
            Some(quote! { .opacity(#n) })
        }
        "border-radius" => {
            let trimmed = value.trim();
            if trimmed == "50%" || trimmed == "9999px" {
                Some(quote! { .rounded_full() })
            } else if trimmed.ends_with('%') || trimmed.ends_with("vw") || trimmed.ends_with("vh") {
                // `rounded` takes AbsoluteLength; relative / viewport lengths are not.
                Some(quote! { .rounded_md() })
            } else {
                length_method("rounded", value).or_else(|| Some(quote! { .rounded_md() }))
            }
        }
        "border-width" => border_width_tokens(value),
        "border" => border_shorthand_tokens(value),
        "border-top" => border_edge_shorthand_tokens("border_t", value),
        "border-right" => border_edge_shorthand_tokens("border_r", value),
        "border-bottom" => border_edge_shorthand_tokens("border_b", value),
        "border-left" => border_edge_shorthand_tokens("border_l", value),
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
        "text-decoration" | "text-decoration-line" => match value.split_whitespace().next()? {
            "underline" => Some(quote! { .underline() }),
            "line-through" => Some(quote! { .line_through() }),
            _ => None,
        },
        "cursor" => match value {
            "pointer" => Some(quote! { .cursor_pointer() }),
            "default" => Some(quote! { .cursor_default() }),
            _ => None,
        },
        "visibility" => match value {
            // `.hidden()` sets display:none; open states must restore a display.
            "hidden" => Some(quote! { .hidden() }),
            "visible" => Some(quote! { .grid() }),
            _ => None,
        },
        // `z-index` is applied via `gpui::deferred` (see `z_index_priority`), not
        // a fluent chain token. IR-known props without fluent mapping (`overflow`,
        // `white-space`, `text-overflow`, …) fall through to `None` so strict
        // builds report RANG324 instead of a silent no-op.
        "z-index" => Some(quote! {}),
        _ => None,
    }
}

fn parse_grid_cols(value: &str) -> Option<u16> {
    parse_grid_tracks(value).map(|t| u16::try_from(t.len()).unwrap_or(u16::MAX))
}

fn grid_tracks_need_flex(tracks: &[GridTrack]) -> bool {
    if tracks.is_empty() {
        return false;
    }
    // Uniform equal columns stay on GPUI `grid_cols`; mixed auto/minmax/fr need flex.
    !tracks.iter().all(|t| t == &tracks[0])
}

fn parse_grid_tracks(value: &str) -> Option<Vec<GridTrack>> {
    let value = value.trim();
    // Sole `repeat(N, …)` of equal flex tracks → GPUI `grid_cols(N)`.
    if let Some(rest) = value.strip_prefix("repeat(")
        && !rest.contains("minmax(")
        && !rest[..rest.find(')')?].contains("rem")
        && !rest[..rest.find(')')?].contains("px")
    {
        let n: u16 = rest.split(',').next()?.trim().parse().ok()?;
        return Some(vec![GridTrack::Flex; n as usize]);
    }
    let mut tracks = Vec::new();
    let mut rest = value;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(after) = rest.strip_prefix("repeat(") {
            let end = find_matching_paren(after)?;
            let inner = after[..end].trim();
            let (n_raw, track_raw) = inner.split_once(',')?;
            let n: usize = n_raw.trim().parse().ok()?;
            let one = parse_grid_tracks(track_raw.trim())?;
            if one.len() != 1 {
                return None;
            }
            // Cap before allocate: avoid OOM on pathological `repeat(usize::MAX, …)`.
            let total = tracks.len().checked_add(n)?;
            if total > u16::MAX as usize {
                return None;
            }
            tracks.extend(std::iter::repeat_n(one[0], n));
            rest = after[end + 1..].trim_start();
            continue;
        }
        if let Some(after) = rest.strip_prefix("minmax(") {
            let end = find_matching_paren(after)?;
            let inner = after[..end].trim();
            let (a, b) = inner.split_once(',')?;
            tracks.push(parse_minmax_track(a.trim(), b.trim())?);
            rest = after[end + 1..].trim_start();
            continue;
        }
        if let Some(after) = rest.strip_prefix("fit-content(") {
            let end = find_matching_paren(after)?;
            tracks.push(GridTrack::Auto);
            rest = after[end + 1..].trim_start();
            continue;
        }
        let track_end = rest
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        let tok = rest[..track_end].trim();
        tracks.push(parse_simple_track(tok)?);
        rest = rest[track_end..].trim_start();
    }
    (!tracks.is_empty()).then_some(tracks)
}

fn parse_minmax_track(min: &str, max: &str) -> Option<GridTrack> {
    if max == "1fr" || max.ends_with("fr") {
        return Some(GridTrack::Flex);
    }
    if max == "auto" || max == "max-content" {
        let min_px = parse_track_px(min).unwrap_or(0.0);
        // Prefer a readable fixed column when max is content-sized.
        let max_px = parse_track_px(min).unwrap_or(min_px).max(min_px);
        return Some(GridTrack::Fixed { min_px, max_px });
    }
    let min_px = parse_track_px(min).unwrap_or(0.0);
    let max_px = parse_track_px(max)?;
    Some(GridTrack::Fixed { min_px, max_px })
}

fn parse_simple_track(tok: &str) -> Option<GridTrack> {
    match tok {
        "auto" | "min-content" | "max-content" => Some(GridTrack::Auto),
        t if t.ends_with("fr") => Some(GridTrack::Flex),
        t => {
            let px = parse_track_px(t)?;
            Some(GridTrack::Fixed {
                min_px: px,
                max_px: px,
            })
        }
    }
}

fn parse_track_px(value: &str) -> Option<f32> {
    if value == "0" {
        return Some(0.0);
    }
    parse_px(value)
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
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
        color = crate::glue_gpui::parse_style_color(part)
            .map(|_| part)
            .or(color);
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

fn border_edge_shorthand_tokens(edge_method: &str, value: &str) -> Option<TokenStream> {
    let value = value.trim();
    if value == "none" || value == "0" || value == "0px" {
        let ident = syn::Ident::new(&format!("{edge_method}_0"), proc_macro2::Span::call_site());
        return Some(quote! { .#ident() });
    }
    let parts: Vec<&str> = value.split_whitespace().collect();
    // Style before width: `none` zeros the edge; unsupported styles reject.
    let mut style: Option<&str> = None;
    let mut width: Option<&str> = None;
    let mut color: Option<&str> = None;
    for part in &parts {
        match *part {
            "none" | "solid" | "dashed" | "dotted" => style = Some(part),
            // Width before color: bare digit strings are also valid short hex colors.
            token if parse_px(token).is_some() || token == "0" => width = Some(token),
            // Same as full `border:`: GPUI has one border color; apply it.
            token if crate::glue_gpui::parse_style_color(token).is_some() => color = Some(token),
            _ => return None,
        }
    }
    if matches!(style, Some("none")) || width == Some("0") || width == Some("0px") {
        let ident = syn::Ident::new(&format!("{edge_method}_0"), proc_macro2::Span::call_site());
        return Some(quote! { .#ident() });
    }
    if matches!(style, Some("dashed" | "dotted")) {
        return None;
    }
    let width = width?;
    let px = parse_px(width)?;
    let mut width_tokens = if (px - 1.0).abs() < f32::EPSILON {
        let ident = syn::Ident::new(&format!("{edge_method}_1"), proc_macro2::Span::call_site());
        quote! { .#ident() }
    } else if (px - 2.0).abs() < f32::EPSILON {
        let ident = syn::Ident::new(&format!("{edge_method}_2"), proc_macro2::Span::call_site());
        quote! { .#ident() }
    } else if (px - 4.0).abs() < f32::EPSILON {
        let ident = syn::Ident::new(&format!("{edge_method}_4"), proc_macro2::Span::call_site());
        quote! { .#ident() }
    } else {
        let ident = syn::Ident::new(edge_method, proc_macro2::Span::call_site());
        quote! { .#ident(gpui::px(#px)) }
    };
    if let Some(color_tokens) = color.and_then(|hex| color_method("border_color", hex)) {
        width_tokens.extend(color_tokens);
    }
    Some(width_tokens)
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
    // `%` / `vw` / `vh` → parent-relative fraction (viewport approx for vw/vh).
    if let Some(num) = value
        .strip_suffix('%')
        .or_else(|| value.strip_suffix("vw"))
        .or_else(|| value.strip_suffix("vh"))
        && let Ok(pct) = num.trim().parse::<f32>()
        && pct.is_finite()
    {
        let frac = pct / 100.0;
        return Some(quote! { .#ident(gpui::relative(#frac)) });
    }
    None
}

struct BoxMethodNames<'a> {
    all: &'a str,
    top: &'a str,
    right: &'a str,
    bottom: &'a str,
    left: &'a str,
    block: &'a str,
    inline: &'a str,
}

/// CSS box shorthand: 1 / 2 / 4 lengths → GPUI `p`/`py`/`px` (or margin equivalents).
fn box_shorthand_tokens(names: &BoxMethodNames<'_>, value: &str) -> Option<TokenStream> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    match parts.as_slice() {
        [one] => length_method(names.all, one),
        [block_v, inline_v] => {
            let a = length_method(names.block, block_v)?;
            let b = length_method(names.inline, inline_v)?;
            let mut out = a;
            out.extend(b);
            Some(out)
        }
        [t, r, b, l] => {
            let mut out = length_method(names.top, t)?;
            out.extend(length_method(names.right, r)?);
            out.extend(length_method(names.bottom, b)?);
            out.extend(length_method(names.left, l)?);
            Some(out)
        }
        // 3-value: top | inline | bottom
        [t, inline_v, b] => {
            let mut out = length_method(names.top, t)?;
            out.extend(length_method(names.inline, inline_v)?);
            out.extend(length_method(names.bottom, b)?);
            Some(out)
        }
        _ => None,
    }
}

fn color_method(method: &str, value: &str) -> Option<TokenStream> {
    let ident = syn::Ident::new(method, proc_macro2::Span::call_site());
    let rgba = crate::glue_gpui::parse_style_color_rgba(value)?;
    if rgba & 0xff == 0xff {
        let rgb = rgba >> 8;
        // Clippy `unreadable_literal`: 0xHHH_HHHH style (8 hex digits + underscore).
        let hex: TokenStream = format!("0x{:04x}_{:04x}", (rgb >> 16) & 0xffff, rgb & 0xffff)
            .parse()
            .ok()?;
        return Some(quote! { .#ident(gpui::rgb(#hex)) });
    }
    let hex: TokenStream = format!("0x{:04x}_{:04x}", rgba >> 16, rgba & 0xffff)
        .parse()
        .ok()?;
    Some(quote! { .#ident(gpui::rgba(#hex)) })
}

fn parse_px(value: &str) -> Option<f32> {
    let value = value.trim();
    if let Some(num) = value.strip_suffix("px") {
        let n: f32 = num.trim().parse().ok()?;
        return n.is_finite().then_some(n);
    }
    if let Some(num) = value.strip_suffix("rem") {
        let rem: f32 = num.trim().parse().ok()?;
        let px = rem * 16.0;
        return px.is_finite().then_some(px);
    }
    if value.chars().all(|c| c.is_ascii_digit() || c == '.') {
        let n: f32 = value.parse().ok()?;
        return n.is_finite().then_some(n);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rangular_css::{GpuiDecl, compile_scss_to_gpui, compile_scss_to_gpui_best_effort};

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
    fn flex_column_does_not_force_row_from_display_flex() {
        let decls = [
            GpuiDecl {
                property: "display".into(),
                value: "flex".into(),
            },
            GpuiDecl {
                property: "flex-direction".into(),
                value: "column".into(),
            },
        ];
        let refs: Vec<&GpuiDecl> = decls.iter().collect();
        let src = style_chain_from_decls(&refs).to_string();
        assert!(
            !src.contains("flex_row"),
            "column flex must not emit flex_row: {src}"
        );
        assert!(src.contains("flex_col"), "{src}");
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
        assert_eq!(
            crate::glue_gpui::parse_style_color("#abc"),
            Some(0x00aa_bbcc)
        );
        assert_eq!(
            crate::glue_gpui::parse_style_color("#112233"),
            Some(0x0011_2233)
        );
        assert!(crate::glue_gpui::parse_style_color("#12").is_none());
        assert_eq!(
            crate::glue_gpui::parse_style_color("red"),
            Some(0x00ff_0000)
        );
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
    fn parse_grid_cols_counts_minmax_tracks() {
        assert_eq!(
            parse_grid_cols("auto minmax(9rem, 14rem) minmax(0, 1fr) auto"),
            Some(4)
        );
        assert_eq!(parse_grid_cols("auto minmax(0, 1fr)"), Some(2));
        assert_eq!(parse_grid_cols("repeat(12, minmax(0, 1fr))"), Some(12));
    }

    #[test]
    fn mixed_grid_tracks_emulate_flex_row() {
        let tracks =
            parse_grid_tracks("auto minmax(9rem, 14rem) minmax(0, 1fr) auto").expect("tracks");
        assert!(grid_tracks_need_flex(&tracks));
        assert_eq!(tracks[0], GridTrack::Auto);
        assert_eq!(
            tracks[1],
            GridTrack::Fixed {
                min_px: 144.0,
                max_px: 224.0
            }
        );
        assert_eq!(tracks[2], GridTrack::Flex);
        assert_eq!(tracks[3], GridTrack::Auto);
        let mixed_repeat =
            parse_grid_tracks("minmax(12rem, 1fr) repeat(6, 4rem)").expect("mixed repeat");
        assert_eq!(mixed_repeat.len(), 7);
        assert_eq!(mixed_repeat[0], GridTrack::Flex);
        assert_eq!(
            mixed_repeat[1],
            GridTrack::Fixed {
                min_px: 64.0,
                max_px: 64.0
            }
        );

        let equal = parse_grid_tracks("repeat(12, minmax(0, 1fr))").expect("eq");
        assert!(!grid_tracks_need_flex(&equal));
    }

    #[test]
    fn empty_style_helpers_and_grid_track_basics() {
        assert!(style_chain_for_element(None, "div", &[], false, None).is_empty());
        assert!(
            style_chain_for_element_with_tracks(None, "div", &[], false, None)
                .0
                .is_empty()
        );
        assert!(z_index_priority(None, "div", &[], false).is_none());
        assert!(!width_is_full(None, "div", &[], false, None));
        assert!(!style_has_padding(None, "div", &[], false, None));
        assert!(style_font_size_px(None, "div", &[], false, None).is_none());
        assert_eq!(parse_z_index("auto"), None);
        assert_eq!(parse_z_index("12"), Some(12));
        assert!(!grid_tracks_need_flex(&[]));
        assert_eq!(parse_grid_tracks(""), None);
        assert_eq!(
            parse_grid_tracks("fit-content(4rem) 1fr"),
            Some(vec![GridTrack::Auto, GridTrack::Flex])
        );
        let _ = parse_grid_tracks("repeat(2, 1rem)");
        let nested = find_matching_paren("a(b())c)");
        assert_eq!(nested, Some(7));
        assert!(find_matching_paren("no-close").is_none());

        let child = quote! { gpui::div() };
        for track in [
            GridTrack::Auto,
            GridTrack::Flex,
            GridTrack::Fixed {
                min_px: 8.0,
                max_px: 16.0,
            },
        ] {
            assert!(!wrap_child_for_track(&track, &child).is_empty());
        }
    }

    #[test]
    fn layout_paint_decl_tokens_cover_common_values() {
        let col_rev = [
            GpuiDecl {
                property: "display".into(),
                value: "inline-flex".into(),
            },
            GpuiDecl {
                property: "flex-direction".into(),
                value: "column-reverse".into(),
            },
        ];
        let refs: Vec<&GpuiDecl> = col_rev.iter().collect();
        let src = style_chain_from_decls(&refs).to_string();
        assert!(src.contains("flex_col_reverse"), "{src}");
        let extra = [
            ("display", "inline-flex"),
            ("display", "block"),
            ("display", "inline-block"),
            ("aspect-ratio", "1"),
            ("aspect-ratio", "1 / 1"),
            ("aspect-ratio", "16/9"),
            ("position", "absolute"),
            ("position", "relative"),
            ("position", "sticky"),
            ("top", "4px"),
            ("right", "0"),
            ("bottom", "10%"),
            ("left", "100%"),
            ("gap", "4px 8px"),
            ("gap", "4px 8px 12px"),
            ("flex", "1"),
            ("flex-shrink", "0"),
            ("flex-shrink", "1"),
            ("flex-wrap", "wrap"),
            ("flex-wrap", "nowrap"),
            ("flex-wrap", "wrap-reverse"),
            ("border-radius", "50%"),
            ("border-radius", "9999px"),
            ("visibility", "hidden"),
            ("visibility", "visible"),
            ("visibility", "collapse"),
            ("z-index", "3"),
            ("overflow", "hidden"),
            ("padding", "1px 2px 3px 4px"),
            ("padding", "1px 2px 3px"),
            ("width", "50%"),
            ("background", "transparent"),
        ];
        for (property, value) in extra {
            let _ = decl_tokens(&GpuiDecl {
                property: property.into(),
                value: value.into(),
            });
        }
    }

    #[test]
    fn host_and_grid_sheet_helpers() {
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            :host { z-index: 4; width: 100%; padding: 1px; font-size: 12px; }
            input[type=text] { width: 100vw; }
            .grid {
              display: grid;
              grid-template-columns: auto minmax(0, 1fr);
              flex-direction: column;
            }
            ",
        );
        assert!(z_index_priority(Some(&sheet), "div", &[], true).is_some());
        assert!(width_is_full(Some(&sheet), "div", &[], true, None));
        assert!(width_is_full(
            Some(&sheet),
            "input",
            &[],
            false,
            Some("text")
        ));
        assert!(style_has_padding(Some(&sheet), "div", &[], true, None));
        assert!(style_font_size_px(Some(&sheet), "div", &[], true, None).is_some());
        let (chain, tracks) =
            style_chain_for_element_with_tracks(Some(&sheet), "div", &["grid"], false, None);
        assert!(tracks.is_some());
        assert!(!chain.is_empty() || tracks.is_some());
        let grid_decls: Vec<&GpuiDecl> = sheet
            .decls_for("div", &["grid"], false)
            .into_iter()
            .collect();
        let _ = style_chain_and_flex_tracks(&grid_decls);
        parse_minmax_track("auto", "auto");
        parse_minmax_track("10px", "1fr");
        parse_minmax_track("2px", "max-content");
        parse_simple_track("3fr");
        parse_simple_track("auto");
        parse_track_px("0");
    }

    #[test]
    fn grid_padding_radius_and_unmapped_display() {
        let row_flex = [GpuiDecl {
            property: "display".into(),
            value: "flex".into(),
        }];
        let row_refs: Vec<&GpuiDecl> = row_flex.iter().collect();
        let row_src = style_chain_from_decls(&row_refs).to_string();
        assert!(row_src.contains("flex_row"), "{row_src}");

        assert_eq!(parse_grid_cols("repeat(3, 1fr)"), Some(3));
        assert_eq!(
            parse_grid_tracks("repeat(4, auto)"),
            Some(vec![GridTrack::Flex; 4])
        );
        assert!(parse_grid_tracks("repeat(2, 10px)").is_some());
        assert!(parse_grid_tracks("1fr   ").is_some());
        assert!(parse_grid_tracks("repeat(2, minmax(0, 1fr) minmax(0, 1fr))").is_none());
        assert!(
            decl_tokens(&GpuiDecl {
                property: "grid-template-columns".into(),
                value: "repeat(3, 1fr)".into(),
            })
            .is_some()
        );
        assert!(
            decl_tokens(&GpuiDecl {
                property: "padding".into(),
                value: "1px 2px 3px 4px 5px".into(),
            })
            .is_none()
        );
        assert!(
            border_shorthand_tokens("1px solid").is_some()
                && border_shorthand_tokens("1px solid #abc").is_some()
        );
        let pct = decl_tokens(&GpuiDecl {
            property: "border-radius".into(),
            value: "25%".into(),
        })
        .expect("percent radius");
        assert!(pct.to_string().contains("rounded_md"), "{pct}");
        for viewport_radius in ["25vw", "10vh"] {
            let tokens = decl_tokens(&GpuiDecl {
                property: "border-radius".into(),
                value: viewport_radius.into(),
            })
            .expect("viewport radius")
            .to_string();
            assert!(
                tokens.contains("rounded_md") && !tokens.contains("relative"),
                "{viewport_radius} radius must not use relative: {tokens}"
            );
        }
        assert!(parse_grid_tracks("repeat(70000, 1px)").is_none());
        let mut issues = Vec::new();
        report_unmapped_decls(
            &[&GpuiDecl {
                property: "display".into(),
                value: "contents".into(),
            }],
            &mut issues,
        );
        assert!(issues.iter().any(|i| i.code == "RANG324"));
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

    #[test]
    fn flex_one_and_none_emit_distinct_builders() {
        let one = decl_tokens(&GpuiDecl {
            property: "flex".into(),
            value: "1".into(),
        })
        .expect("flex 1")
        .to_string();
        assert!(one.contains("flex_1"), "{one}");
        let none = decl_tokens(&GpuiDecl {
            property: "flex".into(),
            value: "none".into(),
        })
        .expect("flex none")
        .to_string();
        assert!(none.contains("flex_none"), "{none}");
    }

    #[test]
    fn two_value_gap_emits_row_and_column() {
        let tokens = decl_tokens(&GpuiDecl {
            property: "gap".into(),
            value: "0 12px".into(),
        })
        .expect("two-value gap")
        .to_string();
        assert!(tokens.contains("gap_y"), "{tokens}");
        assert!(tokens.contains("gap_x"), "{tokens}");
    }

    #[test]
    fn border_bottom_emits_edge_builder() {
        let sheet = compile_scss_to_gpui("div { border-bottom: 1px solid #123456; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], false).to_string();
        assert!(tokens.contains("border_b"), "{tokens}");
        assert!(
            tokens.contains("border_color"),
            "edge shorthand must emit border_color:\n{tokens}"
        );
    }

    #[test]
    fn border_bottom_maps_eight_digit_hex_rgb() {
        let sheet = compile_scss_to_gpui("div { border-bottom: 1px solid #12345678; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let tokens = style_chain_for_reporting(Some(&sheet), "div", &[], false).to_string();
        assert!(tokens.contains("border_b"), "width must remain:\n{tokens}");
        assert!(
            tokens.contains("border_color")
                && tokens.replace(' ', "").contains("gpui::rgba(0x1234_5678)"),
            "8-digit hex must keep its alpha:\n{tokens}"
        );
    }

    #[test]
    fn text_decoration_maps_underline_and_line_through() {
        let decl = |property: &str, value: &str| {
            decl_tokens(&GpuiDecl {
                property: property.into(),
                value: value.into(),
            })
            .map(|t| t.to_string())
        };
        assert!(
            decl("text-decoration", "underline dotted").is_some_and(|t| t.contains("underline"))
        );
        assert!(
            decl("text-decoration-line", "line-through")
                .is_some_and(|t| t.contains("line_through"))
        );
        assert!(decl("text-decoration", "overline").is_none());
        let sheet = compile_scss_to_gpui("a:hover { text-decoration: underline; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let hover = interaction_style_chain_for_element(Some(&sheet), "a", &[], false, None)
            .to_string()
            .replace(' ', "");
        assert!(
            hover.contains(".hover(") && hover.contains("underline()"),
            "{hover}"
        );
    }

    #[test]
    fn overflow_and_ellipsis_are_unmapped_not_silent() {
        assert!(
            decl_tokens(&GpuiDecl {
                property: "overflow-y".into(),
                value: "scroll".into(),
            })
            .is_none()
        );
        assert!(
            decl_tokens(&GpuiDecl {
                property: "white-space".into(),
                value: "nowrap".into(),
            })
            .is_none()
        );
        assert!(
            decl_tokens(&GpuiDecl {
                property: "text-overflow".into(),
                value: "ellipsis".into(),
            })
            .is_none()
        );
        let mut issues = Vec::new();
        report_unmapped_decls(
            &[&GpuiDecl {
                property: "overflow-y".into(),
                value: "scroll".into(),
            }],
            &mut issues,
        );
        assert!(issues.iter().any(|i| i.code == "RANG324"));
    }

    #[test]
    fn interaction_pseudos_emit_gpui_refinements() {
        let sheet = compile_scss_to_gpui(
            "div:hover { color: #fff; } div:focus { color: #eee; } \
             button:active { color: #ddd; }",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let tokens = interaction_style_chain_for_element(Some(&sheet), "div", &[], false, None)
            .to_string()
            .replace(' ', "");
        assert!(tokens.contains(".hover"), "{tokens}");
        assert!(tokens.contains(".focus"), "{tokens}");
        assert!(!tokens.contains(".active"), "{tokens}");
        let button = interaction_style_chain_for_element(Some(&sheet), "button", &[], false, None)
            .to_string()
            .replace(' ', "");
        assert!(button.contains(".active"), "{button}");
    }

    #[test]
    fn interaction_z_index_only_emits_no_refinement() {
        let sheet = compile_scss_to_gpui("div:hover { z-index: 10; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let tokens = interaction_style_chain_for_element(Some(&sheet), "div", &[], false, None);
        assert!(
            tokens.is_empty(),
            "z-index has no fluent hover mapping: {tokens}"
        );
        let mut issues = Vec::new();
        let decls = sheet.decls_for_element_pseudo(
            "div",
            &[],
            false,
            None,
            rangular_css::GpuiPseudo::Hover,
        );
        report_unmapped_interaction_decls(&decls, &mut issues);
        assert!(
            issues
                .iter()
                .any(|i| i.code == "RANG324" && i.message.contains("z-index")),
            "{issues:?}"
        );
    }

    #[test]
    fn row_column_gap_and_flex_auto_initial() {
        let row = decl_tokens(&GpuiDecl {
            property: "row-gap".into(),
            value: "8px".into(),
        })
        .expect("row-gap")
        .to_string();
        assert!(row.contains("gap_y"), "{row}");
        let col = decl_tokens(&GpuiDecl {
            property: "column-gap".into(),
            value: "12px".into(),
        })
        .expect("column-gap")
        .to_string();
        assert!(col.contains("gap_x"), "{col}");
        let auto = decl_tokens(&GpuiDecl {
            property: "flex".into(),
            value: "auto".into(),
        })
        .expect("flex auto")
        .to_string();
        assert!(auto.contains("flex_auto"), "{auto}");
        let one_auto = decl_tokens(&GpuiDecl {
            property: "flex".into(),
            value: "1 1 auto".into(),
        })
        .expect("flex 1 1 auto")
        .to_string();
        assert!(one_auto.contains("flex_auto"), "{one_auto}");
        let initial = decl_tokens(&GpuiDecl {
            property: "flex".into(),
            value: "initial".into(),
        })
        .expect("flex initial")
        .to_string();
        assert!(initial.contains("flex_initial"), "{initial}");
        assert!(
            decl_tokens(&GpuiDecl {
                property: "flex".into(),
                value: "2 2 10%".into(),
            })
            .is_none()
        );
    }

    #[test]
    fn edge_borders_cover_width_variants_and_sides() {
        for (prop, method) in [
            ("border-top", "border_t"),
            ("border-right", "border_r"),
            ("border-left", "border_l"),
        ] {
            let tokens = decl_tokens(&GpuiDecl {
                property: prop.into(),
                value: "1px solid #abcdef".into(),
            })
            .expect("edge border")
            .to_string();
            assert!(tokens.contains(method), "{prop}: {tokens}");
        }
        let none = decl_tokens(&GpuiDecl {
            property: "border-bottom".into(),
            value: "none".into(),
        })
        .expect("border none")
        .to_string();
        assert!(none.contains("border_b_0"), "{none}");
        let two = decl_tokens(&GpuiDecl {
            property: "border-bottom".into(),
            value: "2px".into(),
        })
        .expect("border 2")
        .to_string();
        assert!(two.contains("border_b_2"), "{two}");
        let four = decl_tokens(&GpuiDecl {
            property: "border-top".into(),
            value: "4px solid".into(),
        })
        .expect("border 4")
        .to_string();
        assert!(four.contains("border_t_4"), "{four}");
        let custom = decl_tokens(&GpuiDecl {
            property: "border-left".into(),
            value: "3px".into(),
        })
        .expect("border 3")
        .to_string();
        assert!(
            custom.contains("border_l") && custom.contains('3'),
            "{custom}"
        );
        let bare = border_shorthand_tokens("1px solid").expect("shorthand width only");
        assert_ne!(bare.to_string(), "");
        let none_style = decl_tokens(&GpuiDecl {
            property: "border-bottom".into(),
            value: "1px none #123456".into(),
        })
        .expect("none style zeros edge")
        .to_string();
        assert!(none_style.contains("border_b_0"), "{none_style}");
        let named = decl_tokens(&GpuiDecl {
            property: "border-bottom".into(),
            value: "1px solid red".into(),
        })
        .expect("named edge colors")
        .to_string();
        assert!(
            named.contains("border_color") && named.contains("0x00ff_0000"),
            "named edge colors must emit: {named}"
        );
        // Unitless digit width must not be consumed as a bare hex color.
        let digit_width = decl_tokens(&GpuiDecl {
            property: "border-bottom".into(),
            value: "100 solid #f00".into(),
        })
        .expect("digit width before color")
        .to_string();
        assert!(
            digit_width.contains("border_b") && digit_width.contains("border_color"),
            "digit width must remain a width: {digit_width}"
        );
    }

    #[test]
    fn transparent_colors_and_viewport_lengths_emit() {
        let eight = color_method("bg", "#11223344")
            .expect("8-digit hex")
            .to_string()
            .replace(' ', "");
        assert!(eight.contains("gpui::rgba(0x1122_3344)"), "{eight}");
        let opaque = color_method("bg", "#112233ff")
            .expect("opaque 8-digit hex")
            .to_string()
            .replace(' ', "");
        assert!(opaque.contains("gpui::rgb(0x0011_2233)"), "{opaque}");
        let functional = |value: &str| {
            color_method("bg", value)
                .expect(value)
                .to_string()
                .replace(' ', "")
        };
        assert!(functional("rgba(255, 0, 0, 0.5)").contains("gpui::rgba(0xff00_0080)"));
        assert!(functional("rgb(0 128 255 / 25%)").contains("gpui::rgba(0x0080_ff40)"));
        assert!(functional("rgb(100%, 0%, 0%)").contains("gpui::rgb(0x00ff_0000)"));
        assert!(functional("hsla(0, 0%, 50%, 0.08)").contains("gpui::rgba(0x8080_8014)"));
        assert!(functional("hsl(120deg 100% 25%)").contains("gpui::rgb(0x0000_8000)"));
        assert!(functional("#f008").contains("gpui::rgba(0xff00_0088)"));
        assert!(color_method("bg", "rgba(1, 2)").is_none());
        assert!(color_method("bg", "lab(50% 0 0)").is_none());
        let named_bg = color_method("bg", "red").expect("named").to_string();
        assert!(
            named_bg.contains("ff0000") || named_bg.contains("0x00ff_0000"),
            "{named_bg}"
        );
        assert!(color_method("text_color", "transparent").is_none());
        let vw = length_method("w", "35vw").expect("vw").to_string();
        assert!(vw.contains("relative") && vw.contains("0.35"), "{vw}");
        let vh = length_method("h", "25vh").expect("vh").to_string();
        assert!(vh.contains("relative") && vh.contains("0.25"), "{vh}");
    }
}
