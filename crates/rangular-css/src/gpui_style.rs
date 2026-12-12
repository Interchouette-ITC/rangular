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
        let mut matched: Vec<(u8, usize, &GpuiDecl)> = Vec::new();
        for (source_idx, rule) in self.rules.iter().enumerate() {
            if rule.pseudo != GpuiPseudo::None {
                continue;
            }
            let specificity = match &rule.target {
                GpuiTarget::Host if as_host => 0u8,
                GpuiTarget::Tag(t) if t.eq_ignore_ascii_case(tag) => 1,
                GpuiTarget::Class(c) if classes.contains(&c.as_str()) => 2,
                _ => continue,
            };
            for decl in &rule.decls {
                matched.push((specificity, source_idx, decl));
            }
        }
        matched.sort_by_key(|(spec, idx, _)| (*spec, *idx));
        matched.into_iter().map(|(_, _, decl)| decl).collect()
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
        },
    }
}

/// Parse already-flat CSS into a GPUI style sheet.
#[must_use]
pub fn parse_flat_css_to_gpui(css: &str) -> GpuiStyleSheet {
    let mut sheet = GpuiStyleSheet::default();
    let css = strip_comments(css);
    let mut rest = css.as_str();
    while let Some((selector, body, next)) = next_rule(rest) {
        rest = next;
        match parse_selector(selector) {
            Ok((target, pseudo)) => {
                let (decls, mut issues) = parse_decls(body);
                sheet.issues.append(&mut issues);
                if !decls.is_empty() {
                    sheet.rules.push(GpuiRule {
                        target,
                        pseudo,
                        decls,
                    });
                }
            }
            Err(issue) => sheet.issues.push(issue),
        }
    }
    sheet
}

/// Returns whether `property` is in the supported GPUI mapping set.
#[must_use]
pub fn is_supported_property(property: &str) -> bool {
    matches!(
        normalize_prop(property).as_str(),
        "display"
            | "flex-direction"
            | "align-items"
            | "justify-content"
            | "gap"
            | "width"
            | "height"
            | "min-width"
            | "min-height"
            | "max-width"
            | "max-height"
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
            | "border-radius"
            | "font-size"
            | "font-weight"
            | "text-align"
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

fn parse_selector(selector: &str) -> Result<(GpuiTarget, GpuiPseudo), CssIssue> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err(CssIssue::error(
            "RANG323",
            "GPUI style: empty selector".to_owned(),
        ));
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
}
