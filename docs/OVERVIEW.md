# rangular docs

<p align="center">
  <img src="assets/logo-128.png" alt="rangular mark" width="96" height="96" />
</p>

Start at the [guide](README.md) for a friendly overview and installation
(`rangular` + `rangular-build` from crates.io, or git before publication).
This folder holds the contract, release process, and contributor habits.

| Doc | What it is |
| --- | --- |
| [`SPEC.md`](SPEC.md) | Language contract for **0.1.x** (what is in / out of scope) |
| [`GPUI.md`](GPUI.md) | Native GPUI backend: app setup, `GpuiHost`, bindings, diagnostics |
| [`GPUI-SCSS.md`](GPUI-SCSS.md) | SCSS/CSS → GPUI style IR and emitted properties |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Fixtures, diagnostics, PR habits |
| [`CHANGELOG.md`](CHANGELOG.md) | Release notes |
| [`RELEASING.md`](RELEASING.md) | Versioning and crates.io publication order |

## Scope in one glance

- **In:** web DOM via Leptos (CSR / wasm, native SSR, hydration); native GPU UI
  via GPUI AOT; external `.html` + `.scss`; runtime for tests.
- **Out (v0.1):** full Angular; i18n / NgModule / DI; other toolkits (Dioxus,
  egui, iced) until a separate emitter exists.

A [Tauri](https://v2.tauri.app/) **webview** is still the Leptos/DOM path.
GPUI is a second AOT backend for native windows; see [`GPUI.md`](GPUI.md) and
`make demo-gpui`.

## Related projects

External references (not dependencies):

- [Angust](https://github.com/TudorOrban/Angust) - proposed Angular-style Rust
  GUI on native / desktop widgets (outside a webview)
- [Angular Rust](https://github.com/angular-rust) - Angular-inspired Rust UX
  ecosystem

**[rangular](https://github.com/Interchouette-ITC/rangular)** targets Leptos on
the web (CSR, SSR, hydration) and GPUI on native GPU hosts. Webview desktop
shells: [guide](README.md#shipping-a-desktop-app-with-rangular).
