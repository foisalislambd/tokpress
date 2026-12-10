#!/bin/sh
# Fill the npm packages from release archives.
#
# The npm platform packages intentionally contain no binary in git. This script
# unpacks each `tokpress-<target>.tar.gz` produced by package-release.sh into
# `npm/platforms/<package>/bin/` and copies the license. Run it in the release
# workflow before `npm publish` (M9).
#
# Usage:
#   scripts/pack-npm.sh --release-dir dist
#   scripts/pack-npm.sh --release-dir dist --pack --out npm-dist
#   scripts/pack-npm.sh --release-dir dist --npm-dir /tmp/npm-copy
#
# Publish order matters: platform packages first, then the root `tokpress`
# package whose optionalDependencies point at them.

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGETS_FILE="$ROOT/packaging/targets.json"
RELEASE_DIR=""
NPM_DIR="$ROOT/npm"
OUT_DIR=""
VERSION=""
PACK=0

usage() {
    cat <<'EOF'
Usage: pack-npm.sh --release-dir <dir> [options]

Options:
  --release-dir <dir>  Directory containing tokpress-<target>.tar.gz archives.
  --version <value>    Expected package version (default: crate version).
  --npm-dir <dir>      npm tree to fill (default: <repo>/npm; useful for tests).
  --pack               Also run `npm pack` for every package.
  --out <dir>          Where `npm pack` writes tarballs (default: <repo>/dist/npm).
  -h, --help           Show this help.
EOF
}

fail() {
    printf 'pack-npm: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'pack-npm: error: %s requires a value\n' "$1" >&2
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
        --npm-dir)
            need_value "$@"
            NPM_DIR="$2"
            shift 2
            ;;
        --version)
            need_value "$@"
            VERSION="$2"
            shift 2
            ;;
        --pack)
            PACK=1
            shift
            ;;
        --out)
            need_value "$@"
            OUT_DIR="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'pack-npm: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

[ -n "$RELEASE_DIR" ] || fail "--release-dir is required"
[ -d "$RELEASE_DIR" ] || fail "release directory not found: $RELEASE_DIR"
RELEASE_DIR=$(CDPATH= cd -- "$RELEASE_DIR" && pwd)
[ -d "$NPM_DIR" ] || fail "npm directory not found: $NPM_DIR"
NPM_DIR=$(CDPATH= cd -- "$NPM_DIR" && pwd)

if [ -z "$VERSION" ]; then
    VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)
fi
[ -n "$VERSION" ] || fail "could not determine the crate version; pass --version"

ROOT_PACKAGE="$NPM_DIR/tokpress/package.json"
[ -f "$ROOT_PACKAGE" ] || fail "missing $ROOT_PACKAGE"


# Map an npm package name to the in-repo platforms/ directory name.
# Unscoped names are used as-is; scoped names flatten
# (@tokpress/win32-x64 -> tokpress-win32-x64).
npm_dir_name() {
    printf '%s' "$1" | sed 's/^@//; s|/|-|g'
}

check_version() {
    file=$1
    actual=$(sed -n 's/^[[:space:]]*"version": "\([^"]*\)".*/\1/p' "$file" | head -n 1)
    if [ "$actual" != "$VERSION" ]; then
        fail "$file has version '$actual' but expected '$VERSION'; update the npm packages before publishing"
    fi
}

check_version "$ROOT_PACKAGE"
# Names may be scoped (@tokpress/win32-x64), so do not split name@version on '@'.
for pair in $(sed -n '/"optionalDependencies"/,/}/p' "$ROOT_PACKAGE" | sed -n 's/^[[:space:]]*"\([^"]*\)": "\([^"]*\)".*/\1=\2/p'); do
    name=${pair%%=*}
    pinned=${pair#*=}
    [ "$pinned" = "$VERSION" ] || fail "optionalDependencies.$name is '$pinned' but expected '$VERSION'"
done

if [ -z "$OUT_DIR" ]; then
    OUT_DIR="$ROOT/dist/npm"
fi
if [ "$PACK" -eq 1 ]; then
    command -v npm >/dev/null 2>&1 || fail "--pack requires npm"
    mkdir -p "$OUT_DIR"
fi

TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-npm.XXXXXX")
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT HUP INT TERM

manifest="$TMP_DIR/targets.txt"
sed -n 's/.*"triple": "\([^"]*\)".*/\1/p' "$TARGETS_FILE" > "$TMP_DIR/triples"
sed -n 's/.*"npm": "\([^"]*\)".*/\1/p' "$TARGETS_FILE" > "$TMP_DIR/npms"
paste -d ' ' "$TMP_DIR/triples" "$TMP_DIR/npms" > "$manifest"
[ "$(wc -l < "$manifest" | tr -d ' ')" -eq 6 ] || fail "could not read six targets from $TARGETS_FILE"

while read -r triple package; do
    [ -n "$triple" ] || continue
    package_dir="$NPM_DIR/platforms/$(npm_dir_name "$package")"
    [ -d "$package_dir" ] || fail "missing npm platform package: $package_dir"
    check_version "$package_dir/package.json"

    archive="$RELEASE_DIR/tokpress-$triple.tar.gz"
    [ -f "$archive" ] || fail "missing release archive: $archive"

    case "$triple" in
        *windows*) exe=".exe" ;;
        *) exe="" ;;
    esac

    rm -rf "$TMP_DIR/unpack"
    mkdir -p "$TMP_DIR/unpack"
    tar -xzf "$archive" -C "$TMP_DIR/unpack"
    source_bin="$TMP_DIR/unpack/tokpress-$triple/tokpress$exe"
    [ -f "$source_bin" ] || fail "$archive does not contain tokpress-$triple/tokpress$exe"

    mkdir -p "$package_dir/bin"
    cp "$source_bin" "$package_dir/bin/tokpress$exe"
    chmod 755 "$package_dir/bin/tokpress$exe"
    cp "$ROOT/LICENSE" "$package_dir/LICENSE"
    printf 'Staged %s from %s\n' "$package" "$archive"
done < "$manifest"

cp "$ROOT/LICENSE" "$NPM_DIR/tokpress/LICENSE"

if [ "$PACK" -eq 1 ]; then
    while read -r triple package; do
        [ -n "$triple" ] || continue
        (cd "$NPM_DIR/platforms/$(npm_dir_name "$package")" && npm pack --pack-destination "$OUT_DIR" >/dev/null)
    done < "$manifest"
    (cd "$NPM_DIR/tokpress" && npm pack --pack-destination "$OUT_DIR" >/dev/null)
    printf 'Packed npm tarballs into %s\n' "$OUT_DIR"
fi

printf '\nPublish platform packages first, then the launcher:\n'
while read -r triple package; do
    [ -n "$triple" ] || continue
    printf '  (cd npm/platforms/%s && npm publish --access public)\n' "$(npm_dir_name "$package")"
done < "$manifest"
printf '  (cd npm/tokpress && npm publish --access public)\n'
