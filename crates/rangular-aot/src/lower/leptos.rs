use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use proc_macro2::{Literal, Punct, Spacing, TokenStream, TokenTree};
use quote::{format_ident, quote};
use rangular_expr::Expr;
use rangular_parser::{
    Attr, Element, ForBlock, IfBlock, Node, Projection, Template, allocate_projection_slot_names,
    collect_ng_templates, collect_projection_selects, has_default_projection, template_outlet_ref,
};

use crate::error::{AotIssue, EmitResult, EmitTokens};
use crate::expr_quote::expr_tokens;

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
    scope.loop_item.map_or_else(
        || quote! { rangular::host::LoopScope::NONE },
        |item| {
            quote! {
                rangular::host::LoopScope {
                    item_name: Some(#item),
                    item_val: Some(__rangular_loop.as_str()),
                    index: Some(__rangular_index),
                    count: Some(__rangular_count),
                }
            }
        },
    )
}

fn scoped_closure_body(scope: &Scope<'_>, invoke: &TokenStream) -> TokenStream {
    scope.loop_item.map_or_else(
        || quote! { move || #invoke },
        |_item| {
            quote! {
                move || {
                    let __rangular_loop = std::sync::Arc::clone(&__rangular_loop_store.get_value());
                    let __rangular_index = __rangular_index;
                    let __rangular_count = __rangular_count;
                    #invoke
                }
            }
        },
    )
}

fn hoist_host_closure(
    hoist: &mut HoistState,
    scope: &Scope<'_>,
    invoke: &TokenStream,
) -> TokenStream {
    let invoke = scoped_closure_body(scope, invoke);
    hoist.hoist_closure(&invoke)
}

fn hoist_event_closure(
    hoist: &mut HoistState,
    scope: &Scope<'_>,
    event_name: &str,
    ev_ty: &TokenStream,
    body: &TokenStream,
) -> TokenStream {
    let ev = if matches!(event_name, "error" | "load") {
        format_ident!("_ev")
    } else {
        format_ident!("ev")
    };
    let closure = scope.loop_item.map_or_else(
        || {
            quote! {
                move |#ev: #ev_ty| {
                    #body
                }
            }
        },
        |_item| {
            quote! {
                move |#ev: #ev_ty| {
                    let __rangular_loop = std::sync::Arc::clone(&__rangular_loop_store.get_value());
                    #body
                }
            }
        },
    );
    hoist.hoist_closure(&closure)
}

#[derive(Clone)]
pub struct HeadComponentPaths {
    pub(crate) title: TokenStream,
    pub(crate) meta: TokenStream,
    pub(crate) link: TokenStream,
}

struct HoistState {
    expr_lets: Vec<TokenStream>,
    closure_lets: Vec<TokenStream>,
    head_mode: bool,
    head_adapter: Option<HeadComponentPaths>,
    seen_head_keys: Rc<RefCell<HashSet<String>>>,
    /// Named select → positional param (`slot_*`), allocated for the whole view.
    slot_params: Rc<HashMap<String, String>>,
}

impl HoistState {
    fn new(head_mode: bool, head_adapter: Option<HeadComponentPaths>) -> Self {
        Self {
            expr_lets: Vec::new(),
            closure_lets: Vec::new(),
            head_mode,
            head_adapter,
            seen_head_keys: Rc::new(RefCell::new(HashSet::new())),
            slot_params: Rc::new(HashMap::new()),
        }
    }

    fn slot_param<'a>(&'a self, select: &str) -> &'a str {
        self.slot_params
            .get(select)
            .map_or("slot_named", String::as_str)
    }

    fn prelude(&self) -> TokenStream {
        let expr_lets = &self.expr_lets;
        let closure_lets = &self.closure_lets;
        quote! {
            #(#expr_lets)*
            #(#closure_lets)*
        }
    }

    fn hoist_expr(&mut self, expr: &Expr) -> TokenStream {
        let n = self.expr_lets.len();
        let id = format_ident!("__rangular_e{n}");
        let init = expr_tokens(expr);
        self.expr_lets.push(quote! {
            let #id: &'static rangular::expr::Expr = Box::leak(Box::new(#init));
        });
        quote! { #id }
    }

    fn hoist_closure(&mut self, closure: &TokenStream) -> TokenStream {
        let n = self.closure_lets.len();
        let id = format_ident!("__rangular_f{n}");
        let closure = closure.clone();
        self.closure_lets.push(quote! {
            let #id = leptos::prelude::StoredValue::new(std::sync::Arc::new({
                let host = __rangular_host.get_value();
                #closure
            }));
        });
        quote! { #id }
    }

    fn hoist_view_closure(&mut self, view: &TokenStream) -> TokenStream {
        let n = self.closure_lets.len();
        let id = format_ident!("__rangular_f{n}");
        self.closure_lets.push(quote! {
            let #id = leptos::prelude::StoredValue::new(std::sync::Arc::new(move || view! { #view }));
        });
        quote! { #id }
    }
}

#[must_use]
pub fn emit_rust(template: &Template, fn_name: &str) -> EmitResult {
    let tokens = emit_rust_tokens(template, fn_name);
    EmitResult {
        code: crate::print::tokens_to_rust_source(&tokens.tokens),
        issues: tokens.issues,
    }
}

#[must_use]
pub fn emit_rust_tokens(template: &Template, fn_name: &str) -> EmitTokens {
    emit_rust_tokens_with_head_mode(template, fn_name, false, None)
}

