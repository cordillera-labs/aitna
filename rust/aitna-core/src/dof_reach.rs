//! Does a `param` reach a shape ONLY through the DOF expressions of its joints?
//!
//! [`crate::compile::joint_rests`] reads the joint rests of a shape at many values
//! of one param. When the answer here is yes, everything the compile builds before
//! the joint layer is the same at each value, and one compile serves them all.
//!
//! The param may also reach an ARGUMENT of an instance, `leg(phase: drive)`. The
//! question then moves to the param `phase` of `leg`. The compile asks it where it
//! harvests the instance, because the harvest knows which shape the call names.
//! [`Reach::carriers`] names the statements that the harvest has to answer for.
//!
//! The answer is a static read of the program, and it is CONSERVATIVE: each name
//! it does not understand is a refusal, and a refusal costs time only. The two
//! `match`es of [`mentions`] name every node kind, so a new kind does not compile
//! until somebody decides what it reads.

use std::collections::{HashMap, HashSet};

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::fn_memo::is_pure_call;

/// Why one compile cannot serve every value of a param.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// The shape does not declare the name as a `param`, or a second declaration
    /// has the name of the param or of a `let` that reads it.
    Declaration,
    /// A `part` / `anchor` / `surface` value reads it, outside the arguments of an
    /// instance.
    Geometry,
    /// An `emboss` / `engrave` reads it.
    Relief,
    /// An `attach` reads it, outside the arguments of its subject.
    Attach,
    /// The `of` / `on` / `to` / `by` of a joint reads it, outside the arguments of
    /// a subject that a `by:` seats.
    JointMount,
    /// The domain or the `rest:` of a free DOF reads it.
    FreeDof,
    /// The default or the domain of a `param` reads it.
    ParamMeta,
    /// A `where` reads it.
    Where,
    /// The subject of a `finish` reads it.
    Finish,
    /// The body of a `fn` of this shape reads it.
    Fn,
    /// A field of an `animate` statement reads it.
    Animate,
    /// An `emit`, or a statement that a shape body does not hold, reads it.
    Other,
    /// A statement of the FILE, outside its shapes, reads or declares the name.
    FileScope,
    /// A DOF expression, or a `let` between it and the param, is more than scalar
    /// arithmetic: a comparison, a field, a `fn` that builds geometry.
    Arithmetic,
}

/// What the params reach, when that is DOFs, instance arguments and materials alone.
#[derive(Debug, Default)]
pub struct Reach {
    /// The `let`s that read a param, directly or through another `let`. Their memo
    /// entries go stale when the param changes.
    pub lets: HashSet<String>,
    /// [`Reach::lets`] and the params themselves.
    pub names: HashSet<String>,
    /// The indices in the shape body of the statements that pass one of the names
    /// to an instance.
    pub carriers: Vec<usize>,
    /// Does the material of a `finish` read one of the names? No joint reads a
    /// material, but the compile fails at a value that the material refuses.
    pub paints: bool,
}

/// What `params` of a shape reach. `Err` when one of them reaches anything but the
/// DOF expression of a direct coupled joint or the argument of an instance, or may
/// do so.
pub fn dof_only(body: &[Stmt], program: &[Stmt], params: &[&str]) -> Result<Reach, Blocker> {
    let mut lets: HashSet<String> = HashSet::new();
    let mut tainted: HashSet<String> = params.iter().map(|p| p.to_string()).collect();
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
    let is_param = |p: &&str| body.iter().any(|st| matches!(&st.kind, StmtKind::Param { name, .. } if name == p));
    if !params.iter().all(is_param) {
        return Err(Blocker::Declaration);
    }
    for st in program.iter().filter(|st| !matches!(st.kind, StmtKind::Shape { .. })) {
        if mentions(st, &tainted) || tainted.iter().any(|n| declares(st, n)) {
            return Err(Blocker::FileScope);
        }
    }
    let cx = Decls { body, program };
    // The `let`s that hold a material, or anything else that is not a number, and the
    // `let`s that read them. A `finish` may read them, and nothing else may.
    let mut paint: HashSet<String> = HashSet::new();
    loop {
        let before = paint.len();
        for st in body {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                if lets.contains(name) && (expr_mentions(value, &paint) || !cx.scalar(value, &mut Vec::new())) {
                    paint.insert(name.clone());
                }
            }
        }
        if paint.len() == before {
            break;
        }
    }
    let mut paints = false;
    let arith = |e: &Expr| {
        if !expr_mentions(e, &tainted) || (!expr_mentions(e, &paint) && cx.scalar(e, &mut Vec::new())) {
            Ok(())
        } else {
            Err(Blocker::Arithmetic)
        }
    };
    let none = |es: [Option<&Expr>; 5]| !es.into_iter().flatten().any(|e| expr_mentions(e, &tainted));
    let mut carriers = Vec::new();
    for (i, st) in body.iter().enumerate() {
        let blocker = match &st.kind {
            StmtKind::Let { .. } => continue,
            StmtKind::Finish { subject, material: Some(m), inside, .. } if none([Some(subject), None, None, None, None]) => {
                paints |= expr_mentions(m, &tainted) || inside.as_ref().is_some_and(|m| expr_mentions(m, &tainted));
                continue;
            }
            StmtKind::Joint { of, on, to, by, dof, .. } => {
                if !none([on.as_ref(), to.as_ref(), by.as_ref(), None, None]) {
                    return Err(Blocker::JointMount);
                }
                if expr_mentions(of, &tainted) {
                    if by.is_none() || expr_mentions(of, &paint) || !cx.instance_args(of, &tainted) {
                        return Err(Blocker::JointMount);
                    }
                    carriers.push(i);
                }
                match dof {
                    Some(Dof::Coupled { expr, .. }) => arith(expr)?,
                    Some(d @ Dof::Param { .. }) if dof_mentions(d, &tainted) => return Err(Blocker::FreeDof),
                    Some(Dof::Param { .. }) | None => {}
                }
                continue;
            }
            StmtKind::Named { tag: NamedTag::Part, value, .. }
                if !expr_mentions(value, &paint) && cx.instance_args(value, &tainted) =>
            {
                if expr_mentions(value, &tainted) {
                    carriers.push(i);
                }
                continue;
            }
            StmtKind::Attach { subject, to, by, at, roll, .. }
                if none([to.as_ref(), by.as_ref(), at.as_ref(), roll.as_ref(), None])
                    && !expr_mentions(subject, &paint)
                    && cx.instance_args(subject, &tainted) =>
            {
                if expr_mentions(subject, &tainted) {
                    carriers.push(i);
                }
                continue;
            }
            StmtKind::Named { .. } => Blocker::Geometry,
            StmtKind::Relief { .. } => Blocker::Relief,
            StmtKind::Attach { .. } => Blocker::Attach,
            StmtKind::Param { .. } => Blocker::ParamMeta,
            StmtKind::Where(_) => Blocker::Where,
            StmtKind::Finish { .. } | StmtKind::Break { .. } => Blocker::Finish,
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
    Ok(Reach { lets, names: tainted, carriers, paints })
}

/// What a param can change beside the DOF of a joint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PartReach {
    /// Nothing.
    None,
    /// The material of a finish, and no part.
    Paint,
    /// The place, the size or the shape of a part, or the static read cannot tell.
    Parts,
}

