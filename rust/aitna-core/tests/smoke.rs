//! Smoke tests ported from the Python reference self-tests
//! (`grammar_freeze/grammar_peg.py` and `token_peg_spike.py` `__main__`).
//!
//! Positives must parse; negatives must reject. These lock the load-bearing
//! corners: parenthesized calls with a glued `(`, the `@`/range greed law, the
//! `empty(Solid)` F12 fix, the pipe twins, the animate blind-greedy domain, and
//! the logical-line rule (bracket suppression / trailing-operator / leading
//! continuation / blank-line termination).

use aitna_core::parse;

fn accepts(src: &str) -> bool {
    parse(src).is_ok()
}

#[test]
fn program_positives() {
    let pos = [
        "p = cyl(0.3, 0.2)",
        "foo = shape {\n  let b: Solid = prism(8, 0.62)\n  part g = b |> bevel(edge, radius: 0.24)\n  finish g with:mat\n}",
        "d = x @ 1..2..3", // B1: parses (the checker rejects the chain)
        "e = empty(Solid)",
        "j = a @ (u, v)",
    ];
    for src in pos {
        assert!(accepts(src), "should accept: {src:?}");
    }
}

#[test]
fn program_negatives() {
    let neg = [
        "p = cyl (0.3, 0.2)", // spaced paren — not a call
        "p = cyl 0.3 0.2",    // juxtaposition retired
        "w = 0.1 < r < 0.5",  // chained comparison
        "p = f(empty Solid)", // F12: needs empty(Solid)
    ];
    for src in neg {
        assert!(!accepts(src), "should reject: {src:?}");
    }
}

#[test]
fn at_coord_range_greed() {
    // coord owns the range; an outer op needs parens
    assert!(accepts("z = x @ 1..2"));
    assert!(accepts("z = x @ b * c"));
    assert!(accepts("z = (x @ b) * c"));
    assert!(accepts("z = x @ b @ c")); // left-assoc chain
    assert!(accepts("z = x @ 1..2..3")); // B1 permissive
                                         // a bare `1..2..3` chains permissively too (checker rejects later)
    assert!(accepts("z = 1..2..3"));
}

#[test]
fn parenthesized_calls_and_adjacency() {
    assert!(accepts("z = cyl(0.3, 0.2)")); // glued ( = call
    assert!(!accepts("z = cyl (0.3, 0.2)")); // spaced ( = not a call
    assert!(accepts("z = a.b.c")); // field chain
    assert!(accepts("z = f(g(x), y)")); // nested call
}

#[test]
fn pipe_twins_normalize() {
    assert!(accepts("z = x |> f(2)")); // ASCII
    assert!(accepts("z = x ▷ f(2)")); // U+25B7
    assert!(accepts("z = x ⧐ f(2)")); // U+29D0
}

#[test]
fn empty_lit_f12() {
    assert!(accepts("z = empty(Solid)"));
    assert!(accepts("z = empty"));
    assert!(accepts("z = f(empty, Solid)")); // two args
    assert!(accepts("z = f(empty(Solid))")); // one typed-empty arg
    assert!(!accepts("z = f(empty Solid)")); // spaced SORT juxtaposition rejected
}

#[test]
fn animate_corner() {
    let s = |body: &str| format!("m = shape {{\n  {body}\n}}");
    assert!(accepts(&s("animate x over 0..1 loop")));
    assert!(accepts(&s("animate x loop over dom")));
    assert!(accepts(&s("animate x -0.5..0.5")));
    // B1: `over 0..1 - 2..3` parses permissively as a chained range
    // `(0..(1-2))..3` — the checker rejects the Range-chain later, not the parser.
    assert!(accepts(&s("animate x over 0..1 - 2..3")));
    // r4: `rate: base - trim` → rate=base then a stray `- trim` rejects at parse
    assert!(!accepts(&s("animate x rate: base - trim")));
    assert!(accepts(&s("animate x over 0..1 rate: base")));
}

#[test]
fn logical_line_rule() {
    // newline inside ( ) is suppressed (cond 1) — one statement
    assert!(accepts("a = f(1,\n  2)\nb = a"));
    // trailing operator continues the line (cond 2)
    assert!(accepts("c = 1 +\n  2"));
    // leading |> continues the previous line (cond 3)
    assert!(accepts("d = x\n  |> g(2)"));
    // blank line breaks continuation — the dangling `+` is a loud error
    assert!(!accepts("e = 1 +\n\n  2"));
}
