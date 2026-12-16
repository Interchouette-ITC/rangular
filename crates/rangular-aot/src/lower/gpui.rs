//! GPUI AOT lowering: template AST → GPUI element builders.

use std::collections::HashMap;

use proc_macro2::{Literal, TokenStream};
use quote::{format_ident, quote};
use rangular_css::{GpuiPseudo, GpuiStyleSheet};
use rangular_expr::Expr;
use rangular_parser::{
    Attr, Element, ForBlock, IfBlock, Node, Projection, ProjectionSlotNames, Template,
    allocate_projection_slot_names, collect_ng_templates, collect_projection_selects,
    has_default_projection, template_outlet_ref,
};

use crate::error::{AotIssue, EmitResult, EmitTokens};
use crate::expr_quote::expr_tokens;
use crate::gpui_style_emit::{
    GridTrack, style_chain_for_element_with_tracks, style_chain_for_reporting,
    style_chain_from_decls, style_font_size_px, style_has_padding, width_is_full,
    wrap_child_for_track, z_index_priority,
};

struct Scope<'src> {
    loop_item: Option<&'src str>,
}

impl Scope<'_> {
    const fn root() -> Scope<'static> {
        Scope { loop_item: None }
    }

    const fn with_loop_item(name: &str) -> Scope<'_> {
        Scope {
            loop_item: Some(name),
        }
    }
}