type Modules = std::collections::BTreeMap<String, std::rc::Rc<crate::modules::Module>>;

/// Can `param` of the shape `body` change a part other than through the DOF of a joint?
///
/// This asks less than [`dof_only`], which needs ONE compile to serve all values: here the
/// DOF expression can be any expression, and the read follows an instance argument into
/// the shape that takes it, also into a module. It is conservative in the same way.
pub fn part_reach(body: &[Stmt], program: &[Stmt], modules: &Modules, param: &str) -> PartReach {
    Follow { open: Vec::new() }.shape(body, program, modules, param)
}

/// Does `e` read one of `names`, or call a `fn` that is one of them? The body of such a `fn`
/// reads the param, and its call does not name it: `move(at(0.4))` with
/// `fn at(x: length): Vec3 = (x, 0, q)`. A builtin with the name of a param counts too, and
/// that costs time only.
fn reads(e: &Expr, names: &HashSet<String>) -> bool {
    let mut calls = expr_mentions(e, names);
    each_expr(e, &mut |x| {
        if let ExprKind::Call { head, .. } = &x.kind {
            calls |= matches!(&head.kind, ExprKind::Name(h) if names.contains(h));
        }
    });
    calls
}

struct Follow {
    /// The shapes and params on the way here: a shape cannot hold itself.
    open: Vec<(usize, String)>,
}

/// Where a name of a shape comes from.
#[derive(Clone, Copy)]
struct Home<'a> {
    body: &'a [Stmt],
    program: &'a [Stmt],
    modules: &'a Modules,
}

impl Follow {
    fn shape(&mut self, body: &[Stmt], program: &[Stmt], modules: &Modules, param: &str) -> PartReach {
        let declared = |st: &&Stmt| declares(st, param);
        if !body.iter().any(|st| matches!(&st.kind, StmtKind::Param { name, .. } if name == param))
            || body.iter().filter(declared).count() != 1
        {
            return PartReach::Parts;
        }
        let key = (body.as_ptr() as usize, param.to_string());
        if self.open.contains(&key) || self.open.len() > 24 {
            return PartReach::Parts;
        }
        self.open.push(key);
        let home = Home { body, program, modules };
        let mut names: HashSet<String> = HashSet::from([param.to_string()]);
        let mut out = PartReach::None;
        // the `let`s and the `fn`s that read it, in any order of the text
        loop {
            let before = names.len();
            for st in body {
                match &st.kind {
                    StmtKind::Let { name, value, .. } if !names.contains(name) => {
                        out = out.max(self.bind(name, value, &mut names, home));
                    }
                    StmtKind::Fn { name, body, .. } if reads(body, &names) => {
                        names.insert(name.clone());
                    }
                    _ => {}
                }
            }
            if names.len() == before {
                break;
            }
        }
        for st in body {
            out = out.max(self.stmt(st, &names, home));
        }
        self.open.pop();
        out
    }

    /// The `let` `name = value`: it holds an instance, or a value that reads `names`.
    fn bind(&mut self, name: &str, value: &Expr, names: &mut HashSet<String>, home: Home<'_>) -> PartReach {
        if !reads(value, names) {
            return PartReach::None;
        }
        let through = self.value(value, names, home);
        if through == PartReach::Parts {
            names.insert(name.to_string());
            return PartReach::None;
        }
        through
    }

    fn stmt(&mut self, st: &Stmt, names: &HashSet<String>, home: Home<'_>) -> PartReach {
        let read = |e: &Option<Expr>| e.as_ref().is_some_and(|e| reads(e, names));
        let parts = |yes: bool| if yes { PartReach::Parts } else { PartReach::None };
        match &st.kind {
            StmtKind::Let { .. } | StmtKind::Fn { .. } | StmtKind::Animate { .. }
            | StmtKind::Where(_) | StmtKind::Import { .. } => PartReach::None,
            StmtKind::Named { value, .. } => self.value(value, names, home),
            StmtKind::Break { .. } => PartReach::None,
            StmtKind::Finish { subject, material, inside, .. } => {
                if reads(subject, names) {
                    PartReach::Parts
                } else if read(material) || read(inside) {
                    PartReach::Paint
                } else {
                    PartReach::None
                }
            }
            StmtKind::Joint { of, on, to, by, dof, .. } => {
                let free = match dof {
                    Some(d @ Dof::Param { domain, rest, .. }) => {
                        let bounds = match domain {
                            Some(Domain::Range(e)) => reads(e, names),
                            Some(Domain::Choice(es)) => es.iter().any(|e| reads(e, names)),
                            None => false,
                        };
                        dof_mentions(d, names) || bounds || read(rest)
                    }
                    _ => false,
                };
                parts(free || read(on) || read(to) || read(by)).max(self.value(of, names, home))
            }
            StmtKind::Attach { subject, to, by, at, roll, .. } => {
                parts(read(to) || read(by) || read(at) || read(roll))
                    .max(self.value(subject, names, home))
            }
            _ => {
                let mut calls = mentions(st, names);
                stmt_exprs(st, &mut |e| calls |= reads(e, names));
                parts(calls)
            }
        }
    }

