//! Which `hull(…)` gives a FLAT region: the reading of the program text.
//!
//! `hull` gives a `Surface{Planar}` when the text shows that all operands lie in
//! one plane `z = c`, and a `Solid` in every other case (op-sem §3.6). The checker
//! reads the answer for the sort, and the evaluator reads the same answer to refuse
//! a flat point set that has the sort `Solid`. So there is one reader.
//! [`crate::parser::parse`] calls [`mark`] on the finished tree, and it sets
//! [`Expr::in_plane`] on the first operand of such a `hull`.
//!
//! The LEVEL of an expression is the number `c`, or `None` when the text does not
//! show one. A number is a literal, or arithmetic on literals, directly or through a
//! `let`. A `param`, a DOF and a binder have no number here, so a parameter never
//! changes the sort.
//!
//! The Python twin is `aitna/level.py`. The two files keep the same rules in the same
//! order.

use crate::ast::{Block, Dof, Expr, ExprKind, Stmt, StmtKind};
use std::collections::HashMap;
use std::rc::Rc;

/// Flat shapes and closed paths that a head builds in the plane z = 0.
const FLAT: &[&str] = &[
    "disc", "quad", "square", "ngon", "polygon", "annulus", "sector", "plane", "circle", "rect",
];
/// Ops that keep a flat shape in its plane, whatever their settings are.
const KEEP: &[&str] = &["rotz", "round", "bevel", "offset", "double_sided", "fill"];
/// Transforms: they keep the two ends of a path together or apart.
const MOVES: &[&str] = &["move", "rotx", "roty", "rotz", "rotate", "scale"];
const BUNDLE: &[&str] = &["group", "weld", "fuse", "hull"];
/// Nodes that one `hull` may read.
const BUDGET: usize = 20000;
const DEPTH: usize = 64;

type Params = [(String, Option<String>)];

#[derive(Clone)]
enum Def<'a> {
    /// An expression in the frame that holds the name.
    Here(&'a Expr),
    /// An argument, in the frame of the caller.
    Arg(&'a Expr, Env<'a>),
    Fn(&'a Params, &'a Expr),
    /// The text has no value for the name (a param, a DOF, a binder).
    Opaque,
}

/// One lexical scope.
struct Frame<'a> {
    names: HashMap<&'a str, Def<'a>>,
    up: Option<Env<'a>>,
}
type Env<'a> = Rc<Frame<'a>>;

fn find<'a>(env: &Env<'a>, name: &str) -> Option<(Def<'a>, Env<'a>)> {
    let mut f = env.clone();
    loop {
        if let Some(d) = f.names.get(name) {
            return Some((d.clone(), f.clone()));
        }
        let up = f.up.clone()?;
        f = up;
    }
}

fn declared<'a>(stmts: &'a [Stmt], up: Option<Env<'a>>) -> Env<'a> {
    let mut names = HashMap::new();
    for s in stmts {
        match &s.kind {
            StmtKind::Let { name, value, .. }
            | StmtKind::Def { name, value }
            | StmtKind::Named { name, value, .. } => {
                names.insert(name.as_str(), Def::Here(value));
            }
            StmtKind::Fn { name, params, body, .. } => {
                names.insert(name.as_str(), Def::Fn(params, body));
            }
            StmtKind::Param { name, .. } | StmtKind::Shape { name, .. } => {
                names.insert(name.as_str(), Def::Opaque);
            }
            StmtKind::Import { alias: Some(a), .. } => {
                names.insert(a.as_str(), Def::Opaque);
            }
            StmtKind::Joint { name, dof, .. } => {
                names.insert(name.as_str(), Def::Opaque);
                if let Some(Dof::Param { name, .. } | Dof::Coupled { name, .. }) = dof {
                    names.insert(name.as_str(), Def::Opaque);
                }
            }
            _ => {}
        }
    }
    Rc::new(Frame { names, up })
}

fn binders<'a>(params: &'a Params, up: &Env<'a>) -> Env<'a> {
    let names = params.iter().map(|(n, _)| (n.as_str(), Def::Opaque)).collect();
    Rc::new(Frame { names, up: Some(up.clone()) })
}

fn named<'a>(args: &'a [(String, Expr)], key: &str) -> Option<&'a Expr> {
    args.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

struct Reader {
    left: usize,
}

impl Reader {
    fn spend(&mut self, depth: usize) -> bool {
        self.left = self.left.saturating_sub(1);
        depth < DEPTH && self.left > 0
    }

