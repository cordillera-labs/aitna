//! Does a `param` reach a shape ONLY through the DOF expressions of its joints?
//!
//! [`crate::compile::joint_rests`] reads the joint rests of a shape at many values
//! of one param. When the answer here is yes, everything the compile builds before
//! the joint layer is the same at each value, and one compile serves them all.
//!
//! The answer is a static read of the program, and it is CONSERVATIVE: each name
//! it does not understand is a refusal, and a refusal costs time only. The two
//! `match`es of [`mentions`] name every node kind, so a new kind does not compile
//! until somebody decides what it reads.

use std::collections::HashSet;

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::fn_memo::PURE_BUILTINS;

/// Why one compile cannot serve every value of a param.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// The shape does not declare the name as a `param`, or a second declaration
    /// has the name of the param or of a `let` that reads it.
    Declaration,
    /// A `part` / `anchor` / `surface` value reads it. That includes an argument
    /// of an instance.
    Geometry,
    /// An `emboss` / `engrave` reads it.
    Relief,
    /// An `attach` reads it.
    Attach,
    /// The `of` / `on` / `to` / `by` of a joint reads it.
    JointMount,
    /// The domain or the `rest:` of a free DOF reads it.
    FreeDof,
    /// The default or the domain of a `param` reads it.
    ParamMeta,
    /// A `where` reads it.
    Where,
    /// A `finish` reads it.
    Finish,
    /// The body of a `fn` of this shape reads it.
    Fn,
    /// A field of an `animate` statement reads it.
    Animate,
    /// An `emit`, or a statement that a shape body does not hold, reads it.
    Other,
    /// A statement of the FILE, outside its shapes, reads or declares the name.
    FileScope,
    /// A DOF expression, or a `let` between it and the param, is more than
    /// arithmetic: a `fn` call, a comparison, a block, a field.
    Arithmetic,
}

/// The names whose memo entry goes stale when `param` changes: the `let`s that
/// read it, directly or through another `let`. `Err` when `param` reaches
/// anything but the DOF expression of a direct coupled joint, or may do so.
pub fn dof_only(body: &[Stmt], program: &[Stmt], param: &str) -> Result<HashSet<String>, Blocker> {
    let mut lets: HashSet<String> = HashSet::new();
    let mut tainted: HashSet<String> = HashSet::from([param.to_string()]);
    loop {
        let before = tainted.len();
        for st in body {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                if expr_mentions(value, &tainted) && tainted.insert(name.clone()) {
                    lets.insert(name.clone());
                }
            }
        }
        if tainted.len() == before {
            break;
        }
    }
    // One declaration per name. The evaluator resolves a name by table order, so
    // a second declaration could be the one it reads.
    for n in &tainted {
        if body.iter().filter(|st| declares(st, n)).count() != 1 {
            return Err(Blocker::Declaration);
        }
    }
    if !body.iter().any(|st| matches!(&st.kind, StmtKind::Param { name, .. } if name == param)) {
        return Err(Blocker::Declaration);
    }
    for st in program.iter().filter(|st| !matches!(st.kind, StmtKind::Shape { .. })) {
        if mentions(st, &tainted) || tainted.iter().any(|n| declares(st, n)) {
            return Err(Blocker::FileScope);
        }
    }
    let arith = |e: &Expr| {
        if !expr_mentions(e, &tainted) || arithmetic(e, body, program) {
            Ok(())
        } else {
            Err(Blocker::Arithmetic)
        }
    };
    for st in body {
        let blocker = match &st.kind {
            StmtKind::Let { value, .. } => {
                arith(value)?;
                continue;
            }
            StmtKind::Joint { of, on, to, by, dof, .. } => {
                if [Some(of), on.as_ref(), to.as_ref(), by.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|e| expr_mentions(e, &tainted))
                {
                    return Err(Blocker::JointMount);
                }
                match dof {
                    Some(Dof::Coupled { expr, .. }) => arith(expr)?,
                    Some(d @ Dof::Param { .. }) if dof_mentions(d, &tainted) => return Err(Blocker::FreeDof),
                    Some(Dof::Param { .. }) | None => {}
                }
                continue;
            }
            StmtKind::Named { .. } => Blocker::Geometry,
            StmtKind::Relief { .. } => Blocker::Relief,
            StmtKind::Attach { .. } => Blocker::Attach,
            StmtKind::Param { .. } => Blocker::ParamMeta,
            StmtKind::Where(_) => Blocker::Where,
            StmtKind::Finish { .. } => Blocker::Finish,
            StmtKind::Fn { .. } => Blocker::Fn,
            StmtKind::Animate { .. } => Blocker::Animate,
            StmtKind::Emit(_) | StmtKind::Def { .. } | StmtKind::Import { .. } | StmtKind::Shape { .. } => {
                Blocker::Other
            }
        };
        if mentions(st, &tainted) {
            return Err(blocker);
        }
    }
    Ok(lets)
}

