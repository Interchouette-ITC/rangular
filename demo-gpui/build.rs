use std::fmt::Write;
use std::path::{Path, PathBuf};

use rangular::css::GpuiStyleSheet;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let components = manifest.join("../demo-leptos/src/components");
    let out_dir = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("rangular");
    std::fs::create_dir_all(&out_dir).expect("create rangular OUT_DIR");

    println!("cargo:rerun-if-changed=../demo-leptos/src/components");

    let panels = [
        ("seed_bar", "seed_bar_view"),
        ("chrome_header", "chrome_header_view"),
        ("color_field", "color_field_view"),
        ("item_list", "item_list_view"),
        ("asset_icon", "asset_icon_view"),
        ("layout_shell", "layout_shell_view"),
        ("named_slots", "named_slots_view"),
        ("io_child", "io_child_view"),
        ("io_parent", "io_parent_view"),
        ("pipes", "pipes_view"),
        ("two_way", "two_way_view"),
        ("field_required", "field_required_view"),
        ("field_validators", "field_validators_view"),
        ("event_payload", "event_payload_view"),
        ("template_outlet", "template_outlet_view"),
    ];

    for (dir, fn_name) in panels {
        compile_panel(&components, &out_dir, dir, fn_name);
    }

    emit_slot_ident_edges(&out_dir);
    emit_kit_controls(&manifest, &out_dir);
    emit_shell_styles(&manifest, &out_dir);
}

struct Spec {
    rust_fn: &'static str,
    tag: &'static str,
    classes: &'static [&'static str],
    div_root: bool,
}

