#!/usr/bin/env sh
# Full local verification for tokpress.
#
# Runs the same gates as CI: formatting, clippy with warnings as errors, a
# workspace build, the workspace test suite, and an end-to-end path that starts
# a loopback mock upstream plus `tokpress serve`, then exercises setup, doctor
# and uninstall against a throwaway prefix.
#
# Requirements: cargo (with a Rust toolchain), python3 (3.9+), curl, and a
# POSIX shell. Every network connection is loopback; no real API key or LLM is
# used.
#
# Usage:
#   sh scripts/test-all.sh
#
# CI runs this script from the `check` job in .github/workflows/release.yml.

set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

fail() {
    echo "test-all: $*" >&2
    exit 1
}

for tool in cargo python3 curl grep sed awk cmp; do
    command -v "$tool" >/dev/null 2>&1 || fail "missing required command: $tool"
done

echo "==> cargo fmt --all --check"
cargo fmt --all --check

echo "==> cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> cargo build --workspace"
cargo build --workspace

echo "==> cargo test --workspace"
cargo test --workspace

echo "==> Python SDK tests (loopback mock upstream + real tokpress serve)"
python3 -m unittest discover -s python/tests -v

echo "==> end-to-end: proxy + setup/doctor/uninstall"
cargo build --workspace --example mock_upstream

case "$(uname -s 2>/dev/null || echo unknown)" in
    MINGW* | MSYS* | CYGWIN*) exe=".exe" ;;
    *) exe="" ;;
esac
bin="$root/target/debug/tokpress$exe"
mock="$root/target/debug/examples/mock_upstream$exe"
[ -x "$bin" ] || fail "missing built binary: $bin"
[ -x "$mock" ] || fail "missing mock upstream: $mock"

tmp=$(mktemp -d "${TMPDIR:-/tmp}/tokpress-e2e.XXXXXX")
serve_pid=""
mock_pid=""

cleanup() {
    for pid in $serve_pid $mock_pid; do
        if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
            kill "$pid" 2>/dev/null || true
        fi
    done
    for pid in $serve_pid $mock_pid; do
        if [ -n "$pid" ]; then
            wait "$pid" 2>/dev/null || true
        fi
    done
    rm -rf "$tmp"
}
trap 'status=$?; cleanup; exit $status' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

file_size() {
    wc -c < "$1" | awk '{print $1}'
}

wait_for_nonempty_file() {
    file=$1
    label=$2
    count=0
    while [ ! -s "$file" ]; do
        count=$((count + 1))
        [ "$count" -le 200 ] || fail "timed out waiting for $label"
        sleep 0.1
    done
}

# Escape a fixture as one JSON string value (backslashes, quotes, newlines).
json_string() {
    sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' "$1" |
        awk '{ gsub(/\r/, ""); gsub(/\t/, "\\t"); printf "%s\\n", $0 }'
}

fake_key="sk-tokpress-e2e-not-real"

# --- Loopback upstream + `tokpress serve` ---------------------------------

"$mock" --port-file "$tmp/mock.port" --capture-dir "$tmp/captures" --requests 2 \
    >"$tmp/mock.log" 2>&1 &
mock_pid=$!
wait_for_nonempty_file "$tmp/mock.port" "mock upstream"
read -r mock_port <"$tmp/mock.port"
[ -n "$mock_port" ] || fail "mock upstream did not report a port"

TOKPRESS_STATS_PATH="$tmp/stats.jsonl" \
    "$bin" --no-config serve \
    --listen 127.0.0.1:0 \
    --upstream "http://127.0.0.1:$mock_port" \
    --stats --record >"$tmp/serve.log" 2>&1 &
serve_pid=$!

count=0
while ! grep -q 'listening on http://' "$tmp/serve.log" 2>/dev/null; do
    if ! kill -0 "$serve_pid" 2>/dev/null; then
        cat "$tmp/serve.log" >&2
        fail "tokpress serve exited before listening"
    fi
    count=$((count + 1))
    [ "$count" -le 200 ] || fail "timed out waiting for tokpress serve"
    sleep 0.1
done
proxy=$(sed -n 's/.*listening on http:\/\/\([^ ]*\).*/\1/p' "$tmp/serve.log" | sed -n '1p')
[ -n "$proxy" ] || fail "could not read the proxy address"

tool=$(json_string crates/tokpress/tests/fixtures/cargo_test_output.txt)
printf '{"model":"gpt-4o-mini","messages":[{"role":"system","content":"You are terse."},{"role":"user","content":"run the tests"},{"role":"tool","tool_call_id":"call_1","content":"%s"}],"stream":false}' \
    "$tool" >"$tmp/request.json"

status=$(curl -sS --max-time 30 -o "$tmp/response.json" -w '%{http_code}' \
    -H 'Content-Type: application/json' \
    -H "Authorization: Bearer $fake_key" \
    --data-binary "@$tmp/request.json" \
    "http://$proxy/v1/chat/completions") || fail "curl could not reach tokpress serve"
[ "$status" = "200" ] || fail "compressed request returned HTTP $status"

printf '{not valid json' >"$tmp/invalid.json"
status=$(curl -sS --max-time 30 -o "$tmp/invalid-response.json" -w '%{http_code}' \
    -H 'Content-Type: application/json' \
    --data-binary "@$tmp/invalid.json" \
    "http://$proxy/v1/chat/completions") || fail "curl could not send the pass-through request"
[ "$status" = "200" ] || fail "pass-through request returned HTTP $status"

count=0
while kill -0 "$mock_pid" 2>/dev/null; do
    count=$((count + 1))
    [ "$count" -le 200 ] || fail "mock upstream did not receive both requests"
    sleep 0.1
