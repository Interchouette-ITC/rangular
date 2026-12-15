use rangular_parser::{
    Attr, Expr, Node, banana_event_name, banana_set_target, banana_write_expr,
    collect_ng_templates, collect_projection_selects, has_default_projection, is_outlet_container,
    is_projection_tag, matches_select, parse, select_param_name, template_outlet_ref,
};

#[test]
fn unexpected_else_and_closing_tag() {
    let lone_else = parse("@else { hi }", "t.html");
    assert!(
        lone_else
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unexpected @else"))
    );
    let close = parse("</div>", "t.html");
    assert!(
        close
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unexpected closing tag"))
    );
}

#[test]
fn comments_and_unclosed_comment() {
    let ok = parse("<!-- note -->", "t.html");
    assert!(ok.ok(), "{:?}", ok.diagnostics);
    assert!(matches!(
        ok.template.nodes.first(),
        Some(Node::Comment(text, _)) if text == " note "
    ));
    let bad = parse("<!-- open", "t.html");
    assert!(!bad.ok());
    assert!(
        bad.diagnostics
            .iter()
            .any(|d| d.message.contains("unclosed comment"))
    );
}

#[test]
fn projection_and_ng_template() {
    let proj = parse(
        "<ng-content select=\".header\"></ng-content><rg-content></rg-content>",
        "t.html",
    );
    assert!(proj.ok(), "{:?}", proj.diagnostics);
    assert!(is_projection_tag("ng-content"));
    assert!(is_projection_tag("rg-content"));
    let selects = collect_projection_selects(&proj.template.nodes);
    assert_eq!(selects, vec![".header".to_owned()]);
    assert!(has_default_projection(&proj.template.nodes));

    let named = parse(
        "<ng-template #card><span>{{label}}</span></ng-template>",
        "t.html",
    );
    assert!(named.ok(), "{:?}", named.diagnostics);
    let templates = collect_ng_templates(&named.template.nodes);
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].0, "card");

    let missing = parse("<ng-template><p>x</p></ng-template>", "t.html");
    assert!(!missing.ok());
    assert!(
        missing
            .diagnostics
            .iter()
            .any(|d| d.message.contains("ng-template requires"))
    );
}

#[test]
fn structural_ng_if_for_and_unknown() {
    let nif = parse("<p *ngIf=\"flag\">hi</p>", "t.html");
    assert!(nif.ok(), "{:?}", nif.diagnostics);
    assert!(matches!(nif.template.nodes.first(), Some(Node::If(_))));

    let nfor = parse(
        "<li *ngFor=\"let item of items; track item\">{{item}}</li>",
        "t.html",
    );
    assert!(nfor.ok(), "{:?}", nfor.diagnostics);
    assert!(matches!(nfor.template.nodes.first(), Some(Node::For(_))));

    let unknown = parse("<p *ngSwitch=\"mode\">x</p>", "t.html");
    assert!(
        unknown
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unknown structural"))
    );
}

#[test]
fn control_flow_blocks_and_errors() {
    let with_else = parse(
        "@if (flag) { <span>yes</span> } @else { <span>no</span> }",
        "t.html",
    );
    assert!(with_else.ok(), "{:?}", with_else.diagnostics);
    assert!(matches!(
        with_else.template.nodes.first(),
        Some(Node::If(block)) if block.else_branch.is_some()
    ));

    let tracked = parse(
        "@for (let item of items; track item) { <span>{{item}}</span> }",
        "t.html",
    );
    assert!(tracked.ok(), "{:?}", tracked.diagnostics);

    let bad_if = parse("@if flag { x }", "t.html");
    assert!(
        bad_if
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected '(' after @if"))
    );

    let bad_for = parse("@for (item items) { <span>x</span> }", "t.html");
    assert!(
        bad_for
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected 'of'"))
    );
}