const SHELL_SPECS: [Spec; 16] = [
    Spec {
        rust_fn: "demo_main",
        tag: "main",
        classes: &["demo"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_hero",
        tag: "div",
        classes: &["demo__hero"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_hero_copy",
        tag: "div",
        classes: &["demo__hero-copy"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_title",
        tag: "h1",
        classes: &["demo__title"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_title_logo",
        tag: "img",
        classes: &["demo__title-logo"],
        div_root: false,
    },
    Spec {
        rust_fn: "demo_subtitle",
        tag: "p",
        classes: &["demo__subtitle"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_hero_seed_bar",
        tag: "section",
        classes: &["seed-bar"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_nav",
        tag: "nav",
        classes: &["demo__nav"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_nav_link",
        tag: "a",
        classes: &["demo__nav-link"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_nav_link_selected",
        tag: "a",
        classes: &["demo__nav-link--selected"],
        div_root: false,
    },
    Spec {
        rust_fn: "demo_panel",
        tag: "section",
        classes: &["demo__panel"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_panel_title",
        tag: "h2",
        classes: &["demo__panel-title"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_panel_head",
        tag: "div",
        classes: &["demo__panel-head"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_panel_mark",
        tag: "img",
        classes: &["demo__panel-mark"],
        div_root: false,
    },
    Spec {
        rust_fn: "demo_decor",
        tag: "div",
        classes: &["demo-decor"],
        div_root: true,
    },
    Spec {
        rust_fn: "demo_decor_crab",
        tag: "div",
        classes: &["demo-decor__crab"],
        div_root: true,
    },
];

/// Fluent GPUI starters for app shell chrome from shared `demo-leptos/style/main.css`.
fn emit_shell_styles(manifest: &Path, out_dir: &Path) {
    use rangular::css::compile_scss_to_gpui_best_effort;

    let css_path = manifest.join("../demo-leptos/style/main.css");
    let css = std::fs::read_to_string(&css_path).unwrap_or_else(|err| {
        panic!("read {}: {err}", css_path.display());
    });
    println!("cargo:rerun-if-changed={}", css_path.display());

    let sheet = compile_scss_to_gpui_best_effort(&css);
    let mut out = String::from(
        "// @generated from demo-leptos/style/main.css - do not edit.\n\
         use gpui::div;\n\n",
    );
    emit_shell_spec_fns(&mut out, &sheet);

    let rs_path = out_dir.join("shell_styles.rs");
    std::fs::write(&rs_path, out).unwrap_or_else(|err| {
        panic!("write {}: {err}", rs_path.display());
    });
}

fn emit_shell_spec_fns(out: &mut String, sheet: &GpuiStyleSheet) {
    use rangular::aot::gpui_style_emit::style_chain_for_element;
    use rangular::aot::tokens_to_rust_source;

    for spec in &SHELL_SPECS {
        let tokens = style_chain_for_element(Some(sheet), spec.tag, spec.classes, false, None);
        let chain = tokens_to_rust_source(&tokens);
        if spec.div_root {
            let _ = write!(
                out,
                "#[must_use]\npub fn {}() -> gpui::Div {{\n    div(){chain}\n}}\n\n",
                spec.rust_fn
            );
        } else {
            let _ = write!(
                out,
                "#[must_use]\npub fn {}<I: gpui::Styled + gpui::InteractiveElement>(base: I) -> I {{\n    base{chain}\n}}\n\n",
                spec.rust_fn
            );
        }
    }
}

/// Slot-ident edge cases: generated views must type-check under strict Clippy.
fn emit_slot_ident_edges(out_dir: &Path) {
    let cases: &[(&str, &str)] = &[
        (
            "slot_edge_header_view",
            r#"<div><rg-content select="header"></rg-content></div>"#,
        ),
        (
            "slot_edge_numeric_view",
            r#"<div><rg-content select="123"></rg-content></div>"#,
        ),
        (
            "slot_edge_keyword_view",
            r#"<div><rg-content select="type"></rg-content></div>"#,
        ),
        (
            "slot_edge_children_view",
            r#"<div><rg-content select="children"></rg-content><rg-content></rg-content></div>"#,
        ),
        (
            "slot_edge_collision_view",
            r#"<div><rg-content select="foo-bar"></rg-content><rg-content select="foo_bar"></rg-content></div>"#,
        ),
        (
            "slot_edge_three_numeric_view",
            r#"<div>
              <rg-content select="123"></rg-content>
              <rg-content select="234"></rg-content>
              <rg-content select="345"></rg-content>
            </div>"#,
        ),
        // Digit-adjacent selects must not emit similar positional stems
        // (`slot_123` / `slot_n123` / `slot_n123_2`).
        (
            "slot_edge_colliding_numeric_view",
            r#"<div>
              <rg-content select="123"></rg-content>
              <rg-content select="n123"></rg-content>
              <rg-content select="n123_2"></rg-content>
            </div>"#,
        ),
        (
            "slot_edge_seven_areas_view",
            r#"<div>
              <rg-content select="area1"></rg-content>
              <rg-content select="area2"></rg-content>
              <rg-content select="area3"></rg-content>
              <rg-content select="area4"></rg-content>
              <rg-content select="area5"></rg-content>
              <rg-content select="area6"></rg-content>
              <rg-content select="area7"></rg-content>
            </div>"#,
        ),
        (
            "slot_edge_bare_width_view",
            r#"<div [style.width]="value"></div>"#,
        ),
        ("slot_edge_title_view", r#"<div [title]="hint">Open</div>"#),
        (
            "slot_edge_placeholder_view",
            r#"<div [placeholder]="seed"></div>"#,
        ),
    ];
    for (fn_name, html) in cases {
        let aot = rangular::aot::compile_named_gpui_with_styles(
            html,
            &format!("slot_ident_edges/{fn_name}.html"),
            fn_name,
            None,
        );
        assert!(aot.ok(), "slot ident edge {fn_name}: {:?}", aot.issues);
        let rs_path = out_dir.join(format!("{fn_name}.rs"));
        std::fs::write(&rs_path, &aot.code).unwrap_or_else(|err| {
            panic!("write {}: {err}", rs_path.display());
        });
    }
}

fn emit_kit_controls(manifest: &Path, out_dir: &Path) {
    use rangular::css::compile_scss_to_gpui;

    let fixture = manifest.join("fixtures/kit-controls");
    let html_path = fixture.with_extension("html");
    let scss_path = fixture.with_extension("scss");
    let html = std::fs::read_to_string(&html_path).unwrap_or_else(|err| {
        panic!("read {}: {err}", html_path.display());
    });
    let scss = std::fs::read_to_string(&scss_path).unwrap_or_else(|err| {
        panic!("read {}: {err}", scss_path.display());
    });
    println!("cargo:rerun-if-changed={}", html_path.display());
    println!("cargo:rerun-if-changed={}", scss_path.display());
    let sheet = compile_scss_to_gpui(&scss);
    assert!(sheet.ok(), "kit-controls.scss: {:?}", sheet.issues);
    let aot = rangular::aot::compile_named_gpui_with_styles(
        &html,
        "fixtures/kit-controls.html",
        "kit_controls_view",
        Some(&sheet),
    );
    assert!(aot.ok(), "kit-controls.html: {:?}", aot.issues);
    let rs_path = out_dir.join("kit_controls_view.rs");
    std::fs::write(&rs_path, &aot.code)
        .unwrap_or_else(|err| panic!("write {}: {err}", rs_path.display()));
}

fn compile_panel(components: &Path, out_dir: &Path, dir: &str, fn_name: &str) {
    let panel_dir = components.join(dir);
    let html_path = panel_dir.join(format!("{dir}.html"));
    let html = std::fs::read_to_string(&html_path).unwrap_or_else(|err| {
        panic!("read {}: {err}", html_path.display());
    });
    let source = format!("demo-leptos/src/components/{dir}/{dir}.html");

    let scss_path = panel_dir.join(format!("{dir}.scss"));
    let sheet = if scss_path.is_file() {
        let scss = std::fs::read_to_string(&scss_path).unwrap_or_else(|err| {
            panic!("read {}: {err}", scss_path.display());
        });
        Some(rangular::css::compile_scss_to_gpui_best_effort(&scss))
    } else {
        None
    };
    if let Some(sheet) = &sheet {
        assert!(
            sheet.issues.iter().all(|i| i.code != "RANG301"),
            "{dir}.scss: {:?}",
            sheet.issues
        );
    }

    let aot =
        rangular::aot::compile_named_gpui_with_styles(&html, &source, fn_name, sheet.as_ref());
    assert!(aot.ok(), "{dir}.html: {:?}", aot.issues);
    let rs_path = out_dir.join(format!("{fn_name}.rs"));
    std::fs::write(&rs_path, &aot.code).unwrap_or_else(|err| {
        panic!("write {}: {err}", rs_path.display());
    });
}
