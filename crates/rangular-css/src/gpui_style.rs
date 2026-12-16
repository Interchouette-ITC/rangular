//! SCSS / flat CSS → GPUI style IR (no gpui crate dependency).

use crate::error::CssIssue;

/// One CSS declaration mapped for GPUI emission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuiDecl {
    pub property: String,
    pub value: String,
}

/// A style rule targeting a tag, class, `:host`, or pseudo-state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuiRule {
    /// `host`, tag name (`button`), or class without dot (`primary`).
    pub target: GpuiTarget,
    pub pseudo: GpuiPseudo,
    pub decls: Vec<GpuiDecl>,
}

/// Selector target for a [`GpuiRule`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuiTarget {
    Host,
    Tag(String),
    Class(String),
    /// `input[type="..."]` (after best-effort flatten of a descendant selector).
    InputType(String),
    /// `.subject:has(.child)` - subject styles when a descendant toggles `child`.
    Has {
        subject_class: String,
        child_class: String,
    },
}

/// Pseudo-state applied via GPUI interactivity refinements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GpuiPseudo {
    #[default]
    None,
    Hover,
    Focus,
    Active,
}

/// Stylesheet compiled from SCSS for GPUI AOT.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuiStyleSheet {
    pub rules: Vec<GpuiRule>,
    pub issues: Vec<CssIssue>,
    /// When true (best-effort sheets), AOT skips `RANG324` for unmapped declarations.
    pub lenient: bool,
}

impl GpuiStyleSheet {
    #[must_use]
    pub const fn ok(&self) -> bool {
        self.issues.is_empty()
    }

    /// Declarations for `tag` in the base (non-pseudo) state, including `:host` when `as_host`.
    ///
    /// Matching rules are ordered by ascending specificity (`:host` < tag < class), then
    /// source order, so later / more-specific declarations win when emitted as a chain.
    #[must_use]
    pub fn decls_for(&self, tag: &str, classes: &[&str], as_host: bool) -> Vec<&GpuiDecl> {
        self.decls_for_element(tag, classes, as_host, None)
    }

    /// Like [`Self::decls_for`], with optional `input type="..."` for typed input rules.
    #[must_use]
    pub fn decls_for_element(
        &self,
        tag: &str,
        classes: &[&str],
        as_host: bool,
        input_type: Option<&str>,
    ) -> Vec<&GpuiDecl> {
        self.decls_for_element_pseudo(tag, classes, as_host, input_type, GpuiPseudo::None)
    }

    /// Like [`Self::decls_for_element`], for one GPUI interaction pseudo-state.
    #[must_use]
    pub fn decls_for_element_pseudo(
        &self,
        tag: &str,
        classes: &[&str],
        as_host: bool,
        input_type: Option<&str>,
        pseudo: GpuiPseudo,
    ) -> Vec<&GpuiDecl> {
        let mut matched: Vec<(u8, usize, &GpuiDecl)> = Vec::new();
        for (source_idx, rule) in self.rules.iter().enumerate() {
            if rule.pseudo != pseudo {
                continue;
            }
            let specificity = match &rule.target {
                GpuiTarget::Host if as_host => 0u8,
                // Bare `input` rules still apply; [`GpuiTarget::InputType`] wins on conflicts.
                GpuiTarget::Tag(t) if t.eq_ignore_ascii_case(tag) => 1,
                GpuiTarget::Class(c) if classes.contains(&c.as_str()) => 2,
                GpuiTarget::InputType(ty)
                    if tag.eq_ignore_ascii_case("input") && input_type == Some(ty.as_str()) =>
                {
                    3
                }
                _ => continue,
            };
            for decl in &rule.decls {
                matched.push((specificity, source_idx, decl));
            }
        }
        matched.sort_by_key(|(spec, idx, _)| (*spec, *idx));
        matched.into_iter().map(|(_, _, decl)| decl).collect()
    }

