# Releasing rangular

All nine workspace packages share one version (`[workspace.package]` in the
root `Cargo.toml`) and are released together: GitHub Release, Docker image,
Tauri installers (including unsigned macOS `.dmg`), native GPUI demo binaries,
and crates.io. Crates.io publication waits until the full desktop asset
inventory is on the Release.

## Packages

| Package          | Audience                                |
| ---------------- | --------------------------------------- |
| `rangular`       | Applications (`[dependencies]`)         |
| `rangular-build` | Applications (`[build-dependencies]`)   |
| other seven      | Implementation crates behind the facade |

The implementation crates are published only because Cargo requires every
registry dependency of `rangular` / `rangular-build` to be on crates.io.

## Publication order

`cargo publish` uploads one package at a time, and a package can only be
published once its versioned dependencies are on the registry index:

1. `rangular-host`
2. `rangular-expr` (host)
3. `rangular-parser` (expr)
4. `rangular-css`
5. `rangular-macros`
6. `rangular-aot` (expr, host, parser)
7. `rangular-runtime` (expr, host, parser; dev-dependency aot)
8. `rangular-build` (aot, css)
9. `rangular` (aot, css, expr, host, macros, parser, runtime)

`rangular-host` has a path-only dev-dependency on `rangular-expr`; Cargo
removes it from the published manifest, which breaks the host ↔ expr cycle.
[`make/publish/publish-crates.sh`](../make/publish/publish-crates.sh) holds this list
and fails if it drifts from the workspace members.

## Checklist

1. `make version-set VERSION=x.y.z` (workspace, demos, `tauri.conf.json`,
   lockfiles including the consumer fixture, and the `rangular = "x.y.z"` /
   `rangular-build = "x.y.z"` installation snippets listed in `VERSIONED_DOCS`
   in [`make/version/version.mk`](../make/version/version.mk)).
2. Move `[Unreleased]` entries into a new section of
   [`CHANGELOG.md`](CHANGELOG.md).
3. Validate locally:

   ```bash
   make lint test no-panic doc
   make test-hydration   # CHROME_BIN=... if Chrome and chromedriver differ
   make publish-check    # PUBLISH_CHECK_ARGS=--allow-dirty before committing
   ```

   `make publish-check` runs `cargo package --workspace --locked`, which
   builds every package from its `.crate` file against a temporary local
   registry, so dependents are verified before their dependencies are on
   crates.io.

4. Merge, wait for CI and the dev Docker image, then create the GitHub
   Release with tag `vx.y.z` (published, not draft or pre-release). The
   release workflow reruns CI on the tag anyway, so a red check blocks
   publication even if it was missed here.

## What the release workflow does

[`release.yml`](../.github/workflows/release.yml) validates the tag against
the workspace and demo versions, then runs the whole
[`ci.yml`](../.github/workflows/ci.yml) workflow on the tagged commit (its `ci`
job: lint, tests, MSRV 1.100, no-panic, demos, hydration, rustdoc,
supply-chain, coverage). Desktop builders (`desktop`, `desktop-gpui`) only
upload Actions artifacts (read-only checkout). `publish-desktop` downloads
them, fails if any expected Tauri/GPUI asset for the version is missing, writes
a SHA-256 sidecar per file plus `SHA256SUMS` (GNU `sha256sum` format, same
idea as serenade / InterQuota), then uploads to the GitHub Release. `crates`
needs `publish-desktop` (and CI), so crates.io cannot finish before demos are
complete. `docker` still needs only `validate` and `ci`. Then the `crates` job,
on Rust 1.100:

1. runs `make publish-check` on the tag;
2. runs `make/publish/publish-crates.sh publish` with the `CARGO_REGISTRY_TOKEN`
   repository secret, exposed only to that step. The script:
   - fails immediately if the token is empty;
   - does not re-upload versions that already exist on crates.io, but still
     waits for each of them in the sparse index, so a rerun after a partial
     failure (including an index timeout) resumes where it stopped;
   - publishes in the order above with `cargo publish --locked` (full
     verification, never `--no-verify`);
   - retries HTTP 429 rate limits, waiting until the reset time reported by
     crates.io or 60 seconds if none is available. It rechecks whether the
     version exists before each retry. Retries are bounded by
     `PUBLISH_MAX_ATTEMPTS` (default 6 per crate, maximum 100) and
     `PUBLISH_MAX_WAIT` (default 7200 seconds of rate-limit waiting per run,
     maximum 86400); other errors fail immediately;
   - waits for each version to appear in the sparse index before the next
     package (bounded: `INDEX_ATTEMPTS` × `INDEX_INTERVAL` seconds, default
     10 minutes) and fails on timeout.

