//! Select the capability file that matches active Cargo features, then run tauri-build.

fn main() {
    #[cfg(feature = "pilot")]
    let capabilities = "capabilities/pilot.json";
    #[cfg(not(feature = "pilot"))]
    let capabilities = "capabilities/default.json";

    println!("cargo:rerun-if-changed={capabilities}");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_PILOT");

    tauri_build::try_build(
        tauri_build::Attributes::new().capabilities_path_pattern(capabilities),
    )
    .unwrap_or_else(|err| panic!("tauri-build failed: {err:#}"));
}
