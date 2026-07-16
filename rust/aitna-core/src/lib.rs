//! `aitna-core` — a Rust reference core for the Aitna language.
//!
//! This is the start of the port described in the Rust-core plan: a faithful
//! reimplementation of the frozen grammar (`spec/GRAMMAR_SPEC.md`, executable
//! form in `grammar_freeze/grammar_peg.py`). It currently covers the front
//! stage — lexer and PEG parser — and is conformance-tested against the Python
//! reference over the corpus. The checker, typed IR, and rig math follow.
//!
//! Pipeline: [`lexer::lex`] resolves source into a significant-newline token
//! stream, then [`parser::parse`] runs the token-PEG.
#![forbid(unsafe_code)]

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod token;

pub use parser::{parse, parse_expr, ParseError};
