"""Tests for the tokpress Python SDK.

The integration tests start a loopback mock upstream and a real ``tokpress
serve`` process. No real LLM, API key or external network is used. The central
assertion is that compressed tool output still contains every diagnostic the
Rust compressors promise to keep.

Run from the repository root after ``cargo build --workspace``::

    python3 -m unittest discover -s python/tests -v
"""

import json
import os
import socket
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "python"))

import tokpress as tokpress_package  # noqa: E402
from tokpress import (  # noqa: E402
    Tokpress,
    TokpressError,
    TokpressNotFoundError,
    anthropic_base_url,
    environment,
    openai_base_url,
    resolve_binary,
)

FIXTURES = REPO / "crates" / "tokpress" / "tests" / "fixtures"
CARGO = (FIXTURES / "cargo_test_output.txt").read_text(encoding="utf-8")
FAKE_KEY = "sk-tokpress-python-sdk-not-real"

DIAGNOSTICS = (
    "error[E0425]",
    "src/lib.rs:5:9",
    "attempt to divide by zero",
    "tests::test_div_zero",
    "test result: FAILED",
    "error: test failed",
)


def header(headers, name):
    wanted = name.lower()
    for key, value in headers.items():
        if key.lower() == wanted:
            return value
    return None


def version_md_value():
    in_comment = False
    for raw in (REPO / "VERSION.md").read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if in_comment:
            if "-->" in line:
                in_comment = False
            continue
        if line.startswith("<!--"):
            if "-->" not in line:
                in_comment = True
            continue
        if not line or line.startswith("#"):
            continue
        return line[1:] if line.startswith("v") else line
    raise AssertionError("VERSION.md has no version line")


class MockUpstream:
    """A tiny loopback HTTP server that records requests and replays a body."""

    def __init__(self, body=b'{"ok":true}', *, status=200, content_type="application/json"):
        self.body = body
        self.status = status
        self.content_type = content_type
        self.requests = []
        upstream = self

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                length = int(self.headers.get("Content-Length") or "0")
                raw = self.rfile.read(length)
                upstream.requests.append(
                    {
                        "method": self.command,
                        "path": self.path,
                        "headers": {key: value for key, value in self.headers.items()},
                        "body": raw,
                    }
                )
                self.send_response(upstream.status)
                self.send_header("Content-Type", upstream.content_type)
                self.send_header("Content-Length", str(len(upstream.body)))
                self.end_headers()
                self.wfile.write(upstream.body)

            def log_message(self, format, *args):  # noqa: A002 - stdlib signature
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, exc_type, exc, tb):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=5)

    @property
    def base_url(self):
        return "http://127.0.0.1:{}".format(self.server.server_address[1])


class UrlTests(unittest.TestCase):
    def test_base_urls(self):
        self.assertEqual(openai_base_url("127.0.0.1:8787"), "http://127.0.0.1:8787/v1")
        self.assertEqual(anthropic_base_url("127.0.0.1:8787"), "http://127.0.0.1:8787")
        self.assertEqual(
            openai_base_url("http://localhost:9000/"), "http://localhost:9000/v1"
        )
        with self.assertRaises(ValueError):
            openai_base_url("   ")

    def test_environment_matches_setup_routes_and_has_no_secret(self):
        env = environment("127.0.0.1:8787")
        self.assertEqual(env["OPENAI_BASE_URL"], "http://127.0.0.1:8787/v1")
        self.assertEqual(env["OPENAI_API_BASE"], "http://127.0.0.1:8787/v1")
        self.assertEqual(env["ANTHROPIC_BASE_URL"], "http://127.0.0.1:8787")
        self.assertEqual(
            env["OPENROUTER_BASE_URL"], "http://127.0.0.1:8787/openrouter/v1"
        )
        self.assertEqual(
            env["GEMINI_BASE_URL"], "http://127.0.0.1:8787/gemini/v1beta/openai"
        )
        self.assertEqual(env["GROQ_BASE_URL"], "http://127.0.0.1:8787/groq/v1")
        self.assertNotIn(FAKE_KEY, json.dumps(env))
        for value in env.values():
            self.assertTrue(value.startswith("http://127.0.0.1:8787"), value)


class SdkTestCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Prefer the binary built from this checkout, even if the developer
        # also has an older tokpress on PATH.
        local = REPO / "target" / "debug" / (
            "tokpress.exe" if os.name == "nt" else "tokpress"
        )
        if local.is_file():
            cls.binary = str(local)
            return
        try:
            cls.binary = resolve_binary()
        except TokpressNotFoundError as exc:
            raise unittest.SkipTest(str(exc))
        if not Path(cls.binary).is_file():
            raise unittest.SkipTest("tokpress binary is not built")

    def setUp(self):
        self.sdk = Tokpress(binary=self.binary, config=False)
        self._temp = tempfile.TemporaryDirectory(prefix="tokpress-sdk-")
        self.tmp = Path(self._temp.name)
        self.stats = self.tmp / "stats.jsonl"

    def tearDown(self):
        self._temp.cleanup()

    def serve(self, upstream, *, args=("--stats", "--record"), env=None):
        child_env = {"TOKPRESS_STATS_PATH": str(self.stats)}
        if env:
            child_env.update(env)
        return self.sdk.serve(
            listen="127.0.0.1:0",
            upstream=upstream.base_url,
            args=list(args),
            env=child_env,
        )

    def wait_for_stats(self, count=1, timeout=3.0):
        deadline = time.monotonic() + timeout
        last = []
        while time.monotonic() < deadline:
            if self.stats.exists():
                entries = []
                complete = True
                for line in self.stats.read_text(encoding="utf-8").splitlines():
                    if not line.strip():
                        continue
                    try:
                        entries.append(json.loads(line))
                    except json.JSONDecodeError:
                        # The proxy may be mid-append; retry the whole file.
                        complete = False
                        break
                last = entries
                if complete and len(entries) >= count:
                    return entries
            time.sleep(0.05)
        self.fail("stats store did not receive {} entries; got {}".format(count, last))


class SdkBinaryTests(SdkTestCase):
    def test_trim_count_and_version(self):
        out = self.sdk.trim(CARGO)
        self.assertLess(len(out), len(CARGO))
        for needle in DIAGNOSTICS:
            self.assertIn(needle, out)
        self.assertNotIn("tests::test_add ... ok", out)

        self.assertGreater(self.sdk.count(CARGO), self.sdk.count(out))
        self.assertEqual(self.sdk.count("hello world"), 3)
        details = self.sdk.count_details("hello world")
        self.assertEqual(details["tokens"], 3)
        self.assertEqual(details["chars_per_token"], 4)
        self.assertEqual(details["tokenizer"], "heuristic")
        self.assertTrue(self.sdk.version().startswith("tokpress "))

    def test_forced_kind_and_divisor_still_keep_failures(self):
        out = self.sdk.trim(CARGO, kind="cargo", chars_per_token=8)
        self.assertLess(len(out), len(CARGO))
        for needle in DIAGNOSTICS:
            self.assertIn(needle, out)

    def test_trim_bytes_preserves_non_utf8_input(self):
        data = b"\xff\xfeerror: broken\n"
        self.assertEqual(self.sdk.trim_bytes(data), data)

    def test_env_is_scoped_to_child_processes(self):
        before = os.environ.get("TOKPRESS_CHARS_PER_TOKEN")
        scoped = Tokpress(
            binary=self.binary,
            config=False,
            env={"TOKPRESS_CHARS_PER_TOKEN": "8"},
        )
        self.assertEqual(os.environ.get("TOKPRESS_CHARS_PER_TOKEN"), before)
        self.assertEqual(scoped.count_details("12345678")["chars_per_token"], 8)
        self.assertEqual(self.sdk.count_details("12345678")["chars_per_token"], 4)

    def test_missing_binary_is_a_clear_error(self):
        with self.assertRaises(TokpressNotFoundError):
            Tokpress(binary=self.tmp / "does-not-exist")

    def test_failure_does_not_echo_input(self):
        secret = "sk-input-that-must-not-appear-in-an-error"
        with self.assertRaises(TokpressError) as caught:
            self.sdk.run(
                ["count", "--tokenizer-command", str(self.tmp / "missing-tokenizer")],
                input=secret,
            )
        self.assertNotIn(secret, str(caught.exception))

    def test_package_version_matches_version_md(self):
        self.assertEqual(tokpress_package.__version__, version_md_value())


