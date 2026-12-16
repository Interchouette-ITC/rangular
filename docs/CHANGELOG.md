# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.2.1] - 2026-12-16

### Added

- GPUI AOT emits `:hover`, `:active`, and `:focus` refinements; lowers
  `<button>` / `<switch>` to gpui-kit controls via `rangular::gpui::kit::…`;
  routes bound `[title]` and Kit-control `title` / `[title]` through
  `title_tooltip` (Kit controls use a wrapper `div`); and adds
  `rangular::gpui::on_action` so handlers receive `Window` / `App` (replaces
  `Host::call` for those generated handlers; no gpui-kit dep on `rangular-aot`
  / Leptos builds). GPUI also honors `[id]="…"` (host string, track-suffixed
  inside `@for`) so repeated controls keep distinct tooltip and hover state.
- GitHub Release attaches native `demo-gpui` binaries (Linux, Windows, macOS
  arm64/x86_64) and unsigned Tauri macOS `.dmg` installers alongside the
  existing Linux/Windows Tauri bundles.

### Changed

- Release desktop builders upload Actions artifacts only; `publish-desktop`
  verifies the full inventory before Release upload, and crates.io waits on
  that job.
- `Release desktop` workflow_dispatch backfills a tag by building only
  assets still missing from that GitHub Release (no redo of existing files).
- Dev Docker image rebuild no longer triggers on `demo-tauri/**` alone.
- Release/desktop workflows use `upload-artifact@v7` and
  `download-artifact@v8` (Node 24 runtimes).
- CI runs MSRV on pull requests again; workspace tests run once via
  `cargo llvm-cov` (`test · coverage`), not a separate `make test` job.
- macOS Tauri release builds install Homebrew LLVM so `trunk` /
  `arborium-sysroot` can compile for `wasm32-unknown-unknown` (Apple clang
  cannot).
- Desktop Release assets use an explicit `rangular-demo-leptos-…` prefix
  (alongside `rangular-demo-gpui-…`) and ship SHA-256 sidecars plus
  `SHA256SUMS` for verification.

### Fixed

- Bound-class `:hover` / `:active` / `:focus` no longer emit
  `StyleRefinement::when` (invalid GPUI). Flags fold with `if` inside one
  pseudo setter, without a trailing `let`/`return` that forced consumers to
  `allow(clippy::let_and_return)`.

## [1.2.0] - 2026-12-15

### Added

- GPUI AOT backend (`Backend::Gpui`, `GpuiHost`, SCSS → style-builder bridge)
  alongside the default Leptos path; `demo-gpui` and CI `demo-gpui` job.
  See [`GPUI.md`](GPUI.md).
- Expanded GPUI author documentation: [`GPUI.md`](GPUI.md) (full app guide),
  [`GPUI-SCSS.md`](GPUI-SCSS.md) (style catalog), README GPUI quick start.
- Best-effort `[style.width]` / `[style.height]` (and min/max) bindings,
  including `%` / `vw` / `vh` / `px` / `em` / `rem` via `parse_style_length` /
  `parse_style_em_px`; `[style.color]` / `[style.background]` via
  `parse_style_color` (hex + CSS named colors). Digit-leading slot fields
  use `n123` (no shared `s_` prefix). Views with more than six named slots
  (arity over seven with `host`) emit only `*_view_slots`.
- `[title]` → GPUI `.tooltip`; `[placeholder]` → muted placeholder text.
- Projection factories pass `(item, index, track_key)`; named selects also
  generate a `*Slots` struct and `*_view_slots` entry.
- Optional `gpui` feature: `rangular::gpui::once_slot` and
  `rangular::gpui::title_tooltip` (GPUI AOT `[title]` emit requires this feature).

### Changed

- GPUI optional dependency / `demo-gpui`: `gpui-kit` **1.0**.
- GPUI `@if` emits branch elements directly (no empty wrapper `div` when false).
- `flex: 1` / `flex: none` and two-value `gap` map to distinct GPUI builders;
  edge borders (`border-bottom`, …) are supported; strict sheets diagnose
  unmapped overflow/ellipsis/whitespace and unsupported pseudos (`RANG324`).
- `rangular-build` with `Backend::Gpui` no longer writes or watches a CSS
  bundle file.
- Generated `*Slots` fields use select stems (`header`, `page`, …) instead of
  a shared `slot_` prefix; positional view params stay `slot_*`.
- Unmapped GPUI property bindings report **RANG411** instead of being dropped
  silently. Edge border shorthands with `#hex` emit `.border_color`. Bare
  `[style.width]` unknown units skip the length builder (not silent `px(0)`).

### Fixed

- GPUI positional projection parameters use `slot_0`, `slot_1`, … (index order)
  so digit-adjacent selects no longer trip `clippy::similar_names`. Generated
  view factories carry `#[must_use]` for public-module Clippy. Docs match Kit 1
  with `features = ["gpui"]`, note parent-relative `vw`/`vh`, and show
  `once_slot` render helpers that return the view (satisfy `#[must_use]`).
