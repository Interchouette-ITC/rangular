//! Projection select matching and template-outlet helpers.

use crate::ast::{Attr, Element, Node};
use crate::expr::Expr;

/// True for default or named content projection tags (`rg-content` or Angular `ng-content`).
#[must_use]
pub fn is_projection_tag(tag: &str) -> bool {
    tag == "rg-content" || tag == "ng-content"
}

///
/// Supported: tag name (`header`), class (`.header`), attribute (`[data-slot]` /
/// `[data-slot=main]`).
#[must_use]
pub fn matches_select(tag: &str, attrs: &[(String, String)], select: &str) -> bool {
    let select = select.trim();
    if select.is_empty() {
        return false;
    }
    if let Some(class) = select.strip_prefix('.') {
        return attrs
            .iter()
            .any(|(name, value)| name == "class" && value.split_whitespace().any(|c| c == class));
    }
    if let Some(inner) = select.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some((attr, expected)) = inner.split_once('=') {
            let expected = expected.trim().trim_matches('"').trim_matches('\'');
            return attrs
                .iter()
                .any(|(name, value)| name == attr.trim() && value == expected);
        }
        let attr = inner.trim();
        return attrs.iter().any(|(name, _)| name == attr);
    }
    tag == select
}

/// Property / structural target name for `[ngTemplateOutlet]="ref"`.
#[must_use]
pub fn template_outlet_ref(attrs: &[Attr]) -> Option<&str> {
    attrs.iter().find_map(|attr| match attr {
        Attr::Property {
            name,
            expr: Expr::Ident(id),
            ..
        } if name == "ngTemplateOutlet" => Some(id.as_str()),
        _ => None,
    })
}

/// Collect unique `select` values from `<rg-content select>` / `<ng-content select>` in document order.
#[must_use]
pub fn collect_projection_selects(nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    walk_selects(nodes, &mut out);
    out
}

fn walk_selects(nodes: &[Node], out: &mut Vec<String>) {
    for node in nodes {
        match node {
            Node::Projection(proj) => {
                if let Some(select) = &proj.select
                    && !out.iter().any(|s| s == select)
                {
                    out.push(select.clone());
                }
            }
            Node::Element(el) => walk_selects(&el.children, out),
            Node::NgTemplate(t) => walk_selects(&t.body, out),
            Node::If(block) => {
                walk_selects(&block.then_branch, out);
                if let Some(else_branch) = &block.else_branch {
                    walk_selects(else_branch, out);
                }
            }
            Node::For(block) => walk_selects(&block.body, out),
            Node::Doctype(_)
            | Node::Text(_, _)
            | Node::Interpolation(_, _)
            | Node::Comment(_, _) => {}
        }
    }
}

/// Whether the tree has a default (unselected) content projection slot.
#[must_use]
pub fn has_default_projection(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Projection(proj) => proj.select.is_none(),
        Node::Element(el) => has_default_projection(&el.children),
        Node::NgTemplate(t) => has_default_projection(&t.body),
        Node::If(block) => {
            has_default_projection(&block.then_branch)
                || block
                    .else_branch
                    .as_ref()
                    .is_some_and(|n| has_default_projection(n))
        }
        Node::For(block) => has_default_projection(&block.body),
        Node::Doctype(_) | Node::Text(_, _) | Node::Interpolation(_, _) | Node::Comment(_, _) => {
            false
        }
    })
}

/// Sanitize a `select` string to a Rust ident stem (`.header` → `header`).
///
/// The stem alone may still be a keyword, digit-leading, or collide with
/// another select after normalization. Prefer [`allocate_projection_slot_names`]
/// when emitting parameters and `*Slots` fields together.
#[must_use]
pub fn select_field_stem(select: &str) -> String {
    let trimmed = select
        .trim()
        .trim_start_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']');
    let mut cleaned = String::with_capacity(trimmed.len());
    for c in trimmed.chars() {
        if c.is_ascii_alphanumeric() {
            cleaned.push(c.to_ascii_lowercase());
        } else {
            cleaned.push('_');
        }
    }
    let cleaned = cleaned.trim_matches('_');
    if cleaned.is_empty() {
        return "named".into();
    }
    cleaned.to_owned()
}