    /// Does the part value `e` read `names` other than as the argument of an instance whose
    /// shape sends it to a joint?
    fn value(&mut self, e: &Expr, names: &HashSet<String>, home: Home<'_>) -> PartReach {
        if !reads(e, names) {
            return PartReach::None;
        }
        let Ok(_in) = crate::eval::stack_level() else { return PartReach::Parts };
        match &e.kind {
            ExprKind::Pipe(l, r) | ExprKind::Bin(_, l, r) | ExprKind::Clause { head: l, arg: r, .. } => {
                self.value(l, names, home).max(self.value(r, names, home))
            }
            ExprKind::List(items) => {
                items.iter().map(|x| self.value(x, names, home)).max().unwrap_or(PartReach::None)
            }
            ExprKind::Closure { params, body } => {
                let mut inner = names.clone();
                for (n, _) in params {
                    inner.remove(n);
                }
                let mut out = PartReach::None;
                for st in &body.locals {
                    let StmtKind::Let { name, value, .. } = &st.kind else { return PartReach::Parts };
                    inner.remove(name);
                    let mut with = inner.clone();
                    out = out.max(self.bind(name, value, &mut with, home));
                    inner = with;
                }
                out.max(self.value(&body.result, &inner, home))
            }
            ExprKind::Call { head, pos, named } => {
                if pos.iter().any(|x| reads(x, names)) || reads(head, names) {
                    return PartReach::Parts;
                }
                let mut out = PartReach::None;
                for (arg, _) in named.iter().filter(|(_, x)| reads(x, names)) {
                    out = out.max(self.argument(head, arg, home));
                }
                out
            }
            _ => PartReach::Parts,
        }
    }

    /// What the param `arg` of the shape that `head` names can change.
    fn argument(&mut self, head: &Expr, arg: &str, home: Home<'_>) -> PartReach {
        fn shape<'p>(program: &'p [Stmt], name: &str) -> Option<&'p [Stmt]> {
            let mut all = program.iter().filter(|st| declares(st, name));
            match (all.next().map(|st| &st.kind), all.next()) {
                (Some(StmtKind::Shape { body, .. }), None) => Some(body),
                _ => None,
            }
        }
        match &head.kind {
            ExprKind::Name(h) if !home.body.iter().any(|st| declares(st, h)) => {
                match shape(home.program, h) {
                    Some(b) => self.shape(b, home.program, home.modules, arg),
                    None => PartReach::Parts,
                }
            }
            ExprKind::Field(m, h) => {
                let ExprKind::Name(alias) = &m.kind else { return PartReach::Parts };
                let Some(m) = home.modules.get(alias) else { return PartReach::Parts };
                match shape(&m.nodes, h) {
                    Some(b) => self.shape(b, &m.nodes, &m.imports, arg),
                    None => PartReach::Parts,
                }
            }
            _ => PartReach::Parts,
        }
    }
}

/// A shape and its file without the statements that no joint needs.
pub struct Slim {
    pub body: Vec<Stmt>,
    pub program: Vec<Stmt>,
    /// A param can change more than DOFs in the full shape, so it needs more than one
    /// comparison with a full compile.
    pub touches: bool,
}

/// The names that carry the value of `params` in `body`: each `let` that reads one, directly
/// or through another `let`.
fn carried(body: &[Stmt], params: &HashSet<String>) -> HashSet<String> {
    let mut names = params.clone();
    loop {
        let before = names.len();
        for st in body {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                if expr_mentions(value, &names) {
                    names.insert(name.clone());
                }
            }
        }
        if names.len() == before {
            return names;
        }
    }
}

/// The names whose value holds an instance: the `let`s, the `fn`s and the parts.
fn holders(body: &[Stmt], cx: &Decls<'_>, parts: bool) -> HashSet<String> {
    let mut through: HashSet<String> = HashSet::new();
    loop {
        let before = through.len();
        for st in body.iter().chain(cx.program) {
            let (name, e) = match &st.kind {
                StmtKind::Let { name, value: e, .. } | StmtKind::Fn { name, body: e, .. } => (name, e),
                StmtKind::Named { name, value: e, .. } if parts => (name, e),
                _ => continue,
            };
            if cx.has_instance(e, &through) {
                through.insert(name.clone());
            }
        }
        if through.len() == before {
            return through;
        }
    }
}

/// Which statements of one shape body do its joints need? `names` carries the params, and
/// `ports` holds the names that another shape can read from an instance.
///
/// It keeps each joint, each instance (its shape can hold joints) and all that these read,
/// directly or through another name. An `attach` goes with its subject. A `finish` and a
/// relief change no joint, so they stay only where they read one of `names`: the material
/// can refuse a value.
fn kept(body: &[Stmt], cx: &Decls<'_>, names: &HashSet<String>, ports: &HashSet<String>) -> Vec<bool> {
    // the `let`s and the `fn`s that an instance comes through
    let through = holders(body, cx, false);
    let mut keep: Vec<bool> = body
        .iter()
        .map(|st| match &st.kind {
            StmtKind::Named { value: e, .. } | StmtKind::Attach { subject: e, .. } => cx.has_instance(e, &through),
            StmtKind::Finish { .. } | StmtKind::Break { .. } | StmtKind::Relief { .. } => mentions(st, names),
            // Nothing evaluates a `let` or a `fn` until something reads it.
            StmtKind::Let { .. } | StmtKind::Fn { .. } => false,
            _ => true,
        })
        .collect();
    let mut read = ports.clone();
    let mut done = vec![false; body.len()];
    loop {
        let before = read.len();
        for (i, st) in body.iter().enumerate() {
            keep[i] |= match &st.kind {
                StmtKind::Named { name, .. } | StmtKind::Let { name, .. } | StmtKind::Fn { name, .. } => {
                    read.contains(name)
                }
                StmtKind::Attach { subject, .. } => expr_mentions(subject, &read),
                _ => false,
            };
            if keep[i] && !std::mem::replace(&mut done[i], true) {
                stmt_exprs(st, &mut |e| words(e, &mut read));
            }
        }
        if read.len() == before && keep == done {
            return keep;
        }
    }
}

fn is_part(st: &Stmt) -> bool {
    matches!(&st.kind, StmtKind::Named { tag: NamedTag::Part, .. })
}

/// The statements that stay, and each `let` and `fn`: nothing evaluates one that nobody reads.
fn cut(body: &[Stmt], keep: &[bool]) -> Vec<Stmt> {
    let lazy = |st: &Stmt| matches!(&st.kind, StmtKind::Let { .. } | StmtKind::Fn { .. });
    body.iter().zip(keep).filter(|(st, k)| **k || lazy(st)).map(|(st, _)| st.clone()).collect()
}

