//! GPUI AOT lowering: template AST → GPUI element builders.

use std::collections::HashMap;

use proc_macro2::{Literal, TokenStream};
use quote::{format_ident, quote};
use rangular_css::GpuiStyleSheet;
use rangular_expr::Expr;
use rangular_parser::{
    Attr, Element, ForBlock, IfBlock, Node, Projection, Template, collect_ng_templates,
    collect_projection_selects, has_default_projection, select_param_name, template_outlet_ref,
};

use crate::error::{AotIssue, EmitResult, EmitTokens};
use crate::expr_quote::expr_tokens;
use crate::gpui_style_emit::style_chain_for_reporting;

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
    let scope = Scope::root();
    let mut hoist = HoistState::new();
    let ctx = LowerCtx { styles };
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
    let tokens = wrap_gpui_fn(fn_name, &hoist.prelude(), &body, &template.nodes);
    EmitTokens { tokens, issues }
}

fn wrap_gpui_fn(
    fn_name: &str,
    prelude: &TokenStream,
    body: &TokenStream,
    nodes: &[Node],
) -> TokenStream {
    let ident = format_ident!("{fn_name}");
    let selects = collect_projection_selects(nodes);
    let has_default = has_default_projection(nodes);
    let has_proj = has_projection(nodes);
    // Call sites must `use gpui::prelude::*` (same habit as Leptos `view!` in scope).
    let host_param = if template_uses_host(nodes) {
        quote! { host: &rangular::aot::GpuiHost<H> }
    } else {
        quote! { _host: &rangular::aot::GpuiHost<H> }
    };

    // Projection slots are factories so `@for` / `@if` branches can materialize
    // a fresh `AnyElement` per use (GPUI elements are not `Copy`).
    if selects.is_empty() && has_proj {
        return quote! {
            pub fn #ident<H: rangular::host::Host + 'static>(
                #host_param,
                children: impl Fn() -> gpui::AnyElement + Clone + 'static,
            ) -> impl gpui::IntoElement {
                #prelude
                let __rangular_projected = children;
                #body
            }
        };
    }
    if !selects.is_empty() {
        let mut params = Vec::new();
        let mut lets = Vec::new();
        for select in &selects {
            let pname = format_ident!("{}", select_param_name(select));
            let stored = format_ident!("__rangular_{pname}");
            params.push(quote! { #pname: impl Fn() -> gpui::AnyElement + Clone + 'static });
            lets.push(quote! { let #stored = #pname; });
        }
        if has_default {
            params.push(quote! { children: impl Fn() -> gpui::AnyElement + Clone + 'static });
            lets.push(quote! { let __rangular_projected = children; });
        }
        return quote! {
            pub fn #ident<H: rangular::host::Host + 'static>(
                #host_param,
                #(#params),*
            ) -> impl gpui::IntoElement {
                #prelude
                #(#lets)*
                #body
            }
        };
    }
    quote! {
        pub fn #ident<H: rangular::host::Host + 'static>(
            #host_param,
        ) -> impl gpui::IntoElement {
            #prelude
            #body
        }
    }
}

fn template_uses_host(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Interpolation(_, _) | Node::For(_) | Node::If(_) => true,
        Node::Element(el) => {
            el.attrs.iter().any(|attr| {
                matches!(
                    attr,
                    Attr::Event { .. }
                        | Attr::Output { .. }
                        | Attr::Property { .. }
                        | Attr::Input { .. }
                        | Attr::Class { .. }
                )
            }) || template_uses_host(&el.children)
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
    let host_style = style_chain_for_reporting(ctx.styles, "div", &[], as_host, issues);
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
            let lit = Literal::string(text);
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
        Node::Projection(Projection { select, .. }) => Some(select.as_ref().map_or_else(
            || quote! { __rangular_projected() },
            |sel| {
                let pname = format_ident!("{}", select_param_name(sel));
                let stored = format_ident!("__rangular_{pname}");
                quote! { #stored() }
            },
        )),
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

    let tag = el.tag.as_str();
    let child_parts = lower_children(&el.children, issues, scope, templates, hoist, ctx);
    let classes = static_classes(&el.attrs);
    let class_refs: Vec<&str> = classes.iter().map(String::as_str).collect();

    let mut chain = quote! { gpui::div() };
    chain = quote! { #chain.flex().flex_col() };

    // Tag defaults first, then stylesheet (so SCSS can override defaults).
    match tag {
        "button" => {
            chain = quote! {
                #chain
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .cursor_pointer()
            };
        }
        "input" => {
            chain = quote! { #chain.border_1().px_2().py_1() };
        }
        _ => {}
    }
    let style_tokens = style_chain_for_reporting(ctx.styles, tag, &class_refs, as_host, issues);
    chain = quote! { #chain #style_tokens };

    let disabled_expr = el.attrs.iter().find_map(|attr| match attr {
        Attr::Property { name, expr, .. } | Attr::Input { name, expr, .. }
            if name == "disabled" =>
        {
            Some(expr)
        }
        _ => None,
    });

    let (needs_id, event_tokens, prop_tokens) =
        lower_element_attrs(&el.attrs, issues, scope, hoist, ctx, disabled_expr);
    if needs_id {
        let n = hoist.next_element_id_index();
        let prefix = Literal::string(tag);
        if scope.loop_item.is_some() {
            chain = quote! {
                #chain.id(format!("rangular-{}-{}-{}", #prefix, #n, __rangular_index))
            };
        } else {
            let id_lit = Literal::string(&format!("rangular-{tag}-{n}"));
            chain = quote! { #chain.id(#id_lit) };
        }
    }

    Some(quote! {
        #chain
            #prop_tokens
            #event_tokens
            #(.child(#child_parts))*
    })
}

fn click_handler_tokens(
    handler: &str,
    ex: &TokenStream,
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
    quote! {
        .on_click({
            let __rangular_host_ev = host.clone();
            let __rangular_ex = #ex.clone();
            #owned_captures
            #disabled_clone
            move |_ev, _window, cx| {
                #disabled_guard
                __rangular_host_ev.emit_native_event_call_scoped(
                    #handler,
                    &__rangular_ex,
                    "click",
                    String::new(),
                    #event_scope,
                );
                if let Some(id) = __rangular_host_ev.bound_entity_id() {
                    cx.notify(gpui::EntityId::from(id));
                }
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
) -> (bool, TokenStream, TokenStream) {
    let mut needs_id = false;
    let mut event_tokens = TokenStream::new();
    let mut prop_tokens = TokenStream::new();
    let disabled_ex = disabled_expr.map(|expr| hoist.hoist_expr(expr));
    let loop_scope = scope_loop(scope);
    for attr in attrs {
        match attr {
            Attr::Event { name, expr, .. } | Attr::Output { name, expr, .. } => {
                needs_id = true;
                let handler = event_handler_name(expr);
                let ex = hoist.hoist_expr(expr);
                match name.as_str() {
                    "click" => {
                        event_tokens.extend(click_handler_tokens(
                            &handler,
                            &ex,
                            scope,
                            disabled_ex.as_ref(),
                        ));
                    }
                    "input" | "change" => {
                        issues.push(AotIssue::error(
                            "RANG411",
                            format!(
                                "GPUI backend does not map event ({name}) yet; only (click) is supported"
                            ),
                        ));
                    }
                    other => {
                        issues.push(AotIssue::error(
                            "RANG411",
                            format!("GPUI backend does not map event ({other}) yet"),
                        ));
                    }
                }
            }
            Attr::Property { name, expr, .. } | Attr::Input { name, expr, .. } => {
                if name == "disabled" {
                    // Pre-hoisted with the click guard whenever this attr exists.
                    let ex = disabled_ex
                        .as_ref()
                        .expect("disabled binding is pre-hoisted when present");
                    prop_tokens.extend(quote! {
                        .when(host.eval_bool_scoped(&#ex, #loop_scope), |el| el.opacity(0.5))
                    });
                } else if name == "value" {
                    let ex = hoist.hoist_expr(expr);
                    prop_tokens.extend(quote! {
                        .child(host.prop_str_scoped(&#ex, #loop_scope))
                    });
                } else if name == "checked" {
                    let ex = hoist.hoist_expr(expr);
                    prop_tokens.extend(quote! {
                        .child(
                            if host.eval_bool_scoped(&#ex, #loop_scope) {
                                "☑"
                            } else {
                                "☐"
                            },
                        )
                    });
                }
            }
            Attr::Class { name, expr, .. } => {
                let ex = hoist.hoist_expr(expr);
                let class_name = name.as_str();
                let class_style =
                    style_chain_for_reporting(ctx.styles, "", &[class_name], false, issues);
                if class_style.is_empty() {
                    prop_tokens.extend(quote! {
                        .when(host.eval_truthy_scoped(&#ex, #loop_scope), |el| {
                            el.font_weight(gpui::FontWeight::BOLD)
                        })
                    });
                } else {
                    prop_tokens.extend(quote! {
                        .when(host.eval_truthy_scoped(&#ex, #loop_scope), |el| {
                            el #class_style
                        })
                    });
                }
            }
            Attr::Static { .. } | Attr::Attribute { .. } | Attr::Ref { .. } => {}
        }
    }
    (needs_id, event_tokens, prop_tokens)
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

fn lower_children(
    nodes: &[Node],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
    ctx: &LowerCtx<'_>,
) -> Vec<TokenStream> {
    nodes
        .iter()
        .filter_map(|node| lower_node(node, issues, scope, templates, hoist, ctx, false))
        .collect()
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
    if let Some(else_branch) = &block.else_branch {
        let else_view = lower_nodes(else_branch, issues, scope, templates, hoist, ctx, false)?;
        Some(quote! {
            {
                let __rangular_cond = host.eval_truthy_scoped(&#cond, #loop_scope);
                gpui::div().when(__rangular_cond, |el| {
                    el.child(#then_view)
                }).when(!__rangular_cond, |el| {
                    el.child(#else_view)
                })
            }
        })
    } else {
        Some(quote! {
            gpui::div().when(host.eval_truthy_scoped(&#cond, #loop_scope), |el| {
                el.child(#then_view)
            })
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
    let iter = hoist.hoist_expr(&block.iter);
    let enclosing_loop = scope_loop(enclosing);
    let item_name = block.item.as_str();
    let item_ident = format_ident!("{}", item_name);
    let scope = Scope::with_loop_item(item_name);
    let mut body_hoist = HoistState::new();
    let body = lower_nodes(
        &block.body,
        issues,
        &scope,
        templates,
        &mut body_hoist,
        ctx,
        false,
    )?;
    let body_prelude = body_hoist.prelude();
    let proj_clones = if has_projection(&block.body) {
        let mut clones = Vec::new();
        if has_default_projection(&block.body) {
            clones.push(quote! { let __rangular_projected = __rangular_projected.clone(); });
        }
        for select in collect_projection_selects(&block.body) {
            let stored = format_ident!("__rangular_{}", select_param_name(&select));
            clones.push(quote! { let #stored = #stored.clone(); });
        }
        quote! { #(#clones)* }
    } else {
        quote! {}
    };
    // Evaluate the iterator before the body prelude so body `__rangular_eN`
    // bindings cannot shadow the list expression. Nested loops use the enclosing
    // scope so `$first` / outer item idents resolve on the iterable expression.
    Some(quote! {
        {
            let __rangular_list = host.eval_list_scoped(&#iter, #enclosing_loop);
            let __rangular_count = __rangular_list.len();
            #body_prelude
            gpui::div()
                .flex()
                .flex_col()
                .children(
                    __rangular_list
                        .into_iter()
                        .enumerate()
                        .map(|(__rangular_index, #item_ident)| {
                            let host = host.clone();
                            #proj_clones
                            #body
                        }),
                )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rangular_css::compile_scss_to_gpui;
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
        assert!(out.code.contains("slot_header"), "{}", out.code);
        assert!(
            out.code.contains("children") && out.code.contains("AnyElement"),
            "{}",
            out.code
        );
        let compact = out.code.replace(' ', "");
        assert!(
            compact.contains("_host:&rangular::aot::GpuiHost"),
            "projection-only shell should not require host reads:\n{}",
            out.code
        );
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
            compact.contains("children:implFn()->gpui::AnyElement"),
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
            compact.contains("slot_header:implFn()->gpui::AnyElement"),
            "{}",
            out.code
        );
        assert!(
            !compact.contains("children:implFn()->gpui::AnyElement"),
            "{}",
            out.code
        );
    }

    #[test]
    fn unmapped_property_binding_is_ignored() {
        let src = r#"<div [title]="label" [placeholder]="seed"></div>"#;
        let parsed = parse(src, "props.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "props_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(!out.code.contains("opacity"), "{}", out.code);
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
            <button type="button" (focus)="onFocus()">Bad</button>
            @if (visible) {
              <span>yes</span>
            } @else {
              <span>no</span>
            }
        "#;
        let parsed = parse(src, "attrs.html");
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "attrs_view");
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));
        let compact = out.code.replace(' ', "");
        assert!(compact.contains("border_1"), "{}", out.code);
        assert!(compact.contains("eval_bool_scoped"), "{}", out.code);
        assert!(compact.contains("prop_str_scoped"), "{}", out.code);
        assert!(
            compact.contains("\"☑\"") || out.code.contains("☑"),
            "{}",
            out.code
        );
        assert!(compact.contains("FontWeight::BOLD"), "{}", out.code);
        assert!(compact.contains("__rangular_cond"), "{}", out.code);
        assert!(compact.contains("when(!__rangular_cond"), "{}", out.code);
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
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));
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
            compact.contains("emit_native_event_call_scoped"),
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
    fn change_event_is_r411() {
        let parsed = parse(
            r#"<button type="button" (change)="onChange()">x</button>"#,
            "change.html",
        );
        assert!(parsed.ok(), "{:?}", parsed.diagnostics);
        let out = emit_gpui(&parsed.template, "change_view");
        assert!(out.issues.iter().any(|i| i.code == "RANG411"));
        assert!(
            out.issues
                .iter()
                .any(|i| i.message.contains("change") && i.message.contains("click")),
            "{:?}",
            out.issues
        );
    }
}
