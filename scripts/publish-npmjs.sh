#!/bin/sh
# Publish the npm launcher and platform packages to the public npm registry.
#
# Publish order matters: platform packages first, then the root `tokpress`
# package whose optionalDependencies point at them. A package is skipped when
# that name@version is already on the registry, so a later release does not
# fail (or try to republish) if a version was published manually.
#
# Usage:
#   scripts/publish-npmjs.sh
#   scripts/publish-npmjs.sh --npm-dir /tmp/npm-copy --dry-run
#
# Environment:
#   NPM_CONFIG_USERCONFIG   optional path to an .npmrc that holds the
#                           registry token. The token is never echoed.

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
NPM_DIR="$ROOT/npm"
DRY_RUN=0

usage() {
    cat <<'USAGE'
Usage: publish-npmjs.sh [--npm-dir <dir>] [--dry-run]

Options:
  --npm-dir <dir>  npm tree to publish (default: <repo>/npm).
  --dry-run        Run `npm publish --dry-run` and do not skip existing versions.
  -h, --help       Show this help.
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
        --npm-dir)
            need_value "$@"
            NPM_DIR="$2"
            shift 2
            ;;
        --dry-run)
            DRY_RUN=1
            shift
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

[ -d "$NPM_DIR" ] || fail "npm directory not found: $NPM_DIR"
NPM_DIR=$(CDPATH= cd -- "$NPM_DIR" && pwd)
command -v npm >/dev/null 2>&1 || fail "npm is required to publish"

# Print name@version if that exact version is already on the public registry.
# Query only; never print tokens. Empty output means "not published".
already_published() {
    dir=$1
    name=$(sed -n 's/^[[:space:]]*"name": "\([^"]*\)".*/\1/p' "$dir/package.json" | head -n 1)
    version=$(sed -n 's/^[[:space:]]*"version": "\([^"]*\)".*/\1/p' "$dir/package.json" | head -n 1)
    [ -n "$name" ] && [ -n "$version" ] || fail "could not read name/version from $dir/package.json"
    published=$(npm view "$name@$version" version --silent 2>/dev/null || true)
    if [ "$published" = "$version" ]; then
        printf '%s@%s' "$name" "$version"
    fi
}

publish() {
    dir=$1
    [ -d "$dir" ] || fail "package directory not found: $dir"
    [ -f "$dir/package.json" ] || fail "missing $dir/package.json"
    if [ "$DRY_RUN" -eq 1 ]; then
        (cd "$dir" && npm publish --access public --dry-run --ignore-scripts)
        return
    fi
    already=$(already_published "$dir" || true)
    if [ -n "$already" ]; then
        printf 'Skipping %s (already published to npmjs)\n' "$already"
        return
    fi
    (cd "$dir" && npm publish --access public --ignore-scripts)
}

for package in "$NPM_DIR"/platforms/*; do
    [ -d "$package" ] || continue
    publish "$package"
done
publish "$NPM_DIR/tokpress"

printf '\nPublic npmjs publish finished.\n'