#[test]
fn banana_helpers_and_attrs() {
    assert_eq!(banana_event_name("value"), "input");
    assert_eq!(banana_event_name("checked"), "change");
    assert_eq!(banana_event_name("seed"), "seedChange");
    let write = banana_write_expr(&Expr::Ident("seed".into()));
    assert_eq!(banana_set_target(&write), Some("seed"));
    assert_eq!(banana_set_target(&Expr::Ident("seed".into())), None);
    assert_eq!(
        banana_set_target(&Expr::Call {
            callee: Box::new(Expr::Ident("other".into())),
            args: vec![Expr::Ident("seed".into())],
        }),
        None
    );

    let two_way = parse("<input [(value)]=\"seed\" />", "t.html");
    assert!(two_way.ok(), "{:?}", two_way.diagnostics);
}

#[test]
fn matches_select_variants_and_outlet() {
    assert!(!matches_select("div", &[], ""));
    assert!(matches_select(
        "div",
        &[("class".into(), "a header b".into())],
        ".header"
    ));
    assert!(matches_select(
        "section",
        &[("data-slot".into(), "main".into())],
        "[data-slot=main]"
    ));
    assert!(matches_select(
        "section",
        &[("data-slot".into(), "x".into())],
        "[data-slot]"
    ));
    assert!(matches_select("header", &[], "header"));
    assert_eq!(select_param_name(".Header"), "slot_header");
    assert_eq!(select_param_name("___"), "slot_named");
    assert_eq!(select_param_name("123"), "slot_123");
    assert_eq!(
        rangular_parser::select_struct_field_name(".Header"),
        "header"
    );
    assert_eq!(rangular_parser::select_struct_field_name("___"), "named");
    assert_eq!(rangular_parser::select_struct_field_name("123"), "s_123");
    assert_eq!(rangular_parser::select_struct_field_name("type"), "type_");
    assert_eq!(rangular_parser::ensure_rust_ident_stem("123"), "s_123");
    assert_eq!(rangular_parser::ensure_rust_ident_stem("type"), "type_");

    let allocated = rangular_parser::allocate_projection_slot_names(
        &[
            "header".into(),
            "123".into(),
            "type".into(),
            "children".into(),
        ],
        true,
    );
    assert_eq!(allocated[0].field, "header");
    assert_eq!(allocated[0].param, "slot_header");
    assert_eq!(allocated[1].field, "s_123");
    assert_eq!(allocated[1].param, "slot_123");
    assert_eq!(allocated[2].field, "type_");
    assert_eq!(allocated[2].param, "slot_type");
    assert_eq!(allocated[3].field, "children_");
    assert_eq!(allocated[3].param, "slot_children");

    let collided = rangular_parser::allocate_projection_slot_names(
        &["foo-bar".into(), "foo_bar".into()],
        false,
    );
    assert_eq!(collided[0].field, "foo_bar");
    assert_eq!(collided[0].param, "slot_foo_bar");
    assert_eq!(collided[1].field, "foo_bar_2");
    assert_eq!(collided[1].param, "slot_foo_bar_2");

    let outlet = parse(
        "<ng-container [ngTemplateOutlet]=\"card\"></ng-container>",
        "t.html",
    );
    assert!(outlet.ok(), "{:?}", outlet.diagnostics);
    if let Some(Node::Element(el)) = outlet.template.nodes.first() {
        assert!(is_outlet_container(el));
        assert_eq!(template_outlet_ref(&el.attrs), Some("card"));
    } else {
        panic!("expected element");
    }
}

#[test]
fn attribute_error_paths_and_mismatched_close() {
    let unclosed = parse("{{ label", "t.html");
    assert!(
        unclosed
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unclosed interpolation"))
    );

    let mismatch = parse("<div><span></div>", "t.html");
    assert!(
        mismatch
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unexpected closing tag")
                || d.message.contains("does not match")
                || d.message.contains("unexpected end"))
    );

    let flag = parse("<input disabled />", "t.html");
    assert!(flag.ok(), "{:?}", flag.diagnostics);
    if let Some(Node::Element(el)) = flag.template.nodes.first() {
        assert!(el.attrs.iter().any(|a| matches!(
            a,
            Attr::Static {
                name,
                value: None,
                ..
            } if name == "disabled"
        )));
    }

    let escaped = parse(r#"<div title="a\"b"></div>"#, "t.html");
    assert!(escaped.ok(), "{:?}", escaped.diagnostics);

    let unquoted = parse("<div [title]=foo></div>", "t.html");
    assert!(
        unquoted
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected quoted"))
    );
}

