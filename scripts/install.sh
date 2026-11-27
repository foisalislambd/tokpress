#!/bin/sh
# tokpress installer for Linux and macOS.
#
# Downloads the prebuilt release binary for this machine, verifies its SHA-256
# checksum, and installs it as `tokpress` in a user-writable directory. It never
# uses sudo and never reads, writes or prints API keys.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/foisalislambd/tokpress/main/scripts/install.sh | sh
#   sh scripts/install.sh --dir "$HOME/.local/bin"
#
# Environment overrides (mainly for tests and air-gapped mirrors):
#   TOKPRESS_VERSION            release tag or version (default: latest)
#   TOKPRESS_INSTALL_DIR        install directory (default: $HOME/.local/bin)
#   TOKPRESS_DOWNLOAD_BASE_URL  mirror directory containing the release assets
#   TOKPRESS_TARGET             override the detected target triple (advanced)
#   TOKPRESS_REPO               GitHub owner/repo (default: foisalislambd/tokpress)
#   TOKPRESS_NO_VERIFY          set to 1 to skip checksum verification (not recommended)
#
# The script installs only the binary. Run `tokpress setup` afterwards to install
# the per-user service and point your AI tools at the local proxy.

set -eu

DEFAULT_REPO="foisalislambd/tokpress"
REPO="${TOKPRESS_REPO:-$DEFAULT_REPO}"
VERSION="${TOKPRESS_VERSION:-latest}"
INSTALL_DIR="${TOKPRESS_INSTALL_DIR:-}"
TARGET="${TOKPRESS_TARGET:-}"
BASE_URL="${TOKPRESS_DOWNLOAD_BASE_URL:-}"
NO_VERIFY="${TOKPRESS_NO_VERIFY:-0}"
DRY_RUN=0

usage() {
    cat <<'EOF'
tokpress installer (Linux and macOS)

Usage: install.sh [options]

Options:
  --dir <path>        Install directory (default: $HOME/.local/bin).
  --version <value>   Release version or tag, e.g. 0.1.0 or v0.1.0
                      (default: latest).
  --base-url <url>    Download from a mirror directory (default: GitHub releases).
  --target <triple>   Override target detection, e.g. x86_64-unknown-linux-gnu.
  --no-verify         Skip the SHA-256 checksum (not recommended).
  --dry-run           Print what would be downloaded and installed.
  -h, --help          Show this help.

Environment variables: TOKPRESS_VERSION, TOKPRESS_INSTALL_DIR,
TOKPRESS_DOWNLOAD_BASE_URL, TOKPRESS_TARGET, TOKPRESS_REPO, TOKPRESS_NO_VERIFY.

After installing, run `tokpress setup` once. It installs the background service
and points supported AI tools at the local proxy.
EOF
}

say() {
    printf '%s\n' "$*"
}

warn() {
    printf 'tokpress: warning: %s\n' "$*" >&2
}

fail() {
    printf 'tokpress: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'tokpress: error: %s requires a value\n' "$1" >&2
        exit 2
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --dir)
            need_value "$@"
            INSTALL_DIR="$2"
            shift 2
            ;;
        --version)
            need_value "$@"
            VERSION="$2"
            shift 2
            ;;
        --base-url)
            need_value "$@"
            BASE_URL="$2"
            shift 2
            ;;
        --target)
            need_value "$@"
            TARGET="$2"
            shift 2
            ;;
        --no-verify)
            NO_VERIFY=1
            shift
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
            printf 'tokpress: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ -z "$INSTALL_DIR" ]; then
    if [ -z "${HOME:-}" ]; then
        fail "HOME is not set; pass --dir <path>"
    fi
    INSTALL_DIR="$HOME/.local/bin"
fi

detect_target() {
    system=$(uname -s 2>/dev/null || true)
    machine=$(uname -m 2>/dev/null || true)
    case "$system" in
        Linux) os="unknown-linux-gnu" ;;
        Darwin) os="apple-darwin" ;;
        *)
            fail "unsupported operating system '$system'; use 'npm install -g tokpress', 'cargo install tokpress', or the PowerShell installer on Windows"
            ;;
    esac
    case "$machine" in
        x86_64|amd64) arch="x86_64" ;;
        aarch64|arm64) arch="aarch64" ;;
        *)
            fail "unsupported CPU architecture '$machine'; use 'cargo install tokpress'"
            ;;
    esac
    printf '%s-%s' "$arch" "$os"
}

if [ -z "$TARGET" ]; then
    TARGET=$(detect_target)
fi

case "$TARGET" in
    x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|x86_64-apple-darwin|aarch64-apple-darwin)
        ;;
    x86_64-pc-windows-msvc|aarch64-pc-windows-msvc)
        fail "this installer is for Linux and macOS; on Windows use install.ps1"
        ;;
    *)
        fail "unknown target '$TARGET'; supported: x86_64-unknown-linux-gnu, aarch64-unknown-linux-gnu, x86_64-apple-darwin, aarch64-apple-darwin"
        ;;