    /// The expression behind a name, and its frame.
    fn follow<'a>(&self, mut e: &'a Expr, env: &Env<'a>) -> (&'a Expr, Env<'a>) {
        let mut at = env.clone();
        for _ in 0..DEPTH {
            let ExprKind::Name(id) = &e.kind else { break };
            match find(&at, id) {
                Some((Def::Here(x), f)) => (e, at) = (x, f),
                Some((Def::Arg(x, f), _)) => (e, at) = (x, f),
                _ => break,
            }
        }
        (e, at)
    }

    fn number(&mut self, e: &Expr, env: &Env, depth: usize) -> Option<f64> {
        if !self.spend(depth) {
            return None;
        }
        let (e, env) = self.follow(e, env);
        match &e.kind {
            ExprKind::Num(s) => s.parse().ok(),
            ExprKind::Unary(op, x) if op == "neg" || op == "-" => {
                self.number(x, &env, depth + 1).map(|x| -x)
            }
            ExprKind::Bin(op, a, b) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
                let a = self.number(a, &env, depth + 1);
                let b = self.number(b, &env, depth + 1);
                let (a, b) = (a?, b?);
                match op.as_str() {
                    "+" => Some(a + b),
                    "-" => Some(a - b),
                    "*" => Some(a * b),
                    _ => (b != 0.0).then(|| a / b),
                }
            }
            _ => None,
        }
    }

    /// The z of a 3-vector that the text writes out.
    fn z_of(&mut self, e: &Expr, env: &Env, depth: usize) -> Option<f64> {
        let (e, env) = self.follow(e, env);
        match &e.kind {
            ExprKind::Vec(v) if v.len() == 3 => self.number(&v[2], &env, depth + 1),
            _ => None,
        }
    }

    fn same<'e>(
        &mut self,
        exprs: impl IntoIterator<Item = &'e Expr>,
        env: &Env,
        depth: usize,
    ) -> Option<f64> {
        let mut out = None;
        for e in exprs {
            let z = self.level(e, env, depth + 1)?;
            if out.is_some_and(|o: f64| o != z) {
                return None;
            }
            out = Some(z);
        }
        out
    }

    fn level(&mut self, e: &Expr, env: &Env, depth: usize) -> Option<f64> {
        if !self.spend(depth) {
            return None;
        }
        let (e, env) = self.follow(e, env);
        match &e.kind {
            ExprKind::Vec(v) if v.len() == 2 => Some(0.0),
            ExprKind::Vec(_) => self.z_of(e, &env, depth),
            ExprKind::List(items) => self.same(items, &env, depth),
            ExprKind::Pipe(l, r) => match &r.kind {
                ExprKind::Name(h) => self.call(h, &[l], &[], &env, depth),
                ExprKind::Call { head, pos, named } => {
                    let ExprKind::Name(h) = &head.kind else { return None };
                    let args: Vec<&Expr> = std::iter::once(&**l).chain(pos).collect();
                    self.call(h, &args, named, &env, depth)
                }
                _ => None,
            },
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(h) = &head.kind else { return None };
                self.call(h, &pos.iter().collect::<Vec<_>>(), named, &env, depth)
            }
            ExprKind::Clause { word, head, arg } if word == "of" => match &head.kind {
                ExprKind::Call { head, pos, named } => {
                    let ExprKind::Name(h) = &head.kind else { return None };
                    self.stamp(h, pos, named, arg, &env, depth)
                }
                ExprKind::Name(h) => self.stamp(h, &[], &[], arg, &env, depth),
                _ => None,
            },
            ExprKind::Bin(op, a, b)
                if matches!(
                    op.as_str(),
                    "∪" | "∩" | "∖" | "union" | "intersect" | "difference"
                ) =>
            {
                self.same([&**a, &**b], &env, depth)
            }
            ExprKind::Unary(op, x) if op == "∂" || op == "boundary" => {
                self.level(x, &env, depth + 1)
            }
            ExprKind::Closure { params, body } => {
                let inner = declared(&body.locals, Some(binders(params, &env)));
                self.level(&body.result, &inner, depth + 1)
            }
            _ => None,
        }
    }

    fn call(
        &mut self,
        h: &str,
        pos: &[&Expr],
        args: &[(String, Expr)],
        env: &Env,
        depth: usize,
    ) -> Option<f64> {
        if let Some((Def::Fn(params, body), at)) = find(env, h) {
            let mut names = HashMap::new();
            for (i, (n, _)) in params.iter().enumerate() {
                let d = match named(args, n).or(pos.get(i).copied()) {
                    Some(a) => Def::Arg(a, env.clone()),
                    None => Def::Opaque,
                };
                names.insert(n.as_str(), d);
            }
            return self.level(body, &Rc::new(Frame { names, up: Some(at) }), depth + 1);
        }
        let first = pos.first().copied();
        match h {
            _ if FLAT.contains(&h) => {
                (h != "plane" || args.iter().all(|(k, _)| k == "size")).then_some(0.0)
            },
            _ if KEEP.contains(&h) => self.level(first?, env, depth + 1),
            _ if BUNDLE.contains(&h) => self.same(pos.iter().copied(), env, depth),
            "move" if pos.len() == 2 && args.is_empty() => {
                let a = self.level(pos[0], env, depth + 1);
                let b = self.z_of(pos[1], env, depth);
                Some(a? + b?)
            }
            "scale" if pos.len() == 2 && args.is_empty() => {
                let a = self.level(pos[0], env, depth + 1)?;
                if a == 0.0 {
                    return Some(a);
                }
                let (k, kf) = self.follow(pos[1], env);
                let k = match &k.kind {
                    ExprKind::Vec(_) => self.z_of(k, &kf, depth),
                    _ => self.number(k, &kf, depth + 1),
                };
                Some(a * k?)
            }
            "point" if pos.len() == 3 => self.number(pos[2], env, depth + 1),
            "point" if pos.len() == 1 => self.level(pos[0], env, depth + 1),
            "segment" => self.same(pos.iter().copied(), env, depth),
            "polyline" | "catmull" if pos.len() == 1 => self.level(pos[0], env, depth + 1),
            "arc" => self.level(first.or(named(args, "center"))?, env, depth + 1),
            "elbow" => {
                let k = [named(args, "from")?, named(args, "via")?, named(args, "to")?];
                self.same(k, env, depth)
            }
            _ => None,
        }
    }

    /// A stamper whose copies stay in the plane of the body.
    fn stamp(
        &mut self,
        h: &str,
        pos: &[Expr],
        args: &[(String, Expr)],
        body: &Expr,
        env: &Env,
        depth: usize,
    ) -> Option<f64> {
        let shift = match named(args, "at") {
            Some(at) if matches!(h, "radial" | "linear" | "grid") => self.z_of(at, env, depth)?,
            _ => 0.0,
        };
        match h {
            "linear" => {
                if let Some(off) = named(args, "offset").or(pos.get(1)) {
                    if self.z_of(off, env, depth) != Some(0.0) {
                        return None;
                    }
                }
            }
            "mirror" => {
                let ax = named(args, "axis").or(pos.first());
                let xy = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n == "x" || n == "y");
                if named(args, "normal").is_some() || ax.is_some_and(|e| !xy(e)) {
                    return None;
                }
            }
            "radial" | "grid" | "map" => {}
            _ => return None,
        }
        Some(self.level(body, env, depth + 1)? + shift)
    }

    /// Does the text show that the ends of a path are apart?
    fn is_open(&mut self, e: &Expr, env: &Env, depth: usize) -> bool {
        if !self.spend(depth) {
            return false;
        }
        let (e, env) = self.follow(e, env);
        let (h, pos) = match &e.kind {
            ExprKind::Pipe(l, r) => {
                let head = if let ExprKind::Call { head, .. } = &r.kind { head } else { r };
                return matches!(&head.kind, ExprKind::Name(h) if MOVES.contains(&h.as_str()))
                    && self.is_open(l, &env, depth + 1);
            }
            ExprKind::Call { head, pos, .. } => match &head.kind {
                ExprKind::Name(h) if find(&env, h).is_none() => (h.as_str(), pos),
                _ => return false,
            },
            _ => return false,
        };
        match (h, &pos[..]) {
            ("segment" | "elbow", _) => true,
            ("arc", [_, _, a, b]) => {
                let (a, b) = (self.number(a, &env, depth + 1), self.number(b, &env, depth + 1));
                matches!((a, b), (Some(a), Some(b))
                    if ((b - a).abs() - std::f64::consts::TAU).abs() > 1e-6)
            }
            ("polyline" | "catmull", [Expr { kind: ExprKind::List(xs), .. }]) if xs.len() > 1 => {
                let (p, pf) = self.follow(&xs[0], &env);
                let (q, qf) = self.follow(&xs[xs.len() - 1], &env);
                let (ExprKind::Vec(p), ExprKind::Vec(q)) = (&p.kind, &q.kind) else {
                    return false;
                };
                p.iter().zip(q).any(|(x, y)| {
                    let (a, b) = (self.number(x, &pf, depth + 1), self.number(y, &qf, depth + 1));
                    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() > 1e-9)
                })
            }
            _ => false,
        }
    }
}