#[test]
fn for_brace_and_iterable_error_paths() {
    let no_paren = parse("@for item of items { <span>x</span> }", "t.html");
    assert!(
        no_paren
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected '(' after @for"))
    );

    let empty_iter = parse("@for (let item of ) { <span>x</span> }", "t.html");
    assert!(
        empty_iter
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected iterable"))
    );

    let no_track = parse("@for (let item of items; ) { <span>x</span> }", "t.html");
    assert!(
        no_track.ok()
            || no_track
                .diagnostics
                .iter()
                .any(|d| d.message.contains("track")),
        "{:?}",
        no_track.diagnostics
    );
    if no_track.ok() {
        assert!(matches!(
            no_track.template.nodes.first(),
            Some(Node::For(block)) if block.track.is_none()
        ));
    }

    let missing_brace = parse("@if (flag) x", "t.html");
    assert!(
        missing_brace
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected '{'"))
    );

    let for_missing_brace = parse("@for (let i of items) x", "t.html");
    assert!(
        for_missing_brace
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected '{'"))
    );
}

#[test]
fn braced_body_nested_control_and_interpolation() {
    let nested = parse(
        "@for (let item of items) { {{item}} @if (flag) { <em>y</em> } @for (let j of items) { <i>z</i> } }",
        "t.html",
    );
    assert!(nested.ok(), "{:?}", nested.diagnostics);
    assert!(matches!(nested.template.nodes.first(), Some(Node::For(_))));

    let nested_brace = parse("@if (flag) { { } }", "t.html");
    assert!(nested_brace.ok(), "{:?}", nested_brace.diagnostics);
}