esac

ASSET="tokpress-$TARGET.tar.gz"
CHECKSUM_ASSET="$ASSET.sha256"

if [ -n "$BASE_URL" ]; then
    BASE_URL="${BASE_URL%/}"
    ARCHIVE_URL="$BASE_URL/$ASSET"
    CHECKSUM_URL="$BASE_URL/$CHECKSUM_ASSET"
elif [ "$VERSION" = "latest" ]; then
    ARCHIVE_URL="https://github.com/$REPO/releases/latest/download/$ASSET"
    CHECKSUM_URL="https://github.com/$REPO/releases/latest/download/$CHECKSUM_ASSET"
else
    TAG="v${VERSION#v}"
    ARCHIVE_URL="https://github.com/$REPO/releases/download/$TAG/$ASSET"
    CHECKSUM_URL="https://github.com/$REPO/releases/download/$TAG/$CHECKSUM_ASSET"
fi

BINARY_PATH="$INSTALL_DIR/tokpress"

if [ "$DRY_RUN" -eq 1 ]; then
    say "target:   $TARGET"
    say "archive:  $ARCHIVE_URL"
    say "checksum: $CHECKSUM_URL"
    say "install:  $BINARY_PATH"
    exit 0
fi

if ! command -v tar >/dev/null 2>&1; then
    fail "tar is required to unpack the release archive"
fi

TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-install.XXXXXX")
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT HUP INT TERM

download() {
    url="$1"
    dest="$2"
    if command -v curl >/dev/null 2>&1; then
        if ! curl -fsSL "$url" -o "$dest"; then
            fail "download failed: $url"
        fi
    elif command -v wget >/dev/null 2>&1; then
        if ! wget -q "$url" -O "$dest"; then
            fail "download failed: $url"
        fi
    else
        fail "curl or wget is required to download $url"
    fi
}

say "Downloading tokpress for $TARGET..."
download "$ARCHIVE_URL" "$TMP_DIR/$ASSET"

if [ "$NO_VERIFY" = "1" ] || [ "$NO_VERIFY" = "true" ] || [ "$NO_VERIFY" = "yes" ]; then
    warn "checksum verification skipped (--no-verify)"
else
    download "$CHECKSUM_URL" "$TMP_DIR/$CHECKSUM_ASSET"
    expected=$(tr -d '\r' < "$TMP_DIR/$CHECKSUM_ASSET" | awk 'NR==1 {print $1}')
    case "$expected" in
        ""|*[!0-9a-fA-F]*)
            fail "malformed checksum file for $ASSET"
            ;;
    esac
    if [ "${#expected}" -ne 64 ]; then
        fail "malformed checksum file for $ASSET (expected 64 hex characters)"
    fi
    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum "$TMP_DIR/$ASSET" | awk '{print $1}')
    elif command -v shasum >/dev/null 2>&1; then
        actual=$(shasum -a 256 "$TMP_DIR/$ASSET" | awk '{print $1}')
    elif command -v openssl >/dev/null 2>&1; then
        actual=$(openssl dgst -sha256 "$TMP_DIR/$ASSET" | awk '{print $NF}')
    else
        fail "no SHA-256 tool found (sha256sum, shasum or openssl); re-run with --no-verify only if you trust the download"
    fi
    expected_lower=$(printf '%s' "$expected" | tr 'A-F' 'a-f')
    actual_lower=$(printf '%s' "$actual" | tr 'A-F' 'a-f')
    if [ "$expected_lower" != "$actual_lower" ]; then
        fail "checksum verification failed for $ASSET"
    fi
fi

mkdir -p "$TMP_DIR/unpack"
if ! tar -xzf "$TMP_DIR/$ASSET" -C "$TMP_DIR/unpack"; then
    fail "could not unpack $ASSET"
fi

DOWNLOADED_BIN="$TMP_DIR/unpack/tokpress-$TARGET/tokpress"
if [ ! -f "$DOWNLOADED_BIN" ]; then
    fail "release archive did not contain tokpress-$TARGET/tokpress"
fi

mkdir -p "$INSTALL_DIR"
STAGED="$INSTALL_DIR/.tokpress.new.$$"
if ! cp "$DOWNLOADED_BIN" "$STAGED"; then
    fail "could not write to $INSTALL_DIR"
fi
chmod 755 "$STAGED"
mv -f "$STAGED" "$BINARY_PATH"

say "Installed tokpress to $BINARY_PATH"
case ":${PATH:-}:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        warn "$INSTALL_DIR is not on your PATH"
        say "Add it with: export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac
say "Next step: run 'tokpress setup' to enable the local proxy."