    /// `:has(.child)` rules whose subject matches one of `classes`.
    ///
    /// Each entry is `(child_class, decls)` for AOT to wire to a descendant
    /// `[class.child]` binding expression.
    #[must_use]
    pub fn has_class_rules_for(&self, classes: &[&str]) -> Vec<(&str, Vec<&GpuiDecl>)> {
        let mut out = Vec::new();
        for rule in &self.rules {
            if rule.pseudo != GpuiPseudo::None {
                continue;
            }
            let GpuiTarget::Has {
                subject_class,
                child_class,
            } = &rule.target
            else {
                continue;
            };
            if !classes.contains(&subject_class.as_str()) {
                continue;
            }
            out.push((child_class.as_str(), rule.decls.iter().collect()));
        }
        out
    }
}

/// Compile component SCSS into a GPUI style sheet.
///
/// Unsupported selectors or properties become diagnostics on the sheet.
#[must_use]
pub fn compile_scss_to_gpui(scss: &str) -> GpuiStyleSheet {
    match grass::from_string(scss.to_owned(), &grass::Options::default()) {
        Ok(css) => parse_flat_css_to_gpui(&css),
        Err(err) => GpuiStyleSheet {
            rules: Vec::new(),
            issues: vec![CssIssue::error("RANG301", format!("scss: {err}"))],
            lenient: false,
        },
    }
}

/// Lenient SCSS→GPUI compile for rich demo sheets.
///
/// Keeps as many mapped rules as possible: resolves demo `--app-*` CSS
/// variables, flattens descendant selectors to their rightmost simple target
/// (slot text targets stay on the parent class), and clears non-parse
/// diagnostics. Always `ok` unless SCSS parse itself fails (`RANG301`).
#[must_use]
pub fn compile_scss_to_gpui_best_effort(scss: &str) -> GpuiStyleSheet {
    match grass::from_string(scss.to_owned(), &grass::Options::default()) {
        Ok(css) => {
            let css = substitute_app_css_vars(&css);
            let mut sheet = parse_flat_css_to_gpui_with(&css, true);
            sheet.issues.clear();
            sheet.lenient = true;
            sheet
        }
        Err(err) => GpuiStyleSheet {
            rules: Vec::new(),
            issues: vec![CssIssue::error("RANG301", format!("scss: {err}"))],
            lenient: true,
        },
    }
}

/// Parse already-flat CSS into a GPUI style sheet.
#[must_use]
pub fn parse_flat_css_to_gpui(css: &str) -> GpuiStyleSheet {
    parse_flat_css_to_gpui_with(css, false)
}

fn parse_flat_css_to_gpui_with(css: &str, lenient: bool) -> GpuiStyleSheet {
    let mut sheet = GpuiStyleSheet::default();
    let css = strip_layer_imports(&strip_comments(css));
    let mut rest = css.as_str();
    while let Some((selector, body, next)) = next_rule(rest) {
        rest = next;
        if selector.starts_with("@layer") {
            let nested = parse_flat_css_to_gpui_with(body, lenient);
            sheet.rules.extend(nested.rules);
            if !lenient {
                sheet.issues.extend(nested.issues);
            }
            continue;
        }
        if selector.starts_with("@keyframes") || selector.starts_with("@media") {
            continue;
        }
        let (decls, mut issues) = parse_decls(body);
        if lenient {
            let _ = &issues;
        } else {
            sheet.issues.append(&mut issues);
        }
        if decls.is_empty() {
            continue;
        }
        // Comma groups share decls (e.g. `.wrap th, .wrap td { … }`).
        for group in selector.split(',') {
            let group = group.trim();
            if group.is_empty() {
                continue;
            }
            let parsed = if lenient {
                parse_selector_lenient(group)
            } else {
                parse_selector(group)
            };
            match parsed {
                Ok((target, pseudo)) => {
                    sheet.rules.push(GpuiRule {
                        target,
                        pseudo,
                        decls: decls.clone(),
                    });
                }
                Err(issue) => {
                    if !lenient {
                        sheet.issues.push(issue);
                    }
                }
            }
        }
    }
    sheet
}

/// Demo shell tokens from `demo-leptos/style/main.css` (`:root`).
const APP_CSS_VARS: &[(&str, &str)] = &[
    ("--app-bg", "#131722"),
    ("--app-surface", "#1e222d"),
    ("--app-surface-elevated", "#2a2e39"),
    ("--app-surface-hover", "#363a45"),
    ("--app-border", "#434651"),
    ("--app-text", "#d1d4dc"),
    ("--app-text-muted", "#787b86"),
    ("--app-section-header-text", "#e8e8e8"),
    ("--app-accent", "#ce422b"),
];

