//! tokpress: all-in-one, lightweight token compression for LLM traffic.
//!
//! This crate implements the CLI filter (M1), OpenAI-compatible proxy (M2), and
//! Anthropic-compatible proxy (M3):
//!
//! * [`compress`] holds the tool-output compressors (cargo and other test
//!   runner logs, diffs, JSON, stack traces, generic logs, ANSI noise).
//! * [`tokens`] holds the documented token estimator.
//! * [`config`] loads optional TOML defaults (file < env < CLI).
//! * [`stats`] stores and aggregates cumulative savings for `tokpress stats`.
//! * [`proxy`] implements the local OpenAI/Anthropic-compatible HTTP proxy.
//! * [`wrap`] implements session-scoped `tokpress wrap` / `tokpress unwrap`.
//! * [`cli`] implements `tokpress trim`, `tokpress count`, `tokpress serve` and
//!   `tokpress stats`.
//!
//! The remaining proxy layers build on the same compression API. See AGENTS.md
//! and ROADMAP.md for the design and current state.

pub mod cli;
pub mod compress;
pub mod config;
pub mod proxy;
pub mod setup;
pub mod stats;
pub mod tokens;
pub mod wrap;

/// Crate version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