/// A shape and its file without the statements that no joint needs, for a compile that is
/// read for its joint rests alone. `None` when no part goes: then the full shape is the one
/// to compile.
///
/// The other shapes of the file lose their statements too, because an instance is read for
/// its joints and its ports. A shape stays complete where a statement that stays reads the
/// geometry of an instance ([`Whole`]).
///
/// This reads names and does not resolve them, so the caller must compare some rests with
/// those of a full compile.
pub fn joints_only(body: &[Stmt], program: &[Stmt], params: &[&str]) -> Option<Slim> {
    let cx = Decls { body, program };
    let params: HashSet<String> = params.iter().map(|p| p.to_string()).collect();
    if params.iter().any(|p| body.iter().filter(|st| declares(st, p)).count() != 1) {
        return None;
    }
    let shapes = shapes_of(program);
    let taint = tainted_params(body, &shapes, &params);
    let mut ports = HashSet::new();
    body.iter().chain(program).for_each(|st| port_names(st, &mut ports));
    let none = HashSet::new();
    let keep = kept(body, &cx, &carried(body, &params), &none);
    let inner: HashMap<&str, Vec<bool>> = shapes
        .iter()
        .map(|(name, b)| {
            let cx = Decls { body: b, program };
            (*name, kept(b, &cx, &carried(b, taint.get(name).unwrap_or(&none)), &ports))
        })
        .collect();
    let mut whole = Whole { shapes: &shapes, program, names: HashSet::new() };
    whole.body(body, &keep);
    inner.iter().for_each(|(name, k)| whole.body(shapes[name], k));
    let ps: Vec<&str> = params.iter().map(String::as_str).collect();
    let touches = dof_only(body, program, &ps).is_err()
        || taint.iter().filter(|(_, p)| !p.is_empty()).any(|(name, p)| {
            let p: Vec<&str> = p.iter().map(String::as_str).collect();
            dof_only(shapes[name], program, &p).is_err()
        });
    slim(body, &keep, program, &whole, &inner, touches)
}

/// The shapes of a file by name.
fn shapes_of(program: &[Stmt]) -> HashMap<&str, &[Stmt]> {
    fn shape(st: &Stmt) -> Option<(&str, &[Stmt])> {
        match &st.kind {
            StmtKind::Shape { name, body } => Some((name, body)),
            _ => None,
        }
    }
    program.iter().filter_map(shape).collect()
}

/// The shape and its file with the statements that stay, `None` when no part goes.
fn slim(
    body: &[Stmt],
    keep: &[bool],
    program: &[Stmt],
    whole: &Whole<'_>,
    inner: &HashMap<&str, Vec<bool>>,
    touches: bool,
) -> Option<Slim> {
    let shapes = whole.shapes;
    let goes = |b: &[Stmt], k: &[bool]| b.iter().zip(k).any(|(st, k)| !k && is_part(st));
    let slim: HashMap<&str, Vec<Stmt>> = inner
        .iter()
        .filter(|(name, k)| !whole.names.contains(**name) && goes(shapes[*name], k))
        .map(|(name, k)| (*name, with_a_part(shapes[name], cut(shapes[name], k))))
        .collect();
    if slim.is_empty() && !goes(body, keep) {
        return None;
    }
    let program = program.iter().map(|st| match &st.kind {
        StmtKind::Shape { name, .. } if slim.contains_key(name.as_str()) => {
            StmtKind::Shape { name: name.clone(), body: slim[name.as_str()].clone() }.spanned(st.span)
        }
        _ => st.clone(),
    });
    Some(Slim { body: cut(body, keep), program: program.collect(), touches })
}

/// `cut` with a small cube in place of the first part, where no part stays: an instance
/// needs a part.
fn with_a_part(body: &[Stmt], mut cut: Vec<Stmt>) -> Vec<Stmt> {
    if cut.iter().any(is_part) {
        return cut;
    }
    if let Some(mut st) = body.iter().find(|st| is_part(st)).cloned() {
        let span = st.span;
        if let StmtKind::Named { value, .. } = &mut st.kind {
            let name = |k: ExprKind| k.spanned(span);
            *value = name(ExprKind::Call {
                head: Box::new(name(ExprKind::Name("cube".into()))),
                pos: vec![name(ExprKind::Num("1".into()))],
                named: Vec::new(),
            });
        }
        cut.push(st);
    }
    cut
}

/// Shape -> its params that can carry one of `params` of `body`, through the arguments of
/// the instances.
fn tainted_params<'p>(
    body: &[Stmt],
    shapes: &HashMap<&'p str, &'p [Stmt]>,
    params: &HashSet<String>,
) -> HashMap<&'p str, HashSet<String>> {
    let mut out: HashMap<&'p str, HashSet<String>> = HashMap::new();
    let mut todo: Vec<(&[Stmt], HashSet<String>)> = vec![(body, params.clone())];
    while let Some((body, params)) = todo.pop() {
        // each name that a statement binds from one of them, whatever it is
        let mut names = carried(body, &params);
        loop {
            let before = names.len();
            for st in body {
                let bound = match &st.kind {
                    StmtKind::Named { name, .. } | StmtKind::Fn { name, .. } => name,
                    _ => continue,
                };
                let mut yes = false;
                stmt_exprs(st, &mut |e| yes |= reads(e, &names));
                if yes {
                    names.insert(bound.clone());
                }
            }
            for st in body {
                stmt_exprs(st, &mut |e| {
                    each_expr(e, &mut |x| {
                        if let ExprKind::Closure { body, .. } = &x.kind {
                            block_reach(&body.locals, &mut names);
                        }
                    });
                });
            }
            names = carried(body, &names);
            if names.len() == before {
                break;
            }
        }
        let mut each = |e: &Expr| {
            let ExprKind::Call { head, pos, named } = &e.kind else { return };
            let ExprKind::Name(h) = &head.kind else { return };
            let Some((name, inner)) = shapes.get_key_value(h.as_str()) else { return };
            let own: Vec<&String> = inner
                .iter()
                .filter_map(|st| match &st.kind {
                    StmtKind::Param { name, .. } => Some(name),
                    _ => None,
                })
                .collect();
            let set = out.entry(name).or_default();
            let before = set.len();
            let args = pos.iter().enumerate().map(|(i, x)| (own.get(i).copied(), x));
            let args = args.chain(named.iter().map(|(k, x)| (Some(k), x)));
            for (param, x) in args {
                if !reads(x, &names) {
                    continue;
                }
                match param {
                    Some(p) => {
                        set.insert(p.clone());
                    }
                    None => set.extend(own.iter().map(|p| p.to_string())),
                }
            }
            if set.len() > before {
                todo.push((inner, set.clone()));
            }
        };
        for st in body {
            stmt_exprs(st, &mut |e| each_expr(e, &mut each));
        }
    }
    out
}