/// The mark is on the first operand, and it holds for all of them.
/// The argument `flat:` states the answer, and it replaces the reading.
fn set(operands: &[&Expr], args: &[(String, Expr)], env: &Env) {
    let word = named(args, "flat").and_then(|v| match &v.kind {
        ExprKind::Name(id) if id == "true" || id == "false" => Some(id == "true"),
        _ => None,
    });
    let mut r = Reader { left: BUDGET };
    operands[0].in_plane.set(
        word.unwrap_or_else(|| r.same(operands.iter().copied(), env, 0).is_some()),
    );
}

/// Find every `hull` and `fill` below `e`, with the scopes that are open there.
fn visit<'a>(e: &'a Expr, env: &Env<'a>) {
    let is_fill = |h: &Expr| matches!(&h.kind, ExprKind::Name(n) if n == "fill");
    let path = match &e.kind {
        ExprKind::Pipe(l, r) => match &r.kind {
            ExprKind::Call { head, .. } => is_fill(head).then_some(&**l),
            _ => is_fill(r).then_some(&**l),
        },
        ExprKind::Call { head, pos, .. } if is_fill(head) => pos.first(),
        _ => None,
    };
    if let Some(p) = path {
        p.open_path.set(Reader { left: BUDGET }.is_open(p, env, 0));
    }
    let is_hull = |h: &Expr| matches!(&h.kind, ExprKind::Name(n) if n == "hull");
    match &e.kind {
        ExprKind::Closure { params, body } => return visit_block(body, &binders(params, env)),
        ExprKind::Pipe(l, r) => match &r.kind {
            ExprKind::Call { head, pos, named } if is_hull(head) => {
                set(&std::iter::once(&**l).chain(pos).collect::<Vec<_>>(), named, env)
            }
            _ if is_hull(r) => set(&[l], &[], env),
            _ => {}
        },
        ExprKind::Call { head, pos, named } if !pos.is_empty() && is_hull(head) => {
            set(&pos.iter().collect::<Vec<_>>(), named, env)
        }
        _ => {}
    }
    for c in children(e) {
        visit(c, env);
    }
}

