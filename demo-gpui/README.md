# rangular GPUI demo

Native [GPUI](https://gpui.rs) showcase using the **same** Angular-shaped
`.html` / `.scss` as [`demo-leptos`](../demo-leptos/). Panels are rangular AOT
(`Backend::Gpui`), not hand-written GPUI UI.

## Documentation

- [`docs/GPUI.md`](../docs/GPUI.md) – build a GPUI app, `GpuiHost`, bindings,
  diagnostics
- [`docs/GPUI-SCSS.md`](../docs/GPUI-SCSS.md) – SCSS/CSS property catalog
- This README – layout and run commands

## Templates (shared with Leptos)

`build.rs` compiles from:

```text
demo-leptos/src/components/<panel>/<panel>.html
demo-leptos/src/components/<panel>/<panel>.scss   (if present)
```

Shell class styles (hero, nav, panels) come from
`demo-leptos/style/main.css` → generated `shell_styles` in `OUT_DIR`.

Edit those files; both demos stay aligned. Each GPUI host lives in
`src/components/<panel>/mod.rs` and `include!`s the generated view.

## Dependencies

[`Cargo.toml`](Cargo.toml) uses **gpui-kit** aliased as `gpui` so AOT-generated
`gpui::div` paths resolve. Single `rangular` path dependency for AOT + CSS.

## Layout

| Path | Role |
| --- | --- |
| `src/main.rs` | `Application::new().run` |
| `src/app/` | Root entity, hero/nav, panels, CODE rail |
| `src/components/` | Per-panel `Host` + `include!` views |
| `src/shell_styles.rs` | `include!` of `build.rs` main.css output |
| `src/showcase/` | Embedded source triples for the rail |
| `src/decor.rs` | Background crabs / marks |

## Run

```bash
make demo-gpui
make demo-gpui-software   # Mesa LLVMpipe (no GPU)
make demo-gpui-check        # fmt + clippy, no window
make demo-gpui-build
```

Software env vars: see `make demo-gpui-software` in [`make/demo.mk`](../make/demo.mk).

Pre-built Linux, Windows, and macOS binaries ship on
**[GitHub Releases](https://github.com/Interchouette-ITC/rangular/releases)**
as `rangular-demo-gpui-<version>-linux-x86_64`,
`…-windows-x64.exe`, `…-aarch64-apple-darwin`, and
`…-x86_64-apple-darwin` (same release workflow as the Tauri webview
installers).

## Honest limits

- CODE rail is plain text (no Monaco).
- `type=color` uses gpui-kit `ColorPicker` when the template opens the picker.
- Some browser-only CSS (filters, fixed decor) is approximated in Rust; see
  [`docs/GPUI.md`](../docs/GPUI.md).