# rangular GPUI demo

Native [GPUI](https://gpui.rs) dogfood for rangular templates: `@if`, `(click)`,
`@for`, `rg-content` projection, and SCSS compiled to GPUI style builders.

## Run

```bash
make demo-gpui
```

Needs a display (and typically a GPU). For compile-only checks:

```bash
make demo-gpui-check
make demo-gpui-build
```

## Layout

```text
src/components/<name>/
  <name>.html   template
  <name>.scss   styles → StyleRefinement emit
  mod.rs        Host + include! of generated view
```

Panels: `counter` (button + `@if`), `item_list` (`@for`), `shell` (named + default slots).

See [`../docs/GPUI.md`](../docs/GPUI.md).
