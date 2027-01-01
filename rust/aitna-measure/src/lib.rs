//! Measurement: pure functions from numbers to numbers.
//!
//! The crate reads plain arrays of `f64`. It knows no Aitna source, no part, no IR and no file.
//! The compiler, the command line and the editor call it, so each answer has one implementation.
//! Each function has a test with an answer that was calculated without this crate.

pub mod bounds;
pub mod curve;
pub mod norm;
pub mod triangles;
