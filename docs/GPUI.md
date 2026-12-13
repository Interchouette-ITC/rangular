# GPUI backend

rangular can lower the same Angular-subset templates to **GPUI** (native GPU UI)
as well as to **Leptos** (DOM). Backend selection is compile-time.

## Backend selection

```rust
use rangular::aot::{Backend, compile_named_with_backend, compile_named_gpui_with_styles};
use rangular::css::compile_scss_to_gpui;

// Leptos remains the default:
let leptos = rangular::aot::compile_named(html, "panel.html", "panel_view");

// Explicit GPUI:
let gpui = compile_named_with_backend(html, "panel.html", "panel_view", Backend::Gpui);

// GPUI + SCSS → StyleRefinement emit:
let sheet = compile_scss_to_gpui(scss);
let gpui = compile_named_gpui_with_styles(html, "panel.html", "panel_view", Some(&sheet));
```

With `rangular-build`:

```rust
use rangular_build::{Backend, Config, build};

build(
    Config::new("src/components", "style/unused.css")
        .backend(Backend::Gpui),
);
```

Generated GPUI views take `&rangular::aot::GpuiHost<H>` (not `HostCell`) and return
`impl gpui::IntoElement`. The module that `include!`s the generated file must bring
GPUI traits into scope the same way Leptos apps bring `view!` into scope:

```rust
use gpui::prelude::*;
include!(concat!(env!("OUT_DIR"), "/rangular/panel_view.rs"));
```

## Binding matrix

| Construct                              | Leptos            | GPUI                                                                                                            |
| -------------------------------------- | ----------------- | --------------------------------------------------------------------------------------------------------------- |
| Text / `{{ expr }}`                    | yes               | yes                                                                                                             |
| Elements                               | HTML tags         | `gpui::div` builders (special-case `input`, `img`)                                                              |
| `@if` / `@else`                        | `<Show>`          | `FluentBuilder::when`                                                                                           |
| `@for`                                 | `<For>`           | `.children` from `Host::eval_list`                                                                              |
| `(click)` / curated events             | `on:` + `web_sys` | `.on_click` + `GpuiHost`                                                                                        |
| `(input)` / banana `[(value)]`         | DOM events        | clipped focusable keydown + banana `$bananaSet` (same templates as Leptos)                                      |
| `(change)` / banana `[(checked)]`      | DOM events        | checkbox click toggles; banana write via `$bananaSet`                                                           |
| `(load)` / `(error)` / `(focus)`       | DOM events        | accepted (no-op wire); start hosts in fallback where needed                                                     |
| `[value]` / `[disabled]` / `[checked]` | DOM props         | value → child text (color → fill); disabled → opacity; checked → ☐/☑                                            |
| `input type="color"`                   | OS color picker   | kit `ColorPicker` (in-app); Palette button keeps leptos 12-swatch strip                                         |
| `[src]` on `img`                       | DOM               | `gpui::img(...)`                                                                                                |
| Pipes                                  | yes               | yes (same expr pipes)                                                                                           |
| `rg-content` / named slots             | `Children` params | `impl IntoElement` params + `.child`                                                                            |
| Component SCSS / `:host`               | CSSOM stylesheet  | SCSS → `StyleRefinement`; use `compile_scss_to_gpui_best_effort` for rich demo sheets                           |
| Document / `<head>` / SSR / hydration  | yes               | Leptos only (needs a DOM document)                                                                              |

## SCSS → GPUI

GPUI has no CSSOM. rangular compiles a supported SCSS subset into style IR
([`compile_scss_to_gpui`](../crates/rangular-css/src/gpui_style.rs)) and the GPUI
AOT emitter applies matching declarations as fluent builders (`.p(px(…))`,
`.bg(rgb(…))`, …).

`compile_scss_to_gpui_best_effort` keeps mapped rules and clears unsupported
selector/property diagnostics so Leptos demo sheets can contribute styles.

Supported properties include layout (flex, gap, align, justify), box model
(width/height/margin/padding), paint (background-color, color, opacity, border,
radius), and text (font-size, font-weight, text-align). `:hover` / `:focus` /
`:active` are recognized on the style sheet; expand emit coverage as panels need
them.

## Projection

Default `<rg-content>` becomes a
`children: impl Fn() -> gpui::AnyElement + Clone + 'static` factory.
Named `select="header"` becomes the same shape as `slot_header`. Call sites
pass closures so `@for` / `@if` can materialize a fresh element per use.

## Controllers

Implement `rangular::host::Host` as on the web. Wrap with `GpuiHost::new(host)`,
call `bind_entity_id` from the GPUI view constructor, and pass `&host` into the
generated view. Click handlers clone the handle and `cx.notify` the bound entity.

## CI and display

Interactive `make demo-gpui` needs a GPU/display. Soft rendering (old GPU):

```bash
make demo-gpui-software
```

CI runs `make demo-gpui-check` (compile + clippy) without opening a window.

## Demo

```bash
make demo-gpui           # native window
make demo-gpui-software  # Mesa software (InterQuota-style env)
make demo-gpui-check     # fmt + clippy
make demo-gpui-build     # cargo build --release
```