fn visit_block<'a>(b: &'a Block, env: &Env<'a>) {
    let inner = declared(&b.locals, Some(env.clone()));
    visit_stmts(&b.locals, &inner);
    visit(&b.result, &inner);
}

fn children(e: &Expr) -> Vec<&Expr> {
    match &e.kind {
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_)
        | ExprKind::Closure { .. } => Vec::new(),
        ExprKind::Unary(_, a) | ExprKind::Field(a, _) => vec![a],
        ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b)
        | ExprKind::Clause { head: a, arg: b, .. } => vec![a, b],
        ExprKind::Call { head, pos, named } => {
            std::iter::once(&**head).chain(pos).chain(named.iter().map(|(_, v)| v)).collect()
        }
        ExprKind::Vec(v) | ExprKind::List(v) => v.iter().collect(),
    }
}

fn visit_stmts<'a>(stmts: &'a [Stmt], env: &Env<'a>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Shape { body, .. } => {
                visit_stmts(body, &declared(body, Some(env.clone())));
            }
            StmtKind::Fn { params, body, defaults, .. } => {
                let env = binders(params, env);
                defaults.iter().for_each(|(_, e)| visit(e, &env));
                visit(body, &env);
            }
            StmtKind::Let { value, .. }
            | StmtKind::Named { value, .. }
            | StmtKind::Def { value, .. }
            | StmtKind::Emit(value) => visit(value, env),
            StmtKind::Break { subject, fracture } => {
                visit(subject, env);
                visit(fracture, env);
            }
            StmtKind::Finish { subject, material, inside, .. } => {
                visit(subject, env);
                material.iter().chain(inside).for_each(|e| visit(e, env));
            }
            StmtKind::Relief { subject, .. } => visit(subject, env),
            StmtKind::Attach { subject, to, by, .. } => {
                visit(subject, env);
                to.iter().chain(by).for_each(|e| visit(e, env));
            }
            StmtKind::Joint { of, to, by, .. } => {
                visit(of, env);
                to.iter().chain(by).for_each(|e| visit(e, env));
            }
            StmtKind::Param { .. }
            | StmtKind::Where(_)
            | StmtKind::Animate { .. }
            | StmtKind::Sequence { .. } | StmtKind::Rangeset { .. } | StmtKind::Loadout { .. }
            | StmtKind::Import { .. } => {}
        }
    }
}

/// Set [`Expr::in_plane`] on the first operand of each `hull` of a program.
pub fn mark(stmts: &[Stmt]) {
    visit_stmts(stmts, &declared(stmts, None));
}