pub fn emit_rust_tokens_with_head_mode(
    template: &Template,
    fn_name: &str,
    head_mode: bool,
    head_adapter: Option<HeadComponentPaths>,
) -> EmitTokens {
    let mut issues = Vec::new();
    if head_mode
        && template
            .nodes
            .iter()
            .any(|node| matches!(node, Node::Doctype(_)))
    {
        issues.push(AotIssue::error(
            "RANG403",
            "`<!DOCTYPE>` is not supported in head templates",
        ));
        return EmitTokens {
            tokens: proc_macro2::TokenStream::new(),
            issues,
        };
    }
    if template
        .nodes
        .iter()
        .all(|node| matches!(node, Node::Doctype(_)))
    {
        issues.push(AotIssue::error("RANG401", "empty template"));
        return EmitTokens {
            tokens: proc_macro2::TokenStream::new(),
            issues,
        };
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
    let mut hoist = HoistState::new(head_mode, head_adapter);
    hoist.slot_params = Rc::new(slot_params);
    let Some(body) = lower_nodes(&template.nodes, &mut issues, &scope, &templates, &mut hoist)
    else {
        return EmitTokens {
            tokens: proc_macro2::TokenStream::new(),
            issues,
        };
    };
    let prelude = hoist.prelude();
    let ident = format_ident!("{fn_name}");
    let tokens = if slot_names.is_empty() && has_projection(&template.nodes) {
        quote! {
            pub fn #ident<H: rangular::host::Host + 'static>(
                host: rangular::aot::HostCell<H>,
                children: Children,
            ) -> impl IntoView {
                let __rangular_host = leptos::prelude::StoredValue::new(host);
                #prelude
                view! { #body }
            }
        }
    } else if !slot_names.is_empty() {
        let mut params = Vec::new();
        for slot in &slot_names {
            let pname = format_ident!("{}", slot.param);
            params.push(quote! { #pname: Children });
        }
        if has_default {
            params.push(quote! { children: Children });
        }
        quote! {
            pub fn #ident<H: rangular::host::Host + 'static>(
                host: rangular::aot::HostCell<H>,
                #(#params),*
            ) -> impl IntoView {
                let __rangular_host = leptos::prelude::StoredValue::new(host);
                #prelude
                view! { #body }
            }
        }
    } else {
        quote! {
            pub fn #ident<H: rangular::host::Host + 'static>(
                host: rangular::aot::HostCell<H>,
            ) -> impl IntoView {
                let __rangular_host = leptos::prelude::StoredValue::new(host);
                #prelude
                view! { #body }
            }
        }
    };
    EmitTokens { tokens, issues }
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

fn lower_nodes(
    nodes: &[Node],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    if nodes.is_empty() {
        return Some(quote! {});
    }
    let parts: Vec<_> = nodes
        .iter()
        .filter_map(|node| lower_node(node, issues, scope, templates, hoist))
        .collect();
    if parts.is_empty() {
        if nodes
            .iter()
            .all(|n| matches!(n, Node::Comment(_, _) | Node::NgTemplate(_)))
        {
            return Some(quote! {});
        }
        issues.push(AotIssue::error("RANG401", "no lowerable template nodes"));
        return None;
    }
    Some(quote! { #(#parts)* })
}

fn lower_node(
    node: &Node,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    if hoist.head_mode
        && matches!(
            node,
            Node::Text(_, _) | Node::Interpolation(_, _) | Node::Projection(_)
        )
    {
        issues.push(AotIssue::error(
            "RANG403",
            "text, interpolation, and projected content are not supported outside head elements",
        ));
        return None;
    }

    match node {
        Node::Doctype(_) => Some(quote! { <!DOCTYPE html> }),
        Node::Element(el) => lower_element(el, issues, scope, templates, hoist),
        Node::Text(text, _) => {
            let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(quote! { #collapsed })
        }
        Node::Interpolation(expr, _) => {
            let ex = hoist.hoist_expr(expr);
            let loop_scope = scope_loop(scope);
            let read = hoist_host_closure(
                hoist,
                scope,
                &quote! { host.prop_str_scoped(#ex, #loop_scope) },
            );
            Some(quote! { {move || #read.get_value()()} })
        }
        Node::Comment(_, _) | Node::NgTemplate(_) => None,
        Node::Projection(Projection { select, .. }) => select.as_ref().map_or_else(
            || Some(quote! { {children()} }),
            |sel| {
                let pname = format_ident!("{}", hoist.slot_param(sel));
                Some(quote! { {#pname()} })
            },
        ),
        Node::If(block) => lower_if(block, issues, scope, templates, hoist),
        Node::For(block) => lower_for(block, issues, templates, hoist),
    }
}

fn lower_element(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    let head_tag = hoist.head_mode.then(|| el.tag.to_ascii_lowercase());
    if let Some(tag) = &head_tag
        && !matches!(
            tag.as_str(),
            "ng-container" | "title" | "meta" | "link" | "script"
        )
    {
        issues.push(AotIssue::error(
            "RANG403",
            format!("unsupported element `<{}>` in head template", el.tag),
        ));
        return None;
    }
    if let Some(name) = template_outlet_ref(&el.attrs) {
        let Some(body) = templates.get(name) else {
            issues.push(AotIssue::error(
                "RANG401",
                format!("unknown ngTemplateOutlet ref `{name}`"),
            ));
            return None;
        };
        return lower_nodes(body, issues, scope, templates, hoist);
    }
    if el.tag == "ng-container" || head_tag.as_deref() == Some("ng-container") {
        return lower_nodes(&el.children, issues, scope, templates, hoist);
    }
    if let Some(head_tag) = head_tag.as_deref() {
        if head_tag == "title" {
            if let Some(component) = hoist
                .head_adapter
                .as_ref()
                .map(|adapter| adapter.title.clone())
            {
                return lower_head_adapter_title(el, issues, scope, hoist, &component);
            }
            return lower_head_title(el, issues, scope, hoist);
        }
        if head_tag == "meta" {
            if let Some(component) = hoist
                .head_adapter
                .as_ref()
                .map(|adapter| adapter.meta.clone())
            {
                return lower_head_adapter_element(el, issues, scope, hoist, &component, "meta");
            }
            return lower_head_meta(el, issues, scope, hoist);
        }
        if head_tag == "link"
            && let Some(component) = hoist
                .head_adapter
                .as_ref()
                .map(|adapter| adapter.link.clone())
        {
            return lower_head_adapter_element(el, issues, scope, hoist, &component, "link");
        }
        if head_tag == "link"
            && static_attr_value(&el.attrs, "rel").is_some_and(|rel| {
                rel.split_ascii_whitespace()
                    .any(|token| token.eq_ignore_ascii_case("canonical"))
            })
        {
            return lower_head_canonical_link(el, issues, scope, hoist);
        }
        if head_tag == "script" {
            if has_static_attr_value(&el.attrs, "type", "application/ld+json") {
                return lower_head_json_ld(el, issues, scope, hoist);
            }
            return Some(lower_head_script(el, scope, hoist));
        }
    }
    let attrs = lower_attrs(&el.attrs, scope, hoist);
    let children = lower_children(
        &el.children,
        el.self_closing,
        issues,
        scope,
        templates,
        hoist,
    )?;
    if el.tag.contains('-') {
        let tag_lit = el.tag.as_str();
        if el.self_closing {
            Some(quote! {
                <div data-rangular-component=#tag_lit #attrs />
            })
        } else {
            Some(quote! {
                <div data-rangular-component=#tag_lit #attrs>#children</div>
            })
        }
    } else {
        let tag = format_ident!("{}", sanitize_tag(&el.tag));
        if el.self_closing {
            Some(quote! { <#tag #attrs /> })
        } else {
            Some(quote! { <#tag #attrs>#children</#tag> })
        }
    }
}

fn lower_head_title(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    let attrs = lower_attrs(&el.attrs, scope, hoist);
    let text = lower_head_text_content(&el.children, issues, scope, hoist, true)?;
    Some(quote! { <title #attrs>{move || #text}</title> })
}

fn lower_head_adapter_title(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    component: &TokenStream,
) -> Option<TokenStream> {
    let key = head_adapter_key(&el.attrs, issues, &hoist.seen_head_keys).ok()?;
    if el.attrs.iter().any(|attr| {
        !matches!(attr, Attr::Ref { .. })
            && !matches!(
                attr,
                Attr::Static { name, .. } if name.eq_ignore_ascii_case("head-key")
            )
    }) {
        issues.push(AotIssue::error(
            "RANG404",
            "head title attributes other than `head-key` are not supported by the component adapter",
        ));
        return None;
    }

    let text = lower_head_text_content(&el.children, issues, scope, hoist, true)?;
    let key_prop = key.map_or_else(TokenStream::new, |key| quote! { head_key=#key });
    Some(quote! {
        <#component text={move || #text} #key_prop />
    })
}

fn lower_head_adapter_element(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    component: &TokenStream,
    tag: &str,
) -> Option<TokenStream> {
    if !el.children.is_empty() {
        issues.push(AotIssue::error(
            "RANG403",
            format!("head {tag} elements cannot contain child nodes"),
        ));
        return None;
    }

    let key = head_adapter_key(&el.attrs, issues, &hoist.seen_head_keys).ok()?;
    let attrs = lower_head_component_attrs(&el.attrs, issues, scope, hoist, tag)?;
    let key_prop = key.map_or_else(TokenStream::new, |key| quote! { head_key=#key });
    Some(quote! {
        <#component #key_prop #attrs />
    })
}

fn head_adapter_key(
    attrs: &[Attr],
    issues: &mut Vec<AotIssue>,
    seen_keys: &RefCell<HashSet<String>>,
) -> Result<Option<String>, ()> {
    let keys = attrs
        .iter()
        .filter(|attr| match attr {
            Attr::Static { name, .. }
            | Attr::Property { name, .. }
            | Attr::Attribute { name, .. } => name.eq_ignore_ascii_case("head-key"),
            _ => false,
        })
        .collect::<Vec<_>>();
    if keys.len() > 1 {
        issues.push(AotIssue::error(
            "RANG404",
            "a head element can have only one `head-key`",
        ));
        return Err(());
    }
    let Some(key) = keys.first() else {
        return Ok(None);
    };
    match key {
        Attr::Static {
            value: Some(value), ..
        } if !value.trim().is_empty() => {
            if !seen_keys.borrow_mut().insert(value.clone()) {
                issues.push(AotIssue::error(
                    "RANG404",
                    format!("duplicate `head-key` value `{value}` across head elements"),
                ));
                return Err(());
            }
            Ok(Some(value.clone()))
        }
        _ => {
            issues.push(AotIssue::error(
                "RANG404",
                "`head-key` must be a non-empty static attribute",
            ));
            Err(())
        }
    }
}

fn lower_head_component_attrs(
    attrs: &[Attr],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    tag: &str,
) -> Option<TokenStream> {
    let mut tokens = Vec::new();
    for attr in attrs {
        if matches!(attr, Attr::Ref { .. })
            || matches!(
                attr,
                Attr::Static { name, .. }
                    | Attr::Property { name, .. }
                    | Attr::Attribute { name, .. }
                    if name.eq_ignore_ascii_case("head-key")
            )
        {
            continue;
        }
        let Some(name) = head_component_prop_name(attr, tag) else {
            issues.push(AotIssue::error(
                "RANG404",
                format!("unsupported `{tag}` attribute in head component adapter"),
            ));
            return None;
        };
        let prop = format_ident!("{name}");
        let value = match attr {
            Attr::Static {
                value: Some(value), ..
            } => quote! { #prop=#value },
            Attr::Property { expr, .. } | Attr::Attribute { expr, .. } => {
                let expr = hoist.hoist_expr(expr);
                let loop_scope = scope_loop(scope);
                let handler = hoist_host_closure(
                    hoist,
                    scope,
                    &quote! { host.prop_str_scoped(#expr, #loop_scope) },
                );
                quote! { #prop={move || #handler.get_value()()} }
            }
            _ => {
                issues.push(AotIssue::error(
                    "RANG404",
                    format!("unsupported `{tag}` attribute in head component adapter"),
                ));
                return None;
            }
        };
        tokens.push(value);
    }
    Some(quote! { #(#tokens)* })
}

fn head_component_prop_name(attr: &Attr, tag: &str) -> Option<String> {
    let (Attr::Static { name, .. } | Attr::Property { name, .. } | Attr::Attribute { name, .. }) =
        attr
    else {
        return None;
    };
    let name = name.to_ascii_lowercase();
    let supported = match tag {
        "meta" => matches!(
            name.as_str(),
            "charset" | "name" | "property" | "http-equiv" | "http_equiv" | "itemprop" | "content"
        ),
        "link" => matches!(
            name.as_str(),
            "id" | "as"
                | "as_"
                | "crossorigin"
                | "fetchpriority"
                | "href"
                | "hreflang"
                | "imagesizes"
                | "imagesrcset"
                | "integrity"
                | "media"
                | "referrerpolicy"
                | "rel"
                | "sizes"
                | "title"
                | "type"
                | "type_"
                | "blocking"
        ),
        _ => false,
    };
    if !supported {
        return None;
    }
    Some(match name.as_str() {
        "as" => "as_".to_owned(),
        "type" => "type_".to_owned(),
        "http-equiv" => "http_equiv".to_owned(),
        other => other.replace('-', "_"),
    })
}

fn lower_head_meta(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    if !el.children.is_empty() {
        issues.push(AotIssue::error(
            "RANG403",
            "head meta elements cannot contain child nodes",
        ));
        return None;
    }

    let attrs = lower_attrs(&el.attrs, scope, hoist);
    Some(quote! { <meta #attrs /> })
}

fn lower_head_canonical_link(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    if !el.children.is_empty() {
        issues.push(AotIssue::error(
            "RANG403",
            "head link elements cannot contain child nodes",
        ));
        return None;
    }
    let attrs = lower_attrs(&el.attrs, scope, hoist);
    Some(quote! { <link #attrs /> })
}

fn lower_head_json_ld(
    el: &Element,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    let type_attribute_count = el
        .attrs
        .iter()
        .filter(|attr| match attr {
            Attr::Static { name, .. }
            | Attr::Property { name, .. }
            | Attr::Attribute { name, .. }
            | Attr::Input { name, .. } => name.eq_ignore_ascii_case("type"),
            Attr::Class { .. } | Attr::Event { .. } | Attr::Output { .. } | Attr::Ref { .. } => {
                false
            }
        })
        .count();
    if type_attribute_count != 1
        || has_dynamic_attr(&el.attrs, "type")
        || !static_attr_value(&el.attrs, "type")
            .is_some_and(|value| value.eq_ignore_ascii_case("application/ld+json"))
    {
        issues.push(AotIssue::error(
            "RANG403",
            "JSON-LD script elements support only the static type attribute",
        ));
        return None;
    }
    let dynamic_values = el
        .children
        .iter()
        .filter(|node| matches!(node, Node::Interpolation(_, _)))
        .count();
    let has_non_whitespace_text = el
        .children
        .iter()
        .any(|node| matches!(node, Node::Text(text, _) if !text.trim().is_empty()));
    if dynamic_values > 1 || (dynamic_values == 1 && has_non_whitespace_text) {
        issues.push(AotIssue::error(
            "RANG403",
            "dynamic JSON-LD must be supplied as one complete JSON interpolation",
        ));
        return None;
    }
    let json = lower_head_text_content(&el.children, issues, scope, hoist, false)?;
    let attrs = lower_attrs(&el.attrs, scope, hoist);
    Some(quote! {
        <script #attrs>
            {move || {
                let __rangular_json = #json;
                rangular::aot::escape_json_ld(&__rangular_json)
            }}
        </script>
    })
}

fn lower_head_script(el: &Element, scope: &Scope<'_>, hoist: &mut HoistState) -> TokenStream {
    let raw_text = el
        .children
        .iter()
        .filter_map(raw_script_text)
        .collect::<String>();
    let attrs = lower_attrs(&el.attrs, scope, hoist);
    let children = quote! { #raw_text };
    quote! { <script #attrs>#children</script> }
}

const fn raw_script_text(node: &Node) -> Option<&str> {
    match node {
        Node::Text(text, _) => Some(text.as_str()),
        _ => None,
    }
}

fn lower_head_text_content(
    nodes: &[Node],
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
    normalize_whitespace: bool,
) -> Option<TokenStream> {
    let mut format = String::new();
    let mut values = Vec::new();
    let has_expression = nodes
        .iter()
        .any(|node| matches!(node, Node::Interpolation(_, _)));
    for node in nodes {
        match node {
            Node::Text(text, _) => {
                let text = if normalize_whitespace && !has_expression {
                    text.split_whitespace().collect::<Vec<_>>().join(" ")
                } else {
                    text.clone()
                };
                if has_expression {
                    format.push_str(&text.replace('{', "{{").replace('}', "}}"));
                } else {
                    format.push_str(&text);
                }
            }
            Node::Interpolation(expr, _) => {
                format.push_str("{}");
                values.push(lower_head_binding(expr, scope, hoist));
            }
            Node::Comment(_, _) => {}
            _ => {
                issues.push(AotIssue::error(
                    "RANG403",
                    "head title and JSON-LD content support only text and interpolations",
                ));
                return None;
            }
        }
    }
    if !has_expression {
        return Some(quote! { String::from(#format) });
    }
    if let [value] = values.as_slice()
        && format == "{}"
    {
        return Some(value.clone());
    }
    Some(quote! { format!(#format, #(#values),*) })
}

fn lower_head_binding(expr: &Expr, scope: &Scope<'_>, hoist: &mut HoistState) -> TokenStream {
    let expr = hoist.hoist_expr(expr);
    let loop_scope = scope_loop(scope);
    let value = hoist_host_closure(
        hoist,
        scope,
        &quote! { host.prop_str_scoped(#expr, #loop_scope) },
    );
    quote! { #value.get_value()() }
}

fn static_attr_value<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a str> {
    attrs.iter().find_map(|attr| match attr {
        Attr::Static {
            name: attr_name,
            value: Some(value),
            ..
        } if attr_name.eq_ignore_ascii_case(name) => Some(value.as_str()),
        _ => None,
    })
}

fn has_static_attr_value(attrs: &[Attr], name: &str, value: &str) -> bool {
    attrs.iter().any(|attr| {
        matches!(
            attr,
            Attr::Static {
                name: attr_name,
                value: Some(attr_value),
                ..
            } if attr_name.eq_ignore_ascii_case(name)
                && attr_value.eq_ignore_ascii_case(value)
        )
    })
}

fn has_dynamic_attr(attrs: &[Attr], name: &str) -> bool {
    attrs.iter().any(|attr| {
        matches!(
            attr,
            Attr::Property { name: attr_name, .. } | Attr::Attribute { name: attr_name, .. }
                if attr_name.eq_ignore_ascii_case(name)
        )
    })
}

fn lower_children(
    children: &[Node],
    self_closing: bool,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    if self_closing {
        return Some(quote! {});
    }
    lower_nodes(children, issues, scope, templates, hoist)
}

fn lower_attrs(attrs: &[Attr], scope: &Scope<'_>, hoist: &mut HoistState) -> TokenStream {
    let mut tokens = Vec::new();
    for attr in attrs {
        if matches!(attr, Attr::Ref { .. }) {
            continue;
        }
        if matches!(
            attr,
            Attr::Property {
                name,
                ..
            } if name == "ngTemplateOutlet"
        ) {
            continue;
        }
        tokens.push(lower_one_attr(attr, scope, hoist));
    }
    if tokens.is_empty() {
        quote! {}
    } else {
        quote! { #(#tokens)* }
    }
}

fn lower_one_attr(attr: &Attr, scope: &Scope<'_>, hoist: &mut HoistState) -> TokenStream {
    let loop_scope = scope_loop(scope);
    match attr {
        Attr::Static {
            name,
            value: Some(value),
            ..
        } => static_attr(name, value),
        Attr::Static {
            name, value: None, ..
        } => html_name(name),
        Attr::Property { name, expr, .. } if name == "disabled" || name == "checked" => {
            let ex = hoist.hoist_expr(expr);
            let handler = hoist_host_closure(
                hoist,
                scope,
                &quote! { host.eval_bool_scoped(#ex, #loop_scope) },
            );
            prop_attr(name, &handler)
        }
        Attr::Property { name, expr, .. } => {
            let ex = hoist.hoist_expr(expr);
            let handler = hoist_host_closure(
                hoist,
                scope,
                &quote! { host.prop_str_scoped(#ex, #loop_scope) },
            );
            prop_attr(name, &handler)
        }
        Attr::Attribute { name, expr, .. } | Attr::Input { name, expr, .. } => {
            let attr_name = match attr {
                Attr::Input { name, .. } => format!("data-input-{name}"),
                _ => name.clone(),
            };
            let ex = hoist.hoist_expr(expr);
            let handler = hoist_host_closure(
                hoist,
                scope,
                &quote! { host.prop_str_scoped(#ex, #loop_scope) },
            );
            attr_binding(&attr_name, &handler)
        }
        Attr::Class { name, expr, .. } => {
            let ex = hoist.hoist_expr(expr);
            let handler = hoist_host_closure(
                hoist,
                scope,
                &quote! { host.eval_truthy_scoped(#ex, #loop_scope) },
            );
            class_attr(name, &handler)
        }
        Attr::Event { name, expr, .. } => lower_dom_event(name, expr, scope, hoist),
        Attr::Output { name, expr, .. } => {
            let attr_name = format!("data-output-{name}");
            let handler = rangular_parser::event_handler_name(expr);
            static_attr(&attr_name, handler)
        }
        Attr::Ref { .. } => quote! {},
    }
}

fn event_value_tokens(event_name: &str) -> TokenStream {
    match event_name {
        "error" | "load" => quote! { String::new() },
        "click" | "dblclick" | "auxclick" => {
            quote! { format!("{},{}", ev.client_x(), ev.client_y()) }
        }
        "change" => quote! {
            {
                use wasm_bindgen::JsCast;
                ev.target()
                    .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                    .map_or_else(
                        || {
                            ev.target()
                                .and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok())
                                .map_or_else(String::new, |el| el.value())
                        },
                        |el| {
                            let ty = el.type_();
                            if ty == "checkbox" || ty == "radio" {
                                el.checked().to_string()
                            } else {
                                el.value()
                            }
                        },
                    )
            }
        },
        _ => quote! {
            {
                use wasm_bindgen::JsCast;
                ev.target()
                    .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                    .map_or_else(String::new, |el| el.value())
            }
        },
    }
}

fn event_param_type(event_name: &str) -> TokenStream {
    match event_name {
        "click" | "dblclick" | "auxclick" => quote! { web_sys::MouseEvent },
        "error" => quote! { web_sys::ErrorEvent },
        _ => quote! { web_sys::Event },
    }
}

fn lower_dom_event(
    name: &str,
    expr: &Expr,
    scope: &Scope<'_>,
    hoist: &mut HoistState,
) -> TokenStream {
    let handler = rangular_parser::event_handler_name(expr);
    let ex = hoist.hoist_expr(expr);
    let loop_scope = scope_loop(scope);
    let ev_ty = event_param_type(name);
    let event_value = event_value_tokens(name);
    let callback = hoist_event_closure(
        hoist,
        scope,
        name,
        &ev_ty,
        &quote! {
            let event_value = #event_value;
            host.emit_dom_event_call_scoped(#handler, #ex, #name, event_value, #loop_scope);
        },
    );
    event_attr(name, &callback)
}

fn lower_if(
    block: &IfBlock,
    issues: &mut Vec<AotIssue>,
    scope: &Scope<'_>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    let cond = hoist.hoist_expr(&block.cond);
    let loop_scope = scope_loop(scope);
    let then_view = lower_nodes(&block.then_branch, issues, scope, templates, hoist)?;
    if let Some(else_branch) = &block.else_branch {
        let else_view = lower_nodes(else_branch, issues, scope, templates, hoist)?;
        let when = hoist_host_closure(
            hoist,
            scope,
            &quote! { host.eval_truthy_scoped(#cond, #loop_scope) },
        );
        let fallback = hoist.hoist_view_closure(&quote! { #else_view });
        Some(quote! {
            <Show
                when=move || #when.get_value()()
                fallback=move || #fallback.get_value()()
            >
                #then_view
            </Show>
        })
    } else {
        let when = hoist_host_closure(
            hoist,
            scope,
            &quote! { host.eval_truthy_scoped(#cond, #loop_scope) },
        );
        Some(quote! {
            <Show when=move || #when.get_value()()>
                #then_view
            </Show>
        })
    }
}

fn lower_for(
    block: &ForBlock,
    issues: &mut Vec<AotIssue>,
    templates: &HashMap<String, Vec<Node>>,
    hoist: &mut HoistState,
) -> Option<TokenStream> {
    let iter = hoist.hoist_expr(&block.iter);
    let item_name = block.item.as_str();
    let item_ident = format_ident!("{}", item_name);
    let scope = Scope::with_loop_item(item_name);
    let mut body_hoist = HoistState::new(hoist.head_mode, hoist.head_adapter.clone());
    body_hoist.seen_head_keys = Rc::clone(&hoist.seen_head_keys);
    body_hoist.slot_params = Rc::clone(&hoist.slot_params);
    let body = lower_nodes(&block.body, issues, &scope, templates, &mut body_hoist)?;
    let body_prelude = body_hoist.prelude();
    let each = hoist.hoist_closure(&quote! {
        move || {
            let list = host.eval_list(#iter);
            let count = list.len();
            list.into_iter()
                .enumerate()
                .map(|(index, item)| (index, count, item))
                .collect::<Vec<(usize, usize, String)>>()
        }
    });
    let item_lit = item_name;
    let key = block.track.as_ref().map_or_else(
        || {
            quote! {
                |row: &(usize, usize, String)| {
                    let (_, _, item) = row;
                    item.clone()
                }
            }
        },
        |track| {
            let tr = hoist.hoist_expr(track);
            let key_fn = hoist.hoist_closure(&quote! {
                move |row: &(usize, usize, String)| {
                    let (__rangular_index, __rangular_count, item) = row;
                    host.prop_str_scoped(
                        #tr,
                        rangular::host::LoopScope {
                            item_name: Some(#item_lit),
                            item_val: Some(item.as_str()),
                            index: Some(*__rangular_index),
                            count: Some(*__rangular_count),
                        },
                    )
                }
            });
            quote! {
                move |row: &(usize, usize, String)| {
                    #key_fn.get_value()(row)
                }
            }
        },
    );
    Some(quote! {
        <For
            each=move || #each.get_value()()
            key=#key
            let:row
        >
            {
                let (__rangular_index, __rangular_count, #item_ident) = row;
                let __rangular_loop_store =
                    leptos::prelude::StoredValue::new(std::sync::Arc::new(#item_ident));
                #body_prelude
                view! { #body }
            }
        </For>
    })
}

fn html_name(name: &str) -> TokenStream {
    let mut out = TokenStream::new();
    let mut first = true;
    let mut after_empty = false;
    for part in name.split('-') {
        if part.is_empty() {
            out.extend([TokenTree::Punct(Punct::new('-', Spacing::Joint))]);
            out.extend([TokenTree::Punct(Punct::new('-', Spacing::Joint))]);
            after_empty = true;
            continue;
        }
        if !first && !after_empty {
            out.extend([TokenTree::Punct(Punct::new('-', Spacing::Joint))]);
        }
        after_empty = false;
        out.extend([TokenTree::Ident(format_ident!("{part}"))]);
        first = false;
    }
    out
}

fn static_attr(name: &str, value: &str) -> TokenStream {
    if name == "property" {
        return custom_attr(name, &quote! { #value });
    }
    let mut out = html_name(name);
    let eq = Punct::new('=', Spacing::Joint);
    out.extend([TokenTree::Punct(eq)]);
    out.extend([TokenTree::Literal(Literal::string(value))]);
    out
}

fn prefix_attr(prefix: &str, name: &str, value: &TokenStream) -> TokenStream {
    let mut out = TokenStream::new();
    out.extend([TokenTree::Ident(format_ident!("{prefix}"))]);
    let colon = Punct::new(':', Spacing::Joint);
    out.extend([TokenTree::Punct(colon)]);
    out.extend(html_name(name));
    let eq = Punct::new('=', Spacing::Joint);
    out.extend([TokenTree::Punct(eq)]);
    out.extend(value.clone());
    out
}

fn prop_attr(name: &str, value: &TokenStream) -> TokenStream {
    let handler = quote! { move || #value.get_value()() };
    prefix_attr("prop", name, &handler)
}

fn attr_binding(name: &str, value: &TokenStream) -> TokenStream {
    let handler = quote! { move || #value.get_value()() };
    if name == "property" {
        return custom_attr(name, &handler);
    }
    let mut out = html_name(name);
    out.extend([TokenTree::Punct(Punct::new('=', Spacing::Joint))]);
    out.extend(handler);
    out
}

fn custom_attr(name: &str, value: &TokenStream) -> TokenStream {
    quote! {
        {..leptos::tachys::html::attribute::custom::custom_attribute(#name, #value)}
    }
}

fn class_attr(name: &str, value: &TokenStream) -> TokenStream {
    let lit = Literal::string(name);
    let handler = quote! { move || #value.get_value()() };
    quote! { class=(#lit, #handler) }
}

fn event_attr(name: &str, value: &TokenStream) -> TokenStream {
    let handler = quote! { move |ev| #value.get_value()(ev) };
    prefix_attr("on", name, &handler)
}

const fn sanitize_tag(tag: &str) -> &str {
    if tag.is_empty() { "div" } else { tag }
}

#[cfg(test)]
mod coverage_arms {
    use super::{
        HoistState, Scope, emit_rust, has_dynamic_attr, head_component_prop_name,
        lower_head_adapter_element, lower_head_canonical_link, lower_head_json_ld, lower_head_meta,
        lower_head_script, lower_one_attr, sanitize_tag,
    };
    use rangular_parser::{Attr, Element, Node, Span};

    fn parse_element(source: &str) -> Element {
        let parsed = rangular_parser::parse(source, "head.html");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        match parsed.template.nodes.into_iter().next() {
            Some(Node::Element(element)) => element,
            other => panic!("expected one element, got {other:?}"),
        }
    }

    fn assert_json_ld_rejected(element: &Element) {
        let mut issues = Vec::new();
        let result = lower_head_json_ld(
            element,
            &mut issues,
            &Scope::root(),
            &mut HoistState::new(true, None),
        );
        assert!(result.is_none());
        assert!(
            issues.iter().any(|issue| issue.code == "RANG403"),
            "expected a JSON-LD diagnostic, got {issues:?}"
        );
    }

    fn input_attr_from_property(attr: Attr) -> Attr {
        match attr {
            Attr::Property { name, expr, span } => Attr::Input { name, expr, span },
            other => panic!("expected property binding, got {other:?}"),
        }
    }

    #[test]
    fn lower_one_attr_ref_emits_empty() {
        let mut hoist = HoistState::new(false, None);
        let scope = Scope::root();
        let attr = Attr::Ref {
            name: "r".into(),
            span: Span::new(0, 1),
        };
        let ts = lower_one_attr(&attr, &scope, &mut hoist);
        assert!(ts.is_empty());
    }

    #[test]
    fn sanitize_tag_empty_becomes_div() {
        assert_eq!(sanitize_tag(""), "div");
        assert_eq!(sanitize_tag("span"), "span");
    }

    #[test]
    fn emit_rust_wrapper_uses_default_lowering() {
        let parsed = rangular_parser::parse("<span>text</span>", "coverage.html");
        let out = emit_rust(&parsed.template, "coverage_view");
        assert!(out.ok(), "{:?}", out.issues);
        assert!(out.code.contains("coverage_view"), "{}", out.code);
        assert!(out.code.contains("\"text\""), "{}", out.code);
    }

    #[test]
    fn emit_rust_allocates_valid_unique_slot_idents() {
        let cases: &[(&str, &[&str])] = &[
            (
                r#"<div><rg-content select="123"></rg-content></div>"#,
                &["slot_123:"],
            ),
            (
                r#"<div><rg-content select="type"></rg-content></div>"#,
                &["slot_type:"],
            ),
            (
                r#"<div><rg-content select="children"></rg-content><rg-content></rg-content></div>"#,
                &["slot_children:", "children:"],
            ),
            (
                r#"<div><rg-content select="foo-bar"></rg-content><rg-content select="foo_bar"></rg-content></div>"#,
                &["slot_foo_bar:", "slot_foo_bar_2:"],
            ),
        ];
        for (i, (src, needles)) in cases.iter().enumerate() {
            let parsed = rangular_parser::parse(src, &format!("leptos_slot_{i}.html"));
            assert!(parsed.ok(), "{i}: {:?}", parsed.diagnostics);
            let out = emit_rust(&parsed.template, &format!("leptos_slot_{i}_view"));
            assert!(out.ok(), "{i}: {:?}", out.issues);
            let compact = out.code.replace([' ', '\n'], "");
            for needle in *needles {
                assert!(
                    compact.contains(needle),
                    "{i}: missing `{needle}` in:\n{}",
                    out.code
                );
            }
            // Body call sites must use the same allocated param names.
            if compact.contains("slot_foo_bar_2:") {
                assert!(
                    compact.contains("{slot_foo_bar_2()}"),
                    "{i}: body must call allocated param:\n{}",
                    out.code
                );
            }
        }
    }

    #[test]
    fn has_dynamic_attr_matches_property_and_attribute_bindings() {
        let property_attrs = parse_element(r#"<script [TYPE]="script_type"></script>"#).attrs;
        let attribute_attrs = parse_element(r#"<script [attr.TYPE]="script_type"></script>"#).attrs;
        let static_attrs = parse_element(r#"<script TYPE="module"></script>"#).attrs;

        assert!(has_dynamic_attr(&property_attrs, "type"));
        assert!(has_dynamic_attr(&attribute_attrs, "type"));
        assert!(!has_dynamic_attr(&property_attrs, "src"));
        assert!(!has_dynamic_attr(&static_attrs, "type"));
    }

    #[test]
    fn head_component_prop_name_rejects_other_tags() {
        let attr = parse_element(r#"<meta name="description" />"#)
            .attrs
            .into_iter()
            .next()
            .expect("static name attribute");
        assert_eq!(head_component_prop_name(&attr, "title"), None);
    }

    #[test]
    fn lower_head_script_keeps_text_around_non_text_ast_nodes() {
        let element = parse_element("<script>before{{ value }}after</script>");
        let tokens = lower_head_script(&element, &Scope::root(), &mut HoistState::new(true, None));
        let generated = tokens.to_string();

        assert!(generated.contains("beforeafter"), "{generated}");
        assert!(generated.contains("script"), "{generated}");
        assert!(!generated.contains("value"), "{generated}");
    }

    #[test]
    #[should_panic(expected = "expected one element")]
    fn parse_element_rejects_non_element_nodes() {
        let _ = parse_element("<!-- comment only -->");
    }

    #[test]
    #[should_panic(expected = "expected property binding")]
    fn input_attr_conversion_rejects_other_attributes() {
        let attr = Attr::Static {
            name: "type".into(),
            value: Some("application/ld+json".into()),
            span: Span::new(0, 1),
        };
        let _ = input_attr_from_property(attr);
    }

    #[test]
    fn head_void_elements_reject_children() {
        let child = Node::Element(parse_element("<span>child</span>"));
        let scope = Scope::root();
        let mut hoist = HoistState::new(true, None);

        let mut meta = parse_element("<meta name=\"description\" />");
        meta.children.push(child.clone());
        let mut issues = Vec::new();
        assert!(lower_head_meta(&meta, &mut issues, &scope, &mut hoist).is_none());
        assert_eq!(issues[0].code, "RANG403");

        let mut canonical = parse_element("<link rel=\"canonical\" href=\"/\" />");
        canonical.children.push(child);
        issues.clear();
        assert!(lower_head_canonical_link(&canonical, &mut issues, &scope, &mut hoist).is_none());
        assert_eq!(issues[0].code, "RANG403");
    }

    #[test]
    fn head_component_adapter_elements_reject_children() {
        let mut meta = parse_element("<meta name=\"description\" />");
        meta.children
            .push(Node::Text("child".into(), Span::new(0, 5)));
        let mut issues = Vec::new();
        let result = lower_head_adapter_element(
            &meta,
            &mut issues,
            &Scope::root(),
            &mut HoistState::new(true, None),
            &proc_macro2::TokenStream::new(),
            "meta",
        );
        assert!(result.is_none());
        assert_eq!(issues[0].code, "RANG403");
    }

    #[test]
    fn json_ld_rejects_invalid_type_bindings() {
        let valid = parse_element(r#"<script type="application/ld+json">{}</script>"#);

        let missing_type = parse_element("<script>{}</script>");
        assert_json_ld_rejected(&missing_type);

        let wrong_value = parse_element(r#"<script type="text/plain">{}</script>"#);
        assert_json_ld_rejected(&wrong_value);

        let mut duplicate_type = valid.clone();
        let type_attr = duplicate_type
            .attrs
            .iter()
            .find(|attr| matches!(attr, Attr::Static { name, .. } if name == "type"))
            .expect("static type attribute")
            .clone();
        duplicate_type.attrs.push(type_attr);
        assert_json_ld_rejected(&duplicate_type);

        let property_attr = parse_element(r#"<script [type]="script_type"></script>"#)
            .attrs
            .into_iter()
            .next()
            .expect("property binding");
        let attribute_attr = parse_element(r#"<script [attr.type]="script_type"></script>"#)
            .attrs
            .into_iter()
            .next()
            .expect("attribute binding");
        let input_attr = input_attr_from_property(property_attr.clone());
        for attr in [property_attr, attribute_attr, input_attr] {
            let mut element = valid.clone();
            element.attrs.push(attr);
            assert_json_ld_rejected(&element);
        }
    }

    #[test]
    fn json_ld_type_count_ignores_non_type_attribute_variants() {
        let mut element = parse_element(r#"<script type="application/ld+json">{}</script>"#);
        let extras = parse_element(
            r#"<script [class.ready]="ready" (click)="clicked" #script_ref></script>"#,
        );
        let output_expr = extras
            .attrs
            .iter()
            .find_map(|attr| match attr {
                Attr::Event { expr, .. } => Some(expr.clone()),
                _ => None,
            })
            .expect("event expression");
        element.attrs.extend(extras.attrs);
        element.attrs.push(Attr::Output {
            name: "changed".into(),
            expr: output_expr,
            span: Span::new(0, 1),
        });

        let mut issues = Vec::new();
        let result = lower_head_json_ld(
            &element,
            &mut issues,
            &Scope::root(),
            &mut HoistState::new(true, None),
        );
        assert!(result.is_some(), "{issues:?}");
        assert!(issues.is_empty(), "{issues:?}");
    }
}
