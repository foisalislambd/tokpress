#!/bin/sh
# Stage the npm launcher and platform packages for GitHub Packages
# (npm.pkg.github.com) under the @foisalislambd scope, then publish them.
#
# The git copies keep their public npmjs names (unscoped linux/mac packages,
# and @tokpress/win32-* for Windows). This script works on a temporary copy:
# it fills binaries with pack-npm.sh, rewrites package names and
# optionalDependencies to the @foisalislambd scope, and publishes platform
# packages first, then the launcher. Already-published versions are skipped.
#
# Usage:
#   scripts/publish-github-npm.sh --release-dir dist --version 1.0.0
#   scripts/publish-github-npm.sh --release-dir dist --version 1.0.0 --dry-run
#
# Environment:
#   GITHUB_TOKEN   required unless --dry-run. Written only to a private
#                  temporary .npmrc and never echoed.

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
SCOPE="@foisalislambd"
REGISTRY="https://npm.pkg.github.com"
RELEASE_DIR=""
VERSION=""
DRY_RUN=0
STAGE_ONLY=0
OUT=""

usage() {
    cat <<'USAGE'
Usage: publish-github-npm.sh --release-dir <dir> --version <X.Y.Z> [--dry-run]
       publish-github-npm.sh --release-dir <dir> --version <X.Y.Z> --stage-only --out <dir>

Options:
  --release-dir <dir>  Directory containing tokpress-<target>.tar.gz archives.
  --version <X.Y.Z>    Package version that must match the npm package.json files.
  --dry-run            Stage and rewrite, then run `npm publish --dry-run`.
  --stage-only         Stage and rewrite scoped packages into --out, then exit.
  --out <dir>          Destination for --stage-only (required with --stage-only).
  -h, --help           Show this help.
USAGE
}

fail() {
    printf 'publish-github-npm: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'publish-github-npm: error: %s requires a value\n' "$1" >&2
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
            printf 'publish-github-npm: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

[ -n "$RELEASE_DIR" ] || fail "--release-dir is required"
[ -n "$VERSION" ] || fail "--version is required"
[ -d "$RELEASE_DIR" ] || fail "release directory not found: $RELEASE_DIR"
command -v python3 >/dev/null 2>&1 || fail "python3 is required to rewrite package names"
if [ "$STAGE_ONLY" -eq 1 ]; then
    [ -n "$OUT" ] || fail "--out is required with --stage-only"
elif [ "$DRY_RUN" -eq 1 ]; then
    command -v npm >/dev/null 2>&1 || fail "npm is required for --dry-run"
else
    command -v npm >/dev/null 2>&1 || fail "npm is required to publish"
    [ -n "${GITHUB_TOKEN:-}" ] || fail "GITHUB_TOKEN is required unless --dry-run or --stage-only"
fi

STAGE=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-github-npm.XXXXXX")
NPMRC=""
cleanup() {
    if [ -n "$NPMRC" ]; then
        rm -f "$NPMRC"
    fi
    rm -rf "$STAGE"
}
trap cleanup EXIT HUP INT TERM

# Copy the npm tree; pack-npm.sh fills binaries and copies LICENSE files.
# Prefer cp -a when available so permissions are preserved.
if command -v cp >/dev/null 2>&1; then
    cp -R "$ROOT/npm" "$STAGE/npm"
else
    fail "cp is required"
fi

sh "$ROOT/scripts/pack-npm.sh" \
    --release-dir "$RELEASE_DIR" \
    --npm-dir "$STAGE/npm" \
    --version "$VERSION"

# Rewrite names and optionalDependencies to the GitHub Packages scope.
# The rewrite is a small Python program so package.json stays valid JSON.
python3 - "$SCOPE" "$STAGE/npm" "$REGISTRY" <<'PY'
import json, sys
from pathlib import Path

scope, root, registry = sys.argv[1], Path(sys.argv[2]), sys.argv[3]

def scoped(name: str) -> str:
    if name.startswith(f"{scope}/"):
        return name
    if name.startswith("@"):
        # @tokpress/win32-x64 -> @foisalislambd/tokpress-win32-x64
        return f"{scope}/{name[1:].replace('/', '-')}"
    return f"{scope}/{name}"

for path in root.rglob("package.json"):
    data = json.loads(path.read_text())
    if "name" in data:
        data["name"] = scoped(data["name"])
    if "optionalDependencies" in data and isinstance(data["optionalDependencies"], dict):
        data["optionalDependencies"] = {
            scoped(key): value for key, value in data["optionalDependencies"].items()
        }
    publish = data.setdefault("publishConfig", {})
    if not isinstance(publish, dict):
        publish = {}
        data["publishConfig"] = publish
    publish["registry"] = registry
    path.write_text(json.dumps(data, indent=2) + "\n")
    print(f"Scoped {path}")
PY

if [ "$STAGE_ONLY" -eq 1 ]; then
    mkdir -p "$OUT"
    # Replace the destination with the staged, scoped npm tree.
    rm -rf "$OUT"
    mv "$STAGE/npm" "$OUT"
    printf 'Staged scoped npm packages in %s\n' "$OUT"
    exit 0
fi

# Publish platform packages first, then the launcher, the same order as npmjs.
# Authentication: a private temp .npmrc; the token is never printed.
if [ "$DRY_RUN" -eq 0 ]; then
    NPMRC="${TMPDIR:-/tmp}/tokpress-github-npmrc.$$"
    (umask 077 && printf '//npm.pkg.github.com/:_authToken=%s\n@foisalislambd:registry=https://npm.pkg.github.com\n' "$GITHUB_TOKEN" > "$NPMRC")
    export NPM_CONFIG_USERCONFIG="$NPMRC"
fi

# Print the package name@version if it is already on GitHub Packages.
# Query only; never print tokens. Empty output means "not published".
published_on_github() {
    dir=$1
    name=$(sed -n 's/^[[:space:]]*"name": "\([^"]*\)".*/\1/p' "$dir/package.json" | head -n 1)
    version=$(sed -n 's/^[[:space:]]*"version": "\([^"]*\)".*/\1/p' "$dir/package.json" | head -n 1)
    published=$(npm view "$name@$version" version --registry="$REGISTRY" --silent 2>/dev/null || true)
    if [ "$published" = "$version" ]; then
        printf '%s@%s' "$name" "$version"
    fi
}

publish() {
    dir=$1
    if [ "$DRY_RUN" -eq 1 ]; then
        (cd "$dir" && npm publish --dry-run --ignore-scripts)
        return
    fi
    already=$(published_on_github "$dir" || true)
    if [ -n "$already" ]; then
        printf 'Skipping %s (already published to GitHub Packages)\n' "$already"
        return
    fi
    (cd "$dir" && npm publish --ignore-scripts)
}

for package in "$STAGE"/npm/platforms/*; do
    [ -d "$package" ] || continue
    publish "$package"
done
publish "$STAGE/npm/tokpress"

printf '\nGitHub Packages npm publish finished for %s/%s@%s\n' "$SCOPE" "tokpress" "$VERSION"