class ProxyTests(SdkTestCase):
    def chat_body(self):
        return {
            "model": "gpt-4o-mini",
            "messages": [
                {"role": "system", "content": "You are terse."},
                {"role": "user", "content": "run the tests"},
                {
                    "role": "tool",
                    "tool_call_id": "call_1",
                    "content": CARGO,
                },
            ],
            "stream": False,
        }

    def test_openai_tool_output_is_compressed_and_diagnostics_survive(self):
        with MockUpstream() as upstream:
            with self.serve(upstream) as proxy:
                self.assertTrue(proxy.base_url.startswith("http://127.0.0.1:"))
                self.assertEqual(proxy.openai_base_url, proxy.base_url + "/v1")
                body = self.chat_body()
                response = proxy.post_json(
                    "/v1/chat/completions",
                    body,
                    headers={"Authorization": "Bearer " + FAKE_KEY},
                )
                self.assertEqual(response.status, 200)
                self.assertEqual(response.body, b'{"ok":true}')

                self.assertEqual(len(upstream.requests), 1)
                received = upstream.requests[0]
                self.assertEqual(received["path"], "/v1/chat/completions")
                self.assertLess(
                    len(received["body"]), len(json.dumps(body).encode("utf-8"))
                )
                self.assertEqual(
                    header(received["headers"], "Authorization"), "Bearer " + FAKE_KEY
                )

                compressed = json.loads(received["body"])
                content = compressed["messages"][2]["content"]
                for needle in DIAGNOSTICS:
                    self.assertIn(needle, content)
                self.assertNotIn("tests::test_add ... ok", content)

                self.assertNotIn(FAKE_KEY, proxy.logs)
                entries = self.wait_for_stats(1)
                self.assertEqual(entries[0]["source"], "proxy")
                self.assertNotIn(FAKE_KEY, self.stats.read_text(encoding="utf-8"))
                self.assertNotIn(
                    "cargo_test_output", self.stats.read_text(encoding="utf-8")
                )

    def test_invalid_json_is_forwarded_byte_for_byte(self):
        raw = b"{not valid json\n"
        with MockUpstream() as upstream:
            with self.serve(upstream) as proxy:
                response = proxy.request(
                    "/v1/chat/completions",
                    raw,
                    headers={"Content-Type": "application/json"},
                )
                self.assertEqual(response.status, 200)
                self.assertEqual(upstream.requests[0]["body"], raw)

    def test_upstream_error_response_is_returned_not_raised(self):
        with MockUpstream(b'{"error":"upstream"}', status=500) as upstream:
            with self.serve(upstream) as proxy:
                response = proxy.post_json(
                    "/v1/chat/completions",
                    {"model": "gpt-4o-mini", "messages": []},
                )
                self.assertEqual(response.status, 500)
                self.assertEqual(response.json()["error"], "upstream")

    def test_anthropic_tool_result_is_compressed_and_key_is_forwarded(self):
        body = {
            "model": "claude-3-5-sonnet",
            "max_tokens": 128,
            "messages": [
                {
                    "role": "user",
                    "content": [
                        {
                            "type": "tool_result",
                            "tool_use_id": "toolu_1",
                            "is_error": True,
                            "content": CARGO,
                        }
                    ],
                }
            ],
        }
        with MockUpstream() as upstream:
            with self.serve(upstream) as proxy:
                response = proxy.post_json(
                    "/v1/messages",
                    body,
                    headers={
                        "x-api-key": FAKE_KEY,
                        "anthropic-version": "2023-06-01",
                    },
                )
                self.assertEqual(response.status, 200)
                received = upstream.requests[0]
                self.assertEqual(received["path"], "/v1/messages")
                self.assertEqual(header(received["headers"], "x-api-key"), FAKE_KEY)
                self.assertLess(
                    len(received["body"]), len(json.dumps(body).encode("utf-8"))
                )
                compressed = json.loads(received["body"])
                content = compressed["messages"][0]["content"][0]["content"]
                for needle in DIAGNOSTICS:
                    self.assertIn(needle, content)
                self.assertNotIn(FAKE_KEY, proxy.logs)
                self.wait_for_stats(1)
                self.assertNotIn(FAKE_KEY, self.stats.read_text(encoding="utf-8"))

    def test_streaming_sse_is_forwarded_and_usage_is_recorded(self):
        sse = (
            b"event: message_start\n"
            b'data: {"type":"message_start","message":{"id":"msg_1","type":"message",'
            b'"role":"assistant","content":[],"model":"claude-test","usage":'
            b'{"input_tokens":42,"output_tokens":1}}}\n\n'
            b"event: message_delta\n"
            b'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},'
            b'"usage":{"output_tokens":7}}\n\n'
            b"event: message_stop\n"
            b'data: {"type":"message_stop"}\n\n'
        )
        with MockUpstream(sse, content_type="text/event-stream") as upstream:
            with self.serve(upstream) as proxy:
                response = proxy.post_json(
                    "/v1/messages",
                    {
                        "model": "claude-test",
                        "max_tokens": 16,
                        "stream": True,
                        "messages": [{"role": "user", "content": "hi"}],
                    },
                    headers={"x-api-key": FAKE_KEY},
                )
                self.assertEqual(response.status, 200)
                self.assertEqual(response.body, sse)
                entries = self.wait_for_stats(1)
                usage = entries[0]["usage"]
                self.assertEqual(usage["input_tokens"], 42)
                self.assertEqual(usage["output_tokens"], 7)

    def test_attach_to_running_proxy_and_stop_is_idempotent(self):
        with MockUpstream() as upstream:
            session = self.serve(upstream)
            try:
                attached = self.sdk.attach(session.base_url)
                self.assertIsNone(attached.process)
                self.assertTrue(attached.health())
                attached.stop()
                self.assertTrue(session.health())
                self.assertEqual(attached.base_url, session.base_url)
            finally:
                session.stop()
                session.stop()
            self.assertIsNotNone(session.process)
            self.assertIsNotNone(session.process.poll())

    def test_attach_to_a_closed_port_fails_clearly(self):
        sock = socket.socket()
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        sock.close()
        with self.assertRaises(TokpressError) as caught:
            self.sdk.attach("127.0.0.1:{}".format(port), timeout=0.5)
        self.assertNotIn(FAKE_KEY, str(caught.exception))


if __name__ == "__main__":
    unittest.main()
