//! `aitna-core` — a Rust reference core for the Aitna language.
//!
//! This is the port described in the Rust-core plan: a faithful
//! reimplementation of the frozen grammar (`spec/GRAMMAR_SPEC.md`, executable
//! form in `grammar_freeze/grammar_peg.py`). It covers the front stage — lexer
//! and PEG parser — conformance-tested against the Python reference over the
//! corpus, plus the first slice of the checker (the four AST-shape CHECKER-layer
//! rules of `grammar_freeze/classify.py`). The typed-IR checker rows (name
//! resolution, sorts, coplanarity, dof-units) follow.
//!
//! Pipeline: [`lexer::lex`] resolves source into a significant-newline token
//! stream, [`parser::parse`] runs the token-PEG, then [`checker::check`] reports
//! the checker-layer diagnostics the grammar parses permissively.
#![forbid(unsafe_code)]

pub mod ast;
pub mod checker;
#[cfg(feature = "serde")]
pub mod compile;
#[cfg(feature = "serde")]
pub mod eval;
#[cfg(feature = "serde")]
pub mod geo;
#[cfg(feature = "serde")]
pub mod ir;
pub mod lexer;
pub mod mat4;
pub mod parser;
pub mod pathmath;
pub mod rigmath;
pub mod token;
pub mod types;

pub use checker::{check, Code, Diagnostic};
pub use mat4::Mat4;
pub use parser::{parse, parse_expr, ParseError};
