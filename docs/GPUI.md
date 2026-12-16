# GPUI backend

Author **Angular-shaped** `.html` / `.scss` templates (the same files as for the
web). At compile time, rangular lowers them either to **Leptos** (DOM) or to
**GPUI** (native GPU UI). You choose the backend in `build.rs` or when calling
the AOT API. Templates are not Leptos-specific markup: they are the rangular
subset described in [`SPEC.md`](SPEC.md).

## Table of contents

- [When to use GPUI vs Leptos](#when-to-use-gpui-vs-leptos)
- [Architecture](#architecture)
- [Dependencies](#dependencies)
- [Minimal GPUI application](#minimal-gpui-application)
- [`GpuiHost` and controllers](#gpuihost-and-controllers)
- [Binding matrix](#binding-matrix)
- [Compile-time diagnostics](#compile-time-diagnostics)
- [SCSS styling](#scss-styling)
- [Projection and slots](#projection-and-slots)
- [CI, display, and Linux packages](#ci-display-and-linux-packages)
- [Reference demo](#reference-demo)
- [Contributing GPUI changes](#contributing-gpui-changes)

## When to use GPUI vs Leptos

| Need                                 | Backend                                                                                      |
| ------------------------------------ | -------------------------------------------------------------------------------------------- |
| Browser, wasm, Trunk, SSR, hydration | **Leptos** (default)                                                                         |
| Tauri webview desktop                | **Leptos** inside the webview (see [README](README.md#shipping-a-desktop-app-with-rangular)) |
| Native GPU window (no DOM)           | **GPUI** (`Backend::Gpui`)                                                                   |

GPUI apps do not use `wasm-bindgen`, `web-sys`, or document/head templates.
SSR, hydration, and `<head>` compilation are **Leptos-only** ([`SPEC.md`](SPEC.md)).

## Architecture

```mermaid
flowchart LR
  subgraph author [Authoring]
    html[".html templates"]
    scss[".scss"]
    host["Host impl"]
  end
  subgraph shared [Shared crates]
    parser[parser + expr + host]
    css[rangular-css]
  end
  subgraph fork [AOT fork]
    leptos[lower Leptos]
    gpui[lower GPUI]
  end
  html --> parser
  scss --> css
  host --> leptos
  host --> gpui
  parser --> leptos
  parser --> gpui
  css --> leptos
  css --> gpui
  leptos --> dom[DOM / wasm]
  gpui --> win[native window]
```

- One parser and Host contract; two emitters.
- GPUI has no CSSOM at runtime. Component SCSS becomes fluent GPUI builders on
  each element at AOT time (see [`GPUI-SCSS.md`](GPUI-SCSS.md)).
- Generated views return `impl gpui::IntoElement` and take `&GpuiHost<H>`.

## Dependencies

GPUI applications depend on **`rangular`** (facade + AOT) and a GPUI stack.
The reference demo uses **gpui-kit** published on crates.io as the `gpui` crate
name (ColorPicker and prebuilt GPUI stack):

```toml
[dependencies]
# Kit 1.0 pulls a matching GPUI 0.3 stack. Crate name stays `gpui` for AOT.
gpui = { package = "gpui-kit", version = "1" }
# Runtime helpers (`once_slot`, `title_tooltip`, `kit`, `on_action`) need the
# `gpui` feature.
rangular = { version = "1.2.0", features = ["gpui"] }

[build-dependencies]
# Option A (`rangular_build::build`):
rangular-build = "1.2.0"
# Option B (manual AOT in build.rs, like demo-gpui):
# rangular = { version = "1.2.0", features = ["gpui"] }
```

From a checkout or unreleased git tip, use path or git deps instead of the
version pins above. Select `Backend::Gpui` in `build.rs`. Bound `[title]` and
Kit-control `title` / `[title]` go through `rangular::gpui::title_tooltip` (kit
`Tooltip`). Static `title` on ordinary elements (for example `<div title="…">`)
is not emitted yet. On Kit button/switch the control is wrapped in a `div` that
carries that tooltip, because kit only exposes `.tooltip(SharedString)`.
Generated kit controls use `rangular::gpui::kit::…` (not `gpui::component::…`)
so apps that depend on crates.io `gpui` 0.3 and `gpui-kit` under separate names
still compile. Template handlers that need `Window` / `App` register
`rangular::gpui::on_action`. That hook **replaces** `Host::call` for generated
handlers: the callback must dispatch or forward every ordinary handler name,
including ones that do not need `Window` / `App`. Image `(load)` / `(error)`
still use `Host::call`. Bound `[id]="…"` sets the GPUI element id from the host
(inside `@for`, the track key is appended) so side-by-side controls do not share
tooltip or hover state. Requires `features = ["gpui"]`.

You do **not** need Leptos, `web-sys`, or Trunk for a GPUI-only app.

Linux **CI / link** packages (Ubuntu, from `.github/workflows/ci.yml`):

`libfontconfig1-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`,
`libx11-xcb-dev`, `libxcb-render0-dev`, `libxcb-shape0-dev`,
`libxcb-xfixes0-dev`, `libstdc++-14-dev`

## Minimal GPUI application

### 1. Component files

Same layout as Leptos: `src/components/<name>/<name>.html`, optional
`<name>.scss`, and a Rust `Host` in `mod.rs`.

### 2. `build.rs`

**Option A – `rangular-build`:**

```rust
fn main() {
    rangular_build::build(
        rangular_build::Config::new("src/components", "style/unused.css")
            .backend(rangular_build::Backend::Gpui),
    );
}
```

On GPUI, component SCSS is **not** concatenated into `style/unused.css`. It is
compiled to GPUI style IR and embedded in generated views. The CSS path is a
build API placeholder; keep a file name for `Config::new`.

GPUI rejects **document** / **head** / **body** template registration
(`document()`, `head()`, `body()` on `Config`). Use Leptos for full HTML
documents.

**Option B – manual AOT (like `demo-gpui/build.rs`):**

Put `rangular` under `[build-dependencies]` (not only `[dependencies]`), then:

```rust
let sheet = rangular::css::compile_scss_to_gpui_best_effort(scss);
let aot = rangular::aot::compile_named_gpui_with_styles(
    &html,
    "src/components/panel/panel.html",
    "panel_view",
    Some(&sheet),
);
```

### 3. `main.rs` / application entry

```rust
use gpui::{Application, prelude::*};

mod components;

fn main() {
    Application::new().run(|cx: &mut gpui::App| {
        // Installs Kit theme globals; required before any `title_tooltip` hover.
        gpui::init(cx);
        cx.open_window(
            gpui::WindowOptions::default(),
            |window, cx| {
                cx.new(|cx| MyRoot::new(window, cx))
            },
        )
        .unwrap();
    });
}
```

### 4. `include!` generated views

The module that includes generated code must import GPUI traits:

```rust
use gpui::prelude::*;
include!(concat!(env!("OUT_DIR"), "/rangular/panel_view.rs"));
```

Full pattern: [`demo-gpui/src/app/root.rs`](../demo-gpui/src/app/root.rs),
[`demo-gpui/src/components/item_list/mod.rs`](../demo-gpui/src/components/item_list/mod.rs).

## `GpuiHost` and controllers

Implement [`rangular::host::Host`](../crates/rangular-host) as for the web.

```rust
use rangular::aot::GpuiHost;
use rangular::host::Host;

struct MyHost { /* state */ }

impl Host for MyHost {
    /* get / set / call / eval_* */
}

// In your GPUI entity constructor:
let host = GpuiHost::new(MyHost::new());
host.bind_entity_id(cx.entity_id().as_u64()); // after cx.new(...)
```

- Use **`GpuiHost<H>`**, not `HostCell` (Leptos).
- After mutating host state from a handler, call **`cx.notify()`** on the bound
  entity so GPUI re-renders.
- Click handlers in generated code clone the host handle and notify the entity.

## Binding matrix

Same `.html` as the web; different lowering. **Partial** means supported with
platform differences. **Leptos-only** is rejected or N/A on GPUI.

| Construct                                                                                       | Leptos          | GPUI                                                                                                                                                                               |
| ----------------------------------------------------------------------------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Text / `{{ expr }}`                                                                             | yes             | yes                                                                                                                                                                                |
| Elements                                                                                        | HTML tags       | `gpui::div` (special cases: `input`, `img`, Kit `button` and `switch`)                                                                                                             |
| `@if` / `@else`                                                                                 | `<Show>`        | branch `IntoElement` / `gpui::Empty` (no empty wrapper gap)                                                                                                                        |
| `@for`                                                                                          | `<For>`         | `.children` from `Host::eval_list`; track key for element ids                                                                                                                      |
| `(click)`                                                                                       | DOM             | `.on_click` + `GpuiHost`                                                                                                                                                           |
| `(input)` + banana `[(value)]` on text inputs                                                   | DOM             | focusable div + keydown + `$bananaSet`                                                                                                                                             |
| `(change)` + banana `[(checked)]` on checkbox or Kit switch                                     | DOM             | click toggle + `$bananaSet`                                                                                                                                                        |
| `(load)` / `(error)` / `(focus)`                                                                | DOM             | parsed; wire is minimal or host-driven                                                                                                                                             |
| Other `(event)` names on elements                                                               | DOM             | **compile error** `RANG411`                                                                                                                                                        |
| `[value]` / `[disabled]` / `[checked]`                                                          | DOM             | mapped (text/color/checkbox and Kit switch semantics)                                                                                                                              |
| `[title]`                                                                                       | DOM             | `title_tooltip` everywhere (Kit button/switch: wrapper `div`)                                                                                                                      |
| Kit `<button>` / `<switch>`                                                                     | n/a (GPUI-only) | gpui-kit controls (`label`, `icon`, `size`, `loading`, `disabled`, `checked`, click/change)                                                                                        |
| `[placeholder]`                                                                                 | DOM             | muted child text (with `[value]`: when empty)                                                                                                                                      |
| `[style.width]` / `[style.height]` (and min/max; `.px` / `.%` / `.vw` / `.vh` / `.em` / `.rem`) | DOM             | length → `gpui::px` / `gpui::relative` (`em`/`rem` × 16; `%`/`vw`/`vh` are **parent-relative** fractions today, not window viewport); bare unknown / non-finite skip (not `px(0)`) |
| `[style.color]` / `[style.background]` / `[style.background-color]`                             | DOM             | `.text_color` / `.bg` via `parse_style_color` (hex + CSS named colors; Angular unit suffixes ignored; 8-digit `#RRGGBBAA` keeps RGB and discards alpha today)                      |
| Other `[style.*]` props/units (e.g. `[style.opacity]`, `[style.height.pt]`)                     | DOM             | **`RANG411`** (not applied)                                                                                                                                                        |
| `input type="password"`                                                                         | DOM             | **`RANG411`**; use a native masked control + `once_slot`                                                                                                                           |
| `input type="color"`                                                                            | OS picker       | **Partial:** kit `ColorPicker` in demo shell                                                                                                                                       |
| `[src]` on `img`                                                                                | DOM             | `gpui::img` + asset path                                                                                                                                                           |
| Pipes                                                                                           | yes             | yes                                                                                                                                                                                |
| `rg-content` / named slots                                                                      | `Children`      | `Fn(&str, usize, &str) -> AnyElement` factories + optional `*Slots` struct                                                                                                         |
| `ng-template` / `*ngTemplateOutlet`                                                             | yes             | yes; bad ref → `RANG402`                                                                                                                                                           |
| Component SCSS / `:host`                                                                        | CSSOM file      | fluent builders at AOT                                                                                                                                                             |
| Document / `<head>` / SSR / hydration                                                           | yes             | **Leptos-only** (`RANG410` if head mode)                                                                                                                                           |

The [`demo-gpui`](../demo-gpui/) panels exercise this matrix against shared
`demo-leptos` templates.

Generated Kit `<button>` controls accept `icon`, `label`, `size`, `loading`,
`disabled`, and `title`; plain text / `{{ … }}` children become `.label(…)`.
`<switch>` is GPUI-only: it accepts `label`, `size`, `checked`, `disabled`, and
`title`, and rejects element children (use `label`). Control sizes are `xs`,
`sm`, `md`, and `lg`. Kit controls keep kit hover/active/disabled theming; SCSS
`:hover` / `:active` / `:focus` refinements apply to ordinary elements, not to
Kit button/switch. Apps that use Kit icons must initialize gpui-kit `Assets`.

## Compile-time diagnostics

These appear when AOT **fails** on a template. They are not runtime bugs in a
working build.

| Code         | Meaning                                                                                                    | What you do                                                                                       |
| ------------ | ---------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| **RANG410**  | GPUI backend used with **head/document** compile mode                                                      | Use Leptos for `<head>` / SSR document templates. Normal GPUI apps never hit this.                |
| **RANG411**  | Unsupported GPUI event/control/property/style (e.g. `(keyup)`, `[style.opacity]`, `input type="password"`) | Use a supported binding, or a native control via `rangular::gpui::once_slot` (feature `gpui`).    |
| **RANG324**  | Strict SCSS: declaration accepted in IR but not emitted (e.g. `overflow-y` in a `:hover` rule)             | Drop the declaration, switch to best-effort sheets, or extend emit.                               |
| **RANG402**  | `*ngTemplateOutlet` references `ng-template` **#name** that does not exist                                 | Fix the template ref (typo or missing `<ng-template #name>`).                                     |
| **RANG301+** | SCSS/CSS parse or unsupported selector/property                                                            | See [`GPUI-SCSS.md`](GPUI-SCSS.md); use `compile_scss_to_gpui_best_effort` for demo-grade sheets. |

If `demo-gpui` / your `build.rs` succeeds, your templates do not trigger these
errors.

## SCSS styling

Pipeline and property catalog: **[`GPUI-SCSS.md`](GPUI-SCSS.md)**.

Summary:

- `compile_scss_to_gpui` / `compile_scss_to_gpui_best_effort` → style IR.
- AOT applies rules per element via `gpui_style_emit` (`.p()`, `.bg()`, …).
- `@layer` blocks in plain CSS (e.g. `demo-leptos/style/main.css`) are unwrapped
  during parse so shell rules compile.

## Projection and slots

Default `<rg-content>` becomes a
`children: impl Fn(&str, usize, &str) -> gpui::AnyElement + Clone + 'static`
factory (`item`, `index`, `track_key`). Outside `@for`, generated calls pass
`("", 0, "")`. Named selects become positional parameters `slot_0`, `slot_1`, …
in document order (index-based so pedantic Clippy does not flag similar stems
such as `slot_123` / `slot_n123`).

Templates with named selects also generate a `*Slots` struct and a
`*_view_slots(host, slots)` entry; the positional multi-arg view remains when
arity allows. Struct fields use the select stem **without** the `slot_` prefix
(`header`, `page`, `footer`, `n123`, plus `children` when a default projection
exists). The slots entry forwards `slots.header` into the matching positional
`slot_N`. Generated factories are marked `#[must_use]`.

Field names are allocated across the whole projection list so they stay valid,
unique Rust identifiers: digit-leading selects become `n123` (no shared `s_`
prefix), keywords gain a trailing `_` (`type` → `type_`), a named
`select="children"` becomes `children_` when a default slot already owns
`children`, and normalized collisions (`foo-bar` / `foo_bar`) get `_2`, `_3`, …
suffixes on the struct field. When `host` plus slot parameters would exceed
seven arguments, only `*_view_slots` is generated (no wide positional factory).

Prefer `*_view_slots(host, Slots { … })` when every slot can share one factory
type (same `F`). Distinct closure types still use the positional multi-arg view
when it is generated. At seven named slots, the positional factory is omitted.

### Migrating to the 3-arg factory

Older 0-arg / 1-arg call sites (`|| …`, `|_| …`) do not match the generated
signature. Update every projected factory to take three parameters:

```rust
use rangular::gpui::once_slot;

// Before (no longer compiles against generated views)
// shell_view(host, |_| label("Header").into_any_element(), children);

// After: factories must be `Clone`. Rebuild cheap children in the closure, or
// wrap a single-use owned `AnyElement` with `once_slot` (feature `gpui`).
// Return the view (no trailing `;`) so `#[must_use]` is satisfied under
// `RUSTFLAGS="-D warnings"`.
fn render_shell<H: rangular::host::Host + 'static>(
    host: &GpuiHost<H>,
    children: gpui::AnyElement,
) -> impl gpui::IntoElement {
    shell_view(
        host,
        |_item, _index, _track| gpui::div().child("Header").into_any_element(),
        once_slot(children),
    )
}
```

Shared helpers can keep the old body and adapt at the call site when every
call rebuilds a fresh element (still `Clone`):

```rust
fn header_label() -> gpui::AnyElement {
    label("Header").into_any_element()
}

fn render_shell<H: rangular::host::Host + 'static>(
    host: &GpuiHost<H>,
) -> impl gpui::IntoElement {
    shell_view(
        host,
        |_item, _index, _track| header_label(),
        |_item, _index, _track| page_body(),
    )
}
```

### `once_slot` for single-use native controls

Reusable factories may close over state. For a GPUI Kit control that must be
consumed once per render, enable the `gpui` feature and wrap with
`rangular::gpui::once_slot(control)` (panics if projected twice).
`*Slots` fields share one factory type `F`, so convert every native control to
`AnyElement` before `once_slot` when using the slots entry:

```rust
use rangular::gpui::once_slot;

// Feature `gpui` required. Both fields use the same `once_slot` factory type.
fn render_panel<H: rangular::host::Host + 'static>(
    host: &GpuiHost<H>,
    native_search_field: impl gpui::IntoElement,
    page: impl gpui::IntoElement,
) -> impl gpui::IntoElement {
    panel_view_slots(
        host,
        PanelSlots {
            header: once_slot(native_search_field.into_any_element()),
            children: once_slot(page.into_any_element()),
        },
    )
}
```

## CI, display, and Linux packages

Interactive window (needs display + GPU or Mesa):

```bash
make demo-gpui
make demo-gpui-software   # LIBGL_ALWAYS_SOFTWARE=1, Mesa LLVMpipe (see make/demo.mk)
```

Compile / clippy without opening a window:

```bash
make demo-gpui-check
make demo-gpui-build
```

Environment for software rendering (from `make/demo.mk`):

`env -u WGPU_BACKEND LIBGL_ALWAYS_SOFTWARE=1 VK_LOADER_DRIVERS_SELECT='*lvp*'`

## Reference demo

[`demo-gpui/README.md`](../demo-gpui/README.md): shared templates from
`demo-leptos/src/components/`, GPUI hosts under `demo-gpui/src/components/`,
app shell and CODE rail under `demo-gpui/src/app/`, shell class styles generated
from `demo-leptos/style/main.css` in `build.rs`.

## Contributing GPUI changes

- Extend lowering: [`crates/rangular-aot/src/lower/gpui.rs`](../crates/rangular-aot/src/lower/gpui.rs) + tests in `rangular-aot`.
- Extend SCSS emit: [`gpui_style_emit.rs`](../crates/rangular-aot/src/gpui_style_emit.rs) + [`gpui_style.rs`](../crates/rangular-css/src/gpui_style.rs).
- Run `make demo-gpui-check` and `make lint` / `make test`.