/// The names that a statement reads from an instance: `p.tip`, and each word of a `by:`.
fn port_names(st: &Stmt, out: &mut HashSet<String>) {
    if let StmtKind::Shape { body, .. } = &st.kind {
        return body.iter().for_each(|s| port_names(s, out));
    }
    stmt_exprs(st, &mut |e| {
        each_expr(e, &mut |x| {
            if let ExprKind::Field(_, name) = &x.kind {
                out.insert(name.clone());
            }
        });
    });
    if let StmtKind::Attach { by: Some(by), .. } | StmtKind::Joint { by: Some(by), .. } = &st.kind {
        words(by, out);
    }
}

/// The shapes whose geometry a statement can read: all but an instance that a part places,
/// a joint moves, or a `by:` seats.
struct Whole<'a> {
    shapes: &'a HashMap<&'a str, &'a [Stmt]>,
    program: &'a [Stmt],
    names: HashSet<String>,
}

impl Whole<'_> {
    fn body(&mut self, body: &[Stmt], keep: &[bool]) {
        let cx = Decls { body, program: self.program };
        let through = holders(body, &cx, true);
        for (st, _) in body.iter().zip(keep).filter(|(_, k)| **k) {
            match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, value, .. } => self.placed(value, &cx, &through),
                StmtKind::Attach { subject, by: Some(by), to, at, roll, .. } => {
                    self.seated(subject, &cx, &through);
                    std::iter::once(by).chain(to).chain(at).chain(roll).for_each(|e| self.read(e, &cx, &through));
                }
                StmtKind::Joint { of, on, to, by, dof, .. } => {
                    self.seated(of, &cx, &through);
                    // `on` names a joint or the part that it moves
                    let _ = on;
                    to.iter().chain(by).for_each(|e| self.read(e, &cx, &through));
                    if let Some(Dof::Coupled { expr, .. }) = dof {
                        self.read(expr, &cx, &through);
                    }
                }
                StmtKind::Finish { material, inside, .. } => {
                    material.iter().chain(inside).for_each(|e| self.read(e, &cx, &through));
                }
                _ => stmt_exprs(st, &mut |e| self.read(e, &cx, &through)),
            }
        }
    }

    /// The instances that a statement moves as one body stay complete. `moves` holds the
    /// names whose value a param can change. An argument alone moves no instance.
    fn moved(&mut self, body: &[Stmt], keep: &[bool], moves: &HashSet<String>) {
        let cx = Decls { body, program: self.program };
        let through = holders(body, &cx, true);
        let own = |e: &Expr| match &e.kind {
            ExprKind::Name(n) => body.iter().find_map(|st| match &st.kind {
                StmtKind::Named { name, value, .. } if name == n => Some(value.clone()),
                _ => None,
            }),
            _ => None,
        };
        for (st, _) in body.iter().zip(keep).filter(|(_, k)| **k) {
            let (subject, rest) = match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, value, .. } => (value, Vec::new()),
                StmtKind::Attach { subject, to, by, at, roll, .. } => {
                    (subject, to.iter().chain(by).chain(at).chain(roll).collect())
                }
                StmtKind::Joint { of, to, by, .. } => (of, to.iter().chain(by).collect()),
                _ => continue,
            };
            let value = own(subject);
            let value = value.as_ref().unwrap_or(subject);
            let still = cx.instance_args(value, moves) && !rest.into_iter().any(|e: &Expr| reads(e, moves));
            if cx.has_instance(value, &through) && !still {
                self.read(subject, &cx, &through);
                each_expr(value, &mut |x| {
                    if matches!(&x.kind, ExprKind::Name(n) if cx.names_shape(x) || through.contains(n)) {
                        self.read(x, &cx, &through);
                    }
                });
            }
        }
    }

    fn seated(&mut self, e: &Expr, cx: &Decls<'_>, through: &HashSet<String>) {
        if !matches!(&e.kind, ExprKind::Name(_)) {
            self.placed(e, cx, through);
        }
    }

    /// `e` is the value of a part.
    fn placed(&mut self, e: &Expr, cx: &Decls<'_>, through: &HashSet<String>) {
        const MOVES: [&str; 5] = ["move", "rotx", "roty", "rotz", "rotate"];
        match &e.kind {
            _ if !cx.has_instance(e, through) => {}
            ExprKind::Pipe(l, r) => {
                let moves = matches!(&r.kind, ExprKind::Call { head, .. }
                    if matches!(&head.kind, ExprKind::Name(h) if MOVES.contains(&h.as_str())));
                self.read(r, cx, through);
                if moves { self.placed(l, cx, through) } else { self.read(l, cx, through) }
            }
            ExprKind::Call { head, pos, named } if cx.names_shape(head) => {
                pos.iter().chain(named.iter().map(|(_, x)| x)).for_each(|x| self.read(x, cx, through));
            }
            ExprKind::Name(_) if cx.names_shape(e) => {}
            ExprKind::Clause { word, head, arg } if word == "of" => {
                self.read(head, cx, through);
                match &arg.kind {
                    ExprKind::List(items) => items.iter().for_each(|x| self.placed(x, cx, through)),
                    ExprKind::Closure { body, .. } => {
                        for st in &body.locals {
                            stmt_exprs(st, &mut |x| self.read(x, cx, through));
                        }
                        self.placed(&body.result, cx, through);
                    }
                    _ => self.read(arg, cx, through),
                }
            }
            _ => self.read(e, cx, through),
        }
    }

    /// `e` reads the value of each instance in it, but for `part.port`.
    fn read(&mut self, e: &Expr, cx: &Decls<'_>, through: &HashSet<String>) {
        if let ExprKind::Field(b, _) = &e.kind {
            let mut base = b;
            while let ExprKind::Field(b, _) = &base.kind {
                base = b;
            }
            if matches!(&base.kind, ExprKind::Name(n) if through.contains(n) || cx.names_shape(base)) {
                return;
            }
        }
        match &e.kind {
            ExprKind::Name(n) if through.contains(n) => {
                let all = cx.body.iter().chain(cx.program);
                let own = all.filter(|st| !matches!(st.kind, StmtKind::Shape { .. }) && declares(st, n));
                let mut names = HashSet::new();
                own.for_each(|st| stmt_exprs(st, &mut |x| words(x, &mut names)));
                self.reach(names, cx);
            }
            ExprKind::Name(n) if self.shapes.contains_key(n.as_str()) => {
                self.reach(HashSet::from([n.clone()]), cx);
            }
            _ => kids(e, &mut |x| self.read(x, cx, through)),
        }
    }

    /// Each shape that `names` reach stays complete.
    fn reach(&mut self, names: HashSet<String>, cx: &Decls<'_>) {
        let mut todo: Vec<String> = names.into_iter().collect();
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(n) = todo.pop() {
            if !seen.insert(n.clone()) {
                continue;
            }
            let mut more = HashSet::new();
            if let Some(b) = self.shapes.get(n.as_str()) {
                if !self.names.insert(n.clone()) {
                    continue;
                }
                b.iter().for_each(|st| stmt_exprs(st, &mut |x| words(x, &mut more)));
            }
            let all = cx.body.iter().chain(cx.program);
            for st in all.filter(|st| !matches!(st.kind, StmtKind::Shape { .. }) && declares(st, &n)) {
                stmt_exprs(st, &mut |x| words(x, &mut more));
            }
            todo.extend(more);
        }
    }
}