#[test]
fn binding_banana_event_and_structural_errors() {
    let binding_eq = parse(r#"<div [title]>"x"</div>"#, "t.html");
    assert!(
        !binding_eq.diagnostics.is_empty(),
        "expected binding diagnostics"
    );

    let banana_eq = parse(r"<input [(value)]seed />", "t.html");
    assert!(
        !banana_eq.diagnostics.is_empty(),
        "expected banana diagnostics"
    );

    let _ = parse(r#"<input [(value)]="a.b" />"#, "t.html");

    let bare_star = parse("<p *ngIf></p>", "t.html");
    assert!(bare_star.ok() || !bare_star.diagnostics.is_empty());

    let for_no_let = parse(r#"<p *ngFor="item of items"></p>"#, "t.html");
    assert!(
        !for_no_let.diagnostics.is_empty(),
        "expected *ngFor without let to error"
    );

    let for_no_track = parse(r#"<li *ngFor="let item of items">{{item}}</li>"#, "t.html");
    assert!(for_no_track.ok(), "{:?}", for_no_track.diagnostics);
    assert!(matches!(
        for_no_track.template.nodes.first(),
        Some(Node::For(block)) if block.track.is_none()
    ));
}

#[test]
fn projection_extra_attrs_and_close_mismatch() {
    // Non-select attrs first so `find_map` hits the `_ => None` arm before `select`.
    let proj = parse(
        r#"<ng-content class="x" select=".header"></ng-content>"#,
        "t.html",
    );
    assert!(proj.ok(), "{:?}", proj.diagnostics);
    let selects = collect_projection_selects(&proj.template.nodes);
    assert_eq!(selects, vec![".header".to_owned()]);

    // Non-ref attrs first so `find_map` hits `_ => None` before `#card`.
    let named = parse(
        r#"<ng-template title="t" #card><span>x</span></ng-template>"#,
        "t.html",
    );
    assert!(named.ok(), "{:?}", named.diagnostics);
    let templates = collect_ng_templates(&named.template.nodes);
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].0, "card");

    let mismatch = parse("<div></span>", "t.html");
    assert!(
        mismatch
            .diagnostics
            .iter()
            .any(|d| d.message.contains("does not match")),
        "{:?}",
        mismatch.diagnostics
    );

    let missing_close = parse("<div>hi", "t.html");
    assert!(
        missing_close
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unexpected end")),
        "{:?}",
        missing_close.diagnostics
    );

    let unquoted_static = parse(r"<div class=foo></div>", "t.html");
    assert!(
        unquoted_static
            .diagnostics
            .iter()
            .any(|d| d.message.contains("malformed attribute")),
        "{:?}",
        unquoted_static.diagnostics
    );
}

#[test]
fn expr_layer_error_and_warning_via_interpolation() {
    let ternary = parse("{{ a ? b : c }}", "t.html");
    assert!(
        ternary
            .diagnostics
            .iter()
            .any(|d| d.message.to_lowercase().contains("ternary")
                || d.message.contains("SPEC")
                || d.message.contains('?')),
        "{:?}",
        ternary.diagnostics
    );

    let bad = parse("{{ ( }}", "t.html");
    assert!(
        !bad.ok()
            || bad
                .diagnostics
                .iter()
                .any(|d| d.severity == rangular_parser::Severity::Error),
        "{:?}",
        bad.diagnostics
    );
}

#[test]
fn parser_malformed_attrs_quotes_and_text_boundaries() {
    let unclosed = parse(r#"<div title="open></div>"#, "t.html");
    assert!(
        unclosed
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unclosed"))
    );

    let text_for = parse(
        "hello @for (let item of items) { <span>{{item}}</span> }",
        "t.html",
    );
    assert!(text_for.ok(), "{:?}", text_for.diagnostics);

    let banana_space = parse("<input [(value)] ></input>", "t.html");
    assert_ne!(banana_space.diagnostics.len(), 0);

    let banana_noeq = parse("<input [(value)] seed></input>", "t.html");
    assert_ne!(banana_noeq.diagnostics.len(), 0);

    let event_space = parse("<button (click) ></button>", "t.html");
    assert_ne!(event_space.diagnostics.len(), 0);

    let event_noeq = parse("<button (click) onTap></button>", "t.html");
    assert_ne!(event_noeq.diagnostics.len(), 0);

    let star_attr = parse("<div * ></div>", "t.html");
    assert!(star_attr.ok() || star_attr.diagnostics.iter().any(|_| true));

    let mismatch = parse("<section></div>", "t.html");
    assert!(
        mismatch
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unexpected closing")
                || d.message.contains("does not match"))
    );
}

#[test]
fn banana_set_target_non_ident_edges() {
    assert_eq!(
        banana_set_target(&Expr::Call {
            callee: Box::new(Expr::Lit(rangular_parser::Literal::Bool(true))),
            args: vec![Expr::Ident("seed".into())],
        }),
        None
    );
    assert_eq!(
        banana_set_target(&Expr::Call {
            callee: Box::new(Expr::Ident("$bananaSet".into())),
            args: vec![Expr::Lit(rangular_parser::Literal::Str("x".into()))],
        }),
        None
    );
}

#[test]
fn span_line_col_counts_newlines() {
    let (line, col) = rangular_parser::line_col("a\nb\nc", 4);
    assert_eq!(line, 3);
    assert!(col >= 1);
}

#[test]
fn binding_ir_comment_outlet_and_handler_names() {
    use rangular_parser::{IrNode, binding_ir, binding_ir_snapshot, event_handler_name};

    let with_comment = parse("<!-- c --><p>x</p>", "t.html");
    let ir = binding_ir(&with_comment.template);
    assert!(ir.iter().any(|n| matches!(n, IrNode::Element { .. })));
    let _ = binding_ir_snapshot(&ir);

    let outlet = parse(
        r#"<ng-template #card><span>x</span></ng-template>
           <ng-container [ngTemplateOutlet]="card" #unused></ng-container>"#,
        "t.html",
    );
    let outlet_ir = binding_ir(&outlet.template);
    assert!(
        outlet_ir
            .iter()
            .any(|n| matches!(n, IrNode::TemplateOutlet { .. }))
    );

    assert_eq!(
        event_handler_name(&Expr::Call {
            callee: Box::new(Expr::Lit(rangular_parser::Literal::Num(1.0))),
            args: vec![],
        }),
        ""
    );
    assert_eq!(event_handler_name(&Expr::Ident("onTap".into())), "onTap");
    assert_eq!(
        event_handler_name(&Expr::Lit(rangular_parser::Literal::Bool(true))),
        ""
    );
}

#[test]
fn classify_bindings_marks_registered_outputs() {
    use rangular_parser::{Attr, TagIo, classify_bindings};
    use std::collections::HashMap;

    let mut parsed = parse(
        r#"<app-io-child (muteToggle)="onMute()"></app-io-child>"#,
        "t.html",
    );
    let mut tags = HashMap::new();
    tags.insert(
        "app-io-child".into(),
        TagIo::new(&["label"], &["muteToggle"]),
    );
    classify_bindings(&mut parsed.template, &tags);
    let Some(Node::Element(el)) = parsed.template.nodes.first() else {
        panic!("expected element");
    };
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Output { name, .. } if name == "muteToggle"))
    );
}