/// The declared names that `param` of a shape reaches, itself included: each
/// binding whose expression mentions one of them, in the shape and in the file
/// around it. A name with two declarations counts for both. A part that is not in
/// the set has the same value at each value of the param.
pub(crate) fn reached(body: &[Stmt], program: &[Stmt], param: &str) -> HashSet<String> {
    let bindings: Vec<(&String, &Stmt)> = body
        .iter()
        .chain(program)
        .filter_map(|st| match &st.kind {
            StmtKind::Let { name, .. }
            | StmtKind::Named { name, .. }
            | StmtKind::Def { name, .. }
            | StmtKind::Fn { name, .. }
            | StmtKind::Param { name, .. } => Some((name, st)),
            _ => None,
        })
        .collect();
    let mut out: HashSet<String> = HashSet::from([param.to_string()]);
    loop {
        let before = out.len();
        for (name, st) in &bindings {
            if !out.contains(*name) && mentions(st, &out) {
                out.insert(name.to_string());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// Is `e` scalar arithmetic over names: `+ - * /`, a sign, an angle unit, and the
/// builtins that read their arguments and nothing else? A comparison is not. It
/// can refuse a value (`exactnum`), and no DOF needs one.
fn arithmetic(e: &Expr, body: &[Stmt], program: &[Stmt]) -> bool {
    let rec = |x: &Expr| arithmetic(x, body, program);
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Name(_) => true,
        ExprKind::Unary(op, x) => matches!(op.as_str(), "-" | "neg" | "√" | "°" | "◌") && rec(x),
        ExprKind::Bin(op, l, r) => matches!(op.as_str(), "+" | "-" | "*" | "/") && rec(l) && rec(r),
        ExprKind::Call { head, pos, named } => {
            let ExprKind::Name(h) = &head.kind else { return false };
            named.is_empty()
                && PURE_BUILTINS.iter().any(|(n, arity)| n == h && arity.is_none_or(|a| a == pos.len()))
                && !body.iter().chain(program).any(|st| declares(st, h))
                && pos.iter().all(rec)
        }
        _ => false,
    }
}

/// Does `st` bind `name` in the scope that holds it?
fn declares(st: &Stmt, name: &str) -> bool {
    match &st.kind {
        StmtKind::Let { name: n, .. }
        | StmtKind::Fn { name: n, .. }
        | StmtKind::Param { name: n, .. }
        | StmtKind::Named { name: n, .. }
        | StmtKind::Def { name: n, .. }
        | StmtKind::Shape { name: n, .. } => n == name,
        StmtKind::Import { alias, .. } => alias.as_deref() == Some(name),
        StmtKind::Where(_)
        | StmtKind::Emit(_)
        | StmtKind::Finish { .. }
        | StmtKind::Relief { .. }
        | StmtKind::Attach { .. }
        | StmtKind::Joint { .. }
        | StmtKind::Animate { .. } => false,
    }
}

/// Does any expression of `st` name one of `names`? The channel name of an
/// `animate` is not an expression, and it drives the param from outside.
///
/// This is wider than `sem::refd_names`, which skips the head of a call and the
/// statements of a block that bind no value.
fn mentions(st: &Stmt, names: &HashSet<String>) -> bool {
    let e = |x: &Expr| expr_mentions(x, names);
    let o = |x: &Option<Expr>| x.as_ref().is_some_and(|x| expr_mentions(x, names));
    let d = |x: &Option<Domain>| x.as_ref().is_some_and(|x| domain_mentions(x, names));
    match &st.kind {
        StmtKind::Let { value, .. } | StmtKind::Named { value, .. } | StmtKind::Def { value, .. } => e(value),
        StmtKind::Fn { body, .. } => e(body),
        StmtKind::Param { domain, default, .. } => d(domain) || o(default),
        StmtKind::Where(x) | StmtKind::Emit(x) => e(x),
        StmtKind::Finish { subject, material, uv } => {
            e(subject) || o(material) || uv.as_ref().is_some_and(|u| names.contains(u))
        }
        StmtKind::Relief { subject, depth, material, .. } => e(subject) || o(depth) || o(material),
        StmtKind::Attach { subject, to, by, at, roll, .. } => e(subject) || o(to) || o(by) || o(at) || o(roll),
        StmtKind::Joint { of, on, to, by, dof, .. } => {
            e(of) || o(on) || o(to) || o(by) || dof.as_ref().is_some_and(|x| dof_mentions(x, names))
        }
        StmtKind::Animate { domain, period, rate, ease, .. } => o(domain) || o(period) || o(rate) || o(ease),
        StmtKind::Import { .. } => false,
        StmtKind::Shape { body, .. } => body.iter().any(|s| mentions(s, names)),
    }
}

fn domain_mentions(d: &Domain, names: &HashSet<String>) -> bool {
    match d {
        Domain::Range(e) => expr_mentions(e, names),
        Domain::Choice(es) => es.iter().any(|e| expr_mentions(e, names)),
    }
}

fn dof_mentions(d: &Dof, names: &HashSet<String>) -> bool {
    match d {
        Dof::Coupled { expr, .. } => expr_mentions(expr, names),
        Dof::Param { domain, rest, .. } => {
            domain.as_ref().is_some_and(|d| domain_mentions(d, names))
                || rest.as_ref().is_some_and(|e| expr_mentions(e, names))
        }
    }
}

fn expr_mentions(e: &Expr, names: &HashSet<String>) -> bool {
    let rec = |x: &Expr| expr_mentions(x, names);
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Empty(_) => false,
        // a word can stand for a name where a construct reads it as one
        ExprKind::Str(s) | ExprKind::Sort(s) | ExprKind::Name(s) => names.contains(s),
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => rec(x),
        ExprKind::Bin(_, l, r)
        | ExprKind::Range(l, r)
        | ExprKind::At(l, r)
        | ExprKind::Pipe(l, r)
        | ExprKind::Subscript(l, r) => rec(l) || rec(r),
        ExprKind::Call { head, pos, named } => {
            rec(head) || pos.iter().any(rec) || named.iter().any(|(_, x)| rec(x))
        }
        ExprKind::Clause { head, arg, .. } => rec(head) || rec(arg),
        ExprKind::Vec(items) | ExprKind::List(items) => items.iter().any(rec),
        ExprKind::Closure { body, .. } => {
            let Block { locals, result } = body.as_ref();
            locals.iter().any(|s| mentions(s, names)) || rec(result)
        }
    }
}
