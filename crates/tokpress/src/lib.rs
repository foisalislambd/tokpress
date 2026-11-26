//! tokpress: all-in-one, lightweight token compression for LLM traffic.
//!
//! This crate currently implements the CLI filter (milestone M1):
//!
//! * [`compress`] holds the tool-output compressors (cargo/test logs, diffs,
//!   JSON, stack traces, generic logs, ANSI noise).
//! * [`tokens`] holds the documented token estimator.
//! * [`cli`] implements `tokpress trim` and `tokpress count`.
//!
//! The HTTP proxy layers will build on the same compression API. See AGENTS.md
//! and ROADMAP.md for the design and current state.

pub mod cli;
pub mod compress;
pub mod tokens;

/// Crate version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