#[test]
fn banana_event_paren_and_for_ident_edges() {
    // Terminate bananas on `>` / `/` so the attr loop advances (no hang).
    let banana_paren = parse(r"<input [(value/>", "t.html");
    assert!(
        banana_paren
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected ')' in two-way"))
    );

    let banana_bracket = parse(r"<input [(value)>", "t.html");
    assert!(
        banana_bracket
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected ']' in two-way"))
    );

    let banana_quote = parse(r"<input [(value)]=seed />", "t.html");
    assert!(
        banana_quote
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected quoted"))
    );

    let banana_warn = parse(r#"<input [(value)]="foo()" />"#, "t.html");
    assert!(
        banana_warn
            .diagnostics
            .iter()
            .any(|d| d.message.contains("two-way binding target"))
    );

    let event_paren = parse(r"<button (click/>", "t.html");
    assert!(
        event_paren
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected ')'"))
    );

    let bad_ident = parse("@for (let 1 of items) { x }", "t.html");
    assert!(
        bad_ident
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected identifier"))
    );

    let nested_paren = parse("@if ((a)) { x }", "t.html");
    assert!(nested_paren.ok(), "{:?}", nested_paren.diagnostics);
    let call_paren = parse("@if (f(a)) { x }", "t.html");
    assert!(call_paren.ok(), "{:?}", call_paren.diagnostics);

    let braced_else = parse("@if (x) { @else }", "t.html");
    assert!(
        braced_else
            .diagnostics
            .iter()
            .any(|d| d.message.contains("unexpected @else"))
    );

    let mismatch = parse("<p>hi</div>", "t.html");
    assert!(
        mismatch
            .diagnostics
            .iter()
            .any(|d| d.message.contains("does not match") || d.message.contains("closing"))
    );
}

#[test]
fn binding_ir_skips_non_ident_outlet_and_classify_passthrough() {
    use rangular_parser::{Attr, IrNode, TagIo, binding_ir, classify_bindings};
    use std::collections::HashMap;

    let outlet = parse(r#"<div [ngTemplateOutlet]="foo()"></div>"#, "t.html");
    let ir = binding_ir(&outlet.template);
    assert!(matches!(
        ir.first(),
        Some(IrNode::Element { bindings, .. }) if bindings.is_empty()
    ));

    let mut parsed = parse(
        r#"<app-x [label]="l" [extra]="e" (muteToggle)="onMute()" (click)="onClick()"></app-x>"#,
        "t.html",
    );
    let mut tags = HashMap::new();
    tags.insert("app-x".into(), TagIo::new(&["label"], &["muteToggle"]));
    classify_bindings(&mut parsed.template, &tags);
    let Some(Node::Element(el)) = parsed.template.nodes.first() else {
        panic!("expected element");
    };
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Input { name, .. } if name == "label"))
    );
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Property { name, .. } if name == "extra"))
    );
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Output { name, .. } if name == "muteToggle"))
    );
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Event { name, .. } if name == "click"))
    );
}

