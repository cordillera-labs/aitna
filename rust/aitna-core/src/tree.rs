//! Readers of the syntax tree of a shape: its names, what one stands for, and the parts of an expression.
//!
//! They evaluate nothing and report nothing. The checker, the picks and the rules of the relations use them.

use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};

/// The immediate child EXPRESSIONS of an expression node — the Rust twin of
/// `refgraph.child_nodes` restricted to the `Expr` sub-forest. Exhaustive over
/// every variant (trap 3); a `Call`'s `head` is deliberately NOT a child
/// (trap 1); a `Closure`'s children are the sub-expressions of its block —
/// each local `let`/`fn`'s driving expression plus the result (mirroring
/// `child_nodes(Block)` → stmts + result → `child_nodes(LetStmt/FnStmt)`).
pub(crate) fn expr_children<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    match &e.kind {
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_) => {}
        ExprKind::Unary(_, x) => out.push(x),
        ExprKind::Bin(_, l, r) | ExprKind::Range(l, r) => {
            out.push(l);
            out.push(r);
        }
        ExprKind::At(a, b) => {
            out.push(a);
            out.push(b);
        }
        ExprKind::Pipe(l, r) => {
            out.push(l);
            out.push(r);
        }
        ExprKind::Field(s, _) => out.push(s),
        ExprKind::Subscript(s, i) => {
            out.push(s);
            out.push(i);
        }
        // trap 1: iterate `pos` + `named` values, NOT the head.
        ExprKind::Call { pos, named, .. } => {
            for p in pos {
                out.push(p);
            }
            for (_, v) in named {
                out.push(v);
            }
        }
        // A clause's `word` is a string, not a reference; visit head + arg.
        ExprKind::Clause { head, arg, .. } => {
            out.push(head);
            out.push(arg);
        }
        ExprKind::Vec(items) | ExprKind::List(items) => {
            for it in items {
                out.push(it);
            }
        }
        ExprKind::Closure { body, .. } => {
            for local in &body.locals {
                match &local.kind {
                    StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => out.push(value),
                    StmtKind::Fn { body: b, defaults, .. } => {
                        out.extend(defaults.iter().map(|(_, e)| e));
                        out.push(b);
                    }
                    _ => {}
                }
            }
            out.push(&body.result);
        }
    }
}

/// `instancing.RIG_PRESERVING_PIPES` (instancing.py 23): pipe heads that pose a
/// value through a matrix and PRESERVE a `Group{rig}` — the rigid isometries
/// (`vocab.RIGID_HEADS`) plus `scale`. Peeling stops at anything else (a fold /
/// build collapses the group, dropping the rig), matching the evaluator.
pub(crate) const RIG_PRESERVING_PIPES: &[&str] =
    &["move", "rotx", "roty", "rotz", "rotate", "align", "scale"];

/// `instancing._pipe_head` (instancing.py 26): the head name of a pipe's RHS (a
/// call head or a bare name), or `None`.
pub(crate) fn pipe_head(rhs: &Expr) -> Option<&str> {
    match &rhs.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(h) => Some(h.as_str()),
            _ => None,
        },
        ExprKind::Name(id) => Some(id.as_str()),
        _ => None,
    }
}

/// `instancing.peel_transforms` (instancing.py 31): strip rig-preserving pipes
/// and params-less result-blocks to the inner expression, the way the evaluator
/// does — so `leg(a) |> move(…)` and `{ …; result leg(a) }` both reduce to the
/// `leg(a)` call, but `leg |> weld` stops at the weld. A Rust params-less
/// `Expr::Closure` is the Python `A.Block`; a with-params closure is not peeled.
pub(crate) fn peel_transforms(e: &Expr) -> &Expr {
    let mut node = e;
    loop {
        match &node.kind {
            ExprKind::Pipe(l, r)
                if pipe_head(r).is_some_and(|h| RIG_PRESERVING_PIPES.contains(&h)) =>
            {
                node = l;
            }
            ExprKind::Closure { params, body } if params.is_empty() => {
                node = body.result.as_ref();
            }
            _ => return node,
        }
    }
}

/// `refgraph.refd_names` — every name referenced anywhere in `e` (one level, not
/// a closure). Accumulates into `out`.
pub(crate) fn refd_names(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Name(id) = &e.kind {
        out.insert(id.clone());
        return;
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        refd_names(c, out);
    }
}