fn substitute_app_css_vars(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("var(") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        let Some(end) = find_matching_paren(after) else {
            out.push_str("var(");
            rest = after;
            continue;
        };
        let inner = after[..end].trim();
        let name = inner.split(',').next().unwrap_or(inner).trim();
        if let Some((_, hex)) = APP_CSS_VARS.iter().find(|(n, _)| *n == name) {
            out.push_str(hex);
        } else {
            out.push_str(&rest[start..=start + 4 + end]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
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

/// Returns whether `property` is in the supported GPUI mapping set.
#[must_use]
fn is_supported_property(property: &str) -> bool {
    matches!(
        normalize_prop(property).as_str(),
        "display"
            | "flex"
            | "flex-direction"
            | "flex-wrap"
            | "flex-shrink"
            | "align-items"
            | "justify-content"
            | "gap"
            | "row-gap"
            | "column-gap"
            | "width"
            | "height"
            | "min-width"
            | "min-height"
            | "max-width"
            | "max-height"
            | "overflow"
            | "overflow-x"
            | "overflow-y"
            | "position"
            | "top"
            | "right"
            | "bottom"
            | "left"
            | "z-index"
            | "grid-template-columns"
            | "aspect-ratio"
            | "visibility"
            | "white-space"
            | "text-overflow"
            | "text-transform"
            | "pointer-events"
            | "object-fit"
            | "margin"
            | "margin-top"
            | "margin-right"
            | "margin-bottom"
            | "margin-left"
            | "padding"
            | "padding-top"
            | "padding-right"
            | "padding-bottom"
            | "padding-left"
            | "background"
            | "background-color"
            | "color"
            | "opacity"
            | "border"
            | "border-width"
            | "border-color"
            | "border-top"
            | "border-right"
            | "border-bottom"
            | "border-left"
            | "border-radius"
            | "font-size"
            | "font-weight"
            | "text-align"
            | "text-decoration"
            | "text-decoration-line"
            | "line-height"
            | "cursor"
    )
}

fn normalize_prop(property: &str) -> String {
    property.trim().to_ascii_lowercase()
}

fn parse_decls(body: &str) -> (Vec<GpuiDecl>, Vec<CssIssue>) {
    let mut decls = Vec::new();
    let mut issues = Vec::new();
    for part in body.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((prop, value)) = part.split_once(':') else {
            issues.push(CssIssue::error(
                "RANG320",
                format!("GPUI style: expected property:value in `{part}`"),
            ));
            continue;
        };
        let property = normalize_prop(prop);
        let value = value.trim().to_owned();
        if value.contains("calc(") {
            issues.push(CssIssue::error(
                "RANG321",
                format!("GPUI style: unsupported value `calc()` for `{property}`"),
            ));
            continue;
        }
        if !is_supported_property(&property) {
            issues.push(CssIssue::error(
                "RANG322",
                format!("GPUI style: unsupported property `{property}`"),
            ));
            continue;
        }
        decls.push(GpuiDecl { property, value });
    }
    (decls, issues)
}

/// Best-effort: keep the rightmost simple class/tag so nested panel SCSS still paints.
/// Nested text targets (`:where`, headings, `p`, `.header`) stay on the parent class so
/// projected slot content inherits (GPUI has no real descendant CSS).
fn parse_selector_lenient(selector: &str) -> Result<(GpuiTarget, GpuiPseudo), CssIssue> {
    if let Ok(parsed) = parse_selector(selector) {
        return Ok(parsed);
    }
    let first_group = selector.split(',').next().unwrap_or(selector).trim();
    let parts: Vec<&str> = first_group
        .split([' ', '>'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let last = parts.last().copied().unwrap_or(first_group);
    if parts.len() >= 2 && is_slot_text_target(last) {
        for parent in parts.iter().rev().skip(1) {
            if parent.starts_with('.')
                && let Ok(parsed) = parse_selector(parent)
            {
                return Ok(parsed);
            }
        }
    }
    if let Some(typed) = parse_input_type_selector(last) {
        return Ok(typed);
    }
    let stripped = strip_attr_selectors(last);
    parse_selector(&stripped)
}

fn is_slot_text_target(part: &str) -> bool {
    part.starts_with(":where")
        || part == ".header"
        || matches!(part, "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "span")
}

/// `input[type="text"]` / `input[type=checkbox]` → [`GpuiTarget::InputType`].
fn parse_input_type_selector(selector: &str) -> Option<(GpuiTarget, GpuiPseudo)> {
    let selector = selector.trim();
    let rest = selector.strip_prefix("input[")?;
    let rest = rest.strip_suffix(']')?;
    let rest = rest.trim();
    let (key, value) = rest.split_once('=')?;
    if key.trim() != "type" {
        return None;
    }
    let value = value.trim().trim_matches('"').trim_matches('\'').trim();
    if value.is_empty()
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some((GpuiTarget::InputType(value.to_owned()), GpuiPseudo::None))
}

fn strip_attr_selectors(selector: &str) -> String {
    let mut out = String::with_capacity(selector.len());
    let mut depth = 0usize;
    for c in selector.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// `.subject:has(.child)` (class subject + class argument only).
fn parse_has_selector(selector: &str) -> Option<Result<(GpuiTarget, GpuiPseudo), CssIssue>> {
    let has_at = selector.find(":has(")?;
    if selector.contains(',')
        || selector[..has_at].contains(' ')
        || selector[..has_at].contains('>')
    {
        return None;
    }
    let subject = selector[..has_at].trim();
    let after = &selector[has_at + 5..];
    let end = find_matching_paren(after)?;
    let inner = after[..end].trim();
    let trail = after[end + 1..].trim();
    if !trail.is_empty() {
        return Some(Err(CssIssue::error(
            "RANG323",
            format!("GPUI style: unsupported :has trail `{selector}`"),
        )));
    }
    let subject_class = subject.strip_prefix('.')?;
    if subject_class.is_empty()
        || !subject_class
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let child_class = inner.strip_prefix('.')?;
    if child_class.is_empty()
        || child_class.contains(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    {
        return Some(Err(CssIssue::error(
            "RANG323",
            format!("GPUI style: unsupported :has argument `{inner}`"),
        )));
    }
    Some(Ok((
        GpuiTarget::Has {
            subject_class: subject_class.to_owned(),
            child_class: child_class.to_owned(),
        },
        GpuiPseudo::None,
    )))
}

fn parse_selector(selector: &str) -> Result<(GpuiTarget, GpuiPseudo), CssIssue> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err(CssIssue::error(
            "RANG323",
            "GPUI style: empty selector".to_owned(),
        ));
    }
    if let Some(has) = parse_has_selector(selector) {
        return has;
    }
    if selector.contains(',') || selector.contains(' ') || selector.contains('>') {
        return Err(CssIssue::error(
            "RANG323",
            format!("GPUI style: unsupported selector `{selector}`"),
        ));
    }
    let (base, pseudo) = if let Some((base, rest)) = selector.split_once(':') {
        let pseudo = match rest {
            "hover" => GpuiPseudo::Hover,
            "focus" => GpuiPseudo::Focus,
            "active" => GpuiPseudo::Active,
            "host" if base.is_empty() => {
                return Ok((GpuiTarget::Host, GpuiPseudo::None));
            }
            other if other.starts_with("host") => {
                return Err(CssIssue::error(
                    "RANG323",
                    format!("GPUI style: unsupported :host form `:{other}`"),
                ));
            }
            other => {
                return Err(CssIssue::error(
                    "RANG323",
                    format!("GPUI style: unsupported pseudo `:{other}`"),
                ));
            }
        };
        (base, pseudo)
    } else {
        (selector, GpuiPseudo::None)
    };

    // Bare `:focus` / `:hover` leave an empty base; reject before the vacuous tag match.
    if base.is_empty() {
        return Err(CssIssue::error(
            "RANG323",
            format!("GPUI style: unsupported selector `{selector}`"),
        ));
    }
    if let Some(class) = base.strip_prefix('.') {
        if class.is_empty()
            || class.contains('.')
            || !class
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(CssIssue::error(
                "RANG323",
                format!("GPUI style: unsupported class selector `{selector}`"),
            ));
        }
        return Ok((GpuiTarget::Class(class.to_owned()), pseudo));
    }
    if base
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Ok((GpuiTarget::Tag(base.to_ascii_lowercase()), pseudo));
    }
    Err(CssIssue::error(
        "RANG323",
        format!("GPUI style: unsupported selector `{selector}`"),
    ))
}

fn next_rule(css: &str) -> Option<(&str, &str, &str)> {
    let start = css.find('{')?;
    let selector = css[..start].trim();
    let mut depth = 0usize;
    let bytes = css.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    let body = css[start + 1..i].trim();
                    let rest = css[i + 1..].trim_start();
                    return Some((selector, body, rest));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Drop `@layer a, b, c;` preludes so the next `{` opens a real rule or `@layer` block.
fn strip_layer_imports(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    for line in css.lines() {
        let t = line.trim();
        if t.starts_with("@layer") && t.ends_with(';') && !t.contains('{') {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(c2) = chars.next() {
                if c2 == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_layer_blocks_for_demo_shell() {
        let sheet = parse_flat_css_to_gpui_with(
            r"
            @layer base, components;
            @layer base {
              .demo__panel { background: #1e222d; padding: 1rem; }
            }
            ",
            true,
        );
        let panel = sheet.decls_for("div", &["demo__panel"], false);
        assert!(
            panel
                .iter()
                .any(|d| d.property == "background-color" || d.property == "background"),
            "{panel:?}"
        );
        assert!(panel.iter().any(|d| d.property == "padding"), "{panel:?}");
    }

    #[test]
    fn compiles_host_and_button_rules() {
        let sheet = compile_scss_to_gpui(
            r"
            :host { padding: 12px; background-color: #334155; }
            button { color: #f8fafc; border-radius: 6px; }
            button:hover { opacity: 0.9; }
            .primary { font-weight: 700; }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        assert!(
            sheet
                .rules
                .iter()
                .any(|r| matches!(r.target, GpuiTarget::Host))
        );
        let button = sheet.decls_for("button", &[], false);
        assert!(button.iter().any(|d| d.property == "color"));
        let primary = sheet.decls_for("div", &["primary"], false);
        assert!(primary.iter().any(|d| d.property == "font-weight"));
    }

    #[test]
    fn unsupported_property_is_diagnostic() {
        let sheet = parse_flat_css_to_gpui("div { filter: blur(2px); }");
        assert!(!sheet.ok());
        assert!(
            sheet
                .issues
                .iter()
                .any(|i| i.code == "RANG322" || i.message.contains("filter"))
        );
    }

    #[test]
    fn scss_compile_error_and_selector_diagnostics() {
        let bad_scss = compile_scss_to_gpui("@mixin broken {");
        assert!(!bad_scss.ok());
        assert!(bad_scss.issues.iter().any(|i| i.code == "RANG301"));

        let sheet = parse_flat_css_to_gpui(
            r"
            /* block comment */
            div { color calc(1px); }
            div { color: calc(1px); }
            :host-context(body) { color: red; }
            :focus { color: red; }
            :active { color: red; }
            :hover-weird { color: red; }
            .a.b { color: red; }
            #id { color: red; }
            * { color: red; }
            button:focus { opacity: 0.5; }
            ",
        );
        assert!(sheet.issues.iter().any(|i| i.code == "RANG320"));
        assert!(sheet.issues.iter().any(|i| i.code == "RANG321"));
        assert!(sheet.issues.iter().any(|i| i.code == "RANG323"));
        assert!(
            sheet
                .rules
                .iter()
                .any(|r| matches!(r.pseudo, GpuiPseudo::Focus))
        );
    }

    #[test]
    fn empty_and_host_selector_edges() {
        assert!(parse_selector("").is_err());
        assert!(parse_selector(":host").is_ok());
        assert!(parse_selector(":host-context(x)").is_err());
        assert!(parse_selector(".only").is_ok());
        assert!(parse_selector("div.only").is_err());
        assert!(parse_selector(":active").is_err());
        assert!(parse_selector(":focus").is_err());
        assert!(parse_selector("div, span").is_err());
        assert!(parse_selector("div span").is_err());
        assert!(parse_selector("div > span").is_err());
        assert!(parse_selector(".primary[data-x]").is_err());
        assert!(next_rule("").is_none());
        assert!(next_rule("div { color: red").is_none());
        let nested = next_rule("div { .x { color: red; } }").expect("nested");
        assert_eq!(nested.0, "div");
        assert!(nested.1.contains(".x"));
    }

    #[test]
    fn class_specificity_overrides_tag() {
        let sheet =
            parse_flat_css_to_gpui(".primary { color: #ffffff; } button { color: #000000; }");
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let decls = sheet.decls_for("button", &["primary"], false);
        assert_eq!(decls.last().map(|d| d.value.as_str()), Some("#ffffff"));
    }

    #[test]
    fn comma_selector_applies_decls_to_each_group() {
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .item-list__implicit th,
            .item-list__implicit td {
              padding: 0.25rem 0.45rem;
              border: 1px solid #434651;
            }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let th = sheet.decls_for("th", &[], false);
        let td = sheet.decls_for("td", &[], false);
        assert!(
            th.iter().any(|d| d.property == "padding"),
            "th missing padding: {th:?}"
        );
        assert!(
            td.iter().any(|d| d.property == "padding"),
            "td missing padding (comma group dropped): {td:?}"
        );
        assert!(
            td.iter().any(|d| d.property == "border"),
            "td missing border: {td:?}"
        );
    }

    #[test]
    fn best_effort_flattens_descendants_and_resolves_app_vars() {
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .seed-bar {
              label { color: var(--app-text); font-size: 0.875rem; }
              .btn { background: var(--app-accent); color: #fff; }
            }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let label = sheet.decls_for("label", &[], false);
        assert!(
            label
                .iter()
                .any(|d| d.property == "color" && d.value == "#d1d4dc"),
            "{label:?}"
        );
        let btn = sheet.decls_for("button", &["btn"], false);
        assert!(
            btn.iter()
                .any(|d| d.property == "background" && d.value == "#ce422b"),
            "{btn:?}"
        );
    }

    #[test]
    fn best_effort_slot_text_styles_land_on_parent_class() {
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .named-slots__header {
              :where(h1, .header) {
                font-size: 0.95rem;
                font-weight: 600;
                color: var(--app-section-header-text);
              }
            }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let header = sheet.decls_for("header", &["named-slots__header"], false);
        assert!(
            header
                .iter()
                .any(|d| d.property == "color" && d.value == "#e8e8e8"),
            "slot header styles must attach to parent class: {header:?}"
        );
    }

    #[test]
    fn substitute_app_css_vars_handles_fallback() {
        let out = substitute_app_css_vars(
            "color: var(--app-text, #111); border: 1px solid var(--app-border);",
        );
        assert!(out.contains("#d1d4dc"), "{out}");
        assert!(out.contains("#434651"), "{out}");
        assert!(!out.contains("var("), "{out}");
    }

    #[test]
    fn parses_input_type_selector() {
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .wrap input[type='text'] { width: 100%; }
            .wrap input[type='checkbox'] { width: 1rem; }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let text = sheet.decls_for_element("input", &[], false, Some("text"));
        assert!(
            text.iter()
                .any(|d| d.property == "width" && d.value == "100%"),
            "{text:?}"
        );
        let check = sheet.decls_for_element("input", &[], false, Some("checkbox"));
        assert!(
            check
                .iter()
                .any(|d| d.property == "width" && d.value == "1rem"),
            "{check:?}"
        );
        assert!(
            !text.iter().any(|d| d.value == "1rem"),
            "text must not get checkbox width: {text:?}"
        );
    }

    #[test]
    fn parses_class_has_class_selector() {
        let sheet = compile_scss_to_gpui_best_effort(
            r"
            .color-field:has(.color-field__palette--open) {
              border-color: var(--app-accent);
              background: var(--app-surface-elevated);
            }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let rules = sheet.has_class_rules_for(&["color-field"]);
        assert_eq!(rules.len(), 1, "{rules:?}");
        assert_eq!(rules[0].0, "color-field__palette--open");
        assert!(
            rules[0]
                .1
                .iter()
                .any(|d| d.property == "border-color" && d.value == "#ce422b"),
            "{:?}",
            rules[0].1
        );
        assert_eq!(
            sheet.decls_for("div", &["color-field"], false).len(),
            0,
            "subject without :has must stay unstyled"
        );
    }

    #[test]
    fn pseudo_declarations_keep_specificity_and_source_order() {
        let sheet = compile_scss_to_gpui(
            r"
            div:hover { color: #111111; }
            .item:hover { color: #222222; }
            .item:hover { background: #333333; }
            .item:focus { color: #444444; }
            ",
        );
        assert!(sheet.ok(), "{:?}", sheet.issues);
        let hover =
            sheet.decls_for_element_pseudo("div", &["item"], false, None, GpuiPseudo::Hover);
        assert_eq!(
            hover
                .iter()
                .map(|decl| decl.value.as_str())
                .collect::<Vec<_>>(),
            ["#111111", "#222222", "#333333"]
        );
        let focus =
            sheet.decls_for_element_pseudo("div", &["item"], false, None, GpuiPseudo::Focus);
        assert_eq!(focus.len(), 1);
        assert_eq!(focus[0].value, "#444444");
        assert_eq!(
            sheet.decls_for_element("div", &["item"], false, None),
            Vec::<&GpuiDecl>::new()
        );
    }

    #[test]
    fn input_has_lenient_and_var_edges() {
        let mut sheet = GpuiStyleSheet::default();
        assert!(sheet.ok());
        sheet.issues.push(CssIssue::error("RANG301", "x"));
        assert!(!sheet.ok());

        let typed = parse_flat_css_to_gpui_with(
            r#"
            @media (min-width: 1px) { div { color: red; } }
            @keyframes spin { from { color: red; } }
            @layer extra { input[type="text"] { width: 100%; } }
            button:hover { color: #fff; }
            .subject:has(.child) { color: #000; }
            , { color: #111; }
            "#,
            true,
        );
        assert!(
            typed
                .decls_for_element("input", &[], false, Some("text"))
                .iter()
                .any(|d| d.property == "width")
        );
        let _ = typed.decls_for("input", &[], false);
        assert_eq!(typed.has_class_rules_for(&["subject"]).len(), 1);
        assert_eq!(typed.has_class_rules_for(&["nope"]).len(), 0);
        let hover = parse_flat_css_to_gpui("button:hover { color: #fff; }");
        assert_eq!(hover.has_class_rules_for(&["x"]).len(), 0);

        let failed = compile_scss_to_gpui_best_effort("{");
        assert!(!failed.ok());
        let failed_strict = compile_scss_to_gpui("{");
        assert!(!failed_strict.ok());

        assert!(parse_input_type_selector(r#"input[type=""]"#).is_none());
        assert!(parse_input_type_selector("input[name=x]").is_none());
        assert!(parse_input_type_selector(r#"input[type="color"]"#).is_some());
        assert_eq!(strip_attr_selectors(r#"div[data-x="1"]"#), "div");
        assert!(parse_has_selector(".a:has(.b) trailing").is_some());
        assert!(parse_has_selector("div:has(.b)").is_none());
        assert!(
            parse_has_selector(". :has(.b)").is_none() || parse_has_selector(".:has(.b)").is_none()
        );
        let trail = parse_has_selector(".ok:has(.nope!)");
        assert!(trail.is_some());

        let vars = substitute_app_css_vars(
            "color: var(--app-text); other: var(--missing, x); broken: var(",
        );
        assert!(vars.contains("#d1d4dc"));
        assert_eq!(find_matching_paren("x)"), Some(1));
        assert!(find_matching_paren("nope").is_none());
        assert!(is_supported_property("overflow"));
        assert!(is_supported_property("pointer-events"));
        let _ = parse_selector_lenient(".named-slots__header :where(h1)");
        let _ = is_slot_text_target("h2");
        let _ = is_slot_text_target(".header");

        let layer_issues = parse_flat_css_to_gpui(
            r"
            @layer extra {
              div { filter: blur(1px); }
            }
            ",
        );
        assert!(!layer_issues.ok());
        assert!(layer_issues.issues.iter().any(|i| i.code == "RANG322"));

        assert_eq!(find_matching_paren("a(b)c)"), Some(5));
        let _ = parse_selector_lenient(".outer .a.b p");
        assert!(parse_has_selector(".:has(.b)").is_none());
        assert!(parse_has_selector(".ok!:has(.b)").is_none());
    }
}
