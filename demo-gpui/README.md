# rangular GPUI demo

Native [GPUI](https://gpui.rs) showcase for the same panels as `demo-leptos`.
Panels are rangular AOT from shared HTML/SCSS (not hand-rolled GPUI UI).

## Templates (shared with Leptos)

HTML + SCSS are **not** duplicated here. `build.rs` compiles them from:

```text
demo-leptos/src/components/<panel>/<panel>.html
demo-leptos/src/components/<panel>/<panel>.scss
```

Edit those files; both demos pick them up. Each GPUI host sits in
`src/components/<panel>/mod.rs` and `include!`s the generated view.

## Layout

| Path                      | Role                                     |
| ------------------------- | ---------------------------------------- |
| `src/main.rs`             | Entry only                               |
| `src/app/`                | Shell: root, hero/nav, panels, CODE rail |
| `src/components/`         | Per-panel `Host` + generated view        |
| `src/showcase/sources.rs` | Embedded source triples for the rail     |
| `src/theme.rs`            | Tokens from `demo-leptos/style/main.css` |
| `src/decor.rs`            | Background crabs / marks                 |

## Run

```bash
make demo-gpui
make demo-gpui-software   # Mesa soft GPU
make demo-gpui-check
make demo-gpui-build
```

See [`../docs/GPUI.md`](../docs/GPUI.md).
