use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let components = manifest.join("src/components");
    let out_dir = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("rangular");
    std::fs::create_dir_all(&out_dir).expect("create rangular OUT_DIR");
    println!("cargo:rerun-if-changed=src/components");

    for (dir, fn_name) in [
        ("counter", "counter_view"),
        ("shell", "shell_view"),
        ("item_list", "item_list_view"),
    ] {
        compile_panel(&components, &out_dir, dir, fn_name);
    }
}

fn compile_panel(components: &Path, out_dir: &Path, dir: &str, fn_name: &str) {
    let panel_dir = components.join(dir);
    let html_path = panel_dir.join(format!("{dir}.html"));
    let html = std::fs::read_to_string(&html_path).unwrap_or_else(|err| {
        panic!("read {}: {err}", html_path.display());
    });
    let source = format!("src/components/{dir}/{dir}.html");

    let scss_path = panel_dir.join(format!("{dir}.scss"));
    let sheet = if scss_path.is_file() {
        let scss = std::fs::read_to_string(&scss_path).unwrap_or_else(|err| {
            panic!("read {}: {err}", scss_path.display());
        });
        Some(rangular::css::compile_scss_to_gpui(&scss))
    } else {
        None
    };
    if let Some(sheet) = &sheet {
        assert!(sheet.ok(), "{dir}.scss: {:?}", sheet.issues);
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
