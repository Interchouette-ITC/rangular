# GPUI SCSS and CSS bridge

GPUI has no stylesheet at runtime. rangular compiles a **subset** of component
SCSS (or flat CSS) into an internal IR, then the GPUI AOT emitter turns each
matching rule into fluent GPUI builder calls on the element being lowered.

App setup and bindings: [`GPUI.md`](GPUI.md).

## Pipeline

```text
.scss or .css
    → grass (SCSS only) → flat CSS
    → substitute_app_css_vars (demo --app-* tokens)
    → parse_flat_css_to_gpui[_with] (unwraps @layer blocks)
    → GpuiStyleSheet { rules, issues }
    → decls_for_element(tag, classes, as_host, input_type)
    → gpui_style_emit::style_chain_for_element → TokenStream / builders
```

Public entry points ([`rangular::css`](../crates/rangular-css/src/lib.rs)):

| Function | Use |
| --- | --- |
| `compile_scss_to_gpui` | Strict: unsupported selectors/properties become diagnostics. |
| `compile_scss_to_gpui_best_effort` | Lenient selectors, demo `--app-*` vars, clears non-parse noise; used by `demo-gpui/build.rs` and panel SCSS. |
| `parse_flat_css_to_gpui` | Already-flat CSS (no grass). |

**Leptos `rangular-build`:** writes component CSS into one output `.css` file.

**GPUI `rangular-build`:** SCSS is compiled to GPUI IR inside generated views;
the `style/components.css` path is not populated from component SCSS.

## Selector model

Rules map to a [`GpuiTarget`](../crates/rangular-css/src/gpui_style.rs) and optional pseudo:

| Selector shape | Target |
| --- | --- |
| `:host` | Host root of the component |
| `tag` | Element tag (`motion`, `div`, `input`, …) |
| `.class` | Class name |
| `input[type="text"]` etc. | `InputType` when lowering `<input>` |

**Pseudos**: `:hover`, `:focus`, and `:active` emit GPUI interaction refinements
for supported declarations on ordinary elements. Kit `<button>` / `<switch>`
skip those refinements (kit theming owns hover/active/disabled). Strict
compilation reports **RANG324** when a matched pseudo rule contains a
declaration without a GPUI builder mapping. GPUI applies refinements in a fixed
order (focus before hover), so overlapping states may not match CSS source
order. Pseudo `z-index` is **RANG324** until interaction-specific priority
exists. Bound `[class.x]` base styles use `.when`; that class's `:hover` /
`:active` / `:focus` merge into the element's single refinement setter (GPUI
allows only one `.hover` / `.active` / `.focus` per element).

**`:has(.child)`** – parent class rules when a descendant class is present;
used for open-state styling (e.g. color-field palette).

**Lenient mode** flattens some descendant selectors to the **rightmost** class/tag
so nested panel rules (e.g. `.panel .header`, `.demo__hero .seed-bar`) still
apply in GPUI-only flat matching.

**Rejected** (strict diagnostics): compound selectors, ids, combinators beyond
lenient flattening, `@media` (skipped in GPUI parse), `@keyframes` (skipped).

**`@layer`:** prelude lines and blocks are unwrapped so rules inside
`demo-leptos/style/main.css` compile.

## Specificity and merge

`GpuiStyleSheet::decls_for_element` collects matching rules in order:
`:host` (0) < tag (1) < class (2) < `input[type]` (3). Later declarations win for
the same property when emitted in chain order.

## Properties that emit GPUI builders

From [`gpui_style_emit.rs`](../crates/rangular-aot/src/gpui_style_emit.rs).

### Layout

| CSS property | Notes |
| --- | --- |
| `display` | `flex`, `inline-flex`, `grid`, `block`, `none` → flex/grid/hidden |
| `position` | `absolute`, `relative` |
| `top`, `right`, `bottom`, `left` | px/rem → `px()` |
| `flex-direction` | row/column + reverse |
| `align-items`, `justify-content` | flex alignment |
| `gap` | one value → `.gap`; two values → `.gap_y` / `.gap_x` (row then column) |
| `row-gap` / `column-gap` | `.gap_y` / `.gap_x` |
| `border-top` / `border-right` / `border-bottom` / `border-left` | width builders; `#hex` / named CSS colors also set `.border_color` (GPUI has one border color) |
| `width`, `height`, `min-*`, `max-*` | lengths, `%` where supported |

Edge shorthands such as `border-bottom: 1px solid #hex` emit width and
`.border_color` (same global border color as a full `border:` rule).
| `flex` | `1` → `.flex_1()`; `none` → `.flex_none()`; `auto` / `initial` mapped |
| `flex-shrink`, `flex-wrap` | |
| `grid-template-columns` | equal columns → `grid_cols(n)`; mixed tracks → flex emulation |
| `aspect-ratio` | square / numeric |

### Box model

| CSS property | GPUI |
| --- | --- |
| `padding`, `padding-*` | `p`, `pt`, `pr`, `pb`, `pl`, `px`, `py` |
| `margin`, `margin-*` | `m`, `mt`, … |

Shorthand `padding: 0.5rem 1rem` and `margin` two- to four-value forms are split.

### Paint and text

| CSS property | GPUI |
| --- | --- |
| `background`, `background-color` | `.bg(rgb(...))` from `#hex` / CSS named colors |
| `color` | `.text_color` from `#hex` / CSS named colors |
| `opacity` | `.opacity` |
| `border`, `border-width`, `border-color` | `.border_*`; edge shorthands with `#hex` / named colors also set `.border_color` |
| `border-radius` | `.rounded` / `.rounded_full` |
| `font-size` | `.text_size(px)` or `.text_base` |
| `font-weight` | `FontWeight::*` |
| `text-align` | `.text_center`, etc. |
| `cursor` | `pointer`, `default` |

### Accepted in IR but no fluent emit (yet)

`overflow`, `overflow-x`, `overflow-y`, `white-space`, `text-overflow`,
`text-transform`, `pointer-events`, `object-fit`: stored in the IR; strict sheets
report **RANG324** (no silent no-op). Best-effort sheets skip that diagnostic.

`z-index` is applied via `gpui::deferred` / `z_index_priority` (not a fluent
chain token).

### Unsupported

`filter`, `box-shadow` (as CSS property), transforms, animations: not mapped to
GPUI CSS IR for panels. Use GPUI APIs in Rust where needed (see demo decor).

CSS compile issues use codes such as **RANG320–323** (selector/property); GPUI
SCSS tests live in `rangular-css` and `rangular-aot`.

## Authoring notes

1. Prefer **class and `:host`** rules; avoid deep descendant chains unless
   lenient flattening covers your pattern.
2. Use **`compile_scss_to_gpui_best_effort`** for shared demo sheets with
   browser-only extras; strict compile for library components you want fully
   diagnosed.
3. **Shell chrome:** `demo-gpui/build.rs` compiles [`demo-leptos/style/main.css`](../demo-leptos/style/main.css) into `shell_styles` helpers (`.demo__panel`, nav, hero). Panel SCSS stays per-component.
4. **Rem / px:** lengths convert to `gpui::px()` using the emitters' rem baseline.

## Cross-references

- [`GPUI.md`](GPUI.md) – application setup, `GpuiHost`, binding matrix, diagnostics.
- [`SPEC.md`](SPEC.md) – template language contract.
- [`demo-gpui/build.rs`](../demo-gpui/build.rs) – panels + shell generation.