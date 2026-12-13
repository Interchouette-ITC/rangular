use std::path::{Path, PathBuf};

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

    let aot = rangular::aot::compile_named_gpui_with_styles(
        &html,
        &source,
        fn_name,
        sheet.as_ref(),
    );
    assert!(aot.ok(), "{dir}.html: {:?}", aot.issues);
    let rs_path = out_dir.join(format!("{fn_name}.rs"));
    std::fs::write(&rs_path, &aot.code).unwrap_or_else(|err| {
        panic!("write {}: {err}", rs_path.display());
    });
}