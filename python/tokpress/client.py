"""Thin, dependency-free Python SDK for the ``tokpress`` binary.

The SDK does not embed a second compressor. It drives the installed
``tokpress`` executable: the ``trim``/``count`` pipe filters and the local
OpenAI/Anthropic-compatible proxy. That keeps one implementation of the
compression rules and one binary to install.

Every network connection made here is loopback. The SDK never logs request
headers, request bodies or environment variables; the proxy itself forwards
keys untouched and never writes them to its log or stats store.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, List, Mapping, Optional, Sequence, Tuple, Union

DEFAULT_LISTEN = "127.0.0.1:8787"

_READY_RE = re.compile(r"listening on (https?://[^\s]+)")
# Ignore http_proxy/https_proxy from the environment: the SDK only talks to
# the local proxy, and a developer's corporate proxy must never see the traffic.
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))

JsonValue = Union[None, bool, int, float, str, List["JsonValue"], Dict[str, "JsonValue"]]
Body = Union[str, bytes, bytearray, Mapping[str, Any], Sequence[Any]]

__all__ = [
    "DEFAULT_LISTEN",
    "ProxySession",
    "Response",
    "Tokpress",
    "TokpressError",
    "TokpressNotFoundError",
    "anthropic_base_url",
    "attach",
    "environment",
    "openai_base_url",
    "resolve_binary",
]


class TokpressError(RuntimeError):
    """A tokpress command or local proxy operation failed."""


class TokpressNotFoundError(TokpressError):
    """The ``tokpress`` executable could not be found."""


@dataclass(frozen=True)
class Response:
    """A local proxy response with decoded status, headers and raw bytes."""

    status: int
    headers: Dict[str, str]
    body: bytes

    def json(self) -> Any:
        """Decode the body as JSON."""
        return json.loads(self.body.decode("utf-8"))

    def header(self, name: str, default: Optional[str] = None) -> Optional[str]:
        """Read a response header case-insensitively."""
        wanted = name.lower()
        for key, value in self.headers.items():
            if key.lower() == wanted:
                return value
        return default


def _root_url(listen: str) -> str:
    value = listen.strip()
    if not value:
        raise ValueError("listen address must not be empty")
    if "://" not in value:
        value = "http://" + value
    return value.rstrip("/")


def openai_base_url(listen: str = DEFAULT_LISTEN) -> str:
    """Return the OpenAI-style base URL (with ``/v1``) for a local proxy."""
    return _root_url(listen) + "/v1"


def anthropic_base_url(listen: str = DEFAULT_LISTEN) -> str:
    """Return the Anthropic-style root base URL for a local proxy."""
    return _root_url(listen)


def environment(listen: str = DEFAULT_LISTEN) -> Dict[str, str]:
    """Return the same base-URL variables that ``tokpress setup`` writes.

    The values point at the local proxy and never contain a key. OpenAI-style
    clients get the ``/v1`` suffix; Anthropic clients get the root because the
    SDK appends ``/v1/messages`` itself.
    """
    root = _root_url(listen)
    variables: List[Tuple[str, str]] = [
        ("OPENAI_BASE_URL", "/v1"),
        ("OPENAI_API_BASE", "/v1"),
        ("ANTHROPIC_BASE_URL", ""),
        ("OPENROUTER_BASE_URL", "/openrouter/v1"),
        ("OPENROUTER_API_BASE", "/openrouter/v1"),
        ("GEMINI_BASE_URL", "/gemini/v1beta/openai"),
        ("GEMINI_API_BASE", "/gemini/v1beta/openai"),
        ("GOOGLE_GEMINI_BASE_URL", "/gemini/v1beta/openai"),
        ("GROQ_BASE_URL", "/groq/v1"),
        ("DEEPSEEK_BASE_URL", "/deepseek/v1"),
        ("TOGETHER_BASE_URL", "/together/v1"),
    ]
    return {name: root + suffix for name, suffix in variables}


def resolve_binary(binary: Optional[Union[str, os.PathLike]] = None) -> str:
    """Find the ``tokpress`` executable.

    Resolution order: an explicit path, ``TOKPRESS_BIN``, ``PATH``, then the
    repository's ``target/debug`` or ``target/release`` binary (which keeps the
    source-tree tests and examples working without an install).
    """
    if binary is not None:
        path = Path(binary).expanduser()
        if path.is_file():
            return str(path)
        raise TokpressNotFoundError(f"tokpress binary not found at {path}")

    configured = os.environ.get("TOKPRESS_BIN")
    if configured:
        path = Path(configured).expanduser()
        if path.is_file():
            return str(path)
        raise TokpressNotFoundError(
            f"TOKPRESS_BIN points to a missing file: {path}"
        )

    found = shutil.which("tokpress")
    if found:
        return found

    repo = Path(__file__).resolve().parents[2]
    names = ("tokpress.exe", "tokpress") if os.name == "nt" else ("tokpress", "tokpress.exe")
    for profile in ("debug", "release"):
        for name in names:
            candidate = repo / "target" / profile / name
            if candidate.is_file():
                return str(candidate)

    raise TokpressNotFoundError(
        "tokpress binary not found. Install it (npm install -g tokpress, "
        "cargo install tokpress, Homebrew, or a release installer) or set "
        "TOKPRESS_BIN to its path."
    )


def _encode_input(value: Union[None, str, bytes, bytearray]) -> Optional[bytes]:
    if value is None:
        return None
    if isinstance(value, str):
        return value.encode("utf-8")
    if isinstance(value, (bytes, bytearray)):
        return bytes(value)
    raise TypeError("input must be str or bytes")


def _encode_body(value: Optional[Body]) -> Tuple[Optional[bytes], Optional[str]]:
    if value is None:
        return None, None
    if isinstance(value, str):
        return value.encode("utf-8"), None
    if isinstance(value, (bytes, bytearray)):
        return bytes(value), None
    if isinstance(value, Mapping):
        return json.dumps(dict(value)).encode("utf-8"), "application/json"
    if isinstance(value, (list, tuple)):
        return json.dumps(list(value)).encode("utf-8"), "application/json"
    raise TypeError("body must be str, bytes, a mapping, a sequence or None")


def _has_header(headers: Mapping[str, str], name: str) -> bool:
    wanted = name.lower()
    return any(key.lower() == wanted for key in headers)


def attach(base_url: str, *, timeout: float = 2.0) -> "ProxySession":
    """Attach to an already-running local proxy without starting a process."""
    session = ProxySession(None, None, base_url=_root_url(base_url))
    if not session.health(timeout=timeout):
        raise TokpressError(f"no healthy tokpress proxy at {session.base_url}")
    return session


class ProxySession:
    """A running local proxy, or an attachment to one.

    Use it as a context manager; leaving the block stops a proxy that this
    session started. Attaching to an existing proxy never stops it.
    """

    def __init__(
        self,
        process: Optional[subprocess.Popen],
        log_path: Optional[Path],
        base_url: Optional[str] = None,
    ) -> None:
        self.process = process
        self.base_url = base_url.rstrip("/") if base_url else None
        self._log_path = log_path
        self._logs = ""
        self._stopped = False

    @property
    def pid(self) -> Optional[int]:
        return self.process.pid if self.process is not None else None

    @property
    def openai_base_url(self) -> str:
        self._require_base_url()
        return self.base_url + "/v1"  # type: ignore[operator]

    @property
    def anthropic_base_url(self) -> str:
        self._require_base_url()
        return self.base_url  # type: ignore[return-value]

    @property
    def logs(self) -> str:
        """The proxy's stderr log. It never contains API keys or tokens."""
        return self._read_logs()

    def _require_base_url(self) -> None:
        if not self.base_url:
            raise TokpressError("the proxy has no base URL yet; call wait_ready() first")

    def _read_logs(self) -> str:
        if self._log_path is None:
            return self._logs
        try:
            return self._log_path.read_text(encoding="utf-8", errors="replace")
        except FileNotFoundError:
            return self._logs

    def url(self, path: str) -> str:
        """Build a URL against the proxy root (``path`` should start with ``/``)."""
        self._require_base_url()
        if path.startswith(("http://", "https://")):
            return path
        return self.base_url + path  # type: ignore[operator]

    def health(self, *, timeout: float = 2.0) -> bool:
        """Return whether ``GET /health`` answers successfully."""
        if not self.base_url:
            return False
        try:
            with _OPENER.open(self.base_url + "/health", timeout=timeout) as response:
                return 200 <= response.status < 300
        except (urllib.error.URLError, OSError):
            return False

    def wait_ready(self, timeout: float = 15.0) -> None:
        """Wait until the proxy has printed its address and answers ``/health``."""
        deadline = time.monotonic() + timeout
        while self.base_url is None:
            if self.process is not None and self.process.poll() is not None:
                raise TokpressError(
                    "tokpress serve exited before listening: " + self.logs.strip()
                )
            match = _READY_RE.search(self.logs)
            if match:
                self.base_url = match.group(1).rstrip("/")
                break
            if time.monotonic() >= deadline:
                raise TokpressError("timed out waiting for tokpress serve to listen")
            time.sleep(0.05)

        while time.monotonic() < deadline:
            if self.health(timeout=min(0.5, max(0.05, deadline - time.monotonic()))):
                return
            if self.process is not None and self.process.poll() is not None:
                raise TokpressError(
                    "tokpress serve exited before becoming healthy: "
                    + self.logs.strip()
                )
            time.sleep(0.05)
        raise TokpressError(
            "tokpress proxy did not become healthy: " + self.logs.strip()
        )

    def request(
        self,
        path: str,
        body: Optional[Body] = None,
        *,
        method: Optional[str] = None,
        headers: Optional[Mapping[str, str]] = None,
        timeout: float = 30.0,
    ) -> Response:
        """Send one request to the local proxy and return the raw response.

        A JSON body is encoded and given ``Content-Type: application/json``
        when the caller did not set one. HTTP error responses are returned, not
        raised, so callers can inspect an upstream 4xx/5xx body.
        """
        data, content_type = _encode_body(body)
        request_headers = dict(headers or {})
        if content_type and not _has_header(request_headers, "Content-Type"):
            request_headers["Content-Type"] = content_type
        request = urllib.request.Request(
            self.url(path),
            data=data,
            headers=request_headers,
            method=method or ("POST" if data is not None else "GET"),
        )
        try:
            with _OPENER.open(request, timeout=timeout) as response:
                return Response(
                    response.status,
                    dict(response.headers.items()),
                    response.read(),
                )
        except urllib.error.HTTPError as exc:
            return Response(
                exc.code,
                dict(exc.headers.items()) if exc.headers is not None else {},
                exc.read(),
            )
        except urllib.error.URLError as exc:
            raise TokpressError(
                f"could not reach tokpress proxy at {self.base_url}: {exc.reason}"
            ) from exc

    def post_json(
        self,
        path: str,
        payload: Body,
        *,
        headers: Optional[Mapping[str, str]] = None,
        timeout: float = 30.0,
    ) -> Response:
        """POST a JSON payload and return the response."""
        return self.request(path, payload, headers=headers, timeout=timeout)

    def stop(self, *, timeout: float = 5.0) -> None:
        """Stop a proxy this session started. Safe to call more than once."""
        if self._stopped:
            return
        self._stopped = True
        process = self.process
        if process is not None and process.poll() is None:
            try:
                process.terminate()
            except OSError:
                pass
            try:
                process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                try:
                    process.kill()
                except OSError:
                    pass
                try:
                    process.wait(timeout=timeout)
                except subprocess.TimeoutExpired:
                    pass
        self._logs = self._read_logs()
        if self._log_path is not None:
            try:
                self._log_path.unlink()
            except OSError:
                pass

    def __enter__(self) -> "ProxySession":
        return self

    def __exit__(self, exc_type: object, exc: object, tb: object) -> None:
        self.stop()