/// A shape and its file without the parts that `params` cannot reach, for a compile that is
/// read for what the params do to the parts. `None` when no part goes.
///
/// Another shape of the file loses its parts in the same way, for the params of it that an
/// argument reaches. It stays complete where a statement reads the geometry of its instance,
/// and where `params` move the instance itself ([`Whole`]): then each part of it moves.
///
/// This reads names and does not resolve them, so the caller must compare some results
/// with those of a full compile.
pub fn parts_only(body: &[Stmt], program: &[Stmt], params: &[&str]) -> Option<Slim> {
    // no name of `body` shows what the clock of an instance moves
    if params.iter().any(|p| crate::anim::Clock::is_name(p)) {
        return None;
    }
    let params: HashSet<String> = params.iter().map(|p| p.to_string()).collect();
    let shapes = shapes_of(program);
    let taint = tainted_params(body, &shapes, &params);
    let mut ports = HashSet::new();
    body.iter().chain(program).for_each(|st| port_names(st, &mut ports));
    let none = HashSet::new();
    let mut whole = Whole { shapes: &shapes, program, names: HashSet::new() };
    let (keep, moves) = reached(body, &params, &none);
    whole.body(body, &keep);
    whole.moved(body, &keep, &moves);
    let mut inner = HashMap::new();
    for (name, b) in &shapes {
        let (keep, moves) = reached(b, taint.get(name).unwrap_or(&none), &ports);
        whole.body(b, &keep);
        whole.moved(b, &keep, &moves);
        inner.insert(*name, keep);
    }
    slim(body, &keep, program, &whole, &inner, true)
}

/// Which statements of one shape body can `params` reach through a part? The names whose
/// value they can change come second. `ports` holds the names that another shape reads.
///
/// It keeps each statement that reads one of `params`, directly or through another name,
/// and all that these read. What seats a part that stays (an `attach`, a joint) stays with
/// it, and so does a relief on it. A part that rides on one that moves reads its name.
fn reached(body: &[Stmt], params: &HashSet<String>, ports: &HashSet<String>) -> (Vec<bool>, HashSet<String>) {
    let name = |st: &Stmt| match &st.kind {
        StmtKind::Named { name, .. }
        | StmtKind::Let { name, .. }
        | StmtKind::Fn { name, .. }
        | StmtKind::Param { name, .. } => Some(name.clone()),
        _ => None,
    };
    // `mentions`, and the calls of a `fn` that reads one of the names
    let mentions = |st: &Stmt, names: &HashSet<String>| {
        let mut yes = mentions(st, names);
        stmt_exprs(st, &mut |e| yes |= reads(e, names));
        yes
    };
    let seated = |st: &Stmt, out: &mut HashSet<String>| match &st.kind {
        StmtKind::Attach { subject: e, .. }
        | StmtKind::Joint { of: e, .. }
        | StmtKind::Relief { subject: e, .. } => words(e, out),
        _ => {}
    };
    // the names whose value the params can change
    let mut moves: HashSet<String> = params.clone();
    loop {
        let before = moves.len();
        for st in body {
            if mentions(st, &moves) {
                moves.extend(name(st));
                seated(st, &mut moves);
            }
        }
        if moves.len() == before {
            break;
        }
    }
    let optional = |st: &Stmt| {
        matches!(
            &st.kind,
            StmtKind::Named { .. }
                | StmtKind::Attach { .. }
                | StmtKind::Joint { .. }
                | StmtKind::Relief { .. }
                | StmtKind::Finish { .. }
                | StmtKind::Break { .. }
                | StmtKind::Let { .. }
                | StmtKind::Fn { .. }
        )
    };
    // All the names that `st` reads, through other names too: a relief names a mark, and
    // the mark is a surface on its host.
    let deep = |st: &Stmt| {
        let mut out = HashSet::new();
        stmt_exprs(st, &mut |e| words(e, &mut out));
        loop {
            let mut more = out.clone();
            for st in body.iter().filter(|st| name(st).is_some_and(|n| out.contains(&n))) {
                stmt_exprs(st, &mut |e| words(e, &mut more));
            }
            if more.len() == out.len() {
                return out;
            }
            out = more;
        }
    };
    let reliefs: Vec<(usize, HashSet<String>)> = (body.iter().enumerate())
        .filter(|(_, st)| matches!(st.kind, StmtKind::Relief { .. }))
        .map(|(i, st)| (i, deep(st)))
        .collect();
    let mut keep: Vec<bool> = body
        .iter()
        .map(|st| !optional(st) || mentions(st, &moves) || name(st).is_some_and(|n| moves.contains(&n)))
        .collect();
    let mut read: HashSet<String> = moves.union(ports).cloned().collect();
    let named = |st: &Stmt| name(st).is_some_and(|n| ports.contains(&n));
    keep.iter_mut().zip(body).for_each(|(k, st)| *k |= named(st));
    let mut done = vec![false; body.len()];
    while keep != done {
        for (i, st) in body.iter().enumerate() {
            if keep[i] && !std::mem::replace(&mut done[i], true) {
                stmt_exprs(st, &mut |e| words(e, &mut read));
            }
        }
        for (i, st) in body.iter().enumerate() {
            keep[i] |= match &st.kind {
                StmtKind::Attach { subject: e, .. } => reads(e, &read),
                // another joint rides `on` it by its name
                StmtKind::Joint { name, of: e, .. } => read.contains(name) || reads(e, &read),
                _ => name(st).is_some_and(|n| read.contains(&n)),
            };
        }
        for (i, names) in &reliefs {
            let hosts = |(st, k): (&Stmt, &bool)| *k && is_part(st) && name(st).is_some_and(|n| names.contains(&n));
            keep[*i] |= body.iter().zip(&keep).any(hosts);
        }
    }
    (keep, moves)
}