/// Turn a sanitized stem into a bare Rust identifier (not yet unique).
///
/// Digit-leading stems get an `s_` prefix; keywords get a trailing `_`.
#[must_use]
pub fn ensure_rust_ident_stem(stem: &str) -> String {
    if stem.is_empty() {
        return "named".into();
    }
    // Digit-leading: `n123` (not `s_123`) so several numeric selects do not share
    // an `s_` prefix that trips clippy::struct_field_names.
    let mut name = if stem.starts_with(|c: char| c.is_ascii_digit()) {
        format!("n{stem}")
    } else {
        stem.to_owned()
    };
    if is_rust_keyword(&name) {
        name.push('_');
    }
    name
}

/// Positional parameter name for a lone `select` (`.header` → `slot_header`).
///
/// Does not disambiguate collisions across a projection list; use
/// [`allocate_projection_slot_names`] when multiple selects share a view.
#[must_use]
pub fn select_param_name(select: &str) -> String {
    format!("slot_{}", select_field_stem(select))
}

/// `*Slots` field name for a lone `select` (`.header` → `header`).
///
/// Applies keyword / digit fixes but not list-wide uniqueness or `children`
/// reservation. Use [`allocate_projection_slot_names`] for full views.
#[must_use]
pub fn select_struct_field_name(select: &str) -> String {
    ensure_rust_ident_stem(&select_field_stem(select))
}

/// Allocated positional param and `*Slots` field for one named select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionSlotNames {
    /// Original `select` attribute value.
    pub select: String,
    /// Positional view parameter (`slot_header`, …).
    pub param: String,
    /// `*Slots` struct field (`header`, `type_`, `n123`, …).
    pub field: String,
}

/// Allocate valid, unique param and field names for every named select.
///
/// When `reserve_children` is true (default projection present), the field
/// name `children` is reserved for that slot so a `select="children"` select
/// cannot collide. Normalized collisions (`foo-bar` / `foo_bar`) and Rust
/// keywords / digit-leading stems are rewritten consistently for params and
/// fields.
#[must_use]
pub fn allocate_projection_slot_names(
    selects: &[String],
    reserve_children: bool,
) -> Vec<ProjectionSlotNames> {
    let mut used_params = std::collections::HashSet::new();
    let mut used_fields = std::collections::HashSet::new();
    if reserve_children {
        used_fields.insert("children".to_owned());
    }
    let mut out = Vec::with_capacity(selects.len());
    for select in selects {
        let stem = select_field_stem(select);
        let param = uniquify_ident(format!("slot_{stem}"), &mut used_params);
        let mut field_stem = ensure_rust_ident_stem(&stem);
        // Prefer `children_` over `children_2` when the default slot owns `children`.
        if reserve_children && field_stem == "children" {
            field_stem.push('_');
        }
        let field = uniquify_ident(field_stem, &mut used_fields);
        out.push(ProjectionSlotNames {
            select: select.clone(),
            param,
            field,
        });
    }
    out
}

fn uniquify_ident(candidate: String, used: &mut std::collections::HashSet<String>) -> String {
    if used.insert(candidate.clone()) {
        return candidate;
    }
    let mut n = 2u32;
    loop {
        let next = format!("{candidate}_{n}");
        if used.insert(next.clone()) {
            return next;
        }
        n = n.saturating_add(1);
    }
}

fn is_rust_keyword(name: &str) -> bool {
    matches!(
        name,
        "as" | "break"
            | "const"
            | "continue"
            | "crate"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "async"
            | "await"
            | "dyn"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "macro"
            | "override"
            | "priv"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
            | "try"
            | "gen"
    )
}

/// Collect `#ref` ng-template bodies keyed by ref name.
#[must_use]
pub fn collect_ng_templates(nodes: &[Node]) -> Vec<(String, Vec<Node>)> {
    let mut out = Vec::new();
    walk_ng_templates(nodes, &mut out);
    out
}

fn walk_ng_templates(nodes: &[Node], out: &mut Vec<(String, Vec<Node>)>) {
    for node in nodes {
        match node {
            Node::NgTemplate(t) => {
                out.push((t.name.clone(), t.body.clone()));
                walk_ng_templates(&t.body, out);
            }
            Node::Element(el) => walk_ng_templates(&el.children, out),
            Node::If(block) => {
                walk_ng_templates(&block.then_branch, out);
                if let Some(else_branch) = &block.else_branch {
                    walk_ng_templates(else_branch, out);
                }
            }
            Node::For(block) => walk_ng_templates(&block.body, out),
            Node::Doctype(_)
            | Node::Projection(_)
            | Node::Text(_, _)
            | Node::Interpolation(_, _)
            | Node::Comment(_, _) => {}
        }
    }
}

