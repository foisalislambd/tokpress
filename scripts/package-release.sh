#!/bin/sh
# Package one release binary as `tokpress-<target>.tar.gz` plus a SHA-256 file.
#
# This is the layout consumed by scripts/install.sh, scripts/install.ps1 and the
# npm platform packages. The M9 release workflow runs it once per matrix target;
# locally you can pass --bin to package an already-built binary.
#
# Usage:
#   scripts/package-release.sh --target x86_64-unknown-linux-gnu
#   scripts/package-release.sh --target x86_64-apple-darwin --bin target/release/tokpress
#   scripts/package-release.sh --target aarch64-pc-windows-msvc --out dist
#
# Assets are intentionally unversioned so GitHub's
# /releases/latest/download/<asset> URL stays stable. The release tag carries
# the version.

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TARGETS_FILE="$ROOT/packaging/targets.json"
TARGET=""
BIN=""
OUT="$ROOT/dist"
VERSION=""
PRINT_PLAN=0

usage() {
    cat <<'EOF'
Usage: package-release.sh --target <triple> [options]

Options:
  --target <triple>  Required. One of the targets in packaging/targets.json.
  --bin <path>       Package this binary instead of running `cargo build`.
  --out <dir>        Output directory (default: <repo>/dist).
  --version <value>  Print the version in the summary (does not change the name).
  --print-plan       Print the asset and checksum paths, then exit.
  -h, --help         Show this help.
EOF
}

fail() {
    printf 'package-release: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'package-release: error: %s requires a value\n' "$1" >&2
        exit 2
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --target)
            need_value "$@"
            TARGET="$2"
            shift 2
            ;;
        --bin)
            need_value "$@"
            BIN="$2"
            shift 2
            ;;
        --out)
            need_value "$@"
            OUT="$2"
            shift 2
            ;;
        --version)
            need_value "$@"
            VERSION="$2"
            shift 2
            ;;
        --print-plan)
            PRINT_PLAN=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'package-release: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

[ -n "$TARGET" ] || fail "--target is required (see packaging/targets.json)"

if ! grep -F -q "\"triple\": \"$TARGET\"" "$TARGETS_FILE"; then
    fail "unknown target '$TARGET'; supported: $(grep -o '"triple": "[^"]*"' "$TARGETS_FILE" | sed 's/.*: "//; s/"$//' | tr '\n' ' ')"
fi

ASSET="tokpress-$TARGET.tar.gz"
CHECKSUM="$ASSET.sha256"

if [ "$PRINT_PLAN" -eq 1 ]; then
    printf 'target:   %s\n' "$TARGET"
    printf 'asset:    %s\n' "$OUT/$ASSET"
    printf 'checksum: %s\n' "$OUT/$CHECKSUM"
    exit 0
fi

case "$TARGET" in
    *windows*) EXE=".exe" ;;
    *) EXE="" ;;
esac

if [ -z "$BIN" ]; then
    printf 'Building tokpress for %s...\n' "$TARGET"
    (cd "$ROOT" && cargo build --release --locked --package tokpress --bin tokpress --target "$TARGET")
    BIN="$ROOT/target/$TARGET/release/tokpress$EXE"
fi

[ -f "$BIN" ] || fail "binary not found: $BIN"

mkdir -p "$OUT"
OUT=$(CDPATH= cd -- "$OUT" && pwd)
STAGE="$OUT/tokpress-$TARGET"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$BIN" "$STAGE/tokpress$EXE"
chmod 755 "$STAGE/tokpress$EXE"
cp "$ROOT/LICENSE" "$STAGE/LICENSE"
cp "$ROOT/NOTICE" "$STAGE/NOTICE"
cp "$ROOT/README.md" "$STAGE/README.md"

rm -f "$OUT/$ASSET" "$OUT/$CHECKSUM"
tar -czf "$OUT/$ASSET" -C "$OUT" "tokpress-$TARGET"
rm -rf "$STAGE"

if command -v sha256sum >/dev/null 2>&1; then
    HASH=$(sha256sum "$OUT/$ASSET" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
    HASH=$(shasum -a 256 "$OUT/$ASSET" | awk '{print $1}')
elif command -v openssl >/dev/null 2>&1; then
    HASH=$(openssl dgst -sha256 "$OUT/$ASSET" | awk '{print $NF}')
else
    fail "no SHA-256 tool found (sha256sum, shasum or openssl)"
fi

printf '%s  %s\n' "$HASH" "$ASSET" > "$OUT/$CHECKSUM"

printf 'Packaged %s\n' "$OUT/$ASSET"
if [ -n "$VERSION" ]; then
    printf 'Version: %s\n' "$VERSION"
fi
printf 'SHA-256: %s\n' "$HASH"
printf 'Checksum file: %s\n' "$OUT/$CHECKSUM"