/// Call `f` on each expression that a statement holds.
pub(crate) fn stmt_exprs(st: &Stmt, f: &mut dyn FnMut(&Expr)) {
    fn domain(d: &Domain, f: &mut dyn FnMut(&Expr)) {
        match d {
            Domain::Range(e) => f(e),
            Domain::Choice(es) => es.iter().for_each(f),
        }
    }
    match &st.kind {
        StmtKind::Let { value: e, .. }
        | StmtKind::Named { value: e, .. }
        | StmtKind::Def { value: e, .. }
        | StmtKind::Fn { body: e, .. }
        | StmtKind::Where(e)
        | StmtKind::Emit(e) => f(e),
        StmtKind::Param { domain: d, default, .. } => {
            d.iter().for_each(|d| domain(d, f));
            default.iter().for_each(f);
        }
        StmtKind::Break { subject, fracture } => {
            f(subject);
            f(fracture);
        }
        StmtKind::Finish { subject, material, inside, .. } => {
            f(subject);
            material.iter().chain(inside).for_each(f);
        }
        StmtKind::Relief { subject, depth, material, .. } => {
            f(subject);
            depth.iter().chain(material).for_each(f);
        }
        StmtKind::Attach { subject, to, by, at, roll, .. } => {
            f(subject);
            to.iter().chain(by).chain(at).chain(roll).for_each(f);
        }
        StmtKind::Joint { of, on, to, by, dof, .. } => {
            f(of);
            on.iter().chain(to).chain(by).for_each(&mut *f);
            match dof {
                Some(Dof::Coupled { expr, .. }) => f(expr),
                Some(Dof::Param { domain: d, rest, .. }) => {
                    d.iter().for_each(|d| domain(d, f));
                    rest.iter().for_each(f);
                }
                None => {}
            }
        }
        StmtKind::Animate { domain, period, rate, ease, .. } => {
            domain.iter().chain(period).chain(rate).chain(ease).for_each(f);
        }
        StmtKind::Import { .. } => {}
        StmtKind::Shape { body, .. } => body.iter().for_each(|s| stmt_exprs(s, f)),
    }
}

/// Call `f` on `e` and on each expression inside it.
pub(crate) fn each_expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    kids(e, &mut |x| each_expr(x, f));
}

/// Call `f` on each expression directly inside `e`.
fn kids(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_) | ExprKind::Empty(_) | ExprKind::Name(_) => {}
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => f(x),
        ExprKind::Bin(_, l, r)
        | ExprKind::Range(l, r)
        | ExprKind::At(l, r)
        | ExprKind::Pipe(l, r)
        | ExprKind::Subscript(l, r)
        | ExprKind::Clause { head: l, arg: r, .. } => {
            f(l);
            f(r);
        }
        ExprKind::Call { head, pos, named } => {
            f(head);
            pos.iter().chain(named.iter().map(|(_, x)| x)).for_each(f);
        }
        ExprKind::Vec(items) | ExprKind::List(items) => items.iter().for_each(f),
        ExprKind::Closure { body, .. } => {
            for st in &body.locals {
                stmt_exprs(st, f);
            }
            f(&body.result);
        }
    }
}

/// Each word in `e` that can stand for a name, the heads of the calls included. A name
/// that a closure hides is there too: one name too many keeps a statement.
fn words(e: &Expr, out: &mut HashSet<String>) {
    each_expr(e, &mut |x| {
        if let ExprKind::Str(s) | ExprKind::Sort(s) | ExprKind::Name(s) = &x.kind {
            out.insert(s.clone());
        }
    });
}

/// The `let`s of a stamp block that read one of `names`, added to `names`.
pub(crate) fn block_reach(locals: &[Stmt], names: &mut HashSet<String>) {
    for st in locals {
        if let StmtKind::Let { name, value, .. } = &st.kind {
            if expr_mentions(value, names) {
                names.insert(name.clone());
            }
        }
    }
}

/// The declarations that a name in a shape body can reach.
struct Decls<'a> {
    body: &'a [Stmt],
    program: &'a [Stmt],
}

