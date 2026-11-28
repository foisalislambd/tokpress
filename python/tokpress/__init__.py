"""Python SDK for the tokpress local proxy and CLI filters.

The package is a thin, dependency-free wrapper around the installed
``tokpress`` binary. It never bundles a second compressor or a tokenizer
vocabulary, so the Rust implementation stays the single source of truth.

Quick start::

    from tokpress import Tokpress

    with Tokpress().serve(upstream="https://api.openai.com") as proxy:
        print(proxy.openai_base_url)

See :mod:`tokpress.client` for the full API.
"""

from .client import (
    DEFAULT_LISTEN,
    ProxySession,
    Response,
    Tokpress,
    TokpressError,
    TokpressNotFoundError,
    anthropic_base_url,
    attach,
    environment,
    openai_base_url,
    resolve_binary,
)

__version__ = "0.0.1"

__all__ = [
    "DEFAULT_LISTEN",
    "ProxySession",
    "Response",
    "Tokpress",
    "TokpressError",
    "TokpressNotFoundError",
    "__version__",
    "anthropic_base_url",
    "attach",
    "environment",
    "openai_base_url",
    "resolve_binary",
]