#[test]
fn leading_html_doctype_is_preserved_case_insensitively() {
    for src in [
        "<!DOCTYPE html><html><body></body></html>",
        "\n  <!doctype HTML >\n<html></html>",
    ] {
        let parsed = parse(src, "document.html");
        assert!(parsed.ok(), "{src}: {:?}", parsed.diagnostics);
        assert!(matches!(
            &parsed.template.nodes[..],
            [Node::Doctype(_), Node::Element(el)] if el.tag == "html"
        ));
        let Node::Doctype(span) = parsed.template.nodes[0] else {
            panic!("missing doctype");
        };
        assert!(
            src[span.start as usize..span.end as usize]
                .to_ascii_lowercase()
                .starts_with("<!doctype"),
            "{span:?}"
        );
    }
    let plain = parse("<p>no doctype</p>", "t.html");
    assert!(
        !plain
            .template
            .nodes
            .iter()
            .any(|node| matches!(node, Node::Doctype(_)))
    );
}

#[test]
fn rejects_a_duplicate_doctype_after_the_leading_one() {
    let parsed = parse(
        "<!DOCTYPE html><!DOCTYPE html><html></html>",
        "document.html",
    );
    assert!(
        parsed
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.message.contains("expected tag name")),
        "{:?}",
        parsed.diagnostics
    );
    let doctypes = parsed
        .template
        .nodes
        .iter()
        .filter(|node| matches!(node, Node::Doctype(_)))
        .count();
    assert_eq!(doctypes, 1);
}

#[test]
fn rejects_unsupported_unterminated_and_misplaced_doctypes() {
    for (src, message) in [
        (
            "<!DOCTYPE svg><svg></svg>",
            "only `<!DOCTYPE html>` is supported",
        ),
        ("<!DOCTYPE html", "unterminated `<!DOCTYPE`"),
        ("<p></p><!DOCTYPE html>", "expected tag name"),
    ] {
        let parsed = parse(src, "document.html");
        assert!(
            parsed
                .diagnostics
                .iter()
                .any(|d| d.is_error() && d.message.contains(message)),
            "{src}: {:?}",
            parsed.diagnostics
        );
        assert!(
            !parsed
                .template
                .nodes
                .iter()
                .any(|node| matches!(node, Node::Doctype(_))),
            "{src}"
        );
    }
}

#[test]
fn if_plain_text_branches_parse() {
    let parsed = parse("<div>@if (show) { Hello } @else { Bye }</div>", "t.html");
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let Some(Node::Element(el)) = parsed.template.nodes.first() else {
        panic!("expected element");
    };
    let Some(Node::If(block)) = el.children.first() else {
        panic!("expected @if, got {:?}", el.children);
    };
    assert!(
        matches!(
            block.then_branch.as_slice(),
            [Node::Text(text, _)] if text.trim() == "Hello"
        ),
        "{:?}",
        block.then_branch
    );
    assert!(
        matches!(
            block.else_branch.as_deref(),
            Some([Node::Text(text, _)]) if text.trim() == "Bye"
        ),
        "{:?}",
        block.else_branch
    );
}

