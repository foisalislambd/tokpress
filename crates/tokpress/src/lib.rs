//! tokpress: all-in-one, lightweight token compression for LLM traffic.
//!
//! tokpress is a small Rust library, CLI and local HTTP proxy that reduces the
//! number of tokens sent to OpenAI- and Anthropic-compatible APIs without
//! dropping errors, failing tests, panic messages or source locations. It is
//! written from scratch and has a deliberately small dependency tree.
//!
//! # Library quick start
//!
//! ```
//! use tokpress::compress::{compress, Kind, Options};
//! use tokpress::tokens;
//!
//! let raw = "running 2 tests\n\
//!            test tests::it_adds ... ok\n\
//!            test tests::it_subtracts ... ok\n\
//!            test result: ok. 2 passed; 0 failed; 0 ignored\n";
//!
//! let outcome = compress(raw, &Options::default());
//! assert_eq!(outcome.kind, Kind::Cargo);
//! assert!(outcome.trimmed, "passing cargo test lines should be trimmed");
//! assert!(tokens::estimate(&outcome.text) < tokens::estimate(raw));
//! ```
//!
//! Compression is conservative: [`compress`] returns the original text when
//! the result would not be smaller in both estimated tokens and bytes. Errors,
//! warnings, failing test names, `file:line` locations and stack frames are
//! protected. Every lossy step can be disabled through [`compress::Options`].
//!
//! # Modules
//!
//! * [`compress`] holds the tool-output compressors (cargo and other test
//!   runner logs, diffs, JSON, stack traces, generic logs, ANSI noise).
//! * [`tokens`] holds the documented token estimator.
//! * [`tokenizer`] bridges to an optional local exact-tokenizer command.
//! * [`config`] loads optional TOML defaults (file < env < CLI).
//! * [`stats`] stores and aggregates cumulative savings for `tokpress stats`.
//! * [`proxy`] implements the local OpenAI/Anthropic-compatible HTTP proxy and
//!   the opt-in conversation pruning/dedup layers.
//! * [`setup`] implements `tokpress setup`, `install`, `doctor` and `uninstall`.
//! * [`wrap`] implements session-scoped `tokpress wrap` / `tokpress unwrap`.
//! * [`cli`] implements the full `tokpress` command-line interface.
//!
//! The binary is installed with `cargo install tokpress`, `npm install -g
//! tokpress`, Homebrew, or the release install scripts. A dependency-free
//! Python SDK that drives the same binary and proxy lives under `python/`.
//! See the [README](https://github.com/foisalislambd/tokpress#readme) for every
//! method, configuration and the measured savings. See AGENTS.md and ROADMAP.md
//! for the design and current state.

pub mod cli;
pub mod compress;
pub mod config;
pub mod proxy;
pub mod setup;
pub mod stats;
pub mod tokenizer;
pub mod tokens;
pub mod transparent;
pub mod wrap;

/// Crate version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