done
wait "$mock_pid" || fail "mock upstream failed"
mock_pid=""

[ -s "$tmp/captures/request-1.body" ] || fail "mock upstream captured no compressed request"
[ -s "$tmp/captures/request-1.head" ] || fail "mock upstream captured no request headers"

before=$(file_size "$tmp/request.json")
after=$(file_size "$tmp/captures/request-1.body")
[ "$after" -lt "$before" ] ||
    fail "tool output was not compressed ($before -> $after bytes)"
for needle in 'error\[E0425\]' 'src/lib.rs:5:9' 'test result: FAILED'; do
    grep -q "$needle" "$tmp/captures/request-1.body" ||
        fail "compressed request lost diagnostic: $needle"
done
grep -qi "^authorization: Bearer $fake_key" "$tmp/captures/request-1.head" ||
    fail "the proxy did not forward the Authorization header untouched"
if grep -q "$fake_key" "$tmp/serve.log"; then
    fail "tokpress serve logged the API key"
fi

cmp "$tmp/invalid.json" "$tmp/captures/request-2.body" ||
    fail "invalid JSON was not forwarded byte for byte"

[ -s "$tmp/stats.jsonl" ] || fail "stats recording wrote no entries"
[ "$(wc -l <"$tmp/stats.jsonl" | awk '{print $1}')" -ge 2 ] ||
    fail "stats recording did not write both requests"
grep -q '"source":"proxy"' "$tmp/stats.jsonl" || fail "stats entries look wrong"
if grep -q "$fake_key" "$tmp/stats.jsonl"; then
    fail "the stats store contains the API key"
fi

kill "$serve_pid" 2>/dev/null || true
wait "$serve_pid" 2>/dev/null || true
serve_pid=""

# --- setup / doctor / uninstall against a fake prefix ---------------------

mkdir -p "$tmp/home" "$tmp/xdg-config/opencode" "$tmp/xdg-state"
printf '{\n  "model": "gpt-4o",\n  "provider": {\n    "openai": {\n      "options": {\n        "apiKey": "%s"\n      }\n    }\n  }\n}\n' \
    "$fake_key" >"$tmp/xdg-config/opencode/opencode.json"
printf 'export KEEP=1\n' >"$tmp/home/.profile"
cp "$tmp/xdg-config/opencode/opencode.json" "$tmp/opencode.original"
cp "$tmp/home/.profile" "$tmp/profile.original"

run_sandbox() {
    env \
        HOME="$tmp/home" \
        XDG_CONFIG_HOME="$tmp/xdg-config" \
        XDG_STATE_HOME="$tmp/xdg-state" \
        TOKPRESS_CONFIG_DIR="$tmp/config/tokpress" \
        TOKPRESS_STATE_DIR="$tmp/state/tokpress" \
        TOKPRESS_SYSTEMD_DIR="$tmp/systemd/user" \
        TOKPRESS_PROFILE="$tmp/home/.profile" \
        TOKPRESS_SETUP_NO_COMMANDS=1 \
        TOKPRESS_RECORD_STATS=0 \
        "$@"
}

run_sandbox "$bin" --no-config setup --no-commands --no-start \
    >"$tmp/setup.out" 2>"$tmp/setup.err" || fail "tokpress setup failed"
grep -q '"baseURL": "http://127.0.0.1:8787/v1"' "$tmp/xdg-config/opencode/opencode.json" ||
    fail "setup did not point opencode at the local proxy"
grep -q "$fake_key" "$tmp/xdg-config/opencode/opencode.json" ||
    fail "setup dropped the user's existing settings"
grep -q '# >>> tokpress setup >>>' "$tmp/home/.profile" ||
    fail "setup did not add its managed profile block"
[ -f "$tmp/config/tokpress/env.sh" ] || fail "setup did not write the env file"
[ -f "$tmp/systemd/user/tokpress.service" ] || fail "setup did not write the service unit"

run_sandbox "$bin" --no-config doctor --no-commands \
    >"$tmp/doctor.out" 2>"$tmp/doctor.err" || fail "tokpress doctor failed"
grep -q 'opencode: configured' "$tmp/doctor.out" || fail "doctor missed the opencode config"
grep -q 'shell profile: configured' "$tmp/doctor.out" || fail "doctor missed the profile block"

run_sandbox "$bin" --no-config uninstall --no-commands \
    >"$tmp/uninstall.out" 2>"$tmp/uninstall.err" || fail "tokpress uninstall failed"
cmp "$tmp/opencode.original" "$tmp/xdg-config/opencode/opencode.json" ||
    fail "uninstall did not restore opencode byte for byte"
cmp "$tmp/profile.original" "$tmp/home/.profile" ||
    fail "uninstall did not restore the shell profile byte for byte"
[ ! -e "$tmp/config/tokpress/env.sh" ] || fail "uninstall left the env file behind"
[ ! -e "$tmp/systemd/user/tokpress.service" ] || fail "uninstall left the service unit behind"

run_sandbox "$bin" --no-config uninstall --no-commands \
    >"$tmp/uninstall2.out" 2>"$tmp/uninstall2.err" || fail "second uninstall failed"
grep -q 'nothing to remove' "$tmp/uninstall2.out" ||
    fail "second uninstall should be a harmless no-op"

for output in setup doctor uninstall; do
    if grep -q "$fake_key" "$tmp/$output.out" "$tmp/$output.err" 2>/dev/null; then
        fail "$output printed the fake API key"
    fi
done

echo "==> all checks passed"
