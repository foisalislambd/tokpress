#!/bin/sh
# Build and push the multi-arch tokpress image to GHCR from release archives.
#
# Expects Docker Buildx to be available. The workflow should log in to
# ghcr.io before calling this script; this script never prints credentials.
#
# Usage:
#   scripts/publish-ghcr.sh --release-dir dist --version 1.0.0
#   scripts/publish-ghcr.sh --release-dir dist --version 1.0.0 --no-push
#
# Images:
#   ghcr.io/foisalislambd/tokpress:<version>
#   ghcr.io/foisalislambd/tokpress:latest

set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
IMAGE="ghcr.io/foisalislambd/tokpress"
RELEASE_DIR=""
VERSION=""
PUSH=1
STAGE_ONLY=0
OUT=""
PLATFORMS="linux/amd64,linux/arm64"

usage() {
    cat <<'USAGE'
Usage: publish-ghcr.sh --release-dir <dir> --version <X.Y.Z> [--no-push]
       publish-ghcr.sh --release-dir <dir> --version <X.Y.Z> --stage-only --out <dir>

Options:
  --release-dir <dir>  Directory containing tokpress-<triple>.tar.gz archives.
  --version <X.Y.Z>    Image version tag (also applied as org.opencontainers.image.version).
  --no-push            Build but do not push (single-platform load is not attempted).
  --stage-only         Unpack Linux binaries into a Docker context and exit.
  --out <dir>          Context directory for --stage-only (required with --stage-only).
  -h, --help           Show this help.
USAGE
}

fail() {
    printf 'publish-ghcr: error: %s\n' "$*" >&2
    exit 1
}

need_value() {
    if [ "$#" -lt 2 ] || [ -z "$2" ]; then
        printf 'publish-ghcr: error: %s requires a value\n' "$1" >&2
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
        --no-push)
            PUSH=0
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
            printf 'publish-ghcr: error: unknown option %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

[ -n "$RELEASE_DIR" ] || fail "--release-dir is required"
[ -n "$VERSION" ] || fail "--version is required"
[ -d "$RELEASE_DIR" ] || fail "release directory not found: $RELEASE_DIR"
[ -f "$ROOT/Dockerfile" ] || fail "Dockerfile not found at $ROOT/Dockerfile"
command -v tar >/dev/null 2>&1 || fail "tar is required"
if [ "$STAGE_ONLY" -eq 0 ]; then
    command -v docker >/dev/null 2>&1 || fail "docker is required"
else
    [ -n "$OUT" ] || fail "--out is required with --stage-only"
fi

# Confirm the two Linux GNU archives exist and place them in the build context.
if [ "$STAGE_ONLY" -eq 1 ]; then
    mkdir -p "$OUT"
    stage=$(CDPATH= cd -- "$OUT" && pwd)
    context="$stage"
else
    stage=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-ghcr.XXXXXX")
    context="$stage/context"
    cleanup() {
        rm -rf "$stage"
    }
    trap cleanup EXIT HUP INT TERM
fi

unpack() {
    triple=$1
    arch=$2
    archive="$RELEASE_DIR/tokpress-$triple.tar.gz"
    [ -f "$archive" ] || fail "missing release archive: $archive"
    unpack_dir=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-ghcr-unpack.XXXXXX")
    tar -xzf "$archive" -C "$unpack_dir"
    src="$unpack_dir/tokpress-$triple/tokpress"
    if [ ! -f "$src" ]; then
        rm -rf "$unpack_dir"
        fail "$archive does not contain tokpress-$triple/tokpress"
    fi
    mkdir -p "$context/binaries/$arch"
    cp "$src" "$context/binaries/$arch/tokpress"
    chmod 0755 "$context/binaries/$arch/tokpress"
    rm -rf "$unpack_dir"
    printf 'Staged %s as binaries/%s/tokpress\n' "$triple" "$arch"
}

unpack "x86_64-unknown-linux-gnu" "amd64"
unpack "aarch64-unknown-linux-gnu" "arm64"
cp "$ROOT/Dockerfile" "$context/Dockerfile"

# Verify checksums when the release provided them, but do not fail the whole
# job on a missing SHA256SUMS if the archives themselves are present.
if [ -f "$RELEASE_DIR/SHA256SUMS" ]; then
    # Only the two Linux archives are required here; ignore other targets.
    (cd "$RELEASE_DIR" && sha256sum -c --ignore-missing SHA256SUMS) \
        || fail "SHA256SUMS verification failed"
fi

if [ "$STAGE_ONLY" -eq 1 ]; then
    printf 'Staged GHCR context in %s\n' "$context"
    exit 0
fi

build_args="--platform $PLATFORMS \
    --build-arg VERSION=$VERSION \
    --file $context/Dockerfile \
    --tag $IMAGE:$VERSION \
    --tag $IMAGE:latest \
    --label org.opencontainers.image.version=$VERSION \
    $context"

# shellcheck disable=SC2086
if [ "$PUSH" -eq 1 ]; then
    docker buildx build --push $build_args
    printf 'Pushed %s:%s and %s:latest (linux/amd64, linux/arm64)\n' "$IMAGE" "$VERSION" "$IMAGE"
else
    docker buildx build $build_args
    printf 'Built %s:%s (not pushed)\n' "$IMAGE" "$VERSION"
fi
