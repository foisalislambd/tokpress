//! tokpress: all-in-one, lightweight token compression for LLM traffic.
//!
//! This crate implements the CLI filter (M1), OpenAI-compatible proxy (M2), and
//! Anthropic-compatible proxy (M3):
//!
//! * [`compress`] holds the tool-output compressors (cargo/test logs, diffs,
//!   JSON, stack traces, generic logs, ANSI noise).
//! * [`tokens`] holds the documented token estimator.
//! * [`proxy`] implements the local OpenAI/Anthropic-compatible HTTP proxy.
//! * [`cli`] implements `tokpress trim`, `tokpress count` and `tokpress serve`.
//!
//! The remaining proxy layers build on the same compression API. See AGENTS.md
//! and ROADMAP.md for the design and current state.

pub mod cli;
pub mod compress;
pub mod proxy;
pub mod tokens;

/// Crate version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