fn scope_loop(scope: &Scope<'_>) -> TokenStream {
    let Some(name) = scope.loop_item else {
        return quote! { rangular::host::LoopScope::NONE };
    };
    let lit = Literal::string(name);
    let item_ident = format_ident!("{name}");
    quote! {
        rangular::host::LoopScope {
            item_name: Some(#lit),
            item_val: Some(#item_ident.as_str()),
            index: Some(__rangular_index),
            count: Some(__rangular_count),
        }
    }
}

/// Loop scope for `'static` event closures (owned item / index captures).
fn scope_loop_event(scope: &Scope<'_>) -> TokenStream {
    let Some(name) = scope.loop_item else {
        return quote! { rangular::host::LoopScope::NONE };
    };
    let lit = Literal::string(name);
    quote! {
        rangular::host::LoopScope {
            item_name: Some(#lit),
            item_val: Some(__rangular_item_owned.as_str()),
            index: Some(__rangular_index_owned),
            count: Some(__rangular_count_owned),
        }
    }
}

fn event_owned_captures(scope: &Scope<'_>) -> TokenStream {
    let Some(name) = scope.loop_item else {
        return quote! {};
    };
    let item_ident = format_ident!("{name}");
    quote! {
        let __rangular_item_owned = #item_ident.clone();
        let __rangular_index_owned = __rangular_index;
        let __rangular_count_owned = __rangular_count;
    }
}

struct HoistState {
    expr_lets: Vec<TokenStream>,
    next_id: usize,
}

impl HoistState {
    const fn new() -> Self {
        Self {
            expr_lets: Vec::new(),
            next_id: 0,
        }
    }

    fn prelude(&self) -> TokenStream {
        let expr_lets = &self.expr_lets;
        quote! { #(#expr_lets)* }
    }

    fn hoist_expr(&mut self, expr: &Expr) -> TokenStream {
        let n = self.expr_lets.len();
        let id = format_ident!("__rangular_e{n}");
        let init = expr_tokens(expr);
        // Owned `Expr` (no `Box::leak`): redraw-friendly for GPUI `Render`.
        self.expr_lets.push(quote! {
            let #id = #init;
        });
        quote! { #id }
    }

    const fn next_element_id_index(&mut self) -> usize {
        let n = self.next_id;
        self.next_id += 1;
        n
    }
}

struct LowerCtx<'a> {
    styles: Option<&'a GpuiStyleSheet>,
    /// Named select → positional param (`slot_*`), allocated for the whole view.
    slot_params: &'a HashMap<String, String>,
}

fn slot_param_name<'a>(ctx: &'a LowerCtx<'a>, select: &str) -> &'a str {
    ctx.slot_params
        .get(select)
        .map_or("slot_named", String::as_str)
}

/// Emits a GPUI view factory as Rust source.
#[must_use]
pub fn emit_gpui(template: &Template, fn_name: &str) -> EmitResult {
    emit_gpui_with_styles(template, fn_name, None)
}

/// Emits a GPUI view factory with an optional SCSS-derived style sheet.
#[must_use]
pub fn emit_gpui_with_styles(
    template: &Template,
    fn_name: &str,
    styles: Option<&GpuiStyleSheet>,
) -> EmitResult {
    let tokens = emit_gpui_tokens_with_styles(template, fn_name, styles);
    EmitResult {
        code: crate::print::tokens_to_rust_source(&tokens.tokens),
        issues: tokens.issues,
    }
}

/// Emits a GPUI view factory as tokens.
#[must_use]
pub fn emit_gpui_tokens(template: &Template, fn_name: &str) -> EmitTokens {
    emit_gpui_tokens_with_styles(template, fn_name, None)
}

/// Emits a GPUI view factory as tokens with styles.
#[must_use]
pub fn emit_gpui_tokens_with_styles(
    template: &Template,
    fn_name: &str,
    styles: Option<&GpuiStyleSheet>,
) -> EmitTokens {
    let mut issues = Vec::new();
    if let Some(sheet) = styles {
        for issue in &sheet.issues {
            issues.push(AotIssue::error(issue.code, issue.message.clone()));
        }
        if !sheet.ok() {
            return EmitTokens {
                tokens: TokenStream::new(),
                issues,
            };
        }
    }
    let templates: HashMap<String, Vec<Node>> =
        collect_ng_templates(&template.nodes).into_iter().collect();
    let selects = collect_projection_selects(&template.nodes);
    let has_default = has_default_projection(&template.nodes);
    let slot_names = allocate_projection_slot_names(&selects, has_default);
    let slot_params: HashMap<String, String> = slot_names
        .iter()
        .map(|s| (s.select.clone(), s.param.clone()))
        .collect();
    let scope = Scope::root();
    let mut hoist = HoistState::new();
    let ctx = LowerCtx {
        styles,
        slot_params: &slot_params,
    };
    let Some(body) = lower_nodes(
        &template.nodes,
        &mut issues,
        &scope,
        &templates,
        &mut hoist,
        &ctx,
        true,
    ) else {
        return EmitTokens {
            tokens: TokenStream::new(),
            issues,
        };
    };
    let tokens = wrap_gpui_fn(
        fn_name,
        &hoist.prelude(),
        &body,
        &template.nodes,
        &slot_names,
        has_default,
    );
    EmitTokens { tokens, issues }
}

fn wrap_gpui_fn(
    fn_name: &str,
    prelude: &TokenStream,
    body: &TokenStream,
    nodes: &[Node],
    slot_names: &[ProjectionSlotNames],
    has_default: bool,
) -> TokenStream {
    let ident = format_ident!("{fn_name}");
    let has_proj = has_projection(nodes);
    // Call sites must `use gpui::prelude::*` (same habit as Leptos `view!` in scope).
    let host_param = if template_uses_host(nodes) {
        quote! { host: &rangular::aot::GpuiHost<H> }
    } else {
        quote! { _host: &rangular::aot::GpuiHost<H> }
    };

    // Projection slots are factories so `@for` / `@if` branches can materialize
    // a fresh `AnyElement` per use (GPUI elements are not `Copy`).
    // Factories receive `(item, index, track_key)`; outside `@for` callers pass
    // `("", 0, "")`.
    let slot_fn = quote! {
        impl Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static
    };
    if slot_names.is_empty() && has_proj {
        return quote! {
            #[must_use]
            pub fn #ident<H: rangular::host::Host + 'static>(
                #host_param,
                children: #slot_fn,
            ) -> impl gpui::IntoElement {
                #prelude
                let __rangular_projected = children;
                #body
            }
        };
    }
    if !slot_names.is_empty() {
        return wrap_named_slot_views(
            fn_name,
            prelude,
            body,
            &host_param,
            &slot_fn,
            slot_names,
            has_default,
        );
    }
    quote! {
        #[must_use]
        pub fn #ident<H: rangular::host::Host + 'static>(
            #host_param,
        ) -> impl gpui::IntoElement {
            #prelude
            #body
        }
    }
}

fn wrap_named_slot_views(
    fn_name: &str,
    prelude: &TokenStream,
    body: &TokenStream,
    host_param: &TokenStream,
    slot_fn: &TokenStream,
    slot_names: &[ProjectionSlotNames],
    has_default: bool,
) -> TokenStream {
    let ident = format_ident!("{fn_name}");
    let mut params = Vec::new();
    let mut lets = Vec::new();
    let mut struct_fields = Vec::new();
    let mut forward_args = Vec::new();
    let mut slot_lets_from_struct = Vec::new();
    // Positional args are `slot_0`, `slot_1`, … (index order). Named stems such as
    // `slot_123` / `slot_n123` trip clippy::similar_names under pedantic lints.
    // Struct fields keep the select stem (`n123`, `header`, …).
    for (i, slot) in slot_names.iter().enumerate() {
        let pname = format_ident!("slot_{i}");
        let field = format_ident!("{}", slot.field);
        let stored = format_ident!("__rangular_{}", slot.param);
        params.push(quote! { #pname: #slot_fn });
        lets.push(quote! { let #stored = #pname; });
        struct_fields.push(quote! { pub #field: F });
        forward_args.push(quote! { slots.#field });
        slot_lets_from_struct.push(quote! { let #stored = slots.#field; });
    }
    if has_default {
        params.push(quote! { children: #slot_fn });
        lets.push(quote! { let __rangular_projected = children; });
        struct_fields.push(quote! { pub children: F });
        forward_args.push(quote! { slots.children });
        slot_lets_from_struct.push(quote! { let __rangular_projected = slots.children; });
    }
    let slots_name = format_ident!("{}", slots_struct_name(fn_name));
    let slots_entry = format_ident!("{fn_name}_slots");
    // Clippy `too_many_arguments` threshold is 7. Host + slots beyond that
    // omit the multi-arg positional factory (Slots entry only).
    let arity = 1usize.saturating_add(params.len());
    let slots_struct = quote! {
        #[allow(dead_code)]
        pub struct #slots_name<F>
        where
            F: Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static,
        {
            #(#struct_fields,)*
        }
    };
    if arity > 7 {
        return quote! {
            #slots_struct

            #[must_use]
            #[allow(dead_code)]
            pub fn #slots_entry<H, F>(
                #host_param,
                slots: #slots_name<F>,
            ) -> impl gpui::IntoElement
            where
                H: rangular::host::Host + 'static,
                F: Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static,
            {
                #prelude
                #(#slot_lets_from_struct)*
                #body
            }
        };
    }
    quote! {
        #slots_struct

        #[must_use]
        pub fn #ident<H: rangular::host::Host + 'static>(
            #host_param,
            #(#params),*
        ) -> impl gpui::IntoElement {
            #prelude
            #(#lets)*
            #body
        }

        #[must_use]
        #[allow(dead_code)]
        pub fn #slots_entry<H, F>(
            host: &rangular::aot::GpuiHost<H>,
            slots: #slots_name<F>,
        ) -> impl gpui::IntoElement
        where
            H: rangular::host::Host + 'static,
            F: Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static,
        {
            #ident(host, #(#forward_args),*)
        }
    }
}

fn slots_struct_name(fn_name: &str) -> String {
    let stem = fn_name.strip_suffix("_view").unwrap_or(fn_name);
    let mut name = String::new();
    for part in stem.split('_') {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            name.push(first.to_ascii_uppercase());
            name.push_str(chars.as_str());
        }
    }
    name.push_str("Slots");
    name
}

fn template_uses_host(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Interpolation(_, _) | Node::For(_) | Node::If(_) => true,
        Node::Element(el) => {
            // Color inputs always emit `openColorPicker` against `host`.
            let color_input = el.tag.eq_ignore_ascii_case("input")
                && static_attr_value(&el.attrs, "type") == Some("color");
            color_input
                || el.attrs.iter().any(|attr| match attr {
                    Attr::Event { .. }
                    | Attr::Output { .. }
                    | Attr::Property { .. }
                    | Attr::Input { .. }
                    | Attr::Class { .. } => true,
                    Attr::Attribute { name, .. }
                        if name == "data-swatch" || name == "data-accent" =>
                    {
                        true
                    }
                    _ => false,
                })
                || template_uses_host(&el.children)
        }
        Node::NgTemplate(t) => template_uses_host(&t.body),
        Node::Projection(_) | Node::Doctype(_) | Node::Text(_, _) | Node::Comment(_, _) => false,
    })
}

fn has_projection(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Projection(_) => true,
        Node::Element(el) => has_projection(&el.children),
        Node::NgTemplate(t) => has_projection(&t.body),
        Node::If(block) => {
            has_projection(&block.then_branch)
                || block
                    .else_branch
                    .as_ref()
                    .is_some_and(|nodes| has_projection(nodes))
        }
        Node::For(block) => has_projection(&block.body),
        Node::Doctype(_) | Node::Text(_, _) | Node::Interpolation(_, _) | Node::Comment(_, _) => {
            false
        }
    })
}

const fn emits_gpui_part(node: &Node) -> bool {
    !matches!(
        node,
        Node::Comment(_, _) | Node::Doctype(_) | Node::NgTemplate(_)
    )
}

fn lower_nodes(
    nodes: &[Node],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    as_host: bool,
) -> Option<TokenStream> {
    if nodes.is_empty() {
        return Some(quote! { gpui::div() });
    }
    // Multi-root templates wrap in a div that owns `:host` styles. In that case
    // the first element must not also receive `as_host` (double padding/bg).
    let part_count = nodes.iter().filter(|n| emits_gpui_part(n)).count();
    let host_index = nodes.iter().position(|n| matches!(n, Node::Element(_)));
    let parts: Vec<_> = nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            let host_here = as_host && part_count == 1 && host_index == Some(i);
            lower_node(node, issues, scope, templates, hoist, ctx, host_here)
        })
        .collect();
    if parts.is_empty() {
        if nodes
            .iter()
            .all(|n| matches!(n, Node::Comment(_, _) | Node::NgTemplate(_)))
        {
            return Some(quote! { gpui::div() });
        }
        issues.push(AotIssue::error("RANG401", "no lowerable template nodes"));
        return None;
    }
    if parts.len() == 1 {
        return Some(parts.into_iter().next().expect("one part"));
    }
    let host_style = style_chain_for_reporting(ctx.styles, "div", &[], as_host);
    Some(quote! {
        gpui::div()
            .flex()
            .flex_col()
            #host_style
            #(.child(#parts))*
    })
}

fn lower_node(
    node: &Node,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    as_host: bool,
) -> Option<TokenStream> {
    match node {
        Node::Comment(_, _) | Node::Doctype(_) | Node::NgTemplate(_) => None,
        Node::Text(text, _) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }
            let lit = Literal::string(trimmed);
            Some(quote! { gpui::div().child(#lit) })
        }
        Node::Interpolation(expr, _) => {
            let ex = hoist.hoist_expr(expr);
            let loop_scope = scope_loop(scope);
            Some(quote! {
                gpui::div().child(host.prop_str_scoped(&#ex, #loop_scope))
            })
        }
        Node::Element(el) => lower_element(el, issues, scope, templates, hoist, ctx, as_host),
        Node::If(block) => lower_if(block, issues, scope, templates, hoist, ctx),
        Node::For(block) => lower_for(block, issues, scope, templates, hoist, ctx),
        Node::Projection(Projection { select, .. }) => {
            let call_args = scope.loop_item.map_or_else(
                || quote! { "", 0usize, "" },
                |item| {
                    let item = format_ident!("{item}");
                    quote! { #item.as_str(), __rangular_index, __rangular_track.as_str() }
                },
            );
            Some(select.as_ref().map_or_else(
                || quote! { __rangular_projected(#call_args) },
                |sel| {
                    let pname = format_ident!("{}", slot_param_name(ctx, sel));
                    let stored = format_ident!("__rangular_{pname}");
                    quote! { #stored(#call_args) }
                },
            ))
        }
    }
}

fn static_classes(attrs: &[Attr]) -> Vec<String> {
    attrs
        .iter()
        .filter_map(|attr| match attr {
            Attr::Static {
                name,
                value: Some(value),
                ..
            } if name == "class" => Some(
                value
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect()
}

fn static_attr_value<'a>(attrs: &'a [Attr], want: &str) -> Option<&'a str> {
    attrs.iter().find_map(|attr| match attr {
        Attr::Static {
            name,
            value: Some(value),
            ..
        } if name == want => Some(value.as_str()),
        _ => None,
    })
}

fn bound_prop_expr<'a>(attrs: &'a [Attr], want: &str) -> Option<&'a Expr> {
    attrs.iter().find_map(|attr| match attr {
        Attr::Property { name, expr, .. } | Attr::Input { name, expr, .. } if name == want => {
            Some(expr)
        }
        _ => None,
    })
}

fn bound_type_attr(attrs: &[Attr]) -> bool {
    attrs.iter().any(|attr| match attr {
        Attr::Property { name, .. } | Attr::Input { name, .. } | Attr::Attribute { name, .. } => {
            name == "type"
        }
        _ => false,
    })
}

fn event_attr<'a>(attrs: &'a [Attr], want: &str) -> Option<&'a Expr> {
    event_attrs(attrs, want).into_iter().next()
}

fn event_attrs<'a>(attrs: &'a [Attr], want: &str) -> Vec<&'a Expr> {
    attrs
        .iter()
        .filter_map(|attr| match attr {
            Attr::Event { name, expr, .. } | Attr::Output { name, expr, .. } if name == want => {
                Some(expr)
            }
            _ => None,
        })
        .collect()
}

fn reject_unsupported_input(
    tag: &str,
    input_type: &str,
    attrs: &[Attr],
    issues: &mut Vec<AotIssue>,
) -> bool {
    if !tag.eq_ignore_ascii_case("input") {
        return false;
    }
    if bound_type_attr(attrs) {
        issues.push(AotIssue::error(
            "RANG411",
            "GPUI backend does not support bound input type (static type= only)",
        ));
        return true;
    }
    if input_type.eq_ignore_ascii_case("password") {
        issues.push(AotIssue::error(
            "RANG411",
            "GPUI backend does not map input type=password; use a native masked \
             control (for example via rangular::gpui::once_slot) until masking is supported",
        ));
        return true;
    }
    false
}

fn report_unmapped_element_decls(
    sheet: &GpuiStyleSheet,
    tag: &str,
    classes: &[&str],
    as_host: bool,
    input_type: Option<&str>,
    issues: &mut Vec<AotIssue>,
) {
    let decls = sheet.decls_for_element(tag, classes, as_host, input_type);
    crate::gpui_style_emit::report_unmapped_decls(&decls, issues);
    for pseudo in [
        rangular_css::GpuiPseudo::Hover,
        rangular_css::GpuiPseudo::Active,
        rangular_css::GpuiPseudo::Focus,
    ] {
        let decls = sheet.decls_for_element_pseudo(tag, classes, as_host, input_type, pseudo);
        crate::gpui_style_emit::report_unmapped_interaction_decls(&decls, issues);
    }
}

fn lower_element(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    as_host: bool,
) -> Option<TokenStream> {
    if let Some(outlet) = template_outlet_ref(&el.attrs) {
        let Some(body) = templates.get(outlet) else {
            issues.push(AotIssue::error(
                "RANG402",
                format!("unknown ng-template #{outlet}"),
            ));
            return None;
        };
        return lower_nodes(body, issues, scope, templates, hoist, ctx, false);
    }

    let PreparedElement {
        tag,
        classes,
        kind,
        surface,
        mut chain,
        img_element_id,
        id_attached,
        flex_tracks,
    } = prepare_element_chain(el, issues, scope, hoist, ctx, as_host)?;
    let class_refs: Vec<&str> = classes.iter().map(String::as_str).collect();
    let is_kit = matches!(surface, ElementSurface::Kit);
    let is_text_input = matches!(surface, ElementSurface::TextInput);
    let is_img = matches!(surface, ElementSurface::Img);

    let disabled_expr = bound_prop_expr(&el.attrs, "disabled");
    let (needs_id, event_tokens, prop_tokens) =
        lower_element_attrs(&el.attrs, issues, scope, hoist, ctx, disabled_expr, kind);
    if !is_kit && !id_attached {
        chain = attach_element_id(
            chain,
            &el.attrs,
            tag.as_str(),
            scope,
            hoist,
            img_element_id.as_deref(),
            needs_id || is_text_input,
        );
    }
    if is_text_input {
        chain = quote! {
            #chain
                .occlude()
                .cursor(gpui::CursorStyle::IBeam)
                .focusable()
                .tab_index(0)
        };
    }
    let children = native_or_div_children(
        kind,
        &el.attrs,
        &el.children,
        issues,
        &mut ChildAttachCtx {
            scope,
            templates,
            hoist,
            ctx,
            flex_tracks: flex_tracks.as_deref(),
        },
        is_img,
    );
    let element = native_control_element_tokens(
        kind,
        &el.attrs,
        quote! { #chain #prop_tokens #event_tokens #children },
    );
    let element = kit_title_via_title_tooltip(kind, &el.attrs, element, scope, hoist);
    if let Some(z) = z_index_priority(ctx.styles, tag.as_str(), &class_refs, as_host) {
        Some(quote! { gpui::deferred(#element).with_priority(#z as usize) })
    } else {
        Some(element)
    }
}

#[derive(Clone, Copy)]
enum ElementSurface {
    Kit,
    TextInput,
    Img,
    Other,
}

struct PreparedElement {
    tag: String,
    classes: Vec<String>,
    kind: ElementKind,
    surface: ElementSurface,
    chain: TokenStream,
    img_element_id: Option<String>,
    id_attached: bool,
    flex_tracks: Option<Vec<GridTrack>>,
}

fn bound_class_expr_pairs(attrs: &[Attr], hoist: &mut HoistState) -> Vec<(String, TokenStream)> {
    attrs
        .iter()
        .filter_map(|attr| match attr {
            Attr::Class { name, expr, .. } => {
                let ex = hoist.hoist_expr(expr);
                Some((name.clone(), ex))
            }
            _ => None,
        })
        .collect()
}

const fn element_surface(kind: ElementKind) -> ElementSurface {
    match kind {
        ElementKind::Button | ElementKind::Switch => ElementSurface::Kit,
        ElementKind::TextInput => ElementSurface::TextInput,
        ElementKind::Img => ElementSurface::Img,
        ElementKind::Checkbox | ElementKind::ColorInput | ElementKind::Other => {
            ElementSurface::Other
        }
    }
}

fn prepare_element_chain(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    as_host: bool,
) -> Option<PreparedElement> {
    let tag = el.tag.clone();
    let classes = static_classes(&el.attrs);
    let class_refs: Vec<&str> = classes.iter().map(String::as_str).collect();
    let input_type = static_attr_value(&el.attrs, "type").unwrap_or("text");
    if reject_unsupported_input(tag.as_str(), input_type, &el.attrs, issues) {
        return None;
    }
    let kind = element_kind(tag.as_str(), input_type);
    let surface = element_surface(kind);
    let is_kit = matches!(surface, ElementSurface::Kit);
    let input_ty = (tag == "input").then_some(input_type);
    if let Some(sheet) = ctx.styles
        && !sheet.lenient
    {
        report_unmapped_element_decls(sheet, tag.as_str(), &class_refs, as_host, input_ty, issues);
    }
    let (style_tokens_pre, flex_tracks) = style_chain_for_element_with_tracks(
        ctx.styles,
        tag.as_str(),
        &class_refs,
        as_host,
        input_ty,
    );
    let bound_class_pairs = bound_class_expr_pairs(&el.attrs, hoist);
    let interaction_style_tokens = if is_kit {
        TokenStream::new()
    } else {
        interaction_style_chain_with_bound_classes(
            ctx.styles,
            tag.as_str(),
            &class_refs,
            &bound_class_pairs,
            as_host,
            input_ty,
            &scope_loop(scope),
        )
    };
    let needs_active_id = element_has_active_refinement(
        ctx.styles,
        tag.as_str(),
        &class_refs,
        &bound_class_pairs,
        as_host,
        input_ty,
    );
    let mut img_element_id = None;
    let chain =
        kit_control_chain(el, tag.as_str(), kind, scope, hoist, issues).unwrap_or_else(|| {
            if matches!(surface, ElementSurface::Img) {
                img_element_chain(
                    &el.attrs,
                    scope,
                    hoist,
                    event_attr(&el.attrs, "load"),
                    event_attr(&el.attrs, "error"),
                    &mut img_element_id,
                )
            } else {
                div_tag_baseline(tag.as_str(), kind, input_type, ctx, &class_refs, as_host)
            }
        });
    let (chain, id_attached) = if !is_kit && needs_active_id {
        (
            attach_element_id(
                chain,
                &el.attrs,
                tag.as_str(),
                scope,
                hoist,
                img_element_id.as_deref(),
                true,
            ),
            true,
        )
    } else {
        (chain, false)
    };
    let chain = quote! { #chain #style_tokens_pre #interaction_style_tokens };
    let chain = apply_has_class_styles(chain, el, ctx, scope, hoist, &class_refs);
    Some(PreparedElement {
        tag,
        classes,
        kind,
        surface,
        chain,
        img_element_id,
        id_attached,
        flex_tracks,
    })
}

fn kit_control_chain(
    el: &Element,
    tag: &str,
    kind: ElementKind,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    issues: &mut Vec<AotIssue>,
) -> Option<TokenStream> {
    if !matches!(kind, ElementKind::Button | ElementKind::Switch) {
        return None;
    }
    let id = native_control_id(&el.attrs, tag, scope, hoist);
    let props = native_control_static_tokens(&el.attrs, kind, issues);
    if matches!(kind, ElementKind::Button) {
        Some(quote! { rangular::gpui::kit::button::Button::new(#id) #props })
    } else {
        Some(quote! { rangular::gpui::kit::switch::Switch::new(#id) #props })
    }
}

fn attach_element_id(
    chain: TokenStream,
    attrs: &[Attr],
    tag: &str,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    img_id: Option<&str>,
    needs_id: bool,
) -> TokenStream {
    if let Some(img_id) = img_id {
        let id_lit = Literal::string(img_id);
        return quote! { #chain.id(#id_lit) };
    }
    // Prefer template HTML id so focus handles stay unique across panels.
    // Inside `@for`, namespace with the track key so repeated markup ids do not collide.
    if let Some(html_id) = static_attr_value(attrs, "id") {
        let id_lit = Literal::string(html_id);
        return if scope.loop_item.is_some() {
            quote! { #chain.id(format!("{}-{}", #id_lit, __rangular_track)) }
        } else {
            quote! { #chain.id(#id_lit) }
        };
    }
    if let Some(id) = bound_element_id(attrs, scope, hoist) {
        return quote! { #chain.id(#id) };
    }
    if !needs_id {
        return chain;
    }
    let n = hoist.next_element_id_index();
    let prefix = Literal::string(tag);
    if scope.loop_item.is_some() {
        quote! { #chain.id(format!("rangular-{}-{}-{}", #prefix, #n, __rangular_track)) }
    } else {
        let id_lit = Literal::string(&format!("rangular-{tag}-{n}"));
        quote! { #chain.id(#id_lit) }
    }
}

#[derive(Clone, Copy)]
enum ElementKind {
    Checkbox,
    TextInput,
    ColorInput,
    Img,
    Button,
    Switch,
    Other,
}

fn element_kind(tag: &str, input_type: &str) -> ElementKind {
    if tag.eq_ignore_ascii_case("button") {
        return ElementKind::Button;
    }
    if tag.eq_ignore_ascii_case("switch") {
        return ElementKind::Switch;
    }
    if tag == "img" {
        return ElementKind::Img;
    }
    if tag != "input" {
        return ElementKind::Other;
    }
    match input_type {
        "checkbox" => ElementKind::Checkbox,
        "color" => ElementKind::ColorInput,
        _ => ElementKind::TextInput,
    }
}

/// `[id]="expr"`: the host value, namespaced with the track key inside `@for`.
/// Child ids are scoped under it, so repeated component roots stay distinct.
fn bound_element_id(
    attrs: &[Attr],
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    let ex = hoist.hoist_expr(bound_prop_expr(attrs, "id")?);
    let loop_scope = scope_loop(scope);
    let value = quote! { host.prop_str_scoped(&#ex, #loop_scope) };
    Some(if scope.loop_item.is_some() {
        quote! { format!("{}-{}", #value, __rangular_track) }
    } else {
        value
    })
}

fn native_control_id(
    attrs: &[Attr],
    tag: &str,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> TokenStream {
    if let Some(id) = static_attr_value(attrs, "id") {
        let id = Literal::string(id);
        return if scope.loop_item.is_some() {
            quote! { format!("{}-{}", #id, __rangular_track) }
        } else {
            quote! { #id }
        };
    }
    if let Some(id) = bound_element_id(attrs, scope, hoist) {
        return id;
    }
    let n = hoist.next_element_id_index();
    let prefix = Literal::string(tag);
    if scope.loop_item.is_some() {
        quote! { format!("rangular-{}-{}-{}", #prefix, #n, __rangular_track) }
    } else {
        let id = Literal::string(&format!("rangular-{tag}-{n}"));
        quote! { #id }
    }
}

fn native_control_static_tokens(
    attrs: &[Attr],
    kind: ElementKind,
    issues: &mut Vec<AotIssue>,
) -> TokenStream {
    let mut tokens = Vec::new();
    if has_static_attr(attrs, "disabled") {
        tokens.push(quote! { .disabled(true) });
    }
    if matches!(kind, ElementKind::Button) {
        if has_static_attr(attrs, "loading") {
            tokens.push(quote! { .loading(true) });
        }
        if let Some(label) = static_attr_value(attrs, "label") {
            let label = Literal::string(label);
            tokens.push(quote! { .label(#label) });
        }
        if let Some(icon) = static_attr_value(attrs, "icon") {
            if let Some(icon) = icon_variant(icon) {
                let icon = format_ident!("{icon}");
                tokens.push(quote! {
                    .icon(rangular::gpui::kit::Icon::new(rangular::gpui::kit::IconName::#icon))
                });
            } else {
                issues.push(AotIssue::error(
                    "RANG411",
                    format!("GPUI button has unsupported icon name `{icon}`"),
                ));
            }
        }
        if let Some(size) = static_attr_value(attrs, "size") {
            if let Some(size) = size_variant(size) {
                let size = format_ident!("{size}");
                tokens.push(quote! { .with_size(rangular::gpui::kit::Size::#size) });
            } else {
                issues.push(AotIssue::error(
                    "RANG411",
                    format!("GPUI button has unsupported size `{size}`"),
                ));
            }
        }
    }
    if matches!(kind, ElementKind::Switch) {
        if let Some(label) = static_attr_value(attrs, "label") {
            let label = Literal::string(label);
            tokens.push(quote! { .label(#label) });
        }
        if has_static_attr(attrs, "checked") {
            tokens.push(quote! { .checked(true) });
        }
        if let Some(size) = static_attr_value(attrs, "size") {
            if let Some(size) = size_variant(size) {
                let size = format_ident!("{size}");
                tokens.push(quote! { .with_size(rangular::gpui::kit::Size::#size) });
            } else {
                issues.push(AotIssue::error(
                    "RANG411",
                    format!("GPUI switch has unsupported size `{size}`"),
                ));
            }
        }
    }
    quote! { #(#tokens)* }
}

fn native_control_trait_imports(attrs: &[Attr]) -> TokenStream {
    let has_disabled =
        has_static_attr(attrs, "disabled") || bound_prop_expr(attrs, "disabled").is_some();
    let has_size = has_static_attr(attrs, "size") || bound_prop_expr(attrs, "size").is_some();
    let disableable = has_disabled.then(|| quote! { use rangular::gpui::kit::Disableable; });
    let sizable = has_size.then(|| quote! { use rangular::gpui::kit::Sizable; });
    quote! { #disableable #sizable }
}

fn native_control_element_tokens(
    kind: ElementKind,
    attrs: &[Attr],
    element: TokenStream,
) -> TokenStream {
    if !matches!(kind, ElementKind::Button | ElementKind::Switch) {
        return element;
    }
    let trait_imports = native_control_trait_imports(attrs);
    if trait_imports.is_empty() {
        element
    } else {
        quote! {{
            #trait_imports
            #element
        }}
    }
}

struct ChildAttachCtx<'a> {
    scope: &'a Scope<'a>,
    templates: &'a HashMap<String, Vec<Node>>,
    hoist: &'a mut HoistState,
    ctx: &'a LowerCtx<'a>,
    flex_tracks: Option<&'a [GridTrack]>,
}

fn native_or_div_children(
    kind: ElementKind,
    attrs: &[Attr],
    children: &[Node],
    issues: &mut Vec<AotIssue>,
    attach: &mut ChildAttachCtx<'_>,
    is_img: bool,
) -> TokenStream {
    if is_img {
        return TokenStream::new();
    }
    match kind {
        ElementKind::Switch => {
            if children.iter().any(node_has_content) {
                issues.push(AotIssue::error(
                    "RANG411",
                    "GPUI <switch> does not accept children; use the label attribute",
                ));
            }
            TokenStream::new()
        }
        ElementKind::Button => button_children_tokens(attrs, children, issues, attach),
        _ => lower_child_attach(
            children,
            issues,
            attach.scope,
            attach.templates,
            attach.hoist,
            attach.ctx,
            attach.flex_tracks,
        ),
    }
}

fn node_has_content(node: &Node) -> bool {
    match node {
        Node::Comment(_, _) | Node::Doctype(_) | Node::NgTemplate(_) => false,
        Node::Text(text, _) => !text.trim().is_empty(),
        _ => true,
    }
}

fn button_children_tokens(
    attrs: &[Attr],
    children: &[Node],
    issues: &mut Vec<AotIssue>,
    attach: &mut ChildAttachCtx<'_>,
) -> TokenStream {
    let has_label_attr =
        has_static_attr(attrs, "label") || bound_prop_expr(attrs, "label").is_some();
    let content: Vec<&Node> = children.iter().filter(|n| node_has_content(n)).collect();
    if content.is_empty() {
        return TokenStream::new();
    }
    if has_label_attr {
        issues.push(AotIssue::error(
            "RANG411",
            "GPUI <button> cannot combine a label attribute with child content",
        ));
        return TokenStream::new();
    }
    if content
        .iter()
        .all(|n| matches!(n, Node::Text(_, _) | Node::Interpolation(_, _)))
    {
        return button_label_from_text_nodes(&content, attach.scope, attach.hoist);
    }
    lower_child_attach(
        children,
        issues,
        attach.scope,
        attach.templates,
        attach.hoist,
        attach.ctx,
        attach.flex_tracks,
    )
}

fn button_label_from_text_nodes(
    nodes: &[&Node],
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> TokenStream {
    let loop_scope = scope_loop(scope);
    match nodes {
        [Node::Text(text, _)] => {
            let lit = Literal::string(text.trim());
            quote! { .label(#lit) }
        }
        [Node::Interpolation(expr, _)] => {
            let ex = hoist.hoist_expr(expr);
            quote! { .label(host.prop_str_scoped(&#ex, #loop_scope)) }
        }
        _ => {
            let mut parts = Vec::new();
            for node in nodes {
                if let Node::Text(text, _) = node {
                    let lit = Literal::string(text.trim());
                    parts.push(quote! { String::from(#lit) });
                }
                if let Node::Interpolation(expr, _) = node {
                    let ex = hoist.hoist_expr(expr);
                    parts.push(quote! { host.prop_str_scoped(&#ex, #loop_scope) });
                }
            }
            quote! {
                .label([#(#parts),*].concat())
            }
        }
    }
}

fn has_static_attr(attrs: &[Attr], wanted: &str) -> bool {
    attrs
        .iter()
        .any(|attr| matches!(attr, Attr::Static { name, .. } if name == wanted))
}

fn icon_variant(name: &str) -> Option<&'static str> {
    Some(match name {
        "Check" => "Check",
        "ChevronDown" => "ChevronDown",
        "ChevronLeft" => "ChevronLeft",
        "ChevronRight" => "ChevronRight",
        "ChevronUp" => "ChevronUp",
        "ChevronsUpDown" => "ChevronsUpDown",
        "CircleAlert" => "CircleAlert",
        "CircleX" => "CircleX",
        "Close" => "Close",
        "Copy" => "Copy",
        "Delete" => "Delete",
        "ExternalLink" => "ExternalLink",
        "Github" => "Github",
        "Heart" => "Heart",
        "Loader" => "Loader",
        "Moon" => "Moon",
        "Plus" => "Plus",
        "RefreshCw" => "RefreshCw",
        "Search" => "Search",
        "SortAscending" => "SortAscending",
        "SortDescending" => "SortDescending",
        "Sun" => "Sun",
        "User" => "User",
        _ => return None,
    })
}

fn size_variant(size: &str) -> Option<&'static str> {
    Some(match size {
        "xs" => "XSmall",
        "sm" => "Small",
        "md" => "Medium",
        "lg" => "Large",
        _ => return None,
    })
}

fn img_element_chain(
    attrs: &[Attr],
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    load_event: Option<&Expr>,
    error_event: Option<&Expr>,
    img_element_id: &mut Option<String>,
) -> TokenStream {
    let src_eval = bound_prop_expr(attrs, "src").map_or_else(
        || {
            static_attr_value(attrs, "src").map_or_else(
                || quote! { String::new() },
                |src| {
                    let lit = Literal::string(src);
                    quote! { #lit.to_owned() }
                },
            )
        },
        |src_expr| {
            let ex = hoist.hoist_expr(src_expr);
            let loop_scope = scope_loop(scope);
            quote! { host.prop_str_scoped(&#ex, #loop_scope) }
        },
    );
    let img_lifecycle = load_event.is_some() || error_event.is_some();
    if img_lifecycle {
        let n = hoist.next_element_id_index();
        let id = format!("rangular-img-{n}");
        *img_element_id = Some(id.clone());
        let key_expr = if scope.loop_item.is_some() {
            let prefix = Literal::string(&id);
            quote! { format!("{}-{}", #prefix, __rangular_index) }
        } else {
            let key_lit = Literal::string(&id);
            quote! { #key_lit.to_owned() }
        };
        let loop_scope = scope_loop(scope);
        let load_arg = load_event.map_or_else(
            || quote! { None },
            |expr| {
                let name = Literal::string(&event_handler_name(expr));
                let ex = hoist.hoist_expr(expr);
                quote! { Some((#name, &#ex)) }
            },
        );
        let error_arg = error_event.map_or_else(
            || quote! { None },
            |expr| {
                let name = Literal::string(&event_handler_name(expr));
                let ex = hoist.hoist_expr(expr);
                quote! { Some((#name, &#ex)) }
            },
        );
        quote! {
            {
                // Trim once so lifecycle classification and `gpui::img` agree.
                let __rangular_img_src = #src_eval.trim().to_owned();
                let __rangular_img_key = #key_expr;
                host.emit_img_lifecycle_scoped(
                    __rangular_img_key.as_str(),
                    __rangular_img_src.as_str(),
                    #load_arg,
                    #error_arg,
                    #loop_scope,
                );
                if __rangular_img_src.starts_with("http://")
                    || __rangular_img_src.starts_with("https://")
                {
                    gpui::img(__rangular_img_src)
                } else {
                    gpui::img(std::path::PathBuf::from(__rangular_img_src))
                }
            }
        }
    } else if static_attr_value(attrs, "src").is_none() && bound_prop_expr(attrs, "src").is_none() {
        quote! { gpui::div().flex().flex_col() }
    } else {
        quote! {
            {
                let __rangular_img_src = #src_eval;
                if __rangular_img_src.starts_with("http://")
                    || __rangular_img_src.starts_with("https://")
                {
                    gpui::img(__rangular_img_src)
                } else {
                    gpui::img(std::path::PathBuf::from(__rangular_img_src))
                }
            }
        }
    }
}

fn apply_has_class_styles(
    mut chain: TokenStream,
    el: &Element,
    ctx: &LowerCtx<'_>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    class_refs: &[&str],
) -> TokenStream {
    let Some(sheet) = ctx.styles else {
        return chain;
    };
    let loop_scope_styles = scope_loop(scope);
    for (child_class, decls) in sheet.has_class_rules_for(class_refs) {
        let has_style = style_chain_from_decls(&decls);
        if has_style.is_empty() {
            continue;
        }
        let has_exprs = find_class_binding_exprs(&el.children, child_class);
        if has_exprs.is_empty() {
            continue;
        }
        let mut cond = TokenStream::new();
        for (i, has_expr) in has_exprs.into_iter().enumerate() {
            let ex = hoist.hoist_expr(has_expr);
            if i == 0 {
                cond = quote! { host.eval_truthy_scoped(&#ex, #loop_scope_styles) };
            } else {
                cond = quote! { #cond || host.eval_truthy_scoped(&#ex, #loop_scope_styles) };
            }
        }
        chain = quote! {
            #chain.when(#cond, |el| {
                el #has_style
            })
        };
    }
    chain
}

fn div_tag_baseline(
    tag: &str,
    kind: ElementKind,
    input_type: &str,
    ctx: &LowerCtx<'_>,
    class_refs: &[&str],
    as_host: bool,
) -> TokenStream {
    let mut chain = quote! { gpui::div().flex().flex_col() };
    match tag {
        "tr" => {
            chain = quote! { #chain.flex_row().w_full() };
        }
        "th" | "td" => {
            chain = quote! { #chain.flex_shrink_0() };
        }
        "input" if matches!(kind, ElementKind::ColorInput) => {
            chain = quote! {
                #chain
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .cursor_pointer()
            };
        }
        "input" if matches!(kind, ElementKind::TextInput) => {
            chain = text_input_baseline(&chain, tag, input_type, ctx, class_refs, as_host);
        }
        _ => {}
    }
    chain
}

fn text_input_baseline(
    chain: &TokenStream,
    tag: &str,
    input_type: &str,
    ctx: &LowerCtx<'_>,
    class_refs: &[&str],
    as_host: bool,
) -> TokenStream {
    let fill = width_is_full(ctx.styles, tag, class_refs, as_host, Some(input_type));
    let pad = if style_has_padding(ctx.styles, tag, class_refs, as_host, Some(input_type)) {
        TokenStream::new()
    } else {
        quote! { .px_2().py_1() }
    };
    let font_px =
        style_font_size_px(ctx.styles, tag, class_refs, as_host, Some(input_type)).unwrap_or(14.0);
    let line_px = (font_px * 1.45 * 10.0).round() / 10.0;
    let width = if fill {
        quote! { .w_full() }
    } else {
        quote! {
            .w(gpui::px(224.))
            .min_w(gpui::px(0.))
            .max_w(gpui::px(224.))
        }
    };
    quote! {
        #chain
            .flex_row()
            .items_center()
            .border_1()
            #pad
            #width
            .min_w(gpui::px(0.))
            .overflow_hidden()
            .whitespace_nowrap()
            .line_height(gpui::px(#line_px))
    }
}

fn notify_bound(host_ident: &TokenStream) -> TokenStream {
    quote! {
        if let Some(id) = #host_ident.bound_entity_id() {
            cx.notify(gpui::EntityId::from(id));
        }
    }
}

/// Hoisted handler expressions are moved into `FnOnce` handlers at view scope
/// and cloned inside `@for` bodies where the same binding is shared across `FnMut`
/// loop closures.
fn capture_hoisted_expr(ident: &TokenStream, scope: &Scope<'_>) -> TokenStream {
    if scope.loop_item.is_some() {
        quote! { #ident.clone() }
    } else {
        quote! { #ident }
    }
}

fn capture_host_for_handler(scope: &Scope<'_>) -> TokenStream {
    // View scope: `host` is `&GpuiHost` (must clone). Loop scope: owned per
    // iteration; move into the last capture. Callers that emit several handlers
    // clone for every capture except the last.
    if scope.loop_item.is_some() {
        quote! { host }
    } else {
        quote! { host.clone() }
    }
}

fn click_handler_tokens(
    handler: &str,
    ex: &TokenStream,
    scope: &Scope<'_>,
    disabled_ex: Option<&TokenStream>,
    event_name: &str,
    event_value: &TokenStream,
) -> TokenStream {
    let event_scope = scope_loop_event(scope);
    let owned_captures = event_owned_captures(scope);
    let disabled_guard = disabled_ex.map_or_else(
        || quote! {},
        |dex| {
            quote! {
                if __rangular_host_ev.eval_bool_scoped(&#dex, #event_scope) {
                    return;
                }
            }
        },
    );
    let disabled_clone =
        disabled_ex.map_or_else(|| quote! {}, |dex| quote! { let #dex = #dex.clone(); });
    let ex_capture = capture_hoisted_expr(ex, scope);
    let host_capture = capture_host_for_handler(scope);
    let notify = notify_bound(&quote! { __rangular_host_ev });
    let (ev_pat, value_tokens) = if event_name == "click" {
        (
            quote! { ev },
            quote! {
                {
                    let __p = ev.position();
                    format!("{:.0},{:.0}", f32::from(__p.x), f32::from(__p.y))
                }
            },
        )
    } else {
        (quote! { _ev }, event_value.clone())
    };
    quote! {
        .on_click({
            let __rangular_host_ev = #host_capture;
            let __rangular_ex = #ex_capture;
            #owned_captures
            #disabled_clone
            move |#ev_pat, window, cx| {
                #disabled_guard
                let __rangular_event_value = #value_tokens;
                rangular::gpui::emit_native_event_call_scoped_in(
                    &__rangular_host_ev,
                    #handler,
                    &__rangular_ex,
                    #event_name,
                    __rangular_event_value,
                    #event_scope,
                    window,
                    cx,
                );
                #notify
            }
        })
    }
}

fn empty_event_value() -> TokenStream {
    quote! { String::new() }
}

fn text_input_key_handler(
    handler: &str,
    handler_ex: &TokenStream,
    value_ex: &TokenStream,
    control_id: &TokenStream,
    scope: &Scope<'_>,
    disabled_ex: Option<&TokenStream>,
) -> TokenStream {
    let event_scope = scope_loop_event(scope);
    let owned_captures = event_owned_captures(scope);
    let disabled_guard = disabled_ex.map_or_else(
        || quote! {},
        |dex| {
            quote! {
                if __rangular_host_ev.eval_bool_scoped(&#dex, #event_scope) {
                    return;
                }
            }
        },
    );
    let disabled_clone =
        disabled_ex.map_or_else(|| quote! {}, |dex| quote! { let #dex = #dex.clone(); });
    let handler_capture = capture_hoisted_expr(handler_ex, scope);
    let value_capture = capture_hoisted_expr(value_ex, scope);
    // Two handlers share the loop-owned host: clone for the first, move/clone for the last.
    // `on_mouse_down_out` also needs a host clone when the key handler moves it.
    let host_mouse = quote! { host.clone() };
    let host_out = quote! { host.clone() };
    let host_key = capture_host_for_handler(scope);
    let notify = notify_bound(&quote! { __rangular_host_ev });
    quote! {
        .on_mouse_down(gpui::MouseButton::Left, {
            let __rangular_host_ev = #host_mouse;
            let __rangular_control_id = #control_id;
            move |_ev, window, _cx| {
                // Click = select-all: next edit replaces the field (DOM-like).
                __rangular_host_ev.mark_text_replace(__rangular_control_id.as_str());
                window.request_virtual_keyboard();
            }
        })
        .on_mouse_down_out({
            let __rangular_host_ev = #host_out;
            let __rangular_control_id = #control_id;
            move |_ev, _window, _cx| {
                // Approximate blur: drop replace-all when the user clicks away.
                __rangular_host_ev.clear_text_replace(__rangular_control_id.as_str());
            }
        })
        .on_key_down({
            let __rangular_host_ev = #host_key;
            let __rangular_ex = #handler_capture;
            let __rangular_value_ex = #value_capture;
            let __rangular_control_id = #control_id;
            #owned_captures
            #disabled_clone
            move |ev: &gpui::KeyDownEvent, window, cx| {
                #disabled_guard
                let ks = ev.keystroke.clone().with_simulated_ime();
                if ks.modifiers.platform
                    || (ks.modifiers.control && !ks.modifiers.alt)
                {
                    if ks.modifiers.control && !ks.modifiers.alt && ks.key == "a" {
                        __rangular_host_ev.mark_text_replace(__rangular_control_id.as_str());
                        cx.stop_propagation();
                    }
                    return;
                }
                let mut __rangular_value =
                    __rangular_host_ev.prop_str_scoped(&__rangular_value_ex, #event_scope);
                let replace = __rangular_host_ev.take_text_replace(__rangular_control_id.as_str());
                if replace {
                    if ks.key == "backspace" || ks.key == "delete" {
                        __rangular_value.clear();
                    } else if let Some(ch) = ks.key_char.as_deref() {
                        if ch.chars().all(|c| !c.is_control()) {
                            ch.clone_into(&mut __rangular_value);
                        } else {
                            return;
                        }
                    } else {
                        return;
                    }
                } else if ks.key == "backspace" {
                    __rangular_value.pop();
                } else if let Some(ch) = ks.key_char.as_deref() {
                    if ch.chars().all(|c| !c.is_control()) {
                        __rangular_value.push_str(ch);
                    } else {
                        return;
                    }
                } else {
                    return;
                }
                rangular::gpui::emit_native_event_call_scoped_in(
                    &__rangular_host_ev,
                    #handler,
                    &__rangular_ex,
                    "input",
                    __rangular_value,
                    #event_scope,
                    window,
                    cx,
                );
                #notify
                cx.stop_propagation();
            }
        })
    }
}

fn wire_checked_control_toggle(
    checked_expr: &Expr,
    handler_expr: &Expr,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    disabled_ex: Option<&TokenStream>,
) -> TokenStream {
    let handler = event_handler_name(handler_expr);
    let handler_ex = hoist.hoist_expr(handler_expr);
    let checked_ex = hoist.hoist_expr(checked_expr);
    let event_scope = scope_loop_event(scope);
    let owned_captures = event_owned_captures(scope);
    let disabled_clone =
        disabled_ex.map_or_else(|| quote! {}, |dex| quote! { let #dex = #dex.clone(); });
    let disabled_guard = disabled_ex.map_or_else(
        || quote! {},
        |dex| {
            quote! {
                if __rangular_host_ev.eval_bool_scoped(&#dex, #event_scope) {
                    return;
                }
            }
        },
    );
    let handler_capture = capture_hoisted_expr(&handler_ex, scope);
    let checked_capture = capture_hoisted_expr(&checked_ex, scope);
    let host_capture = capture_host_for_handler(scope);
    let notify = notify_bound(&quote! { __rangular_host_ev });
    quote! {
        .on_click({
            let __rangular_host_ev = #host_capture;
            let __rangular_ex = #handler_capture;
            let __rangular_checked_ex = #checked_capture;
            #owned_captures
            #disabled_clone
            move |_ev, window, cx| {
                #disabled_guard
                let __rangular_next =
                    (!__rangular_host_ev.eval_bool_scoped(&__rangular_checked_ex, #event_scope))
                        .to_string();
                rangular::gpui::emit_native_event_call_scoped_in(
                    &__rangular_host_ev,
                    #handler,
                    &__rangular_ex,
                    "change",
                    __rangular_next,
                    #event_scope,
                    window,
                    cx,
                );
                #notify
            }
        })
    }
}

/// Kit `Switch::on_click` receives the requested checked value (`&bool`).
///
/// Runs every `(change)` / `(click)` expression (banana writeback first when
/// present, then explicit handlers) so `[(checked)]` and `(change)` both fire.
fn wire_switch_toggle(
    handler_exprs: &[&Expr],
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    disabled_ex: Option<&TokenStream>,
) -> TokenStream {
    let event_scope = scope_loop_event(scope);
    let owned_captures = event_owned_captures(scope);
    let disabled_clone =
        disabled_ex.map_or_else(|| quote! {}, |dex| quote! { let #dex = #dex.clone(); });
    let disabled_guard = disabled_ex.map_or_else(
        || quote! {},
        |dex| {
            quote! {
                if __rangular_host_ev.eval_bool_scoped(&#dex, #event_scope) {
                    return;
                }
            }
        },
    );
    let host_capture = capture_host_for_handler(scope);
    let notify = notify_bound(&quote! { __rangular_host_ev });
    let mut banana_first: Vec<&Expr> = Vec::new();
    let mut rest: Vec<&Expr> = Vec::new();
    for expr in handler_exprs {
        if rangular_parser::banana_set_target(expr).is_some() {
            banana_first.push(expr);
        } else {
            rest.push(expr);
        }
    }
    banana_first.extend(rest);
    let multi = banana_first.len() > 1;
    let mut dispatches = Vec::new();
    let mut captures = Vec::new();
    for (i, handler_expr) in banana_first.into_iter().enumerate() {
        let handler = event_handler_name(handler_expr);
        let handler_ex = hoist.hoist_expr(handler_expr);
        let capture = capture_hoisted_expr(&handler_ex, scope);
        let bind = format_ident!("__rangular_sw_ex_{i}");
        captures.push(quote! { let #bind = #capture; });
        let next_value = if multi {
            quote! { __rangular_next.clone() }
        } else {
            quote! { __rangular_next }
        };
        dispatches.push(quote! {
            rangular::gpui::emit_native_event_call_scoped_in(
                &__rangular_host_ev,
                #handler,
                &#bind,
                "change",
                #next_value,
                #event_scope,
                window,
                cx,
            );
        });
    }
    quote! {
        .on_click({
            let __rangular_host_ev = #host_capture;
            #(#captures)*
            #owned_captures
            #disabled_clone
            move |checked: &bool, window, cx| {
                #disabled_guard
                let __rangular_next = checked.to_string();
                #(#dispatches)*
                #notify
            }
        })
    }
}

fn lower_element_attrs(
    attrs: &[Attr],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    disabled_expr: Option<&Expr>,
    kind: ElementKind,
) -> (bool, TokenStream, TokenStream) {
    let mut needs_id = false;
    let mut event_tokens = TokenStream::new();
    let mut prop_tokens = TokenStream::new();
    let disabled_ex = disabled_expr.map(|expr| hoist.hoist_expr(expr));
    let loop_scope = scope_loop(scope);

    needs_id |= wire_kind_controls(
        attrs,
        kind,
        scope,
        hoist,
        disabled_ex.as_ref(),
        &mut event_tokens,
        issues,
    );
    let mut out = AttrBindOut {
        needs_id: false,
        event_tokens: &mut event_tokens,
        prop_tokens: &mut prop_tokens,
    };
    collect_attr_bindings(
        &AttrBindIn {
            attrs,
            scope,
            ctx,
            kind,
            loop_scope: &loop_scope,
            disabled_ex: disabled_ex.as_ref(),
        },
        issues,
        hoist,
        &mut out,
    );
    needs_id |= out.needs_id;
    (needs_id, event_tokens, prop_tokens)
}

struct AttrBindIn<'a> {
    attrs: &'a [Attr],
    scope: &'a Scope<'a>,
    ctx: &'a LowerCtx<'a>,
    kind: ElementKind,
    loop_scope: &'a TokenStream,
    disabled_ex: Option<&'a TokenStream>,
}

struct AttrBindOut<'a> {
    needs_id: bool,
    event_tokens: &'a mut TokenStream,
    prop_tokens: &'a mut TokenStream,
}

fn wire_kind_controls(
    attrs: &[Attr],
    kind: ElementKind,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    disabled_ex: Option<&TokenStream>,
    event_tokens: &mut TokenStream,
    issues: &mut Vec<AotIssue>,
) -> bool {
    let value_expr = bound_prop_expr(attrs, "value");
    let checked_expr = bound_prop_expr(attrs, "checked");
    let input_event = event_attr(attrs, "input");
    let change_event = event_attr(attrs, "change");
    let mut needs_id = false;

    if matches!(kind, ElementKind::TextInput)
        && let (Some(value_expr), Some(handler_expr)) = (value_expr, input_event.or(change_event))
    {
        needs_id = true;
        if let (Some(inp), Some(chg)) = (input_event, change_event)
            && event_handler_name(inp) != event_handler_name(chg)
        {
            issues.push(AotIssue::error(
                "RANG411",
                "GPUI text input cannot wire both (input) and (change); use one event",
            ));
        }
        let handler = event_handler_name(handler_expr);
        let handler_ex = hoist.hoist_expr(handler_expr);
        let value_ex = hoist.hoist_expr(value_expr);
        let n = hoist.next_element_id_index();
        let control_id = if scope.loop_item.is_some() {
            quote! { format!("text-replace-{}-{}", #n, __rangular_index) }
        } else {
            let id_lit = Literal::string(&format!("text-replace-{n}"));
            quote! { String::from(#id_lit) }
        };
        event_tokens.extend(text_input_key_handler(
            &handler,
            &handler_ex,
            &value_ex,
            &control_id,
            scope,
            disabled_ex,
        ));
    }

    if matches!(kind, ElementKind::Switch) {
        let mut switch_handlers = event_attrs(attrs, "change");
        if let Some(click) = event_attr(attrs, "click") {
            switch_handlers.push(click);
        }
        if checked_expr.is_none() && !switch_handlers.is_empty() {
            issues.push(AotIssue::error(
                "RANG411",
                "GPUI switch with (change) or (click) requires [checked] or [(checked)]",
            ));
        } else if checked_expr.is_some() && !switch_handlers.is_empty() {
            needs_id = true;
            event_tokens.extend(wire_switch_toggle(
                &switch_handlers,
                scope,
                hoist,
                disabled_ex,
            ));
        }
    }

    if matches!(kind, ElementKind::Checkbox)
        && let (Some(checked_expr), Some(handler_expr)) =
            (checked_expr, change_event.or(input_event))
    {
        needs_id = true;
        event_tokens.extend(wire_checked_control_toggle(
            checked_expr,
            handler_expr,
            scope,
            hoist,
            disabled_ex,
        ));
    }

    if matches!(kind, ElementKind::ColorInput) {
        needs_id = true;
        let open = Expr::Call {
            callee: Box::new(Expr::Ident("openColorPicker".into())),
            args: Vec::new(),
        };
        let open_ex = hoist.hoist_expr(&open);
        event_tokens.extend(click_handler_tokens(
            "openColorPicker",
            &open_ex,
            scope,
            disabled_ex,
            "click",
            &empty_event_value(),
        ));
    }
    needs_id
}

fn diagnose_unwired_control_event(
    kind: ElementKind,
    attrs: &[Attr],
    name: &str,
    issues: &mut Vec<AotIssue>,
) {
    match kind {
        ElementKind::TextInput if bound_prop_expr(attrs, "value").is_none() => {
            issues.push(AotIssue::error(
                "RANG411",
                format!("GPUI text input ({name}) requires [value] or [(value)]"),
            ));
        }
        ElementKind::Checkbox | ElementKind::Switch
            if bound_prop_expr(attrs, "checked").is_none() =>
        {
            issues.push(AotIssue::error(
                "RANG411",
                format!("GPUI {name} requires [checked] or [(checked)]"),
            ));
        }
        _ => {}
    }
}

fn collect_attr_bindings(
    input: &AttrBindIn<'_>,
    issues: &mut Vec<AotIssue>,
    hoist: &mut HoistState,
    out: &mut AttrBindOut<'_>,
) {
    let AttrBindIn {
        attrs,
        scope,
        ctx,
        kind,
        loop_scope,
        disabled_ex,
    } = *input;
    let empty_value = empty_event_value();
    for attr in attrs {
        match attr {
            Attr::Event { name, expr, .. } | Attr::Output { name, expr, .. } => {
                out.needs_id = true;
                let handler = event_handler_name(expr);
                let ex = hoist.hoist_expr(expr);
                match name.as_str() {
                    "click" => {
                        if !matches!(kind, ElementKind::Switch) {
                            out.event_tokens.extend(click_handler_tokens(
                                &handler,
                                &ex,
                                scope,
                                disabled_ex,
                                "click",
                                &empty_value,
                            ));
                        }
                    }
                    "input" | "change" => {
                        diagnose_unwired_control_event(kind, attrs, name, issues);
                        if matches!(
                            kind,
                            ElementKind::Img | ElementKind::Other | ElementKind::Button
                        ) {
                            out.event_tokens.extend(click_handler_tokens(
                                &handler,
                                &ex,
                                scope,
                                disabled_ex,
                                name,
                                &empty_value,
                            ));
                        }
                    }
                    "load" | "error" | "focus" => {}
                    other => {
                        issues.push(AotIssue::error(
                            "RANG411",
                            format!("GPUI backend does not map event ({other}) yet"),
                        ));
                    }
                }
            }
            Attr::Property { name, expr, .. } | Attr::Input { name, expr, .. } => {
                if name == "title" {
                    out.needs_id = true;
                }
                let mut prop_ctx = PropBindCtx {
                    hoist,
                    loop_scope,
                    disabled_ex,
                    is_img: matches!(kind, ElementKind::Img),
                    is_color_input: matches!(kind, ElementKind::ColorInput),
                    kind,
                    attrs,
                };
                match prop_binding_tokens(name, expr, &mut prop_ctx) {
                    Some(tokens) => out.prop_tokens.extend(tokens),
                    None => {
                        issues.push(AotIssue::error(
                            "RANG411",
                            format!("GPUI backend does not map property binding [{name}] yet"),
                        ));
                    }
                }
            }
            Attr::Class { name, expr, .. } => {
                out.prop_tokens.extend(class_binding_tokens(
                    name, expr, hoist, ctx, loop_scope, issues,
                ));
            }
            Attr::Attribute { name, expr, .. } => {
                out.prop_tokens
                    .extend(data_attribute_tokens(name, expr, hoist, loop_scope));
            }
            Attr::Static { .. } | Attr::Ref { .. } => {}
        }
    }
}

fn data_attribute_tokens(
    name: &str,
    expr: &Expr,
    hoist: &mut HoistState,
    loop_scope: &TokenStream,
) -> Option<TokenStream> {
    let style = match name {
        "data-swatch" => quote! { |el, __rangular_rgb| el.bg(gpui::rgb(__rangular_rgb)) },
        "data-accent" => quote! { |el, __rangular_rgb| el.text_color(gpui::rgb(__rangular_rgb)) },
        _ => return None,
    };
    let ex = hoist.hoist_expr(expr);
    Some(quote! {
        .when_some(
            rangular::aot::parse_style_color(&host.prop_str_scoped(&#ex, #loop_scope)),
            #style,
        )
    })
}

struct PropBindCtx<'a> {
    hoist: &'a mut HoistState,
    loop_scope: &'a TokenStream,
    disabled_ex: Option<&'a TokenStream>,
    is_img: bool,
    is_color_input: bool,
    kind: ElementKind,
    attrs: &'a [Attr],
}

fn prop_binding_tokens(name: &str, expr: &Expr, ctx: &mut PropBindCtx<'_>) -> Option<TokenStream> {
    if matches!(ctx.kind, ElementKind::Button | ElementKind::Switch)
        && let Some(tokens) = native_control_prop_binding_tokens(name, expr, ctx)
    {
        return Some(tokens);
    }
    match name {
        // Handled by `attach_element_id` / `native_control_id`.
        "id" => Some(TokenStream::new()),
        "disabled" => {
            let ex = ctx
                .disabled_ex
                .expect("disabled binding is pre-hoisted when present");
            let loop_scope = ctx.loop_scope;
            if matches!(ctx.kind, ElementKind::Button | ElementKind::Switch) {
                Some(quote! {
                    .disabled(host.eval_bool_scoped(&#ex, #loop_scope))
                })
            } else {
                Some(quote! {
                    .when(host.eval_bool_scoped(&#ex, #loop_scope), |el| el.opacity(0.5))
                })
            }
        }
        "value" if ctx.is_color_input => {
            let ex = ctx.hoist.hoist_expr(expr);
            let loop_scope = ctx.loop_scope;
            Some(quote! {
                .when_some(
                    rangular::aot::parse_style_color(&host.prop_str_scoped(&#ex, #loop_scope)),
                    |el, __rangular_rgb| el.bg(gpui::rgb(__rangular_rgb)),
                )
            })
        }
        "value" => Some(value_binding_tokens(expr, ctx)),
        "placeholder" => Some(placeholder_binding_tokens(expr, ctx)),
        "title" => {
            let ex = ctx.hoist.hoist_expr(expr);
            let loop_scope = ctx.loop_scope;
            Some(quote! {
                .tooltip({
                    let __rangular_title = host.prop_str_scoped(&#ex, #loop_scope);
                    rangular::gpui::title_tooltip(__rangular_title)
                })
            })
        }
        "checked" => {
            let ex = ctx.hoist.hoist_expr(expr);
            let loop_scope = ctx.loop_scope;
            if matches!(ctx.kind, ElementKind::Switch) {
                return Some(quote! {
                    .checked(host.eval_bool_scoped(&#ex, #loop_scope))
                });
            }
            // Bordered square (closer to a native checkbox than emoji ☑/☐).
            Some(quote! {
                .child(
                    gpui::div()
                        .size(gpui::px(14.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(gpui::rgb(0x0043_4651))
                        .rounded(gpui::px(2.))
                        .bg(gpui::rgb(0x002a_2e39))
                        .child(
                            if host.eval_bool_scoped(&#ex, #loop_scope) {
                                "✓"
                            } else {
                                ""
                            },
                        ),
                )
            })
        }
        // `src` is applied on the img element chain; binding is accepted, no prop tokens.
        "src" if ctx.is_img => Some(quote! {}),
        name if name.starts_with("style.") => {
            style_binding_tokens(name, expr, ctx.hoist, ctx.loop_scope)
        }
        _ => None,
    }
}

/// Kit Button/Switch only expose `.tooltip(SharedString)`. GPUI divs use a
/// tooltip builder. Put `[title]` / `title` on a wrapping div via
/// `rangular::gpui::title_tooltip` so every template title uses one helper.
fn kit_title_via_title_tooltip(
    kind: ElementKind,
    attrs: &[Attr],
    element: TokenStream,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> TokenStream {
    if !matches!(kind, ElementKind::Button | ElementKind::Switch) {
        return element;
    }
    let tooltip = if let Some(expr) = bound_prop_expr(attrs, "title") {
        let ex = hoist.hoist_expr(expr);
        let loop_scope = scope_loop(scope);
        quote! {{
            let __rangular_title = host.prop_str_scoped(&#ex, #loop_scope);
            rangular::gpui::title_tooltip(__rangular_title)
        }}
    } else if let Some(title) = static_attr_value(attrs, "title") {
        let title = Literal::string(title);
        quote! { rangular::gpui::title_tooltip(String::from(#title)) }
    } else {
        return element;
    };
    let wrap_id = native_control_id(attrs, "title", scope, hoist);
    // Parent-facing flex growth must live on the wrapper (it becomes the flex item).
    quote! {
        gpui::div()
            .id(#wrap_id)
            .flex()
            .flex_1()
            .tooltip(#tooltip)
            .child(#element)
    }
}

fn native_control_prop_binding_tokens(
    name: &str,
    expr: &Expr,
    ctx: &mut PropBindCtx<'_>,
) -> Option<TokenStream> {
    let loop_scope = ctx.loop_scope;
    match name {
        // Handled by [`kit_title_via_title_tooltip`].
        "title" => Some(TokenStream::new()),
        "loading" if matches!(ctx.kind, ElementKind::Button) => {
            let ex = ctx.hoist.hoist_expr(expr);
            Some(quote! { .loading(host.eval_bool_scoped(&#ex, #loop_scope)) })
        }
        "label" => {
            let ex = ctx.hoist.hoist_expr(expr);
            Some(quote! { .label(host.prop_str_scoped(&#ex, #loop_scope)) })
        }
        "icon" if matches!(ctx.kind, ElementKind::Button) => {
            let ex = ctx.hoist.hoist_expr(expr);
            Some(quote! {
                .when_some(
                    rangular::gpui::icon_name(&host.prop_str_scoped(&#ex, #loop_scope)),
                    |el, icon| el.icon(rangular::gpui::kit::Icon::new(icon)),
                )
            })
        }
        "size" => {
            let ex = ctx.hoist.hoist_expr(expr);
            Some(quote! {
                .when_some(
                    rangular::gpui::control_size(&host.prop_str_scoped(&#ex, #loop_scope)),
                    |el, size| el.with_size(size),
                )
            })
        }
        _ => None,
    }
}

fn value_binding_tokens(expr: &Expr, ctx: &mut PropBindCtx<'_>) -> TokenStream {
    let ex = ctx.hoist.hoist_expr(expr);
    let loop_scope = ctx.loop_scope;
    let ph_ex = bound_prop_expr(ctx.attrs, "placeholder").map(|ph| ctx.hoist.hoist_expr(ph));
    ph_ex.map_or_else(
        || {
            quote! {
                .child(
                    gpui::div()
                        .w_full()
                        .min_w(gpui::px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(host.prop_str_scoped(&#ex, #loop_scope)),
                )
            }
        },
        |ph_ex| {
            quote! {
                .child({
                    let __rangular_value = host.prop_str_scoped(&#ex, #loop_scope);
                    if __rangular_value.is_empty() {
                        gpui::div()
                            .w_full()
                            .min_w(gpui::px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .opacity(0.5)
                            .child(host.prop_str_scoped(&#ph_ex, #loop_scope))
                    } else {
                        gpui::div()
                            .w_full()
                            .min_w(gpui::px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(__rangular_value)
                    }
                })
            }
        },
    )
}

fn placeholder_binding_tokens(expr: &Expr, ctx: &mut PropBindCtx<'_>) -> TokenStream {
    // Folded into `[value]` when both are present.
    if bound_prop_expr(ctx.attrs, "value").is_some() {
        return quote! {};
    }
    let ex = ctx.hoist.hoist_expr(expr);
    let loop_scope = ctx.loop_scope;
    quote! {
        .child(
            gpui::div()
                .opacity(0.5)
                .child(host.prop_str_scoped(&#ex, #loop_scope)),
        )
    }
}

/// Maps supported `[style.*]` bindings. Unsupported property or unit → `None`
/// so the caller reports **RANG411** (no silent drop).
///
/// Lengths: width/height/min/max with bare, `px`, `%` / `percent` / `vw` / `vh`,
/// `em`, `rem` (`em`/`rem` use the same 16px root as SCSS `parse_px`). Color:
/// `[style.color]` / `[style.background]` / `[style.background-color]` (Angular
/// unit suffixes such as `.px` are ignored) via `parse_style_color`.
fn style_binding_tokens(
    name: &str,
    expr: &Expr,
    hoist: &mut HoistState,
    loop_scope: &TokenStream,
) -> Option<TokenStream> {
    let rest = name.strip_prefix("style.").unwrap_or(name);
    let (prop, unit) = match rest.rsplit_once('.') {
        Some((prop, unit)) if !prop.is_empty() && !unit.is_empty() => (prop, Some(unit)),
        _ => (rest, None),
    };
    if matches!(prop, "color" | "background" | "background-color") {
        let method = match prop {
            "color" => "text_color",
            _ => "bg",
        };
        let method_ident = format_ident!("{method}");
        let ex = hoist.hoist_expr(expr);
        return Some(quote! {
            .when_some(
                rangular::aot::parse_style_color(&host.prop_str_scoped(&#ex, #loop_scope)),
                |el, __rangular_rgb| el.#method_ident(gpui::rgb(__rangular_rgb)),
            )
        });
    }
    let method = match prop {
        "width" => "w",
        "height" => "h",
        "min-width" => "min_w",
        "min-height" => "min_h",
        "max-width" => "max_w",
        "max-height" => "max_h",
        _ => return None,
    };
    let method_ident = format_ident!("{method}");
    let ex = hoist.hoist_expr(expr);
    match unit {
        Some("%" | "percent" | "vw" | "vh") => Some(quote! {
            .#method_ident(gpui::relative(
                host.prop_str_scoped(&#ex, #loop_scope)
                    .trim()
                    .trim_end_matches('%')
                    .trim_end_matches("vw")
                    .trim_end_matches("vh")
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.)
                    / 100.,
            ))
        }),
        Some("px") => Some(quote! {
            .#method_ident(gpui::px(
                host.prop_str_scoped(&#ex, #loop_scope)
                    .trim()
                    .trim_end_matches("px")
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.),
            ))
        }),
        Some("em" | "rem") => Some(quote! {
            .#method_ident(gpui::px(rangular::aot::parse_style_em_px(
                &host.prop_str_scoped(&#ex, #loop_scope),
            )))
        }),
        // Bare binding: shared helper avoids clippy::option_if_let_else.
        None => Some(quote! {
            .when_some(
                rangular::aot::parse_style_length(&host.prop_str_scoped(&#ex, #loop_scope)),
                |el, __rangular_len| match __rangular_len {
                    rangular::aot::StyleLength::Relative(f) => el.#method_ident(gpui::relative(f)),
                    rangular::aot::StyleLength::Px(px) => el.#method_ident(gpui::px(px)),
                },
            )
        }),
        Some(_) => None,
    }
}

fn class_binding_tokens(
    name: &str,
    expr: &Expr,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    loop_scope: &TokenStream,
    issues: &mut Vec<AotIssue>,
) -> TokenStream {
    let ex = hoist.hoist_expr(expr);
    if let Some(sheet) = ctx.styles
        && !sheet.lenient
    {
        // Base + pseudo validation (pseudos emit once on the element chain).
        report_unmapped_element_decls(sheet, "", &[name], false, None, issues);
    }
    // Base styles only: interaction refinements are merged once on the element
    // (see `interaction_style_chain_with_bound_classes`) so `.hover` is not set twice.
    let class_style = style_chain_for_element_with_tracks(ctx.styles, "", &[name], false, None).0;
    if class_style.is_empty() {
        quote! {
            .when(host.eval_truthy_scoped(&#ex, #loop_scope), |el| {
                el.font_weight(gpui::FontWeight::BOLD)
            })
        }
    } else {
        quote! {
            .when(host.eval_truthy_scoped(&#ex, #loop_scope), |el| {
                el #class_style
            })
        }
    }
}

fn element_has_active_refinement(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    bound_classes: &[(String, TokenStream)],
    as_host: bool,
    input_type: Option<&str>,
) -> bool {
    let Some(sheet) = sheet else {
        return false;
    };
    let static_active =
        sheet.decls_for_element_pseudo(tag, classes, as_host, input_type, GpuiPseudo::Active);
    if !style_chain_from_decls(&static_active).is_empty() {
        return true;
    }
    bound_classes.iter().any(|(name, _)| {
        let decls =
            sheet.decls_for_element_pseudo("", &[name.as_str()], false, None, GpuiPseudo::Active);
        !style_chain_from_decls(&decls).is_empty()
    })
}

fn interaction_style_chain_with_bound_classes(
    sheet: Option<&GpuiStyleSheet>,
    tag: &str,
    classes: &[&str],
    bound_classes: &[(String, TokenStream)],
    as_host: bool,
    input_type: Option<&str>,
    loop_scope: &TokenStream,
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
        let static_decls =
            sheet.decls_for_element_pseudo(tag, classes, as_host, input_type, pseudo);
        let static_style = style_chain_from_decls(&static_decls);
        // StyleRefinement has no `.when`. Evaluate bound-class flags at paint time and
        // fold them with `if` inside one pseudo setter so static + bound styles merge.
        // End the closure on the last `if` expression (no trailing `style`) so generated
        // code does not trip `clippy::let_and_return` in consumer crates.
        let mut bound_lets = TokenStream::new();
        let mut bound_styles: Vec<(syn::Ident, TokenStream)> = Vec::new();
        for (index, (name, ex)) in bound_classes.iter().enumerate() {
            let decls = sheet.decls_for_element_pseudo("", &[name.as_str()], false, None, pseudo);
            let style = style_chain_from_decls(&decls);
            if style.is_empty() {
                continue;
            }
            let flag = syn::Ident::new(
                &format!("__rangular_{method}_bound_{index}"),
                proc_macro2::Span::call_site(),
            );
            bound_lets.extend(quote! {
                let #flag = host.eval_truthy_scoped(&#ex, #loop_scope);
            });
            bound_styles.push((flag, style));
        }
        if static_style.is_empty() && bound_styles.is_empty() {
            continue;
        }
        let method = syn::Ident::new(method, proc_macro2::Span::call_site());
        if bound_styles.is_empty() {
            out.extend(quote! {
                .#method(|style| {
                    style #static_style
                })
            });
            continue;
        }
        let mut prelude = TokenStream::new();
        if !static_style.is_empty() {
            prelude.extend(quote! {
                let style = style #static_style;
            });
        }
        let (last_flag, last_style) = bound_styles
            .pop()
            .expect("non-empty after bound_styles.is_empty check");
        for (flag, style) in &bound_styles {
            prelude.extend(quote! {
                let style = if #flag {
                    style #style
                } else {
                    style
                };
            });
        }
        out.extend(quote! {
            .#method({
                #bound_lets
                move |style| {
                    #prelude
                    if #last_flag {
                        style #last_style
                    } else {
                        style
                    }
                }
            })
        });
    }
    out
}

fn event_handler_name(expr: &Expr) -> String {
    match expr {
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident(name) => name.clone(),
            _ => "handler".into(),
        },
        Expr::Ident(name) => name.clone(),
        _ => "handler".into(),
    }
}

/// All `[class.name]="expr"` bindings in a subtree (`:has` ORs matching descendants).
fn find_class_binding_exprs<'a>(nodes: &'a [Node], class_name: &str) -> Vec<&'a Expr> {
    let mut out = Vec::new();
    collect_class_binding_exprs(nodes, class_name, &mut out);
    out
}

fn collect_class_binding_exprs<'a>(nodes: &'a [Node], class_name: &str, out: &mut Vec<&'a Expr>) {
    for node in nodes {
        match node {
            Node::Element(el) => {
                for attr in &el.attrs {
                    if let Attr::Class { name, expr, .. } = attr
                        && name == class_name
                    {
                        out.push(expr);
                    }
                }
                collect_class_binding_exprs(&el.children, class_name, out);
            }
            Node::For(block) => collect_class_binding_exprs(&block.body, class_name, out),
            Node::If(block) => {
                collect_class_binding_exprs(&block.then_branch, class_name, out);
                if let Some(else_branch) = block.else_branch.as_ref() {
                    collect_class_binding_exprs(else_branch, class_name, out);
                }
            }
            Node::NgTemplate(t) => collect_class_binding_exprs(&t.body, class_name, out),
            Node::Comment(_, _)
            | Node::Doctype(_)
            | Node::Text(_, _)
            | Node::Interpolation(_, _)
            | Node::Projection(_) => {}
        }
    }
}

/// Attach element children. `@for` is flattened with `.children(...)` so items
/// participate in the parent's grid/flex (a wrapper `flex_col` would steal the layout).
///
/// When `flex_tracks` is set (mixed CSS grid template), each child is wrapped to
/// approximate auto / minmax / 1fr columns under GPUI flex.
fn lower_child_attach(
    nodes: &[Node],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
    flex_tracks: Option<&[GridTrack]>,
) -> TokenStream {
    let mut out = TokenStream::new();
    let mut track_i = 0usize;
    for node in nodes {
        if let Node::For(block) = node {
            if let Some(iter) = lower_for_iter(block, issues, scope, templates, hoist, ctx) {
                out.extend(quote! { .children(#iter) });
            }
            continue;
        }
        let Some(part) = lower_node(node, issues, scope, templates, hoist, ctx, false) else {
            continue;
        };
        let child = if let Some(tracks) = flex_tracks {
            let track = tracks.get(track_i).copied().unwrap_or(GridTrack::Flex);
            track_i = track_i.saturating_add(1);
            wrap_child_for_track(&track, &part)
        } else {
            part
        };
        out.extend(quote! { .child(#child) });
    }
    out
}

fn lower_if(
    block: &IfBlock,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
) -> Option<TokenStream> {
    let cond = hoist.hoist_expr(&block.cond);
    let loop_scope = scope_loop(scope);
    let then_view = lower_nodes(
        &block.then_branch,
        issues,
        scope,
        templates,
        hoist,
        ctx,
        false,
    )?;
    // Emit the branch element directly (no empty wrapper `div`) so a false
    // condition does not reserve flex/layout space.
    if let Some(else_branch) = &block.else_branch {
        let else_view = lower_nodes(else_branch, issues, scope, templates, hoist, ctx, false)?;
        Some(quote! {
            {
                let __rangular_cond = host.eval_truthy_scoped(&#cond, #loop_scope);
                if __rangular_cond {
                    (#then_view).into_any_element()
                } else {
                    (#else_view).into_any_element()
                }
            }
        })
    } else {
        Some(quote! {
            {
                let __rangular_cond = host.eval_truthy_scoped(&#cond, #loop_scope);
                if __rangular_cond {
                    (#then_view).into_any_element()
                } else {
                    gpui::Empty.into_any_element()
                }
            }
        })
    }
}

fn lower_for(
    block: &ForBlock,
    issues: &mut Vec<AotIssue>,
    enclosing: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
) -> Option<TokenStream> {
    // Standalone `@for` (root / `@if` body): keep a width-filling wrapper.
    // Element parents flatten via [`lower_for_iter`] + `.children(...)`.
    let iter = lower_for_iter(block, issues, enclosing, templates, hoist, ctx)?;
    Some(quote! {
        gpui::div().w_full().children(#iter)
    })
}

fn lower_for_iter(
    block: &ForBlock,
    issues: &mut Vec<AotIssue>,
    enclosing: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
) -> Option<TokenStream> {
    let iter = hoist.hoist_expr(&block.iter);
    let enclosing_loop = scope_loop(enclosing);
    let item_name = block.item.as_str();
    let item_ident = format_ident!("{}", item_name);
    let scope = Scope::with_loop_item(item_name);
    // Continue element-id allocation across sibling `@for` bodies so generated
    // keys (text-replace, img lifecycle, focus ids) stay unique for the template.
    let mut body_hoist = HoistState::new();
    body_hoist.next_id = hoist.next_id;
    let body = lower_nodes(
        &block.body,
        issues,
        &scope,
        templates,
        &mut body_hoist,
        ctx,
        false,
    )?;
    hoist.next_id = body_hoist.next_id;
    let body_prelude = body_hoist.prelude();
    let proj_clones = if has_projection(&block.body) {
        let mut clones = Vec::new();
        if has_default_projection(&block.body) {
            clones.push(quote! { let __rangular_projected = __rangular_projected.clone(); });
        }
        for select in collect_projection_selects(&block.body) {
            let stored = format_ident!("__rangular_{}", slot_param_name(ctx, &select));
            clones.push(quote! { let #stored = #stored.clone(); });
        }
        quote! { #(#clones)* }
    } else {
        quote! {}
    };
    let track_bind = block.track.as_ref().map_or_else(
        || {
            // Index keeps sibling element ids unique when items repeat.
            quote! {
                let __rangular_track = __rangular_index.to_string();
            }
        },
        |track| {
            let track_ex = expr_tokens(track);
            let item_loop = scope_loop(&scope);
            quote! {
                let __rangular_track = host.prop_str_scoped(&#track_ex, #item_loop);
            }
        },
    );
    // Evaluate the iterator before the body prelude so body `__rangular_eN`
    // bindings cannot shadow the list expression. Nested loops use the enclosing
    // scope so `$first` / outer item idents resolve on the iterable expression.
    // Collect inside the block so hoisted `__rangular_eN` locals outlive the map
    // closures (a lazy iterator must not escape past those bindings).
    Some(quote! {
        {
            let __rangular_list = host.eval_list_scoped(&#iter, #enclosing_loop);
            let __rangular_count = __rangular_list.len();
            #body_prelude
            __rangular_list
                .into_iter()
                .enumerate()
                .map(|(__rangular_index, #item_ident)| {
                    let host = host.clone();
                    #track_bind
                    #proj_clones
                    #body
                })
                .collect::<Vec<_>>()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::quote;
    use rangular_css::{GpuiStyleSheet, compile_scss_to_gpui, compile_scss_to_gpui_best_effort};
    use rangular_parser::parse;

    #[test]
    fn emits_gpui_button_and_if() {
        let src = r#"
            <p>{{ label }}</p>
            @if (visible) {
              <button type="button" (click)="onClick()">Toggle</button>
            }
        "#;
        let parsed = parse(src, "spike.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "spike_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("gpui::div"));
        assert!(out.code.contains("on_click"));
        assert!(out.code.contains("eval_truthy_scoped"));
        assert!(!out.code.contains("IntoView"));
        assert!(!out.code.contains("view!"));
        assert!(!out.code.contains("Show"));
    }

    #[test]
    fn emits_projection_params() {
        let src = r#"
            <div class="shell">
              <rg-content select="header"></rg-content>
              <rg-content></rg-content>
            </div>
        "#;
        let parsed = parse(src, "shell.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "shell_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("slot_0") && out.code.contains("__rangular_slot_header"),
            "{}",
            out.code
        );
        assert!(
            out.code.contains("children") && out.code.contains("AnyElement"),
            "{}",
            out.code
        );
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("pubheader:") && !compact.contains("pubslot_header:"),
            "Slots fields must be unprefixed (header, not slot_header):\n{}",
            out.code
        );
        assert!(
            compact.contains("slots.header") && !compact.contains("slots.slot_header"),
            "slots entry must forward unprefixed fields:\n{}",
            out.code
        );
        assert!(
            compact.contains("_host:&rangular::aot::GpuiHost"),
            "projection-only shell should not require host reads:\n{}",
            out.code
        );
    }

    #[test]
    fn bound_id_names_divs_controls_and_loop_rows() {
        let src = r#"<div [id]="key" title="Tip"><button [id]="key + '-go'">Go</button></div>
@for (row of rows; track row) { <span [id]="row" (click)="pick(row)">x</span> }"#;
        let parsed = parse(src, "ids.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "ids_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains(".id(host.prop_str_scoped("),
            "div id must come from the host:\n{}",
            out.code
        );
        assert!(
            compact.contains("Button::new(host.prop_str_scoped("),
            "kit control id must come from the host:\n{}",
            out.code
        );
        assert!(
            compact.contains("format!(\"{}-{}\",host.prop_str_scoped("),
            "loop ids keep the track suffix:\n{}",
            out.code
        );
        assert!(!compact.contains("\"rangular-div-"), "{}", out.code);
    }

    #[test]
    fn host_param_is_borrowed_when_bindings_exist() {
        let src = r#"<button type="button" (click)="onClick()">Go</button>"#;
        let parsed = parse(src, "btn.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "btn_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("host:&rangular::aot::GpuiHost"),
            "{}",
            out.code
        );
        assert!(!out.code.contains("#[allow"));
    }

    #[test]
    fn applies_scss_host_styles() {
        let src = r#"<div class="panel"><button type="button">Go</button></div>"#;
        let parsed = parse(src, "styled.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let sheet = compile_scss_to_gpui(
            r"
            :host { padding: 16px; background-color: #1e293b; }
            button { color: #f8fafc; }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "styled_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("rgb"), "{}", out.code);
    }

    #[test]
    fn unmapped_interaction_declarations_report_rang324() {
        let parsed = parse("<div></div>", "interaction.html");
        let sheet = compile_scss_to_gpui("div:hover { overflow-y: scroll; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "interaction_view", Some(&sheet));
        assert!(
            out.issues.iter().any(|issue| issue.code == "RANG324"),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn emits_for_loop() {
        let src = r"
            @for (item of items; track item) {
              <span>{{ item }}</span>
            }
        ";
        let parsed = parse(src, "list.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "list_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("eval_list"));
        assert!(out.code.contains("children"));
    }

    #[test]
    fn event_handler_name_fallbacks() {
        assert_eq!(
            event_handler_name(&Expr::Lit(rangular_expr::Literal::Bool(true))),
            "handler"
        );
        assert_eq!(
            event_handler_name(&Expr::Call {
                callee: Box::new(Expr::Lit(rangular_expr::Literal::Num(1.0))),
                args: Vec::new(),
            }),
            "handler"
        );
        assert_eq!(
            event_handler_name(&Expr::Ident("onClick".into())),
            "onClick"
        );
    }

    #[test]
    fn emit_gpui_tokens_matches_emit_gpui() {
        let parsed = parse("<p>hi</p>", "t.html");
        let tokens = emit_gpui_tokens(&parsed.template, "t_view");
        assert!(tokens.ok(), "{:?}", tokens.issues);
        let printed = crate::print::tokens_to_rust_source(&tokens.tokens);
        let out = emit_gpui(&parsed.template, "t_view");
        assert_eq!(printed, out.code);
    }

    #[test]
    fn style_sheet_errors_abort_emit() {
        let sheet = compile_scss_to_gpui("div { filter: blur(1px); }");
        assert!(!sheet.ok());
        let parsed = parse("<div></div>", "bad.html");
        let out = emit_gpui_tokens_with_styles(&parsed.template, "bad_view", Some(&sheet));
        assert!(!out.ok());
        assert!(out.tokens.is_empty());
    }

    #[test]
    fn empty_and_comment_only_emit_div() {
        let empty = parse("", "e.html");
        let out = emit_gpui(&empty.template, "e_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("gpui::div()"), "{}", out.code);

        let comments = parse("<!-- a --><!-- b -->", "c.html");
        let out = emit_gpui(&comments.template, "c_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("gpui::div()"), "{}", out.code);
    }

    #[test]
    fn doctype_only_is_r401() {
        let parsed = parse("<!DOCTYPE html>", "d.html");
        let out = emit_gpui(&parsed.template, "d_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG401"));
    }

    #[test]
    fn default_only_projection_uses_children_param() {
        let src = "<div><rg-content></rg-content></div>";
        let parsed = parse(src, "def.html");
        let out = emit_gpui(&parsed.template, "def_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("children:implFn(&str,usize,&str)->gpui::AnyElement"),
            "{}",
            out.code
        );
        assert!(out.code.contains("__rangular_projected"));
        assert!(!out.code.contains("slot_"));
    }

    #[test]
    fn named_projection_without_default_omits_children_param() {
        let src = r#"<div><rg-content select="header"></rg-content></div>"#;
        let parsed = parse(src, "named.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "named_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("slot_0:implFn(&str,usize,&str)->gpui::AnyElement"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("pubheader:F") && !compact.contains("pubslot_header:F"),
            "Slots field must be header, not slot_header:\n{}",
            out.code
        );
        assert!(
            !compact.contains("children:implFn(&str,usize,&str)->gpui::AnyElement"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("structNamedSlots") && compact.contains("named_view_slots"),
            "expected named Slots struct entry:\n{}",
            out.code
        );
    }

    #[test]
    fn title_and_placeholder_bindings_emit() {
        let src = r#"<div [title]="label" [placeholder]="seed"></div>"#;
        let parsed = parse(src, "props.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "props_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("rangular::gpui::title_tooltip") && out.code.contains(".tooltip"),
            "title must emit tooltip:\n{}",
            out.code
        );
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("opacity(0.5)") && compact.contains("prop_str_scoped"),
            "placeholder must emit muted child:\n{}",
            out.code
        );
    }

    #[test]
    fn value_with_placeholder_folds_empty_check() {
        let src = r#"<input [value]="text" [placeholder]="hint" (input)="onInput($event)" />"#;
        let parsed = parse(src, "value_ph.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "value_ph_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace([' ', '\n'], "");
        assert!(
            compact.contains("__rangular_value.is_empty()")
                && compact.contains("opacity(0.5)")
                && compact.contains("prop_str_scoped"),
            "value+placeholder must emit empty-check muted placeholder:\n{}",
            out.code
        );
    }

    #[test]
    fn still_unmapped_property_binding_reports_rang411() {
        let src = r#"<div [aria-label]="label"></div>"#;
        let parsed = parse(src, "aria.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "aria_view");
        assert!(!out.ok(), "unmapped props must fail emit: {:?}", out.issues);
        assert!(
            out.issues
                .iter()
                .any(|i| i.code == "RANG411" && i.message.contains("[aria-label]")),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn ng_template_outlet_and_unknown_ref() {
        let src = r#"
            <ng-template #row><span>x</span></ng-template>
            <ng-container [ngTemplateOutlet]="row"></ng-container>
        "#;
        let parsed = parse(src, "outlet.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "outlet_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("\"x\"") || out.code.contains("gpui::div"),
            "{}",
            out.code
        );

        let bad = parse(
            r#"<ng-container [ngTemplateOutlet]="missing"></ng-container>"#,
            "missing.html",
        );
        assert!(bad.ok(), "{:?}", bad.diagnostics);
        let out = emit_gpui(&bad.template, "missing_view");
        assert!(
            !out.ok() && out.issues.iter().any(|i| i.code == "RANG402"),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn input_attrs_events_and_else_branch() {
        let src = r#"
            <input [value]="seed" [disabled]="locked" [checked]="on" [class.active]="on" />
            <button type="button" (click)="onClick()">Go</button>
            <button type="button" (focus)="onFocus()">Focus</button>
            @if (visible) {
              <span>yes</span>
            } @else {
              <span>no</span>
            }
        "#;
        let parsed = parse(src, "attrs.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "attrs_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("border_1"), "{}", out.code);
        assert!(compact.contains("eval_bool_scoped"), "{}", out.code);
        assert!(compact.contains("prop_str_scoped"), "{}", out.code);
        assert!(
            compact.contains("\"✓\"") || out.code.contains('✓'),
            "{}",
            out.code
        );
        assert!(compact.contains("FontWeight::BOLD"), "{}", out.code);
        assert!(compact.contains("__rangular_cond"), "{}", out.code);
        assert!(
            compact.contains("into_any_element") && compact.contains("if__rangular_cond"),
            "{}",
            out.code
        );
    }

    #[test]
    fn if_plain_text_compiles_without_false_wrapper_div() {
        let src = "<div>@if (show) { Hello } @else { Bye }</div>";
        let parsed = parse(src, "if_text.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "if_text_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("Hello"), "{}", out.code);
        assert!(out.code.contains("Bye"), "{}", out.code);
        assert!(out.code.contains("into_any_element"), "{}", out.code);
        assert!(
            !out.code.replace(' ', "").contains("when(!__rangular_cond"),
            "false branch must not use empty when-wrapper:\n{}",
            out.code
        );
    }

    #[test]
    fn style_width_height_bindings_emit_relative_and_px() {
        let pct = parse(r#"<div [style.width.%]="percent"></div>"#, "w.html");
        assert!(pct.ok(), "{:?}", pct.diagnostics);
        let out = emit_gpui(&pct.template, "w_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains(".w(gpui::relative(") || compact.contains("gpui::relative("),
            "{}",
            out.code
        );

        let px = parse(r#"<div [style.height.px]="tall"></div>"#, "h.html");
        assert!(px.ok(), "{:?}", px.diagnostics);
        let out = emit_gpui(&px.template, "h_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains(".h(gpui::px(") || compact.contains("gpui::px("),
            "{}",
            out.code
        );

        let bare = parse(r#"<div [style.width]="percent"></div>"#, "bare.html");
        assert!(bare.ok(), "{:?}", bare.diagnostics);
        let out = emit_gpui(&bare.template, "bare_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("parse_style_length") && out.code.contains("when_some"),
            "bare width must use shared helper + when_some:\n{}",
            out.code
        );
        assert!(
            !out.code.contains("if let Some"),
            "bare width must not emit if-let (clippy::option_if_let_else):\n{}",
            out.code
        );
        assert!(
            !out.code.contains("px(0.)") && !out.code.contains("px(0. )"),
            "bare width must not fake px(0) for parse None:\n{}",
            out.code
        );

        for (attr, needle) in [
            ("[style.min-width.px]=\"m\"", "min_w"),
            ("[style.min-height.px]=\"m\"", "min_h"),
            ("[style.max-width.px]=\"m\"", "max_w"),
            ("[style.max-height.px]=\"m\"", "max_h"),
        ] {
            let src = format!("<div {attr}></div>");
            let parsed = parse(&src, "minmax.html");
            assert!(parsed.ok(), "{attr}: {:?}", parsed.diagnostics);
            let out = emit_gpui(&parsed.template, "minmax_view");
            assert!(out.ok(), "{attr}: {:?}", out.issues);
            assert!(
                out.code.replace(' ', "").contains(needle),
                "{attr}: {}",
                out.code
            );
        }

        let em = parse(r#"<div [style.width.em]="x"></div>"#, "em.html");
        assert!(em.ok(), "{:?}", em.diagnostics);
        let out = emit_gpui(&em.template, "em_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("parse_style_em_px"),
            "style.width.em must use em helper:\n{}",
            out.code
        );

        let rem = parse(r#"<div [style.height.rem]="y"></div>"#, "rem.html");
        assert!(rem.ok(), "{:?}", rem.diagnostics);
        let out = emit_gpui(&rem.template, "rem_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.replace(' ', "").contains(".h(gpui::px("),
            "style.height.rem must emit px:\n{}",
            out.code
        );

        for (label, src) in [
            ("pt", r#"<div [style.height.pt]="x"></div>"#),
            ("opacity", r#"<div [style.opacity]="o"></div>"#),
        ] {
            let parsed = parse(src, &format!("{label}.html"));
            assert!(parsed.ok(), "{label}: {:?}", parsed.diagnostics);
            let out = emit_gpui(&parsed.template, &format!("{label}_view"));
            assert!(
                out.issues.iter().any(|i| i.code == "RANG411"),
                "{label}: unsupported [style.*] must diagnose RANG411: {:?}",
                out.issues
            );
            assert!(!out.ok(), "{label}: {:?}", out.issues);
        }
    }

    #[test]
    fn style_color_background_and_viewport_bindings_emit() {
        let color = parse(r#"<div [style.color]="c"></div>"#, "color.html");
        assert!(color.ok(), "{:?}", color.diagnostics);
        let out = emit_gpui(&color.template, "color_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("text_color") && compact.contains("parse_style_color"),
            "style.color must emit text_color:\n{}",
            out.code
        );

        let color_px = parse(r#"<div [style.color.px]="c"></div>"#, "color_px.html");
        assert!(color_px.ok(), "{:?}", color_px.diagnostics);
        let out = emit_gpui(&color_px.template, "color_px_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("parse_style_color") && out.code.contains("text_color"),
            "style.color.px must ignore unit and emit color:\n{}",
            out.code
        );

        let bg = parse(r#"<div [style.background]="c"></div>"#, "bg.html");
        assert!(bg.ok(), "{:?}", bg.diagnostics);
        let out = emit_gpui(&bg.template, "bg_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("parse_style_color") && out.code.replace(' ', "").contains(".bg("),
            "style.background must emit bg:\n{}",
            out.code
        );

        let bgc = parse(r#"<div [style.background-color]="c"></div>"#, "bgc.html");
        assert!(bgc.ok(), "{:?}", bgc.diagnostics);
        let out = emit_gpui(&bgc.template, "bgc_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("parse_style_color"),
            "style.background-color must emit bg:\n{}",
            out.code
        );

        let vw = parse(r#"<div [style.width.vw]="w"></div>"#, "vw.html");
        assert!(vw.ok(), "{:?}", vw.diagnostics);
        let out = emit_gpui(&vw.template, "vw_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.replace(' ', "").contains(".w(gpui::relative("),
            "style.width.vw must emit relative:\n{}",
            out.code
        );

        let vh = parse(r#"<div [style.height.vh]="h"></div>"#, "vh.html");
        assert!(vh.ok(), "{:?}", vh.diagnostics);
        let out = emit_gpui(&vh.template, "vh_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.replace(' ', "").contains(".h(gpui::relative("),
            "style.height.vh must emit relative:\n{}",
            out.code
        );
    }

    #[test]
    fn for_without_track_uses_item_as_track_key() {
        let src = "@for (item of items) { <span>{{ item }}</span> }";
        let parsed = parse(src, "no_track.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "no_track_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("let__rangular_track=__rangular_index.to_string()"),
            "{}",
            out.code
        );
    }

    #[test]
    fn slots_struct_name_skips_empty_segments() {
        let src = r#"<div><rg-content select="header"></rg-content></div>"#;
        let parsed = parse(src, "slots.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "panel__view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("struct PanelSlots") || out.code.contains("PanelSlots"),
            "{}",
            out.code
        );
    }

    #[test]
    fn three_select_slots_fields_are_unprefixed() {
        let src = r#"
            <div>
              <rg-content select="header"></rg-content>
              <rg-content select="page"></rg-content>
              <rg-content select="footer"></rg-content>
            </div>
        "#;
        let parsed = parse(src, "three.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "shell_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        for field in ["header", "page", "footer"] {
            assert!(
                compact.contains(&format!("pub{field}:F")),
                "expected pub {field}: F in Slots:\n{}",
                out.code
            );
            assert!(
                !compact.contains(&format!("pubslot_{field}:F")),
                "Slots must not use slot_{field}:\n{}",
                out.code
            );
            assert!(
                compact.contains(&format!("slots.{field}")),
                "expected slots.{field} forward:\n{}",
                out.code
            );
        }
        assert!(
            compact.contains("slot_0:")
                && compact.contains("slot_1:")
                && compact.contains("slot_2:"),
            "positional params are index-based slot_N:\n{}",
            out.code
        );
        assert!(
            out.code.contains("#[must_use]"),
            "factories must be #[must_use]:\n{}",
            out.code
        );
    }

    #[test]
    fn slot_select_edge_names_emit_valid_unique_rust() {
        // Digit stems, keywords, reserved children, and normalized collisions.
        // syn::parse_file catches invalid idents; demo-gpui `slot_ident_edges`
        // is the consumer Clippy gate.
        let cases: &[(&str, &[&str])] = &[
            (
                r#"<div><rg-content select="header"></rg-content></div>"#,
                &["pubheader:F", "slot_0:", "slots.header"],
            ),
            (
                r#"<div><rg-content select="123"></rg-content></div>"#,
                &["pubn123:F", "slot_0:", "slots.n123"],
            ),
            (
                r#"<div><rg-content select="type"></rg-content></div>"#,
                &["pubtype_:F", "slot_0:", "slots.type_"],
            ),
            (
                r#"<div><rg-content select="children"></rg-content><rg-content></rg-content></div>"#,
                &[
                    "pubchildren_:F",
                    "pubchildren:F",
                    "slot_0:",
                    "slots.children_",
                    "slots.children",
                ],
            ),
            (
                r#"<div><rg-content select="foo-bar"></rg-content><rg-content select="foo_bar"></rg-content></div>"#,
                &[
                    "pubfoo_bar:F",
                    "pubfoo_bar_2:F",
                    "slot_0:",
                    "slot_1:",
                    "slots.foo_bar",
                    "slots.foo_bar_2",
                ],
            ),
        ];
        for (i, (src, needles)) in cases.iter().enumerate() {
            let parsed = parse(src, &format!("slot_edge_{i}.html"));
            assert!(parsed.ok(), "{i}: {:?}", parsed.diagnostics);
            let out = emit_gpui(&parsed.template, &format!("edge_{i}_view"));
            assert!(out.ok(), "{i}: {:?}", out.issues);
            assert!(
                syn::parse_file(&out.code).is_ok_and(|file| !file.items.is_empty()),
                "{i}: generated Rust failed to parse or had no items:\n{}",
                out.code
            );
            let compact = out.code.replace([' ', '\n'], "");
            for needle in *needles {
                assert!(
                    compact.contains(needle),
                    "{i}: missing `{needle}` in:\n{}",
                    out.code
                );
            }
            assert!(
                !compact.contains("pubslot_"),
                "{i}: Slots must not use shared slot_ field prefix:\n{}",
                out.code
            );
        }
    }

    #[test]
    fn colliding_numeric_slot_params_use_indexes_not_similar_stems() {
        // Selects 123 / n123 / n123_2 must not emit slot_123 / slot_n123 /
        // slot_n123_2 (clippy::similar_names under pedantic).
        let src = r#"
            <div>
              <rg-content select="123"></rg-content>
              <rg-content select="n123"></rg-content>
              <rg-content select="n123_2"></rg-content>
            </div>
        "#;
        let parsed = parse(src, "names.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "names_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace([' ', '\n'], "");
        assert!(
            compact.contains("slot_0:")
                && compact.contains("slot_1:")
                && compact.contains("slot_2:"),
            "positional args must be slot_N:\n{}",
            out.code
        );
        assert!(
            !compact.contains("slot_123:")
                && !compact.contains("slot_n123:")
                && !compact.contains("slot_n123_2:"),
            "must not emit similar stem params:\n{}",
            out.code
        );
        assert!(
            compact.contains("pubn123:F")
                && compact.contains("pubn123_2:F")
                && compact.contains("pubn123_2_2:F")
                && compact.contains("slots.n123")
                && compact.contains("slots.n123_2")
                && compact.contains("slots.n123_2_2"),
            "Slots fields keep select stems with collision suffixes:\n{}",
            out.code
        );
        assert!(
            out.code.contains("#[must_use]"),
            "exported factories need #[must_use]:\n{}",
            out.code
        );
    }

    #[test]
    fn three_numeric_slots_use_n_prefix_without_shared_s_underscore() {
        let src = r#"
            <div>
              <rg-content select="123"></rg-content>
              <rg-content select="234"></rg-content>
              <rg-content select="345"></rg-content>
            </div>
        "#;
        let parsed = parse(src, "three_num.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "three_num_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace([' ', '\n'], "");
        assert!(
            compact.contains("pubn123:F")
                && compact.contains("pubn234:F")
                && compact.contains("pubn345:F"),
            "numeric fields must be n123 style:\n{}",
            out.code
        );
        assert!(
            !compact.contains("pubs_"),
            "must not use s_ field prefix:\n{}",
            out.code
        );
    }

    #[test]
    fn many_slots_omit_wide_positional() {
        let src = r#"
            <div>
              <rg-content select="area1"></rg-content>
              <rg-content select="area2"></rg-content>
              <rg-content select="area3"></rg-content>
              <rg-content select="area4"></rg-content>
              <rg-content select="area5"></rg-content>
              <rg-content select="area6"></rg-content>
              <rg-content select="area7"></rg-content>
            </div>
        "#;
        let parsed = parse(src, "seven.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "seven_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            !out.code.contains("pub fn seven_view<"),
            "7 named slots must omit wide positional:\n{}",
            out.code
        );
        assert!(
            out.code.contains("seven_view_slots"),
            "expected Slots entry:\n{}",
            out.code
        );
        assert!(
            !out.code.contains("clippy::too_many_arguments"),
            "must not paper over arity with a lint allow:\n{}",
            out.code
        );
    }

    #[test]
    fn slot_param_name_falls_back_when_select_missing_from_map() {
        let empty = HashMap::new();
        let ctx = LowerCtx {
            styles: None,
            slot_params: &empty,
        };
        assert_eq!(slot_param_name(&ctx, "missing"), "slot_named");
    }

    #[test]
    fn for_loop_clones_allocated_collision_slot_params() {
        let src = r#"
            <div>
              <rg-content select="foo-bar"></rg-content>
              <rg-content select="foo_bar"></rg-content>
              @for (item of items; track item) {
                <div><rg-content select="foo_bar"></rg-content></div>
              }
            </div>
        "#;
        let parsed = parse(src, "for_collision.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "for_collision_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace([' ', '\n'], "");
        assert!(
            compact.contains("slot_0:") && compact.contains("slot_1:"),
            "positional params must be unique indexes:\n{}",
            out.code
        );
        assert!(
            compact.contains("__rangular_slot_foo_bar_2=__rangular_slot_foo_bar_2.clone()"),
            "for-body clones must use allocated second collision name:\n{}",
            out.code
        );
        assert!(
            compact.contains("__rangular_slot_foo_bar_2("),
            "projection call site must use allocated name:\n{}",
            out.code
        );
    }

    #[test]
    fn for_projection_passes_item_index_and_track() {
        let src = r#"
            @for (item of items; track item) {
              <div id="row"><rg-content></rg-content></div>
            }
        "#;
        let parsed = parse(src, "for_proj.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "for_proj_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains(
                "__rangular_projected(item.as_str(),__rangular_index,__rangular_track.as_str())"
            ),
            "projected factory must receive typed item/index/track:\n{}",
            out.code
        );
        assert!(
            compact.contains("__rangular_track")
                && compact.contains("format!")
                && compact.contains("\"row\""),
            "explicit id must namespace with track key:\n{}",
            out.code
        );
    }

    #[test]
    fn empty_element_children_and_handler_fallbacks() {
        let src = r#"
            <button type="button" (click)="onClick"></button>
            <div><!-- only comment --></div>
        "#;
        let parsed = parse(src, "empty.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "empty_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("gpui::div()"), "{}", out.code);
    }

    #[test]
    fn projection_inside_control_flow_and_template() {
        let src = r#"
            <ng-template #slot><rg-content></rg-content></ng-template>
            @if (show) {
              <div><rg-content select="header"></rg-content></div>
            }
            @for (item of items; track item) {
              <div>
                <rg-content select="header"></rg-content>
                <rg-content></rg-content>
              </div>
            }
        "#;
        let parsed = parse(src, "proj.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "proj_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("slot_header") || out.code.contains("children"));
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("__rangular_projected=__rangular_projected.clone()"),
            "for-body must clone default projection factory:\n{}",
            out.code
        );
        assert!(
            compact.contains("__rangular_slot_header=__rangular_slot_header.clone()"),
            "for-body must clone named projection factory:\n{}",
            out.code
        );
    }

    #[test]
    fn loop_click_disabled_and_class_styles() {
        let src = r#"
            @for (item of items; track item) {
              <button type="button"
                      [disabled]="locked"
                      [class.primary]="on"
                      (click)="onClick(item)"
                      (input)="onInput($event)">
                {{ item }}
              </button>
            }
        "#;
        let parsed = parse(src, "loop.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let sheet = compile_scss_to_gpui(".primary { color: #ffffff; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "loop_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("format!(\"rangular-{}-{}-{}\""),
            "{}",
            out.code
        );
        assert!(compact.contains("__rangular_item_owned"), "{}", out.code);
        assert!(compact.contains("eval_bool_scoped"), "{}", out.code);
        assert!(
            compact.contains("text_color") || compact.contains("rgb"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("rangular::gpui::emit_native_event_call_scoped_in"),
            "{}",
            out.code
        );
    }

    #[test]
    fn for_named_projection_only_clones_named_slot() {
        let src = r#"
            @for (item of items; track item) {
              <div><rg-content select="header"></rg-content>{{ item }}</div>
            }
        "#;
        let parsed = parse(src, "named-for.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "named_for_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("__rangular_slot_header=__rangular_slot_header.clone()"),
            "{}",
            out.code
        );
        assert!(
            !compact.contains("__rangular_projected=__rangular_projected.clone()"),
            "{}",
            out.code
        );
    }

    #[test]
    fn multi_root_host_styles_only_on_wrapper() {
        let src = r"<div class='a'>A</div><div class='b'>B</div>";
        let parsed = parse(src, "multi.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let sheet = compile_scss_to_gpui(":host { padding: 8px; } .a { color: #ffffff; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "multi_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        // Wrapper carries :host padding once; first child keeps class styles only.
        assert!(compact.contains(".p(gpui::px(8"), "{}", out.code);
        let host_pads = compact.matches(".p(gpui::px(8").count();
        assert_eq!(host_pads, 1, "host padding applied twice:\n{}", out.code);
    }

    #[test]
    fn nested_for_uses_enclosing_scope_for_iter() {
        let src = r"
            @for (row of rows; track row) {
              @for (item of items; track item) {
                <span>{{ item }}</span>
              }
            }
        ";
        let parsed = parse(src, "nested.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "nested_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("eval_list_scoped"), "{}", out.code);
        // Inner iterable is evaluated with the outer loop scope (not NONE-only).
        assert!(compact.contains("item_name:Some(\"row\")"), "{}", out.code);
    }

    #[test]
    fn img_load_error_emits_lifecycle_helper() {
        let parsed = parse(
            r#"<img [src]="iconSrc" (load)="onLoad($event)" (error)="onError($event)" />"#,
            "img.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "img_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("emit_img_lifecycle_scoped"),
            "{}",
            out.code
        );
        assert!(compact.contains("\"onLoad\""), "{}", out.code);
        assert!(compact.contains("\"onError\""), "{}", out.code);
        assert!(compact.contains("gpui::img"), "{}", out.code);
        assert!(
            compact.contains("PathBuf::from"),
            "filesystem img src must use PathBuf: {}",
            out.code
        );
    }

    #[test]
    fn change_event_on_button_synthesizes_click() {
        let parsed = parse(
            r#"<button type="button" (change)="onChange()">x</button>"#,
            "change.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "change_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code
                .contains("rangular::gpui::emit_native_event_call_scoped_in"),
            "{}",
            out.code
        );
    }

    #[test]
    fn button_and_switch_use_gpui_kit_controls() {
        let parsed = parse(
            r#"
            <button id="refresh" icon="RefreshCw" size="sm"
                    [loading]="busy" [disabled]="disabled" [title]="hint"
                    (click)="refresh()">Refresh all</button>
            <switch id="used" label="Used" [checked]="used"
                    [disabled]="disabled" (change)="setUsed($event)"></switch>
            "#,
            "kit-controls.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "kit_controls_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("rangular::gpui::kit::button::Button::new"),
            "{}",
            out.code
        );
        assert!(compact.contains("IconName::RefreshCw"), "{}", out.code);
        assert!(
            compact.contains(".with_size(rangular::gpui::kit::Size::Small)"),
            "{}",
            out.code
        );
        assert!(
            compact.contains(".loading(host.eval_bool_scoped"),
            "{}",
            out.code
        );
        assert!(
            compact.contains(".disabled(host.eval_bool_scoped"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("rangular::gpui::title_tooltip"),
            "{}",
            out.code
        );
        assert!(
            !compact.contains(".tooltip(host.prop_str_scoped"),
            "{}",
            out.code
        );
        assert!(
            compact.contains(".label(\"Refreshall\")"),
            "button text children must become .label: {}",
            out.code
        );
        assert!(
            !compact.contains(".child(gpui::div().child(\"Refresh"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("rangular::gpui::kit::switch::Switch::new"),
            "{}",
            out.code
        );
        assert!(
            compact.contains(".checked(host.eval_bool_scoped"),
            "{}",
            out.code
        );
        assert!(compact.contains("checked:&bool"), "{}", out.code);
        assert!(compact.contains("\"change\""), "{}", out.code);
    }

    #[test]
    fn unsupported_static_button_icon_and_size_report_rang411() {
        for src in [
            r#"<button icon="NotAnIcon">x</button>"#,
            r#"<button size="huge">x</button>"#,
        ] {
            let parsed = parse(src, "invalid-control.html");
            let out = emit_gpui(&parsed.template, "invalid_control_view");
            assert!(
                out.issues.iter().any(|issue| issue.code == "RANG411"),
                "{src}: {:?}",
                out.issues
            );
        }
    }

    #[test]
    fn switch_change_requires_a_checked_binding() {
        let parsed = parse(r#"<switch (change)="toggle()"></switch>"#, "switch.html");
        let out = emit_gpui(&parsed.template, "switch_view");
        assert!(
            out.issues.iter().any(|issue| issue.code == "RANG411"),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn switch_rejects_child_content() {
        let parsed = parse(r#"<switch [checked]="on">label</switch>"#, "switch.html");
        let out = emit_gpui(&parsed.template, "switch_children_view");
        assert!(
            out.issues.iter().any(|issue| issue.code == "RANG411"),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn kit_static_props_bound_props_and_label_rules() {
        let parsed = parse(
            r#"
            <button disabled loading label="Go" icon="Search" size="md" title="Tip"></button>
            <button size="xs" icon="Check">{{ caption }} more</button>
            <button [label]="caption" [icon]="iconName" [size]="btnSize"></button>
            <button label="Go">child</button>
            <switch checked label="On" size="lg" [checked]="used"></switch>
            <switch size="huge" [checked]="used"></switch>
            @for (row of rows; track row) {
              <button id="row-go" icon="Plus">Go</button>
            }
            "#,
            "kit-static.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "kit_static_view");
        let compact = out.code.replace([' ', '\n'], "");
        assert!(
            compact.contains(".disabled(true)") && compact.contains(".loading(true)"),
            "{}",
            out.code
        );
        assert!(
            compact.contains(".label(\"Go\")") && compact.contains("IconName::Search"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("Size::Medium")
                && compact.contains("Size::XSmall")
                && compact.contains("Size::Large"),
            "{}",
            out.code
        );
        assert!(
            compact.contains(".label([") && compact.contains("host.prop_str_scoped"),
            "text+interpolation label: {}",
            out.code
        );
        assert!(
            compact.contains(".label(host.prop_str_scoped")
                && compact.contains("rangular::gpui::icon_name")
                && compact.contains("rangular::gpui::control_size"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("rangular::gpui::title_tooltip(String::from"),
            "{}",
            out.code
        );
        assert!(compact.contains(".checked(true)"), "{}", out.code);
        assert!(
            compact.contains("format!(\"{}-{}\",\"row-go\",__rangular_track)"),
            "{}",
            out.code
        );
        assert!(
            out.issues.iter().any(|issue| {
                issue.code == "RANG411"
                    && issue.message.contains("label attribute with child content")
            }),
            "{:?}",
            out.issues
        );
        assert!(
            out.issues.iter().any(|issue| {
                issue.code == "RANG411" && issue.message.contains("unsupported size `huge`")
            }),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn active_refinement_attaches_id_before_active_setter() {
        let parsed = parse("<div class=\"row\"></div>", "active.html");
        let sheet = compile_scss_to_gpui(".row:active { color: #ffffff; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "active_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        let id_at = compact.find(".id(").expect("stateful id");
        let active_at = compact.find(".active(").expect("active refinement");
        assert!(id_at < active_at, "id before active: {}", out.code);
    }

    #[test]
    fn switch_banana_and_explicit_change_both_dispatch() {
        let parsed = parse(
            r#"<switch [(checked)]="used" (change)="commit($event)"></switch>"#,
            "switch-both.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "switch_both_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("\"$bananaSet\"") && out.code.contains("\"commit\""),
            "{}",
            out.code
        );
    }

    #[test]
    fn bound_class_hover_emits_single_hover_setter() {
        let parsed = parse(
            r#"<div class="base" [class.hot]="on"></div>"#,
            "bound-hover.html",
        );
        let sheet = compile_scss_to_gpui(
            ".base:hover { background-color: #ff0000; } .hot:hover { color: #0000ff; }",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "bound_hover_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert_eq!(
            compact.matches(".hover(").count(),
            1,
            "one hover setter: {}",
            out.code
        );
        assert!(
            compact.contains("__rangular_hover_bound_0") && compact.contains("move|style|"),
            "bound hover must use if-flags inside hover, not StyleRefinement::when: {}",
            out.code
        );
        assert!(
            !compact.contains("style.when("),
            "StyleRefinement has no when: {}",
            out.code
        );
        // Closure must end on the `if` expression (no trailing `style`) for clippy::let_and_return.
        assert!(
            compact.contains("if__rangular_hover_bound_0{")
                && !compact.contains("}else{style};style}"),
            "hover body must not let-and-return style: {}",
            out.code
        );
    }

    #[test]
    fn bound_class_only_hover_active_focus_avoid_style_when() {
        let parsed = parse(
            r#"<div [class.darkCard]="dark" [class.loud]="loud"></div>"#,
            "bound-only-hover.html",
        );
        let sheet = compile_scss_to_gpui(
            ".darkCard:hover { background-color: #111111; } \
             .loud:hover { opacity: 0.5; } \
             .loud:active { color: #ffffff; } \
             .darkCard:focus { border-color: #00ff00; }",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "bound_only_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains(".hover(")
                && compact.contains(".active(")
                && compact.contains(".focus("),
            "{}",
            out.code
        );
        assert!(
            compact.contains("__rangular_hover_bound_0")
                && compact.contains("__rangular_hover_bound_1")
                && compact.contains("__rangular_active_bound_1")
                && compact.contains("__rangular_focus_bound_0"),
            "{}",
            out.code
        );
        assert!(
            !compact.contains("style.when(") && !compact.contains("}else{style};style}"),
            "StyleRefinement has no when; no let_and_return: {}",
            out.code
        );
    }

    #[test]
    fn pseudo_z_index_reports_rang324() {
        let parsed = parse("<div class=\"row\"></div>", "zhover.html");
        let sheet = compile_scss_to_gpui(".row:hover { z-index: 10; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "zhover_view", Some(&sheet));
        assert!(
            out.issues.iter().any(|issue| issue.code == "RANG324"),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn kit_nested_comment_keydown_swatch_and_switch_click() {
        let parsed = parse(
            r#"
            <button type="button"><span>nested</span></button>
            <button type="button"><!-- skip -->Go</button>
            <button type="button" (click)="go()" (keydown)="nope()">x</button>
            <button>{{ caption }}</button>
            <switch [checked]="used" (click)="ignored()" (change)="setUsed($event)"></switch>
            <div [attr.data-swatch]="swatch" [attr.data-foo]="x" [attr.data-accent]="accent"></div>
            "#,
            "kit-edges.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "kit_edges_view");
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("nested"), "{}", out.code);
        assert!(compact.contains(".label(\"Go\")"), "{}", out.code);
        assert!(
            compact.contains(".label(host.prop_str_scoped"),
            "{}",
            out.code
        );
        assert!(
            compact.contains("parse_style_color")
                && compact.contains(".bg(gpui::rgb")
                && compact.contains(".text_color(gpui::rgb"),
            "{}",
            out.code
        );
        assert!(
            out.issues.iter().any(|issue| {
                issue.code == "RANG411" && issue.message.contains("does not map event (keydown)")
            }),
            "{:?}",
            out.issues
        );
    }

    #[test]
    fn kit_icon_name_table_covers_known_variants() {
        let icons = [
            "Check",
            "ChevronDown",
            "ChevronLeft",
            "ChevronRight",
            "ChevronUp",
            "ChevronsUpDown",
            "CircleAlert",
            "CircleX",
            "Close",
            "Copy",
            "Delete",
            "ExternalLink",
            "Github",
            "Heart",
            "Loader",
            "Moon",
            "Plus",
            "Search",
            "SortAscending",
            "SortDescending",
            "Sun",
            "User",
        ];
        let src = icons
            .iter()
            .map(|name| format!(r#"<button icon="{name}">x</button>"#))
            .collect::<Vec<_>>()
            .join("\n");
        let parsed = parse(&src, "icons.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "icons_view");
        assert!(out.ok(), "{:?}", out.issues);
        for name in icons {
            assert!(
                out.code.contains(&format!("IconName::{name}")),
                "missing {name}: {}",
                out.code
            );
        }
    }

    #[test]
    fn mapped_interaction_pseudos_do_not_report_rang324() {
        let parsed = parse("<div class=\"row\"></div>", "hover.html");
        let sheet = compile_scss_to_gpui(
            ".row:hover { color: #ffffff; } .row:active { color: #eeeeee; } \
             .row:focus { color: #dddddd; }",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "hover_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            !out.issues.iter().any(|issue| issue.code == "RANG324"),
            "{:?}",
            out.issues
        );
        let compact = out.code.replace(' ', "");
        assert!(compact.contains(".hover"), "{}", out.code);
        assert!(compact.contains(".active"), "{}", out.code);
        assert!(compact.contains(".focus"), "{}", out.code);
    }

    #[test]
    fn banana_text_input_emits_keydown() {
        let parsed = parse(r#"<input type="text" [(value)]="seed" />"#, "banana.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "banana_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("on_key_down"), "{}", out.code);
        assert!(compact.contains("focusable"), "{}", out.code);
        assert!(compact.contains("with_simulated_ime"), "{}", out.code);
        assert!(compact.contains("occlude"), "{}", out.code);
        assert!(compact.contains("\"input\""), "{}", out.code);
    }

    #[test]
    fn text_input_prefers_html_id() {
        let parsed = parse(
            r#"<input id="demo-seed-input" type="text" [(value)]="seed" />"#,
            "seed.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "seed_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("demo-seed-input"),
            "expected HTML id as GPUI element id: {}",
            out.code
        );
    }

    #[test]
    fn checkbox_banana_toggles_on_click() {
        let parsed = parse(
            r#"<input type="checkbox" [(checked)]="on" />"#,
            "check.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "check_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("\"change\""), "{}", out.code);
        assert!(
            out.code.contains('✓') || out.code.contains("border_1"),
            "{}",
            out.code
        );
    }

    #[test]
    fn color_input_opens_picker_not_text_field() {
        let parsed = parse(
            r#"<input type="color" [value]="accent" (input)="onColorInput($event)" />"#,
            "color.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "color_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("openColorPicker"), "{}", out.code);
        assert!(out.code.contains("parse_style_color"), "{}", out.code);
        assert!(
            !out.code.contains("on_key_down"),
            "color well must not be a text field: {}",
            out.code
        );
    }

    #[test]
    fn z_index_wraps_element_in_deferred() {
        let src = r#"<div class="overlay">hi</div>"#;
        let parsed = parse(src, "z.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let sheet = compile_scss_to_gpui(".overlay { position: absolute; z-index: 30; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "z_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("gpui::deferred(") && compact.contains("with_priority(30"),
            "{}",
            out.code
        );
    }

    #[test]
    fn has_selector_applies_subject_styles_from_child_class_binding() {
        let src = r#"
            <div class="color-field">
              <div [class.color-field__palette--open]="paletteOpen">swatches</div>
              <div [class.color-field__palette--open]="otherOpen">more</div>
            </div>
        "#;
        let parsed = parse(src, "has.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .color-field:has(.color-field__palette--open) {
              border-color: #ce422b;
              background: #2a2e39;
            }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let out = emit_gpui_with_styles(&parsed.template, "has_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("border_color") && compact.contains("0x00ce_422b"),
            "expected :has border on subject: {}",
            out.code
        );
        assert!(
            compact.contains("eval_truthy_scoped") && compact.contains("||"),
            "expected when(any matching descendant): {}",
            out.code
        );
    }

    #[test]
    fn img_static_src_swatch_accent_and_flex_tracks() {
        let parsed = parse("<div>   </div>", "ws.html");
        let out = emit_gpui(&parsed.template, "ws_view");
        assert!(out.ok(), "{:?}", out.issues);

        let img_static = parse(r#"<img src="icon.png" />"#, "img-static.html");
        let out = emit_gpui(&img_static.template, "img_static_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("gpui::img"), "{}", out.code);

        let img_empty = parse("<img />", "img-empty.html");
        let out = emit_gpui(&img_empty.template, "img_empty_view");
        assert!(out.ok(), "{:?}", out.issues);

        let img_load = parse(
            r#"<img src="icon.png" (load)="onLoad($event)" />"#,
            "img-load.html",
        );
        let out = emit_gpui(&img_load.template, "img_load_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("emit_img_lifecycle_scoped"),
            "{}",
            out.code
        );

        let img_err = parse(
            r#"<img src="icon.png" (error)="onError($event)" />"#,
            "img-err.html",
        );
        let out = emit_gpui(&img_err.template, "img_err_view");
        assert!(out.ok(), "{:?}", out.issues);

        let swatch = parse(
            r#"<span [attr.data-swatch]="accent" [attr.data-accent]="accent" [class.on]="on">x</span>"#,
            "swatch.html",
        );
        assert!(swatch.ok(), "{:?}", swatch.diagnostics);
        let out = emit_gpui(&swatch.template, "swatch_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("parse_style_color"), "{}", out.code);

        let src = r#"
            <div class="color-field">
              @if (on) {
                <div [class.color-field__palette--open]="paletteOpen">a</div>
              } @else {
                <div [class.color-field__palette--open]="paletteOpen">b</div>
              }
              @for (item of items; track item) {
                <div [class.color-field__palette--open]="paletteOpen">{{ item }}</div>
              }
              <ng-template #tpl>
                <div [class.color-field__palette--open]="paletteOpen">t</div>
              </ng-template>
            </div>
        "#;
        let parsed = parse(src, "has-nested.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .color-field:has(.color-field__palette--open) { color: #ce422b; }
            .tracks {
              display: grid;
              grid-template-columns: auto minmax(0, 1fr);
            }
            ",
        );
        let out = emit_gpui_with_styles(&parsed.template, "has_nested_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);

        let grid = parse(
            r#"<div class="tracks"><span>a</span><span>b</span></div>"#,
            "tracks.html",
        );
        let out = emit_gpui_with_styles(&grid.template, "tracks_view", Some(&sheet));
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("flex_shrink_0") || out.code.contains("flex_1"),
            "{}",
            out.code
        );
    }

    fn mark_class_leaf() -> Node {
        Node::Element(Element {
            tag: "span".into(),
            attrs: vec![Attr::Class {
                name: "mark".into(),
                expr: Expr::Ident("open".into()),
                span: rangular_parser::Span::EMPTY,
            }],
            children: vec![],
            span: rangular_parser::Span::EMPTY,
            self_closing: false,
        })
    }

    #[test]
    fn empty_whitespace_text_is_skipped() {
        let mut issues = Vec::new();
        let mut hoist = HoistState::new();
        let templates = HashMap::new();
        let slot_params = HashMap::new();
        let ctx = LowerCtx {
            styles: None,
            slot_params: &slot_params,
        };
        let scope = Scope::root();
        assert!(
            lower_node(
                &Node::Text("  \n".into(), rangular_parser::Span::EMPTY),
                &mut issues,
                &scope,
                &templates,
                &mut hoist,
                &ctx,
                false,
            )
            .is_none()
        );
    }

    #[test]
    fn find_class_binding_exprs_walks_elements_and_control_flow() {
        let class_leaf = mark_class_leaf();
        let wrapped = Node::Element(Element {
            tag: "div".into(),
            attrs: vec![],
            children: vec![class_leaf.clone()],
            span: rangular_parser::Span::EMPTY,
            self_closing: false,
        });
        assert_eq!(
            find_class_binding_exprs(std::slice::from_ref(&wrapped), "mark").len(),
            1
        );
        // Non-matching class name still walks the element (covers the false `&&` arm).
        assert_eq!(
            find_class_binding_exprs(std::slice::from_ref(&wrapped), "nope").len(),
            0
        );
        assert_eq!(
            find_class_binding_exprs(
                &[
                    class_leaf.clone(),
                    Node::Element(Element {
                        tag: "span".into(),
                        attrs: vec![Attr::Class {
                            name: "mark".into(),
                            expr: Expr::Ident("other".into()),
                            span: rangular_parser::Span::EMPTY,
                        }],
                        children: vec![],
                        span: rangular_parser::Span::EMPTY,
                        self_closing: false,
                    }),
                ],
                "mark"
            )
            .len(),
            2
        );
        assert_eq!(
            find_class_binding_exprs(
                &[Node::For(ForBlock {
                    item: "item".into(),
                    iter: Expr::Ident("items".into()),
                    track: None,
                    body: vec![class_leaf.clone()],
                    span: rangular_parser::Span::EMPTY,
                })],
                "mark"
            )
            .len(),
            1
        );
        assert_eq!(
            find_class_binding_exprs(
                &[Node::If(IfBlock {
                    cond: Expr::Ident("on".into()),
                    then_branch: vec![Node::Text("x".into(), rangular_parser::Span::EMPTY)],
                    else_branch: Some(vec![class_leaf.clone()]),
                    span: rangular_parser::Span::EMPTY,
                })],
                "mark"
            )
            .len(),
            1
        );
        assert_eq!(
            find_class_binding_exprs(
                &[Node::If(IfBlock {
                    cond: Expr::Ident("on".into()),
                    then_branch: vec![class_leaf],
                    else_branch: None,
                    span: rangular_parser::Span::EMPTY,
                })],
                "mark"
            )
            .len(),
            1
        );
    }

    #[test]
    fn find_class_binding_exprs_skips_non_element_nodes() {
        let class_leaf = mark_class_leaf();
        assert_eq!(
            find_class_binding_exprs(
                &[Node::NgTemplate(rangular_parser::NgTemplate {
                    name: "tpl".into(),
                    body: vec![class_leaf],
                    span: rangular_parser::Span::EMPTY,
                })],
                "mark"
            )
            .len(),
            1
        );
        assert_eq!(
            find_class_binding_exprs(
                &[
                    Node::Comment("c".into(), rangular_parser::Span::EMPTY),
                    Node::Doctype(rangular_parser::Span::EMPTY),
                    Node::Text("hi".into(), rangular_parser::Span::EMPTY),
                    Node::Interpolation(Expr::Ident("x".into()), rangular_parser::Span::EMPTY),
                    Node::Projection(Projection {
                        select: None,
                        span: rangular_parser::Span::EMPTY,
                    }),
                ],
                "mark"
            )
            .len(),
            0
        );
    }

    #[test]
    fn apply_has_class_styles_and_input_baselines() {
        let class_leaf = mark_class_leaf();
        let mut sheet = GpuiStyleSheet::default();
        sheet.rules.push(rangular_css::GpuiRule {
            target: rangular_css::GpuiTarget::Has {
                subject_class: "host".into(),
                child_class: "mark".into(),
            },
            pseudo: rangular_css::GpuiPseudo::None,
            decls: vec![],
        });
        sheet.rules.push(rangular_css::GpuiRule {
            target: rangular_css::GpuiTarget::Has {
                subject_class: "host".into(),
                child_class: "nope".into(),
            },
            pseudo: rangular_css::GpuiPseudo::None,
            decls: vec![rangular_css::GpuiDecl {
                property: "color".into(),
                value: "#ce422b".into(),
            }],
        });
        let host_el = Element {
            tag: "div".into(),
            attrs: vec![],
            children: vec![class_leaf],
            span: rangular_parser::Span::EMPTY,
            self_closing: false,
        };
        let mut hoist2 = HoistState::new();
        let empty_slots = HashMap::new();
        let scope = Scope::root();
        let slot_params = HashMap::new();
        let ctx = LowerCtx {
            styles: None,
            slot_params: &slot_params,
        };
        let styled = apply_has_class_styles(
            quote! { gpui::div() },
            &host_el,
            &LowerCtx {
                styles: Some(&sheet),
                slot_params: &empty_slots,
            },
            &scope,
            &mut hoist2,
            &["host"],
        );
        assert!(!styled.is_empty());
        let skip = apply_has_class_styles(
            quote! { gpui::div() },
            &host_el,
            &LowerCtx {
                styles: None,
                slot_params: &empty_slots,
            },
            &scope,
            &mut hoist2,
            &["host"],
        );
        assert!(!skip.is_empty());

        let _ = div_tag_baseline("tr", ElementKind::Other, "", &ctx, &[], false);
        let _ = div_tag_baseline("th", ElementKind::Other, "", &ctx, &[], false);
        let _ = div_tag_baseline("td", ElementKind::Other, "", &ctx, &[], false);

        let padded =
            compile_scss_to_gpui_best_effort("input[type=text] { width: 100%; padding: 4px; }");
        let ctx_pad = LowerCtx {
            styles: Some(&padded),
            slot_params: &empty_slots,
        };
        let filled = text_input_baseline(
            &quote! { gpui::div() },
            "input",
            "text",
            &ctx_pad,
            &[],
            false,
        );
        assert!(filled.to_string().contains("w_full"), "{filled}");
        let unpadded = compile_scss_to_gpui_best_effort("input[type=password] { color: #fff; }");
        let _ = text_input_baseline(
            &quote! { gpui::div() },
            "input",
            "password",
            &LowerCtx {
                styles: Some(&unpadded),
                slot_params: &empty_slots,
            },
            &[],
            false,
        );
        let text_html = parse(
            r#"<input type="text" [value]="name" (input)="onName($event)" />"#,
            "fill.html",
        );
        let out = emit_gpui_with_styles(&text_html.template, "fill_view", Some(&padded));
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("w_full"), "{}", out.code);
    }

    #[test]
    fn table_disabled_computed_and_for_emit() {
        let templates = HashMap::new();
        let slot_params = HashMap::new();
        let ctx = LowerCtx {
            styles: None,
            slot_params: &slot_params,
        };
        let scope = Scope::root();

        let table = parse("<table><tr><th>h</th><td>c</td></tr></table>", "table.html");
        let out = emit_gpui(&table.template, "table_view");
        assert!(out.ok(), "{:?}", out.issues);

        let disabled_text = parse(
            r#"<input [value]="name" (input)="onName($event)" [disabled]="busy" />"#,
            "dis.html",
        );
        let out = emit_gpui(&disabled_text.template, "dis_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("eval_bool_scoped"), "{}", out.code);

        let computed = parse(
            r#"<input [value]="fullName()" (input)="onName($event)" />"#,
            "comp.html",
        );
        let out = emit_gpui(&computed.template, "comp_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("text-replace-") && out.code.contains("mark_text_replace"),
            "{}",
            out.code
        );

        let disabled_check = parse(
            r#"<input type="checkbox" [checked]="on" (change)="toggle()" [disabled]="busy" />"#,
            "dchk.html",
        );
        let out = emit_gpui(&disabled_check.template, "dchk_view");
        assert!(out.ok(), "{:?}", out.issues);

        let list = parse(
            r"<ul>@for (item of items; track item) { <li>{{ item }}</li> }</ul>",
            "for.html",
        );
        let out = emit_gpui(&list.template, "for_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains(".children"), "{}", out.code);

        let mut for_issues = Vec::new();
        let mut for_hoist = HoistState::new();
        let _ = lower_child_attach(
            &[Node::For(ForBlock {
                item: "item".into(),
                iter: Expr::Ident("items".into()),
                track: None,
                body: vec![Node::Doctype(rangular_parser::Span::EMPTY)],
                span: rangular_parser::Span::EMPTY,
            })],
            &mut for_issues,
            &scope,
            &templates,
            &mut for_hoist,
            &ctx,
            None,
        );
    }

    #[test]
    fn password_and_incomplete_input_bindings_report_rang411() {
        let pwd = parse(
            r#"<input type="password" [(value)]="secret" />"#,
            "pwd.html",
        );
        let out = emit_gpui(&pwd.template, "pwd_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));

        let pwd_upper = parse(
            r#"<input type="PASSWORD" [(value)]="secret" />"#,
            "pwd-upper.html",
        );
        let out = emit_gpui(&pwd_upper.template, "pwd_upper_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));

        let pwd_bound = parse(
            r#"<input [type]="kind" [(value)]="secret" />"#,
            "pwd-bound.html",
        );
        let out = emit_gpui(&pwd_bound.template, "pwd_bound_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));

        let input_no_value = parse(r#"<input (input)="onInput($event)" />"#, "noval.html");
        let out = emit_gpui(&input_no_value.template, "noval_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));

        let check_no_checked = parse(
            r#"<input type="checkbox" (change)="toggle()" />"#,
            "nocheck.html",
        );
        let out = emit_gpui(&check_no_checked.template, "nocheck_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));
    }

    #[test]
    fn accent_color_dual_and_readonly_input_emit() {
        let accent_only = parse(r#"<span [attr.data-accent]="accent">x</span>"#, "acc.html");
        let out = emit_gpui(&accent_only.template, "acc_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("host:") && !out.code.contains("_host:"),
            "{}",
            out.code
        );

        let color_static = parse(r#"<input type="color" />"#, "color-static.html");
        let out = emit_gpui(&color_static.template, "color_static_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(
            out.code.contains("host:") && !out.code.contains("_host:"),
            "{}",
            out.code
        );

        let dual = parse(
            r#"<input [(value)]="name" (change)="commit($event)" />"#,
            "dual.html",
        );
        let out = emit_gpui(&dual.template, "dual_view");
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));

        let readonly = parse(r#"<input [value]="name" />"#, "ro.html");
        let out = emit_gpui(&readonly.template, "ro_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains(".id(") && compact.contains("focusable()"),
            "{}",
            out.code
        );
    }

    #[test]
    fn contents_loop_sites_and_bound_class_diagnostics() {
        let contents = compile_scss_to_gpui("div { display: contents; }");
        assert!(contents.ok(), "{:?}", contents.issues);
        let parsed = parse("<div></div>", "contents.html");
        let out = emit_gpui_with_styles(&parsed.template, "contents_view", Some(&contents));
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG324"));

        let loop_img = parse(
            r#"@for (item of items; track item) { <img [src]="item" (load)="onLoad($event)" /> }"#,
            "loop-img.html",
        );
        let out = emit_gpui(&loop_img.template, "loop_img_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("format!") && compact.contains("__rangular_index"),
            "{}",
            out.code
        );

        let loop_text = parse(
            r#"@for (item of items; track item) { <input [(value)]="item" (input)="onName($event)" /> }"#,
            "loop-text.html",
        );
        let out = emit_gpui(&loop_text.template, "loop_text_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("text-replace-")
                && compact.contains("__rangular_index")
                && compact.contains("host.clone()")
                && compact.contains("let__rangular_host_ev=host;")
                && compact.contains("clear_text_replace")
                && compact.contains("on_mouse_down_out"),
            "{}",
            out.code
        );

        let sibling_fors = parse(
            r#"
            @for (a of left; track a) { <input [(value)]="a" (input)="onA($event)" /> }
            @for (b of right; track b) { <input [(value)]="b" (input)="onB($event)" /> }
            "#,
            "sibling-fors.html",
        );
        let out = emit_gpui(&sibling_fors.template, "sibling_fors_view");
        assert!(out.ok(), "{:?}", out.issues);
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("\"text-replace-{}-{}\",0usize")
                && compact.contains("\"text-replace-{}-{}\",2usize"),
            "sibling @for bodies must not reuse text-replace site ids: {}",
            out.code
        );

        let bound_class = compile_scss_to_gpui(".mark { display: contents; }");
        assert!(bound_class.ok(), "{:?}", bound_class.issues);
        let parsed = parse(r#"<span [class.mark]="on">x</span>"#, "bound-class.html");
        let out = emit_gpui_with_styles(&parsed.template, "bound_class_view", Some(&bound_class));
        assert!(!out.ok());
        assert!(out.issues.iter().any(|i| i.code == "RANG324"));
    }
}
