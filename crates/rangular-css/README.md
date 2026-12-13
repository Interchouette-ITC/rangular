# rangular-css

Component SCSS compilation, `:host` rewriting, and emulated encapsulation
for Leptos. For GPUI, `compile_scss_to_gpui*` parses SCSS/CSS into style IR
for AOT fluent builders. Catalog: [`docs/GPUI-SCSS.md`](../../docs/GPUI-SCSS.md).

This is an implementation package. Applications should depend on the
[`rangular`](https://crates.io/crates/rangular) facade, which re-exports it as
`rangular::css`.