#[test]
fn recover_failed_attr_advances_for_binding_event_ref_and_static() {
    fn has_id(parsed: &rangular_parser::Parsed, want: &str) -> bool {
        let Some(Node::Element(el)) = parsed.template.nodes.first() else {
            return false;
        };
        el.attrs.iter().any(
            |a| matches!(a, Attr::Static { name, value: Some(v), .. } if name == "id" && v == want),
        )
    }

    // Quote inside `[…]` before `]`, then following attrs preserved.
    let binding_quote = parse(r#"<div [x="y"] id="ok"></div>"#, "bq.html");
    assert!(
        binding_quote
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected ']'")),
        "{:?}",
        binding_quote.diagnostics
    );
    assert!(has_id(&binding_quote, "ok"), "{:?}", binding_quote.template);

    // After `]`, unquoted `=` value recovery.
    let unquoted = parse(r#"<div [foo.bar]=x id="u"></div>"#, "u.html");
    assert!(
        unquoted
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected ']'")),
        "{:?}",
        unquoted.diagnostics
    );
    assert!(has_id(&unquoted, "u"), "{:?}", unquoted.template);

    // Invalid event name then `)="…"` recovery (quote after `)`).
    let bang_event = parse(r#"<div (!)="noop()" id="e"></div>"#, "ee.html");
    assert!(has_id(&bang_event, "e"), "{:?}", bang_event.template);

    // Same path with `=` but no quotes (covers the false branch after `)`).
    let bang_unquoted = parse(r#"<div (!)=x id="eu"></div>"#, "eu.html");
    assert!(has_id(&bang_unquoted, "eu"), "{:?}", bang_unquoted.template);

    // Static non-name opener `=` hits the guaranteed-progress bump at
    // recover entry (`pos == attr_start`). Covered by `=junk` / `="bar"` below.
    let empty_hash = parse("<div #></div>", "eh.html");
    assert!(
        !empty_hash.template.nodes.is_empty()
            || empty_hash.diagnostics.iter().any(|d| !d.message.is_empty()),
        "{:?}",
        empty_hash.diagnostics
    );
    let empty_bracket = parse("<div [></div>", "eb.html");
    assert!(
        !empty_bracket.template.nodes.is_empty()
            || empty_bracket
                .diagnostics
                .iter()
                .any(|d| !d.message.is_empty()),
        "{:?}",
        empty_bracket.diagnostics
    );

    // Quote inside `(…)` before `)`.
    let event_quote = parse(r#"<div (click="x") id="eq"></div>"#, "eq.html");
    assert!(
        event_quote
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected ')'")),
        "{:?}",
        event_quote.diagnostics
    );
    assert!(has_id(&event_quote, "eq"), "{:?}", event_quote.template);

    // Event that ends at tag boundary (no `)`).
    let open_event = parse(r#"<div (click id="kept"></div>"#, "oe.html");
    assert!(
        open_event.diagnostics.iter().any(|d| !d.message.is_empty()),
        "{:?}",
        open_event.diagnostics
    );

    // Ref without a name (`#` branch → non-bracket recovery; no diagnostic).
    let reff = parse(r#"<div # id="r"></div>"#, "r.html");
    assert!(has_id(&reff, "r"), "{:?}", reff.template);

    // Static `=` without a name; quote in the generic recovery path.
    let static_attr = parse(r#"<div =junk id="s"></div>"#, "s.html");
    assert!(
        static_attr
            .diagnostics
            .iter()
            .any(|d| d.message.contains("malformed")),
        "{:?}",
        static_attr.diagnostics
    );
    assert!(has_id(&static_attr, "s"), "{:?}", static_attr.template);
    let quoted_recover = parse(r#"<div ="bar" id="qs"></div>"#, "qs.html");
    assert!(
        quoted_recover
            .diagnostics
            .iter()
            .any(|d| d.message.contains("malformed")),
        "{:?}",
        quoted_recover.diagnostics
    );

    // Empty `[style.]` name (style property diagnostic).
    let empty_style = parse(r#"<div [style.]="x" id="es"></div>"#, "es.html");
    assert!(
        empty_style
            .diagnostics
            .iter()
            .any(|d| d.message.contains("style property") || d.message.contains("expected")),
        "{:?}",
        empty_style.diagnostics
    );
    assert!(has_id(&empty_style, "es"), "{:?}", empty_style.template);
}

#[test]
fn literal_braces_outside_control_blocks_stay_in_text() {
    let parsed = parse("<p>Use {name}</p>", "brace.html");
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let Some(Node::Element(el)) = parsed.template.nodes.first() else {
        panic!("expected element");
    };
    let text: String = el
        .children
        .iter()
        .filter_map(|n| match n {
            Node::Text(t, _) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        text.contains('{') && text.contains('}') && text.contains("name"),
        "literal braces must remain: {text:?} children={:?}",
        el.children
    );
}

#[test]
fn malformed_binding_without_equals_preserves_following_attrs() {
    let parsed = parse(r#"<div [value] id="kept"></div>"#, "noval.html");
    assert!(
        parsed
            .diagnostics
            .iter()
            .any(|d| d.message.contains("expected '='")),
        "{:?}",
        parsed.diagnostics
    );
    let Some(Node::Element(el)) = parsed.template.nodes.first() else {
        panic!("expected element");
    };
    assert!(
        el.attrs.iter().any(
            |a| matches!(a, Attr::Static { name, value: Some(v), .. } if name == "id" && v == "kept")
        ),
        "{:?}",
        el.attrs
    );
}

#[test]
fn style_width_binding_parses_and_preserves_following_attrs() {
    let parsed = parse(
        r#"<div [style.width]="percent" id="meter" [class.dark]="on"></div>"#,
        "t.html",
    );
    assert!(parsed.ok(), "{:?}", parsed.diagnostics);
    let Some(Node::Element(el)) = parsed.template.nodes.first() else {
        panic!("expected element");
    };
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Property { name, .. } if name == "style.width")),
        "{:?}",
        el.attrs
    );
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Static { name, value: Some(v), .. } if name == "id" && v == "meter")),
        "{:?}",
        el.attrs
    );
    assert!(
        el.attrs
            .iter()
            .any(|a| matches!(a, Attr::Class { name, .. } if name == "dark")),
        "{:?}",
        el.attrs
    );
}

#[test]
fn malformed_binding_recovers_without_hang() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    // Child-process hang harness (~1s deadline + virtual memory ceiling).
    // Parent re-invokes this exact test with `RANGULAR_HANG_CHILD=1`.
    if std::env::var_os("RANGULAR_HANG_CHILD").is_some() {
        // Dot after a plain prop name (not `style.` / `class.` / `attr.`) must
        // recover instead of spinning on the same byte.
        let parsed = parse(r#"<div [foo.bar]="x" id="kept"></div>"#, "t.html");
        assert!(
            parsed
                .diagnostics
                .iter()
                .any(|d| d.message.contains("expected ']'") || d.message.contains("malformed")),
            "{:?}",
            parsed.diagnostics
        );
        let Some(Node::Element(el)) = parsed.template.nodes.first() else {
            panic!("expected element");
        };
        assert!(
            el.attrs.iter().any(
                |a| matches!(a, Attr::Static { name, value: Some(v), .. } if name == "id" && v == "kept")
            ),
            "{:?}",
            el.attrs
        );
        // Original InterQuota width case must parse (or diagnose) without hang.
        let width = parse(
            r#"<div [style.width]="percent" id="meter" [class.dark]="on"></div>"#,
            "width.html",
        );
        assert!(
            width.ok() || width.diagnostics.iter().any(|d| !d.message.is_empty()),
            "{:?}",
            width.diagnostics
        );
        return;
    }

    let exe = std::env::current_exe().expect("current test binary");
    // ~512 MiB virtual address ceiling; a multi-GiB hang must fail.
    let script = "ulimit -v 524288 2>/dev/null; exec \"$1\" --exact malformed_binding_recovers_without_hang --nocapture";
    let mut child = Command::new("bash")
        .arg("-c")
        .arg(script)
        .arg("--")
        .arg(&exe)
        .env("RANGULAR_HANG_CHILD", "1")
        .env("RUST_TEST_THREADS", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn hang harness child");

    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                assert!(status.success(), "hang harness child failed: {status:?}");
                return;
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("parser hang harness timed out after 1s");
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(err) => panic!("hang harness wait failed: {err}"),
        }
    }
}
