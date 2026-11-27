#!/bin/sh
# Update the Homebrew formula's version and git tag for a release.
#
# Usage:
#   scripts/update-homebrew.sh --version 0.1.0
#   scripts/update-homebrew.sh --version v0.1.0 --file /tmp/tokpress.rb
#
# Run this as part of the M9 release checklist, after VERSION.md and the crate
# version are bumped and before the tag is created.

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
FILE="$ROOT/Formula/tokpress.rb"
VERSION=""

usage() {
    cat <<'EOF'
Usage: update-homebrew.sh --version <X.Y.Z> [--file <formula>]

Options:
  --version <value>  New semver version (a leading v is accepted).
  --file <path>      Formula to update (default: <repo>/Formula/tokpress.rb).
  -h, --help         Show this help.
EOF
}

fail() {
    printf 'update-homebrew: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'update-homebrew: error: %s requires a value\n' "$1" >&2
        exit 2
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            need_value "$@"
            VERSION="$2"
            shift 2
            ;;
        --file)
            need_value "$@"
            FILE="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'update-homebrew: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

[ -n "$VERSION" ] || fail "--version is required"
VERSION="${VERSION#v}"
case "$VERSION" in
    [0-9]*\.[0-9]*\.[0-9]*) ;;
    *) fail "version '$VERSION' is not a semver X.Y.Z value" ;;
esac
case "$VERSION" in
    *[!0-9A-Za-z.+-]*) fail "version '$VERSION' contains unsupported characters" ;;
esac

[ -f "$FILE" ] || fail "formula not found: $FILE"

TMP="$FILE.tmp.$$"
trap 'rm -f "$TMP"' EXIT HUP INT TERM
sed -e "s/^  version \".*\"\$/  version \"$VERSION\"/" \
    -e "s/^      tag: \"v.*\"\$/      tag: \"v$VERSION\"/" \
    "$FILE" > "$TMP"
mv "$TMP" "$FILE"
trap - EXIT HUP INT TERM

printf 'Updated %s to version %s (tag v%s)\n' "$FILE" "$VERSION" "$VERSION"
