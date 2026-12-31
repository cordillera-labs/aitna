//! Which params of a shape are SEEDS: numbers that only choose one of many equal variations.
//!
//! The language has no sort for a seed, so the use decides. A param is a seed when the shape
//! reads it, and each read is inside an argument `seed:`. A `let` that is a seed passes this on
//! to the names in its value, and so does an argument of a shape of the same file whose own
//! param is a seed. A number that also sets a size or a count is no seed.
//!
//! This is a fact for a control panel, which shows a seed with a button in place of a slider. It
//! is not in the wire of the IR.

use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, ExprKind, Stmt, StmtKind};
use crate::dof_reach::{each_expr, stmt_exprs};

/// How deep a shape can call another shape before the search stops.
const DEEPEST: usize = 8;

/// The seeds among the params of the shape `name` of `program`, in the order of the source.
pub fn seeds(program: &[Stmt], name: &str) -> Vec<String> {
    seeds_at(program, name, DEEPEST)
}

fn seeds_at(program: &[Stmt], name: &str, depth: usize) -> Vec<String> {
    let body = program.iter().find_map(|st| match &st.kind {
        StmtKind::Shape { name: n, body } if n == name => Some(body),
        _ => None,
    });
    let (Some(body), true) = (body, depth > 0) else { return Vec::new() };

    // Each read of a name, and the ones that are inside a seed. An address is the identity of a read.
    let mut reads: HashMap<&str, Vec<*const Expr>> = HashMap::new();
    let mut inside: HashSet<*const Expr> = HashSet::new();
    let mut inner: HashMap<String, Vec<String>> = HashMap::new();
    for st in body {
        stmt_exprs(st, &mut |top| {
            each_expr(top, &mut |e| match &e.kind {
                ExprKind::Name(n) => {
                    // A name that a param or a `let` of this body declares is all that counts.
                    if let Some(key) = declared(body, n) {
                        reads.entry(key).or_default().push(e);
                    }
                }
                ExprKind::Call { head, named, .. } => {
                    let of_shape = match &head.kind {
                        ExprKind::Name(h) => {
                            inner.entry(h.clone()).or_insert_with(|| seeds_at(program, h, depth - 1)).as_slice()
                        }
                        _ => &[],
                    };
                    for (key, value) in named {
                        if key == "seed" || of_shape.contains(key) {
                            names_in(value, &mut inside);
                        }
                    }
                }
                _ => {}
            })
        });
    }

    let is_seed = |n: &str, inside: &HashSet<*const Expr>| {
        reads.get(n).is_some_and(|r| r.iter().all(|e| inside.contains(e)))
    };
    let mut lets: Vec<(&String, &Expr)> = body.iter().filter_map(|st| match &st.kind {
        StmtKind::Let { name, value, .. } => Some((name, value)),
        _ => None,
    }).collect();
    loop {
        let before = lets.len();
        lets.retain(|(n, value)| {
            let seed = is_seed(n, &inside);
            if seed {
                names_in(value, &mut inside);
            }
            !seed
        });
        if lets.len() == before {
            break;
        }
    }
    body.iter().filter_map(|st| match &st.kind {
        StmtKind::Param { name, .. } if is_seed(name, &inside) => Some(name.clone()),
        _ => None,
    }).collect()
}

/// The declaration of `n` in `body`, for a key that lives as long as the body.
fn declared<'a>(body: &'a [Stmt], n: &str) -> Option<&'a str> {
    body.iter().find_map(|st| match &st.kind {
        StmtKind::Param { name, .. } | StmtKind::Let { name, .. } if name == n => Some(name.as_str()),
        _ => None,
    })
}

fn names_in(e: &Expr, out: &mut HashSet<*const Expr>) {
    each_expr(e, &mut |x| {
        if matches!(x.kind, ExprKind::Name(_)) {
            out.insert(x);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::seeds;

    fn of(body: &str) -> Vec<String> {
        let src = format!(
            "gravel = shape {{\n  param which: index in 0..9 = 1\n  param size: distance = 1\n  part g = box((0, 0, 0), (size, 1, 1)) |> fracture(count: 4, seed: which)\n}}\n\
             s = shape {{\n  param n: index in 0..50 = 2\n  param m: count in 2..9 = 4\n{body}\n}}\n"
        );
        seeds(&crate::parser::parse(&src).expect("the program parses"), "s")
    }

    #[test]
    fn a_param_that_only_chooses_a_variation_is_a_seed() {
        let crack = |args: &str| format!("  part a = box((0, 0, 0), (1, 1, 1)) |> fracture({args})");
        assert_eq!(of(&crack("count: m, seed: n")), ["n"]);
        assert_eq!(of(&crack("count: m, seed: 2 * n + 1")), ["n"]);
        assert_eq!(of(&format!("  let k = n + 7\n{}", crack("count: m, seed: k"))), ["n"], "through a let");
        assert_eq!(of("  part a = gravel(which: n, size: 2)"), ["n"], "through a shape of the file");
    }

    #[test]
    fn a_param_that_does_more_is_no_seed() {
        let crack = |args: &str| format!("  part a = box((0, 0, 0), (1, 1, 1)) |> fracture({args})");
        assert!(of(&crack("count: m, seed: m")).is_empty(), "it sets the count too");
        assert!(of(&format!("  let k = n + 7\n{}\n  part b = box((0, 0, 0), (k, 1, 1))",
            crack("count: 4, seed: k"))).is_empty(), "its let sets a size too");
        assert!(of("  part a = box((0, 0, 0), (1, 1, 1))").is_empty(), "nothing reads it");
        assert!(of("  part a = gravel(which: 1, size: n)").is_empty(), "the shape reads it as a size");
    }
}