/// True when `el` is an `ng-container` used only as an outlet host.
#[must_use]
pub fn is_outlet_container(el: &Element) -> bool {
    el.tag == "ng-container" && template_outlet_ref(&el.attrs).is_some()
}

#[cfg(test)]
mod slot_ident_tests {
    use super::{
        allocate_projection_slot_names, ensure_rust_ident_stem, select_field_stem,
        select_param_name, select_struct_field_name, uniquify_ident,
    };
    use std::collections::HashSet;

    #[test]
    fn field_stem_sanitizes_selectors() {
        assert_eq!(select_field_stem(".Header"), "header");
        assert_eq!(select_field_stem("[data-slot]"), "data_slot");
        assert_eq!(select_field_stem("foo-bar"), "foo_bar");
        assert_eq!(select_field_stem("___"), "named");
        assert_eq!(select_field_stem("  "), "named");
        assert_eq!(select_field_stem("123"), "123");
    }

    #[test]
    fn ensure_ident_handles_empty_digits_and_keywords() {
        assert_eq!(ensure_rust_ident_stem(""), "named");
        assert_eq!(ensure_rust_ident_stem("123"), "n123");
        assert_eq!(ensure_rust_ident_stem("type"), "type_");
        assert_eq!(ensure_rust_ident_stem("header"), "header");
        assert_eq!(ensure_rust_ident_stem("gen"), "gen_");
        assert_eq!(ensure_rust_ident_stem("self"), "self_");
    }

    #[test]
    fn lone_helpers_match_ensure_rules() {
        assert_eq!(select_param_name("123"), "slot_123");
        assert_eq!(select_param_name("type"), "slot_type");
        assert_eq!(select_struct_field_name("123"), "n123");
        assert_eq!(select_struct_field_name("type"), "type_");
        assert_eq!(select_struct_field_name("___"), "named");
    }

    #[test]
    fn allocate_covers_report_rows_and_children_reservation() {
        let rows = allocate_projection_slot_names(
            &[
                "header".into(),
                "123".into(),
                "type".into(),
                "children".into(),
                "foo-bar".into(),
                "foo_bar".into(),
            ],
            true,
        );
        assert_eq!(rows[0].field, "header");
        assert_eq!(rows[0].param, "slot_header");
        assert_eq!(rows[1].field, "n123");
        assert_eq!(rows[1].param, "slot_123");
        assert_eq!(rows[2].field, "type_");
        assert_eq!(rows[2].param, "slot_type");
        assert_eq!(rows[3].field, "children_");
        assert_eq!(rows[3].param, "slot_children");
        assert_eq!(rows[4].field, "foo_bar");
        assert_eq!(rows[4].param, "slot_foo_bar");
        assert_eq!(rows[5].field, "foo_bar_2");
        assert_eq!(rows[5].param, "slot_foo_bar_2");

        let no_default = allocate_projection_slot_names(&["children".into()], false);
        assert_eq!(no_default[0].field, "children");
        assert_eq!(no_default[0].param, "slot_children");
    }

    #[test]
    fn uniquify_walks_past_taken_suffixes() {
        let mut used = HashSet::new();
        assert_eq!(uniquify_ident("x".into(), &mut used), "x");
        assert_eq!(uniquify_ident("x".into(), &mut used), "x_2");
        assert_eq!(uniquify_ident("x".into(), &mut used), "x_3");
        assert_eq!(uniquify_ident("x".into(), &mut used), "x_4");

        let triple =
            allocate_projection_slot_names(&["a-b".into(), "a_b".into(), "a.b".into()], false);
        assert_eq!(triple[0].field, "a_b");
        assert_eq!(triple[1].field, "a_b_2");
        assert_eq!(triple[2].field, "a_b_3");
        assert_eq!(triple[0].param, "slot_a_b");
        assert_eq!(triple[1].param, "slot_a_b_2");
        assert_eq!(triple[2].param, "slot_a_b_3");
    }
}