- Attribute parse recovery always advances (no hang on malformed bindings such
  as `[foo.bar]` before `[style.*]` support).
- Retry crates.io rate limits at the reported reset time during publication,
  with bounded attempts and waiting time.
- Projection slot field/param names are allocated as valid unique Rust
  identifiers (digit-leading selects, keywords, reserved `children`, and
  normalized collisions such as `foo-bar` / `foo_bar`).
- Unsupported GPUI `[style.*]` properties and units (e.g. `[style.opacity]`,
  `[style.height.pt]`) report **RANG411** instead of compiling with a silent
  no-op.
- GPUI `[style.width.vw]` / `[style.height.vh]`, `[style.background]` /
  `[style.background-color]`, and `[style.color.px]` (unit ignored) emit
  builders. `parse_style_color` maps CSS named colors and 8-digit hex (no gray
  stand-in). `parse_style_length` accepts `vw`/`vh` and rejects non-finite
  values.

## [1.1.0] - 2026-11-17

First release prepared for publication on [crates.io](https://crates.io/).

### Changed

- **Breaking for generated code:** AOT output now references Rangular only
  through the `rangular` facade (`rangular::host`, `rangular::aot`,
  `rangular::expr`) instead of `rangular_host`, `rangular_aot`, and
  `rangular_expr`. Consumers depend on `rangular` (plus `rangular-build` as a
  build dependency) rather than the implementation crates, and should import
  `rangular::aot::HostCell` / `rangular::host::…`. Templates that bind DOM events
  or two-way form values still need direct `web-sys` (and `wasm-bindgen`)
  dependencies.
- Minimum supported Rust version is now **1.100** for the workspace and both
  demos; the Docker builder image moves to `rust:1.100.0-bookworm`. A CI job
  (`msrv`) runs `make lint test doc` on Rust 1.100, and the release `crates`
  job publishes with 1.100.
- `demo-leptos` depends on the `rangular` facade only; `demo-tauri` and
  `tauri.conf.json` are aligned to 1.1.0.
- All nine packages are publishable: `publish = false` removed, and each has a
  README and the `LICENSE` file (`license-file.workspace = true`),
  keywords, and categories. `rangular-host`'s dev-dependency on
  `rangular-expr` is path-only so the published dependency graph has no cycle.
  `rangular-build` excludes `tests/` from its package: the consumer-fixture
  test needs the repository and runs in workspace CI instead.
- `make version-set` / `version-bump-*` also refresh the consumer fixture
  lockfile and the `rangular` / `rangular-build` installation snippets in the
  READMEs.
- The `Makefile` is a thin index that includes `make/*.mk`; long recipes live
  in companion scripts (`make/hydration/test-hydration.sh`,
  `make/version/version-apply.sh`, `make/publish/publish-crates.sh`). Target
  names and overrides are unchanged.

### Added

- Native SSR and SSR-to-browser hydration tests: a consumer crate renders a
  counter component on the server, and `make test-hydration` (CI job
  `hydration`) hydrates that exact HTML in headless Chrome, checking that
  server DOM nodes are reused and that events and reactive updates work.
  Before hydrating, the server HTML must match a client render of the same
  view node by node (tags, attributes, text, and Leptos markers), since
  Leptos itself accepts some mismatches silently, such as a renamed tag or a
  missing marker. The test also fails on any browser `console.error` /
  `console.warn`, uncaught error, or unhandled rejection during hydration.
  Negative tests ensure a fresh client render, each structural corruption,
  and each diagnostic channel are detected. The fixture's server-only
  `render_counter` / `render_page` are gated behind `ssr`, because Leptos
  panics when rendering HTML from a hydrate-only build.
- A test asserting generated code contains no implementation-crate paths.
- crates.io publication: `make/publish/publish-crates.sh` (dependency-ordered,
  does not re-upload published versions but still waits for each in the
  index, so reruns resume safely), `make publish-check`,
  and a `crates` job in the release workflow using the `CARGO_REGISTRY_TOKEN`
  secret. See [`RELEASING.md`](RELEASING.md).
- Release gate: `release.yml` reruns the full CI workflow (now also
  `workflow_call`) on the tagged commit, and the crates.io, Docker and Tauri
  jobs only run once it passes. When called this way, CI runs every check
  instead of skipping Markdown-only changes.
- `docs/RELEASING.md` and a `rangular-build` README.

### Fixed

- The `document_consumer` test failed under `cargo test --locked` because the
  consumer fixture's `Cargo.lock` was stale after the version bump; it is
  refreshed and kept in sync by the version helper.
- The version helper ran `cargo metadata --no-deps`, which left the workspace
  and demo lockfiles at the previous version and broke later `--locked`
  commands; it now refreshes every lockfile and fails if a refresh fails.

### Documentation

- The guide leads with `rangular` + `rangular-build`, documents the facade
  modules, the package layout and publication model, and keeps manual AOT
  compilation as an advanced `build.rs` option.
- CSR, SSR, and hydration are stated consistently as supported targets across
  `README.md`, `OVERVIEW.md`, and `SPEC.md`, with their test coverage.
- The `rangular` crate README contains a complete working example.

## [1.0.5] - 2026-11-15

### Added

- AOT head component adapters for title, metadata, and link integrations, with
  stable `head-key` registry keys. ([#97](https://github.com/Interchouette-ITC/rangular/pull/97))
- `rangular-build` document templates: `Config::document`, `Config::head`,
  `Config::body`, and optional `Config::head_adapter` compile application-level
  templates through the existing AOT pipeline into `<file-stem>_view.rs`, with
  sibling SCSS for document and body templates. Components become optional when
  a document template is registered; view-name collisions are build errors.
  `HeadComponentAdapter` is re-exported from `rangular-build`.
- Parser, AOT and runtime preserve a leading `<!DOCTYPE html>` in document
  templates as `Node::Doctype`, `IrNode::Doctype` and `VNode::Doctype`; generated
  views and runtime snapshots emit the canonical declaration. Head templates
  reject it with `RANG403`. ([#98](https://github.com/Interchouette-ITC/rangular/pull/98))

## [1.0.4] - 2026-11-11

### Added

- `rangular-build` Cargo helper for component discovery, HTML-to-Rust view
  compilation, and SCSS compilation; generated CSS paths participate in rebuild
  tracking. ([#88](https://github.com/Interchouette-ITC/rangular/pull/88),
  [#89](https://github.com/Interchouette-ITC/rangular/pull/89))
- Opt-in AOT document-head compiler for title, metadata, links, scripts, and
  safely escaped JSON-LD. ([#95](https://github.com/Interchouette-ITC/rangular/pull/95))

### Fixed

- `[checked]` / `[(checked)]` use boolean evaluation and `change`-event writeback,
  so `false` is preserved when updating checkbox state.
  ([#87](https://github.com/Interchouette-ITC/rangular/pull/87))
- Parse interpolated attribute values as bindings and emit explicit HTML
  attributes correctly, including Open Graph metadata.
  ([#90](https://github.com/Interchouette-ITC/rangular/pull/90),
  [#93](https://github.com/Interchouette-ITC/rangular/pull/93))
- Reject unsupported content in head templates, preserve raw non-JSON-LD script
  bodies, and handle case-insensitive HTML tag names and JSON-LD string content.
  ([#95](https://github.com/Interchouette-ITC/rangular/pull/95))

### Changed

- Update the Docker demo build and exclude unnecessary files from its build
  context. ([#91](https://github.com/Interchouette-ITC/rangular/pull/91),
  [#92](https://github.com/Interchouette-ITC/rangular/pull/92))

## [1.0.3] - 2026-09-16

### Changed

- Edition 2024 workspace migration, housecleaning, and CI/Make coverage tooling
- Strict pipe Results; drop AOT clippy allows; named opaque lifetimes
- Dependabot / JamesIves action bumps and gRoussac review requests on Dependabot PRs

## [1.0.2] - 2026-08-26

### Changed

- Code showcase no longer follows page scroll. Hovering a fixture panel (or
  opening a hash link) selects its sources; leaving the panel does not change
  the rail.

## [1.0.1] - 2026-08-26

### Added

- **Floating code showcase** in the Leptos browser demo: a read-only
  [`kode-leptos`](https://crates.io/crates/kode-leptos) panel that shows the live
  fixture sources (HTML template, SCSS, Rust host) for the panel in view.
- Scroll and hash navigation keep the showcase aligned with the active fixture.
- Per-panel file tabs (compact stem + extension bubbles; middle ellipsis when
  names are long). The `io-parent` fixture exposes parent and child triples.
- Binding pulse on `io-child` mute: highlights the `(muteToggle)` line when the
  showcase is already on that panel.
- Preference for open/collapsed state in `localStorage`. On narrow viewports
  (tablet and phone) the rail starts collapsed and opens as a bottom sheet with
  a dismiss backdrop so the demo stays usable.

### Fixed

- Docker image builder bumped from Rust 1.88 to **1.98** so the published wasm
  no longer panics at init (`RuntimeError: unreachable` on the live demo).
- Narrow layouts: contain the `item-list` table scroll, hide decorative overflow,
  and keep page width stable.

### Changed

- Trunk `wasm-opt` pinned to Binaryen **version_132** (was Trunk’s default
  `version_123`) so CI/Docker match a current optimizer.

## [1.0.0] - 2026-08-25

### Added

- First stable cut of the library and demos (browser SPA, Docker image, desktop
  installers via GitHub Releases).
