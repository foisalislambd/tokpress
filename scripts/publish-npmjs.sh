#!/bin/sh
# Publish the npm launcher and platform packages to the public npmjs registry
# (registry.npmjs.org).
#
# Public names in git:
#   * launcher: tokpress
#   * linux/mac: tokpress-linux-x64, tokpress-linux-arm64,
#     tokpress-darwin-x64, tokpress-darwin-arm64
#   * Windows: @tokpress/win32-x64, @tokpress/win32-arm64
# In-repo platform folders stay npm/platforms/tokpress-<os>-<arch>.
# GitHub Packages uses a temporary @foisalislambd rewrite in
# scripts/publish-github-npm.sh instead.
#
# Publish order: the six platform packages first, then the launcher whose
# optionalDependencies point at them.
#
# Authentication:
#   * GitHub Actions: npm Trusted Publishing (OIDC). No NPM_TOKEN is used.
#     The calling workflow must be the one configured as a Trusted Publisher
#     on npmjs.com (release.yml) and the publish job must grant
#     `id-token: write`. Leave the GitHub environment blank unless the
#     workflow job sets one (this repository's release job does not).
#   * npm CLI must be >= 11.5.1. Provenance is attached automatically under
#     Trusted Publishing; do not pass --provenance.
#   * A first publish from a maintainer machine: `npm login`, then run this
#     script. Trusted Publishing cannot create a brand-new package; that first
#     version has to be published with a logged-in npmjs account.
#
# Already-published name@version pairs are skipped, so re-running is safe.
# Tokens are never echoed.
#
# Usage:
#   scripts/publish-npmjs.sh --release-dir dist --version 1.0.0
#   scripts/publish-npmjs.sh --release-dir dist --version 1.0.0 --dry-run
#   scripts/publish-npmjs.sh --release-dir dist --version 1.0.0 --stage-only --out /tmp/npmjs

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
REGISTRY="https://registry.npmjs.org"
RELEASE_DIR=""
VERSION=""
DRY_RUN=0
STAGE_ONLY=0
OUT=""

usage() {
    cat <<'USAGE'
Usage: publish-npmjs.sh --release-dir <dir> --version <X.Y.Z> [--dry-run]
       publish-npmjs.sh --release-dir <dir> --version <X.Y.Z> --stage-only --out <dir>

Options:
  --release-dir <dir>  Directory containing tokpress-<target>.tar.gz archives.
  --version <X.Y.Z>    Package version that must match the npm package.json files.
  --dry-run            Stage, then run `npm publish --dry-run --access public`.
  --stage-only         Stage the public npmjs packages into --out, then exit.
  --out <dir>          Destination for --stage-only (required with --stage-only).
  -h, --help           Show this help.
USAGE
}

fail() {
    printf 'publish-npmjs: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'publish-npmjs: error: %s requires a value\n' "$1" >&2
        exit 2
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --release-dir)
            need_value "$@"
            RELEASE_DIR="$2"
            shift 2
            ;;
        --version)
            need_value "$@"
            VERSION="$2"
            shift 2
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        --stage-only)
            STAGE_ONLY=1
            shift
            ;;
        --out)
            need_value "$@"
            OUT="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'publish-npmjs: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

[ -n "$RELEASE_DIR" ] || fail "--release-dir is required"
[ -n "$VERSION" ] || fail "--version is required"
[ -d "$RELEASE_DIR" ] || fail "release directory not found: $RELEASE_DIR"
command -v python3 >/dev/null 2>&1 || fail "python3 is required to set publishConfig"
if [ "$STAGE_ONLY" -eq 1 ]; then
    [ -n "$OUT" ] || fail "--out is required with --stage-only"
elif [ "$DRY_RUN" -eq 1 ]; then
    command -v npm >/dev/null 2>&1 || fail "npm is required for --dry-run"
else
    command -v npm >/dev/null 2>&1 || fail "npm is required to publish"
fi

STAGE=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-npmjs.XXXXXX")
cleanup() {
    rm -rf "$STAGE"
}
trap cleanup EXIT HUP INT TERM

# Copy the npm tree; pack-npm.sh fills binaries and copies LICENSE files.
# pack-npm.sh maps scoped package names to the in-repo folder names.
cp -R "$ROOT/npm" "$STAGE/npm"

sh "$ROOT/scripts/pack-npm.sh" \
    --release-dir "$RELEASE_DIR" \
    --npm-dir "$STAGE/npm" \
    --version "$VERSION"

# Keep the public npmjs names (including @tokpress/win32-*). Only pin
# publishConfig so a local or CI publish cannot pick up another registry,
# and so scoped packages are published with public access.
python3 - "$STAGE/npm" "$REGISTRY" <<'PY'
import json, sys
from pathlib import Path

root, registry = Path(sys.argv[1]), sys.argv[2]
for path in root.rglob("package.json"):
    data = json.loads(path.read_text())
    publish = data.setdefault("publishConfig", {})
    if not isinstance(publish, dict):
        publish = {}
        data["publishConfig"] = publish
    publish["registry"] = registry
    publish["access"] = "public"
    path.write_text(json.dumps(data, indent=2) + "\n")
    print(f"Prepared {path}")
PY

if [ "$STAGE_ONLY" -eq 1 ]; then
    mkdir -p "$OUT"
    rm -rf "$OUT"
    mv "$STAGE/npm" "$OUT"
    printf 'Staged public npmjs packages in %s\n' "$OUT"
    exit 0
fi

package_name() {
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "$1/package.json"
}

already_published() {
    name=$1
    version=$2
    published=$(npm view "$name@$version" version --registry="$REGISTRY" 2>/dev/null || true)
    published=$(printf '%s' "$published" | tr -d '[:space:]')
    [ "$published" = "$version" ]
}

publish() {
    dir=$1
    [ -d "$dir" ] || fail "package directory not found: $dir"
    [ -f "$dir/package.json" ] || fail "missing $dir/package.json"
    name=$(package_name "$dir")
    if already_published "$name" "$VERSION"; then
        printf 'Skipping %s@%s (already published to npmjs)\n' "$name" "$VERSION"
        return 0
    fi
    if [ "$DRY_RUN" -eq 1 ]; then
        (cd "$dir" && npm publish --dry-run --access public --ignore-scripts --registry "$REGISTRY")
    else
        # Provenance is attached automatically when this runs under npm Trusted
        # Publishing. Do not pass --provenance here: a first publish from a
        # maintainer machine has no OIDC identity and would fail.
        (cd "$dir" && npm publish --access public --ignore-scripts --registry "$REGISTRY")
    fi
}

for package in "$STAGE"/npm/platforms/*; do
    [ -d "$package" ] || continue
    publish "$package"
done
publish "$STAGE/npm/tokpress"

printf '\nnpmjs publish finished for tokpress@%s\n' "$VERSION"
