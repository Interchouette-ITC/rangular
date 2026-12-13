#!/usr/bin/env bash
# Moves every version location from <current> to <new>:
#   1. [workspace.package] + workspace dependency versions (Cargo.toml).
#   2. demo-leptos, demo-gpui, and demo-tauri package versions; tauri.conf.json.
#   3. `rangular = "x.y.z"` / `rangular-build = "x.y.z"` install snippets ($VERSIONED_DOCS).
#   4. Lockfiles: workspace, demos, consumer fixture (fails if one cannot refresh).
#
#   make/version/version-apply.sh <current> <new>
#
# Operator entry: `make version-set VERSION=x.y.z` / `make version-bump-patch|minor|major`.
# Env: CARGO, CONSUMER_FIXTURE, VERSIONED_DOCS (space-separated, relative to the repo root).
#
# Replacements are literal (Python re.escape). BRE sed must not be used: `1.1.0`
# would otherwise match inside `rust-version = "1.100"`.
set -euo pipefail

ROOT="$(cd -- "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

current=${1:-}
new=${2:-}
CARGO=${CARGO:-cargo}
CONSUMER_FIXTURE=${CONSUMER_FIXTURE:-$ROOT/crates/rangular-build/tests/fixtures/document-consumer}
VERSIONED_DOCS=${VERSIONED_DOCS:-docs/README.md crates/rangular/README.md crates/rangular-build/README.md}

if [ -z "$current" ]; then echo "empty current version"; exit 1; fi
if [ -z "$new" ]; then echo "empty version"; exit 1; fi

VERSIONED_DOCS="$VERSIONED_DOCS" python3 - "$current" "$new" <<'PY'
import json, os, pathlib, re, sys

current, new = sys.argv[1], sys.argv[2]
cur_re = re.escape(current)


def replace_leading_package_version(path: pathlib.Path) -> None:
    text = path.read_text()
    updated, n = re.subn(
        rf'(?m)^version = "{cur_re}"',
        f'version = "{new}"',
        text,
        count=1,
    )
    if n != 1:
        raise SystemExit(f"{path}: expected one package version = \"{current}\", found {n}")
    path.write_text(updated)


root = pathlib.Path("Cargo.toml")
lines = root.read_text().splitlines(True)
out = []
in_workspace_package = False
package_hits = 0
dep_hits = 0
for line in lines:
    if line.startswith("[workspace.package]"):
        in_workspace_package = True
    elif line.startswith("["):
        in_workspace_package = False

    if re.match(r'^rust-version\s*=', line):
        out.append(line)
        continue

    if in_workspace_package and re.match(r'^version = "', line):
        updated, n = re.subn(
            rf'^version = "{cur_re}"',
            f'version = "{new}"',
            line,
        )
        package_hits += n
        out.append(updated)
        continue

    if "version = " in line:
        updated, n = re.subn(
            rf'version = "{cur_re}"',
            f'version = "{new}"',
            line,
        )
        dep_hits += n
        out.append(updated)
        continue

    out.append(line)

if package_hits != 1:
    raise SystemExit(
        f"Cargo.toml: expected one [workspace.package] version = \"{current}\", found {package_hits}"
    )
root.write_text("".join(out))

for demo in (
    pathlib.Path("demo-leptos/Cargo.toml"),
    pathlib.Path("demo-gpui/Cargo.toml"),
    pathlib.Path("demo-tauri/src/Cargo.toml"),
):
    replace_leading_package_version(demo)

for doc in os.environ["VERSIONED_DOCS"].split():
    path = pathlib.Path(doc)
    text = path.read_text()
    updated, n = re.subn(
        rf'(?m)^(rangular(?:-build)? = )"{cur_re}"',
        rf'\g<1>"{new}"',
        text,
    )
    if n == 0:
        raise SystemExit(f"{path}: no rangular / rangular-build install snippet at {current}")
    path.write_text(updated)

tauri = pathlib.Path("demo-tauri/src/tauri.conf.json")
conf = json.loads(tauri.read_text())
conf["version"] = new
tauri.write_text(json.dumps(conf, indent=2) + "\n")
PY

for manifest in Cargo.toml demo-leptos/Cargo.toml demo-gpui/Cargo.toml demo-tauri/src/Cargo.toml "$CONSUMER_FIXTURE/Cargo.toml"; do
  $CARGO metadata --manifest-path "$manifest" --format-version 1 >/dev/null \
    || { echo "failed to refresh the lockfile of $manifest"; exit 1; }
done

echo "Version $current → $new (workspace + demos + tauri.conf + install snippets)"