class Tokpress:
    """Drive the tokpress binary from Python.

    ``config`` may be a path to a TOML file, ``None`` to use the normal
    configuration search, or ``False`` to pass ``--no-config`` (useful for
    tests and reproducible scripts). ``env`` is merged over the current
    environment for every child process.
    """

    def __init__(
        self,
        binary: Optional[Union[str, os.PathLike]] = None,
        *,
        env: Optional[Mapping[str, str]] = None,
        config: Optional[Union[str, os.PathLike, bool]] = None,
    ) -> None:
        self.binary = resolve_binary(binary)
        self._env = dict(os.environ)
        if env:
            self._env.update({str(key): str(value) for key, value in env.items()})
        self.config = config

    def _global_args(self) -> List[str]:
        if self.config is False:
            return ["--no-config"]
        if self.config is None:
            return []
        return ["--config", str(self.config)]

    def environment(self, listen: str = DEFAULT_LISTEN) -> Dict[str, str]:
        """Return the base-URL variables for a local proxy at ``listen``."""
        return environment(listen)

    def run(
        self,
        args: Sequence[Union[str, os.PathLike]],
        *,
        input: Optional[Union[str, bytes, bytearray]] = None,
        check: bool = True,
        timeout: Optional[float] = None,
        env: Optional[Mapping[str, str]] = None,
    ) -> subprocess.CompletedProcess:
        """Run the binary with ``args`` and captured stdout/stderr.

        Error messages include only the exit code and tokpress's own
        diagnostics. Input text and child output are never echoed by this
        method beyond what tokpress itself prints to stderr.
        """
        argv = [self.binary, *self._global_args(), *[str(arg) for arg in args]]
        child_env = dict(self._env)
        if env:
            child_env.update({str(key): str(value) for key, value in env.items()})
        data = _encode_input(input)
        command = str(args[0]) if args else ""
        try:
            completed = subprocess.run(
                argv,
                input=data,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=child_env,
                timeout=timeout,
            )
        except FileNotFoundError as exc:
            raise TokpressNotFoundError(
                f"tokpress binary not found at {self.binary}"
            ) from exc
        except subprocess.TimeoutExpired as exc:
            raise TokpressError(
                f"tokpress {command} timed out after {timeout} seconds"
            ) from exc
        if check and completed.returncode != 0:
            detail = completed.stderr.decode("utf-8", errors="replace").strip()
            message = f"tokpress {command} exited with code {completed.returncode}"
            if detail:
                message += f": {detail}"
            raise TokpressError(message)
        return completed

    def trim(
        self,
        text: Union[str, bytes, bytearray],
        *,
        kind: Optional[str] = None,
        chars_per_token: Optional[int] = None,
        strip_ansi: Optional[bool] = None,
        extra_args: Sequence[str] = (),
    ) -> str:
        """Compress one tool output with ``tokpress trim`` and return text."""
        args = self._trim_args(
            kind=kind,
            chars_per_token=chars_per_token,
            strip_ansi=strip_ansi,
            extra_args=extra_args,
        )
        return self.run(args, input=text).stdout.decode("utf-8")

    def trim_bytes(
        self,
        data: Union[str, bytes, bytearray],
        *,
        kind: Optional[str] = None,
        chars_per_token: Optional[int] = None,
        strip_ansi: Optional[bool] = None,
        extra_args: Sequence[str] = (),
    ) -> bytes:
        """Byte-preserving variant of :meth:`trim` for non-UTF-8 tool output."""
        args = self._trim_args(
            kind=kind,
            chars_per_token=chars_per_token,
            strip_ansi=strip_ansi,
            extra_args=extra_args,
        )
        return self.run(args, input=data).stdout

    @staticmethod
    def _trim_args(
        *,
        kind: Optional[str],
        chars_per_token: Optional[int],
        strip_ansi: Optional[bool],
        extra_args: Sequence[str],
    ) -> List[str]:
        args = ["trim"]
        if kind:
            args += ["--kind", kind]
        if chars_per_token is not None:
            args += ["--chars-per-token", str(chars_per_token)]
        if strip_ansi is not None:
            args.append("--strip-ansi" if strip_ansi else "--no-ansi")
        args += [str(arg) for arg in extra_args]
        return args

    def count(
        self,
        text: Union[str, bytes, bytearray],
        *,
        chars_per_token: Optional[int] = None,
        tokenizer_command: Optional[str] = None,
    ) -> int:
        """Return the estimated (or exact) token count for ``text``."""
        return int(
            self.count_details(
                text,
                chars_per_token=chars_per_token,
                tokenizer_command=tokenizer_command,
            )["tokens"]
        )

    def count_details(
        self,
        text: Union[str, bytes, bytearray],
        *,
        chars_per_token: Optional[int] = None,
        tokenizer_command: Optional[str] = None,
    ) -> Dict[str, Any]:
        """Return the full ``tokpress count --json`` object."""
        args = ["count", "--json"]
        if chars_per_token is not None:
            args += ["--chars-per-token", str(chars_per_token)]
        if tokenizer_command is not None:
            args += ["--tokenizer-command", tokenizer_command]
        completed = self.run(args, input=text)
        try:
            return json.loads(completed.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise TokpressError("tokpress count returned invalid JSON") from exc

    def version(self) -> str:
        """Return the binary's ``--version`` output."""
        return self.run(["--version"]).stdout.decode("utf-8", errors="replace").strip()

    def serve(
        self,
        *,
        listen: str = DEFAULT_LISTEN,
        upstream: Optional[str] = None,
        args: Sequence[str] = (),
        env: Optional[Mapping[str, str]] = None,
        ready_timeout: float = 15.0,
    ) -> ProxySession:
        """Start a foreground ``tokpress serve`` and wait until it is healthy.

        Use ``listen="127.0.0.1:0"`` to let the OS pick a free port; the actual
        address is available as ``session.base_url``. ``args`` are appended to
        the ``serve`` command, for example ``["--stats", "--record"]``.
        """
        if not listen:
            raise ValueError("listen address must not be empty")
        command = [self.binary, *self._global_args(), "serve", "--listen", str(listen)]
        if upstream is not None:
            command += ["--upstream", str(upstream)]
        command += [str(arg) for arg in args]

        child_env = dict(self._env)
        if env:
            child_env.update({str(key): str(value) for key, value in env.items()})

        log = tempfile.NamedTemporaryFile(
            prefix="tokpress-serve-", suffix=".log", delete=False
        )
        log_path = Path(log.name)
        try:
            process = subprocess.Popen(
                command,
                stdin=subprocess.DEVNULL,
                stdout=log,
                stderr=subprocess.STDOUT,
                env=child_env,
            )
        except FileNotFoundError as exc:
            log.close()
            try:
                log_path.unlink()
            except OSError:
                pass
            raise TokpressNotFoundError(
                f"tokpress binary not found at {self.binary}"
            ) from exc
        except OSError as exc:
            log.close()
            try:
                log_path.unlink()
            except OSError:
                pass
            raise TokpressError(f"could not start tokpress serve: {exc}") from exc
        finally:
            log.close()

        session = ProxySession(process, log_path)
        try:
            session.wait_ready(ready_timeout)
        except BaseException:
            session.stop()
            raise
        return session

    def attach(self, base_url: str, *, timeout: float = 2.0) -> ProxySession:
        """Attach to an existing proxy (see :func:`attach`)."""
        return attach(base_url, timeout=timeout)