The job is serialized (`concurrency: crates-io-publish`) and skipped for
draft and pre-release releases. The workflow runs on `release: created`, so a
release saved as a draft and published later does not trigger it; publish
from a clean checkout of the tag with `make/publish/publish-crates.sh publish`
instead. That manual path bypasses the CI and desktop asset gates. Confirm CI
is green on the tagged commit, and confirm the Release has every expected
Tauri and GPUI asset. If any asset is missing, backfill it first (see
"Backfill missing desktop assets"). A crates.io version cannot be replaced; fix
forward with a new patch release, or `cargo yank` a broken version.

## First publication (1.1.0)

The nine package names do not exist on crates.io before 1.1.0, so the first
run creates them:

- The `CARGO_REGISTRY_TOKEN` token needs the **publish-new** and
  **publish-update** scopes (restrict it to `rangular*` crates if you scope
  by crate name). Its owner becomes the initial owner of every crate.
- After the run, add co-owners to each crate, for example
  `cargo owner --add github:Interchouette-ITC:<team> <crate>`.
- If you prefer to publish the first release by hand, run
  `CARGO_REGISTRY_TOKEN=... make/publish/publish-crates.sh publish` from a clean
  checkout of the tag; the workflow then skips the existing versions.

## Later releases

Only **publish-update** is required once the crates exist. Bump the version,
follow the checklist, and create the GitHub Release; the workflow publishes
all nine packages at the new version.

## Backfill missing desktop assets

If a published **stable** Release is missing some Tauri or GPUI demos (for
example after a partial run), use
[`release-desktop.yml`](../.github/workflows/release-desktop.yml):
**Actions → Release desktop →** set `tag` to the existing `vX.Y.Z`.
Only numeric tags matching `vX.Y.Z` are accepted. Draft or prerelease _status_
on such a tag blocks the workflow until the Release is published stable.
Tags like `v1.2.0-rc.1` fail the tag-format check even after you clear the
prerelease flag: repair those with a local build and `gh release upload`.

The prepare job checks out `refs/tags/vX.Y.Z`, lists assets already on that
Release, and builds **only** the missing legs. GPUI legs are skipped when the
tag has no `demo-gpui` tree (pre-1.2.0), so Tauri-only backfill still uploads.
Build jobs check out the same tag ref. The publish job re-reads the Release
inventory and uploads only filenames that are still absent (no overwrite), then
refreshes `SHA256SUMS` from every `*.sha256` on the Release.
It does not touch crates.io or Docker, and does not re-run the release CI gate
(maintainer-trusted repair for a published tag).

## Desktop asset names and checksums

For version `X.Y.Z`, the Release attaches:

| Kind           | Pattern                                                         |
| -------------- | --------------------------------------------------------------- |
| Leptos / Tauri | `rangular-demo-leptos-X.Y.Z-<platform>.{deb,AppImage,exe,dmg}`  |
| GPUI           | `rangular-demo-gpui-X.Y.Z-<platform>[.exe]`                     |
| Per file       | `<asset>.sha256` (`<hex>  <filename>`)                          |
| Aggregate      | `SHA256SUMS` (concatenated sidecars; `sha256sum -c SHA256SUMS`) |

Verify one file with `sha256sum -c rangular-demo-leptos-X.Y.Z-….sha256`.
Against the aggregate, download that asset plus `SHA256SUMS` and run
`sha256sum --ignore-missing -c SHA256SUMS` (confirm the intended name is
`OK`; without `--ignore-missing`, missing siblings make the command fail).
Checksums are SHA-256 only (not MD5).

A full `release.yml` publish writes a sidecar for every expected binary.
`Release desktop` backfill only hashes binaries it **uploads**; assets that
already existed on the Release keep their prior sidecar (if any). Older
uploads that never got a `.sha256` stay unverified until rebuilt or hashed
in a later full release. If `SHA256SUMS` is missing or omits a sidecar that
is already on the Release, a checksum-only dispatch refreshes the aggregate
without rebuilding binaries.
