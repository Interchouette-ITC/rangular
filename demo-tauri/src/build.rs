//! Write capabilities matching the active Cargo features, then run tauri-build.

use std::path::PathBuf;

fn main() {
    write_capabilities();
    tauri_build::build();
}

fn write_capabilities() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let path = manifest.join("capabilities/default.json");
    let permissions = if std::env::var_os("CARGO_FEATURE_PILOT").is_some() {
        r#"["core:default", "pilot:default"]"#
    } else {
        r#"["core:default"]"#
    };
    let body = format!(
        "{{\n  \"$schema\": \"../gen/schemas/desktop-schema.json\",\n  \"identifier\": \"default\",\n  \"description\": \"Capability for the main window\",\n  \"windows\": [\"main\"],\n  \"permissions\": {permissions}\n}}\n"
    );
    std::fs::write(&path, body).unwrap_or_else(|err| {
        panic!("write {}: {err}", path.display());
    });
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_PILOT");
}