impl Decls<'_> {
    /// Is `e` scalar arithmetic over names: `+ - * /`, a sign, an angle unit, a
    /// block of `let`s, the builtins that read their arguments and nothing else, and
    /// the `fn`s whose bodies are the same? A comparison is not. It can refuse a
    /// value (`exactnum`), and no DOF needs one.
    ///
    /// `open` holds the `fn`s around `e`: a recursive `fn` is not arithmetic.
    fn scalar(&self, e: &Expr, open: &mut Vec<String>) -> bool {
        let Ok(_in) = crate::eval::stack_level() else { return false };
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Name(_) => true,
            ExprKind::Unary(op, x) => matches!(op.as_str(), "-" | "neg" | "√" | "°" | "◌") && self.scalar(x, open),
            ExprKind::Bin(op, l, r) => {
                matches!(op.as_str(), "+" | "-" | "*" | "/") && self.scalar(l, open) && self.scalar(r, open)
            }
            ExprKind::Closure { params, body } if params.is_empty() => {
                let Block { locals, result } = body.as_ref();
                locals.iter().all(|st| matches!(&st.kind, StmtKind::Let { value, .. } if self.scalar(value, open)))
                    && self.scalar(result, open)
            }
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(h) = &head.kind else { return false };
                if !pos.iter().chain(named.iter().map(|(_, x)| x)).all(|x| self.scalar(x, open)) {
                    return false;
                }
                let own: Vec<&Stmt> = self.body.iter().filter(|st| declares(st, h)).collect();
                let file: Vec<&Stmt> = self.program.iter().filter(|st| declares(st, h)).collect();
                let decl = match (own.as_slice(), file.as_slice()) {
                    ([], []) => {
                        return is_pure_call(h, pos.len(), named);
                    }
                    ([one], _) | ([], [one]) => one,
                    _ => return false,
                };
                let StmtKind::Fn { body: fn_body, .. } = &decl.kind else { return false };
                if open.contains(h) {
                    return false;
                }
                open.push(h.clone());
                let ok = self.scalar(fn_body, open);
                open.pop();
                ok
            }
            _ => false,
        }
    }

    /// Does `e` read `names` in the arguments of an instance and nowhere else? `e`
    /// is a part value: `sub(args)`, a pipe from it, or a stamp `… of { … }` of it.
    /// The harvest of the compile takes the same forms (`compile::instance_of`,
    /// `compile::combinator_of`), and it confirms each statement that it harvests.
    fn instance_args(&self, e: &Expr, names: &HashSet<String>) -> bool {
        if !expr_mentions(e, names) {
            return true;
        }
        match &e.kind {
            ExprKind::Pipe(l, r) => !expr_mentions(r, names) && self.instance_args(l, names),
            ExprKind::Clause { word, head, arg } if word == "of" && !expr_mentions(head, names) => match &arg.kind {
                ExprKind::List(items) => items.iter().all(|x| self.instance_args(x, names)),
                ExprKind::Closure { params, body } => {
                    let Block { locals, result } = body.as_ref();
                    // Each local name is new, and no `let` reads itself or a later
                    // one. A second meaning of a name inside the block is not
                    // decided here.
                    let mut unbound: HashSet<String> = HashSet::new();
                    for (n, _) in params {
                        if names.contains(n) || !unbound.insert(n.clone()) {
                            return false;
                        }
                    }
                    for st in locals {
                        let StmtKind::Let { name, .. } = &st.kind else { return false };
                        if names.contains(name) || !unbound.insert(name.clone()) {
                            return false;
                        }
                    }
                    for (n, _) in params {
                        unbound.remove(n);
                    }
                    let mut inner = names.clone();
                    for st in locals {
                        let StmtKind::Let { name, value, .. } = &st.kind else { return false };
                        if expr_mentions(value, &unbound)
                            || (expr_mentions(value, &inner) && !self.scalar(value, &mut Vec::new()))
                        {
                            return false;
                        }
                        unbound.remove(name);
                        block_reach(std::slice::from_ref(st), &mut inner);
                    }
                    self.instance_args(result, &inner)
                }
                _ => false,
            },
            ExprKind::Call { head, pos, named } => {
                self.names_shape(head)
                    && !expr_mentions(head, names)
                    && pos
                        .iter()
                        .chain(named.iter().map(|(_, x)| x))
                        .all(|x| !expr_mentions(x, names) || self.scalar(x, &mut Vec::new()))
            }
            _ => false,
        }
    }

    /// Does `e` name a shape, with arguments or as a bare word (`of { wing }`), or one of
    /// `through`?
    fn has_instance(&self, e: &Expr, through: &HashSet<String>) -> bool {
        let mut found = false;
        each_expr(e, &mut |x| {
            found |= self.names_shape(x) || matches!(&x.kind, ExprKind::Name(n) if through.contains(n));
        });
        found
    }

    /// Can the head of a call name a shape of this file or of an import?
    fn names_shape(&self, head: &Expr) -> bool {
        match &head.kind {
            ExprKind::Name(h) => {
                self.program.iter().any(|st| matches!(&st.kind, StmtKind::Shape { name, .. } if name == h))
            }
            ExprKind::Field(base, _) => matches!(&base.kind, ExprKind::Name(a)
                if self.program.iter().any(|st| matches!(&st.kind, StmtKind::Import { alias: Some(x), .. } if x == a))),
            _ => false,
        }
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
        | StmtKind::Break { .. }
        | StmtKind::Relief { .. }
        | StmtKind::Attach { .. }
        | StmtKind::Joint { .. }
        | StmtKind::Animate { .. } => false,
    }
}

/// Does any expression of `st` name one of `names`? The channel name of an
/// `animate` is not an expression, and it drives the param from outside.
///
/// This is wider than `sem::refd_names`: it also reads a call head that is more than a
/// name (`p.f(1)`) and the statements of a block that bind no value.
fn mentions(st: &Stmt, names: &HashSet<String>) -> bool {
    let e = |x: &Expr| expr_mentions(x, names);
    let o = |x: &Option<Expr>| x.as_ref().is_some_and(|x| expr_mentions(x, names));
    let d = |x: &Option<Domain>| x.as_ref().is_some_and(|x| domain_mentions(x, names));
    match &st.kind {
        StmtKind::Let { value, .. } | StmtKind::Named { value, .. } | StmtKind::Def { value, .. } => e(value),
        // a parameter hides the name in the body
        StmtKind::Fn { params, body, .. } if params.iter().any(|(p, _)| names.contains(p)) => {
            let free = names.iter().filter(|n| !params.iter().any(|(p, _)| p == *n)).cloned().collect();
            expr_mentions(body, &free)
        }
        StmtKind::Fn { body, .. } => e(body),
        StmtKind::Param { domain, default, .. } => d(domain) || o(default),
        StmtKind::Where(x) | StmtKind::Emit(x) => e(x),
        StmtKind::Break { subject, fracture } => e(subject) || e(fracture),
        StmtKind::Finish { subject, material, inside, uv } => {
            e(subject) || o(material) || o(inside) || uv.as_ref().is_some_and(|u| names.contains(u))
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

pub(crate) fn expr_mentions(e: &Expr, names: &HashSet<String>) -> bool {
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
            // The name at the head of a call is a builtin, a `fn` or a shape. A param
            // holds a number, so `sweep(…)` does not read a param `sweep`.
            (!matches!(head.kind, ExprKind::Name(_)) && rec(head))
                || pos.iter().any(rec)
                || named.iter().any(|(_, x)| rec(x))
        }
        ExprKind::Clause { head, arg, .. } => rec(head) || rec(arg),
        ExprKind::Vec(items) | ExprKind::List(items) => items.iter().any(rec),
        ExprKind::Closure { params, body } => {
            let Block { locals, result } = body.as_ref();
            let local = |s: &Stmt| names.iter().any(|n| declares(s, n));
            if !params.iter().any(|(p, _)| names.contains(p)) && !locals.iter().any(local) {
                return locals.iter().any(|s| mentions(s, names)) || rec(result);
            }
            // A binder hides the name in the block, and a local hides it from the next
            // statement on. Its own value still reads the outer one.
            let mut free: HashSet<String> = names.clone();
            free.retain(|n| !params.iter().any(|(p, _)| p == n));
            for s in locals {
                if mentions(s, &free) {
                    return true;
                }
                free.retain(|n| !declares(s, n));
            }
            expr_mentions(result, &free)
        }
    }
}