/// `refgraph.free_names`: [`refd_names`] without a name that a closure, a `fn` or a block inside
/// `e` binds itself. A block binds its locals in order, so the value of a `let` still reads the
/// name outside.
pub(crate) fn free_names(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Name(id) => {
            out.insert(id.clone());
        }
        ExprKind::Closure { params, body } => {
            let mut bound: HashSet<&str> = params.iter().map(|(p, _)| p.as_str()).collect();
            let mut add = |e: &Expr, bound: &HashSet<&str>, own: &[(String, Option<String>)]| {
                let mut names = HashSet::new();
                free_names(e, &mut names);
                out.extend(names.into_iter().filter(|n| !bound.contains(n.as_str()) && own.iter().all(|(p, _)| p != n)));
            };
            for local in &body.locals {
                match &local.kind {
                    StmtKind::Let { name, value, .. } => {
                        add(value, &bound, &[]);
                        bound.insert(name);
                    }
                    StmtKind::Fn { name, params, body, defaults, .. } => {
                        defaults.iter().for_each(|(_, e)| add(e, &bound, &[]));
                        add(body, &bound, params);
                        bound.insert(name);
                    }
                    _ => {}
                }
            }
            add(&body.result, &bound, &[]);
        }
        _ => {
            let mut kids = Vec::new();
            expr_children(e, &mut kids);
            kids.into_iter().for_each(|c| free_names(c, out));
        }
    }
}

/// `refgraph.defmap` — `name → defining expression` for the shape-body bindings
/// whose coordinates thread a dependency: `let` / `part` / `anchor` / `surface`
/// (matching the reference's `LetStmt`/`PartStmt`/`AnchorStmt`/`SurfaceStmt`).
pub(crate) fn defmap(body: &[Stmt]) -> HashMap<&str, &Expr> {
    let mut m = HashMap::new();
    for s in body {
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                m.insert(name.as_str(), value);
            }
            StmtKind::Named { name, value, .. } => {
                m.insert(name.as_str(), value);
            }
            _ => {}
        }
    }
    m
}

/// `refgraph.letmap` — `name → expression` for the `let`s alone. A walk that must
/// stop at a part, an anchor or a surface follows this map and not [`defmap`].
pub(crate) fn letmap(body: &[Stmt]) -> HashMap<&str, &Expr> {
    body.iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. } => Some((name.as_str(), value)),
            _ => None,
        })
        .collect()
}

/// `p.inner.lid` as `["p", "inner", "lid"]`, or `None` for another expression
/// (`refgraph.field_path`).
pub(crate) fn field_path(e: &Expr) -> Option<Vec<&str>> {
    match &e.kind {
        ExprKind::Field(base, name) => {
            let mut path = match &base.kind {
                ExprKind::Name(root) => vec![root.as_str()],
                _ => field_path(base)?,
            };
            path.push(name);
            Some(path)
        }
        _ => None,
    }
}

/// `refgraph.finish_lets`: name → expression of each `let` and `surface` of a shape, the names
/// that can stand for the target of a `finish`.
pub(crate) fn finish_lets(body: &[Stmt]) -> HashMap<&str, &Expr> {
    let mut lets = letmap(body);
    lets.extend(body.iter().filter_map(|s| match &s.kind {
        StmtKind::Named { tag: NamedTag::Surface, name, value } => Some((name.as_str(), value)),
        _ => None,
    }));
    lets
}

/// `refgraph.finish_entries`: `(target, material)`, one pair for each entry of a `finish`.
///
/// `finish [a, b, c] with: m` finishes each entry with `m`, and `with: [p, q]` gives entry `i`
/// the material `i mod 2`. So one material of the list belongs to one entry, also when the
/// entry is an array. A target that is no list is one pair, and its `with:` list stays whole:
/// it cycles over the copies of an array. `lets` maps a name to its expression: the target can
/// be the name of a list. The flag is true for a list.
pub(crate) fn finish_entries<'a>(
    target: &'a Expr,
    material: Option<&'a Expr>,
    lets: &HashMap<&'a str, &'a Expr>,
) -> (bool, Vec<(&'a Expr, Option<&'a Expr>)>) {
    let mut items = target;
    for _ in 0..64 {
        let ExprKind::Name(n) = &items.kind else { break };
        let Some(next) = lets.get(n.as_str()) else { break };
        items = next;
    }
    let ExprKind::List(items) = &items.kind else { return (false, vec![(target, material)]) };
    let mats: &[Expr] = match material.map(|m| &m.kind) {
        Some(ExprKind::List(mats)) => mats,
        _ => &[],
    };
    let of = |i: usize| if mats.is_empty() { material } else { mats.get(i % mats.len()) };
    (true, items.iter().enumerate().map(|(i, t)| (t, of(i))).collect())
}

/// `refgraph.follow` — the expression that `e` stands for, through each name that
/// `dm` maps. The static twin of [`crate::eval::Env::follow`], for a pass that has
/// no environment.
pub(crate) fn follow<'a>(e: &'a Expr, dm: &HashMap<&'a str, &'a Expr>) -> &'a Expr {
    let mut e = e;
    for _ in 0..64 {
        let ExprKind::Name(id) = &e.kind else { break };
        let Some(next) = dm.get(id.as_str()) else { break };
        e = next;
    }
    e
}
