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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::fn_memo::is_pure_call;
use crate::modules::{alias_of, Module, Resolver};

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
    /// What carries the value of a param: [`Reach::lets`], the params, and the `fn`s that
    /// read one.
    pub reads: Reads,
    /// The indices in the shape body of the statements that pass one of the names
    /// to an instance.
    pub carriers: Vec<usize>,
    /// Does the material of a `finish` read one of the names? No joint reads a
    /// material, but the compile fails at a value that the material refuses.
    pub paints: bool,
    /// The indices of the parts that a param moves as one rigid body. No joint rest reads
    /// the place of a part ([`place_unread`]), but the compile fails at a value that the
    /// pose refuses.
    pub poses: Vec<usize>,
}

/// `e` without the rigid poses at its end, and those poses.
pub(crate) fn rigid_poses(e: &Expr) -> (&Expr, Vec<&Expr>) {
    let (mut base, mut poses) = (e, Vec::new());
    while let ExprKind::Pipe(l, r) = &base.kind {
        match pose_word(r) {
            Some(w) if w != "scale" => poses.push(r.as_ref()),
            _ => break,
        }
        base = l;
    }
    poses.reverse();
    (base, poses)
}

/// The head of a pose that no geometry decides. `align` measures its subject, and so does a
/// turn `about: center`.
fn pose_word(r: &Expr) -> Option<&str> {
    let ExprKind::Call { head, named, .. } = &r.kind else { return None };
    let ExprKind::Name(h) = &head.kind else { return None };
    let center = |e: &Expr| matches!(&e.kind, ExprKind::Name(n) if n == "center" || n == "centre");
    let known = matches!(h.as_str(), "move" | "rotx" | "roty" | "rotz" | "rotate" | "scale");
    (known && !named.iter().any(|(k, e)| k == "about" && center(e))).then_some(h)
}

/// Can no joint rest of `body` read the place of `parts`? A joint may move such a part or
/// ride on it, and a `finish` may paint it. Nothing else may name it.
pub(crate) fn place_unread(body: &[Stmt], parts: &HashSet<String>) -> bool {
    let reads = Reads::of(body, parts.clone());
    let bare = |e: &Expr| matches!(&e.kind, ExprKind::Name(_)) || !reads.expr(e);
    body.iter().all(|st| match &st.kind {
        StmtKind::Let { .. } | StmtKind::Fn { .. } => true,
        StmtKind::Finish { subject, material, inside, .. } => {
            bare(subject) && !material.iter().chain(inside).any(|e| reads.expr(e))
        }
        StmtKind::Joint { of, to, by, dof, .. } => {
            bare(of) && !to.iter().chain(by).any(|e| reads.expr(e)) && !dof.as_ref().is_some_and(|d| reads.dof(d))
        }
        _ => !reads.stmt(st),
    })
}

/// The names of a shape that carry the value of some params.
#[derive(Clone, Debug, Default)]
pub struct Reads {
    /// The params, and each `let` that reads one, directly or not.
    pub names: HashSet<String>,
    /// The `fn`s whose bodies read one. A CALL of such a `fn` reads the param, and the head of
    /// a call is no name of `names`: `sin(x)` does not read a param `sin`.
    pub fns: HashSet<String>,
}

impl Reads {
    /// The reads of `params` in the shape `body`, in any order of the text.
    fn of(body: &[Stmt], params: HashSet<String>) -> Reads {
        let mut out = Reads { names: params, fns: HashSet::new() };
        loop {
            let before = out.names.len() + out.fns.len();
            for st in body {
                match &st.kind {
                    StmtKind::Let { name, value, .. } if !out.names.contains(name) && out.expr(value) => {
                        out.names.insert(name.clone());
                    }
                    StmtKind::Fn { name, .. } if !out.fns.contains(name) && out.stmt(st) => {
                        out.fns.insert(name.clone());
                    }
                    _ => {}
                }
            }
            if out.names.len() + out.fns.len() == before {
                return out;
            }
        }
    }

    /// Does `e` read one of the params?
    pub(crate) fn expr(&self, e: &Expr) -> bool {
        expr_mentions(e, &self.names) || self.calls(e)
    }

    fn stmt(&self, st: &Stmt) -> bool {
        let mut yes = mentions(st, &self.names);
        if !self.fns.is_empty() {
            stmt_exprs(st, &mut |e| yes |= self.calls(e));
        }
        yes
    }

    fn dof(&self, d: &Dof) -> bool {
        dof_mentions(d, &self.names) || dof_exprs(d).into_iter().any(|e| self.calls(e))
    }

    /// Is the name of one of the `fn`s in `e`? A binder can hide it, and that costs time only.
    fn calls(&self, e: &Expr) -> bool {
        let mut yes = false;
        if !self.fns.is_empty() {
            each_expr(e, &mut |x| yes |= matches!(&x.kind, ExprKind::Name(n) if self.fns.contains(n)));
        }
        yes
    }

    /// Add the `let`s of a stamp block that read a param.
    pub(crate) fn block(&mut self, locals: &[Stmt]) {
        for st in locals {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                if self.expr(value) {
                    self.names.insert(name.clone());
                }
            }
        }
    }

    fn all(&self) -> HashSet<String> {
        self.names.union(&self.fns).cloned().collect()
    }
}

/// What `params` of a shape reach. `Err` when one of them reaches anything but the
/// DOF expression of a direct coupled joint or the argument of an instance, or may
/// do so.
pub fn dof_only(body: &[Stmt], program: &[Stmt], params: &[&str]) -> Result<Reach, Blocker> {
    let reads = Reads::of(body, params.iter().map(|p| p.to_string()).collect());
    let lets: HashSet<String> = reads.names.iter().filter(|n| !params.contains(&n.as_str())).cloned().collect();
    let tainted = reads.all();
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
        if reads.stmt(st) || tainted.iter().any(|n| declares(st, n)) {
            return Err(Blocker::FileScope);
        }
    }
    let cx = Decls { body, program };
    // The `let`s that hold a material, or anything else that is not arithmetic, and the
    // `let`s that read them. A `finish` may read them, and nothing else may.
    let opaque = |st: &Stmt| match &st.kind {
        StmtKind::Let { name, value, .. } if lets.contains(name) && !cx.arithmetic(value, &reads, &mut Vec::new()) => {
            Some(name.clone())
        }
        _ => None,
    };
    let paint = Reads::of(body, body.iter().filter_map(opaque).collect());
    let mut paints = false;
    let arith = |e: &Expr| {
        if !reads.expr(e) || (!paint.expr(e) && cx.arithmetic(e, &reads, &mut Vec::new())) {
            Ok(())
        } else {
            Err(Blocker::Arithmetic)
        }
    };
    let none = |es: [Option<&Expr>; 5]| !es.into_iter().flatten().any(|e| reads.expr(e));
    let (mut carriers, mut poses) = (Vec::new(), Vec::new());
    for (i, st) in body.iter().enumerate() {
        let blocker = match &st.kind {
            // only a call or a read of one counts
            StmtKind::Let { .. } | StmtKind::Fn { .. } => continue,
            StmtKind::Finish { subject, material: Some(m), inside, .. } if none([Some(subject), None, None, None, None]) => {
                paints |= reads.expr(m) || inside.as_ref().is_some_and(|m| reads.expr(m));
                continue;
            }
            StmtKind::Joint { of, on, to, by, dof, .. } => {
                if !none([on.as_ref(), to.as_ref(), by.as_ref(), None, None]) {
                    return Err(Blocker::JointMount);
                }
                if reads.expr(of) {
                    if by.is_none() || paint.expr(of) || !cx.instance_args(of, &reads) {
                        return Err(Blocker::JointMount);
                    }
                    carriers.push(i);
                }
                match dof {
                    Some(Dof::Coupled { expr, .. }) => arith(expr)?,
                    Some(d @ Dof::Param { .. }) if reads.dof(d) => return Err(Blocker::FreeDof),
                    Some(Dof::Param { .. }) | None => {}
                }
                continue;
            }
            StmtKind::Named { tag: NamedTag::Part, value, .. } if {
                let base = rigid_poses(value).0;
                !paint.expr(base) && cx.instance_args(base, &reads)
            } =>
            {
                let (base, pipes) = rigid_poses(value);
                if reads.expr(base) {
                    carriers.push(i);
                }
                if pipes.into_iter().any(|e| reads.expr(e)) {
                    poses.push(i);
                }
                continue;
            }
            StmtKind::Attach { subject, to, by, at, roll, .. }
                if none([to.as_ref(), by.as_ref(), at.as_ref(), roll.as_ref(), None])
                    && !paint.expr(subject)
                    && cx.instance_args(subject, &reads) =>
            {
                if reads.expr(subject) {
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
            StmtKind::Animate { .. } | StmtKind::Sequence { .. } | StmtKind::Rangeset { .. } | StmtKind::Loadout { .. } => Blocker::Animate,
            StmtKind::Emit(_) | StmtKind::Def { .. } | StmtKind::Import { .. } | StmtKind::Shape { .. } => {
                Blocker::Other
            }
        };
        if reads.stmt(st) {
            return Err(blocker);
        }
    }
    let posed = poses.iter().filter_map(|i| match &body[*i].kind {
        StmtKind::Named { name, .. } => Some(name.clone()),
        _ => None,
    });
    if !poses.is_empty() && !place_unread(body, &posed.collect()) {
        return Err(Blocker::Geometry);
    }
    Ok(Reach { lets, reads, carriers, paints, poses })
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
            StmtKind::Let { .. } | StmtKind::Fn { .. } | StmtKind::Animate { .. } | StmtKind::Sequence { .. } | StmtKind::Rangeset { .. } | StmtKind::Loadout { .. }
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
        let Ok(_in) = crate::depth::stack_level() else { return PartReach::Parts };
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

/// A shape and its files without some of the statements.
pub struct Slim {
    pub body: Vec<Stmt>,
    pub program: Vec<Stmt>,
    /// The resolver of the caller, with the imported files that lost statements.
    pub resolver: Resolver,
    /// A param can change more than DOFs in the full shape, so it needs more than one
    /// comparison with a full compile.
    pub touches: bool,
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

/// Which statements of one shape body do its joints need? `reads` carries the params, and
/// `ports` holds the names that another shape can read from an instance.
///
/// It keeps each joint, each instance (its shape can hold joints) and all that these read,
/// directly or through another name. An `attach` goes with its subject. A `finish` and a
/// relief change no joint, so they stay only where one of `reads` is in them: the material
/// can refuse a value.
fn kept(body: &[Stmt], cx: &Decls<'_>, reads: &Reads, ports: &HashSet<String>) -> Vec<bool> {
    // the `let`s and the `fn`s that an instance comes through
    let through = holders(body, cx, false);
    let mut keep: Vec<bool> = body
        .iter()
        .map(|st| match &st.kind {
            StmtKind::Named { value: e, .. } | StmtKind::Attach { subject: e, .. } => cx.has_instance(e, &through),
            StmtKind::Finish { .. } | StmtKind::Break { .. } | StmtKind::Relief { .. } => reads.stmt(st),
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

/// A declaration at the top of a file: the file, and the name.
type Decl<'a> = (usize, &'a str);

/// A program and each file that it imports, directly or not.
struct Files<'a> {
    /// The program is the first one.
    nodes: Vec<&'a [Stmt]>,
    /// Alias -> the file, for the imports of each file.
    imports: Vec<HashMap<&'a str, usize>>,
    modules: Vec<Option<Rc<Module>>>,
    shapes: HashMap<Decl<'a>, &'a [Stmt]>,
    /// `shapes` for each file, by a name of any lifetime.
    by_file: Vec<HashMap<&'a str, &'a [Stmt]>>,
}

/// The modules of `program`, each one after the modules that it imports.
fn modules_of(
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &Resolver,
) -> (BTreeMap<String, Rc<Module>>, Vec<Rc<Module>>) {
    fn add(m: &Rc<Module>, out: &mut Vec<Rc<Module>>) {
        if !out.iter().any(|x| x.path == m.path) {
            m.imports.values().for_each(|c| add(c, out));
            out.push(m.clone());
        }
    }
    let top = crate::modules::Imports::load(program, base_dir, resolver).all().clone();
    let mut all = Vec::new();
    top.values().for_each(|m| add(m, &mut all));
    (top, all)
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

impl<'a> Files<'a> {
    fn of(program: &'a [Stmt], top: &'a BTreeMap<String, Rc<Module>>, all: &'a [Rc<Module>]) -> Files<'a> {
        let at = |m: &Rc<Module>| all.iter().position(|x| x.path == m.path).map(|i| i + 1);
        let aliases = |by: &'a BTreeMap<String, Rc<Module>>| -> HashMap<&'a str, usize> {
            by.iter().filter_map(|(a, m)| Some((a.as_str(), at(m)?))).collect()
        };
        let nodes: Vec<&[Stmt]> = std::iter::once(program).chain(all.iter().map(|m| m.nodes.as_slice())).collect();
        let by_file: Vec<HashMap<&str, &[Stmt]>> = nodes.iter().map(|file| shapes_of(file)).collect();
        let each = |(i, by): (usize, &HashMap<&'a str, &'a [Stmt]>)| -> Vec<_> {
            by.iter().map(|(n, b)| ((i, *n), *b)).collect()
        };
        let shapes = by_file.iter().enumerate().flat_map(each).collect();
        Files {
            nodes,
            imports: std::iter::once(aliases(top)).chain(all.iter().map(|m| aliases(&m.imports))).collect(),
            modules: std::iter::once(None).chain(all.iter().map(|m| Some(m.clone()))).collect(),
            shapes,
            by_file,
        }
    }

    /// What `e` names from the file `file`: `leg`, or `alias.leg`.
    fn named<'e>(&self, file: usize, e: &'e Expr) -> Option<Decl<'e>> {
        match &e.kind {
            ExprKind::Name(n) => Some((file, n)),
            ExprKind::Field(b, n) => match &b.kind {
                ExprKind::Name(a) => Some((*self.imports[file].get(a.as_str())?, n)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The key and the body of the shape that `e` names.
    fn shape(&self, file: usize, e: &Expr) -> Option<(Decl<'a>, &'a [Stmt])> {
        let (f, n) = self.named(file, e)?;
        self.find(f, n)
    }

    fn find(&self, file: usize, name: &str) -> Option<(Decl<'a>, &'a [Stmt])> {
        let (name, body) = self.by_file[file].get_key_value(name)?;
        Some(((file, *name), *body))
    }

    fn cx<'b>(&self, file: usize, body: &'b [Stmt]) -> Decls<'b>
    where
        'a: 'b,
    {
        Decls { body, program: self.nodes[file] }
    }

    fn ports(&self, body: &[Stmt]) -> HashSet<String> {
        let mut out = HashSet::new();
        body.iter().for_each(|st| port_names(st, &mut out));
        self.nodes.iter().flat_map(|n| n.iter()).for_each(|st| port_names(st, &mut out));
        out
    }

    /// The shape and its files with the statements that stay, `None` when no part goes.
    fn slim(
        &self,
        body: &[Stmt],
        keep: &[bool],
        whole: &HashSet<Decl<'a>>,
        inner: &HashMap<Decl<'a>, Vec<bool>>,
        touches: bool,
        resolver: &Resolver,
    ) -> Option<Slim> {
        let goes = |b: &[Stmt], k: &[bool]| b.iter().zip(k).any(|(st, k)| !k && is_part(st));
        let slim: HashMap<Decl, Vec<Stmt>> = inner
            .iter()
            .filter(|(key, k)| !whole.contains(*key) && goes(self.shapes[*key], k))
            .map(|(key, k)| (*key, with_a_part(self.shapes[key], cut(self.shapes[key], k))))
            .collect();
        if slim.is_empty() && !goes(body, keep) {
            return None;
        }
        let file = |i: usize| -> Vec<Stmt> {
            let each = self.nodes[i].iter().map(|st| match &st.kind {
                StmtKind::Shape { name, .. } if slim.contains_key(&(i, name.as_str())) => {
                    let body = slim[&(i, name.as_str())].clone();
                    StmtKind::Shape { name: name.clone(), body }.spanned(st.span)
                }
                _ => st.clone(),
            });
            each.collect()
        };
        let mut resolver = resolver.clone();
        if slim.keys().any(|k| k.0 > 0) {
            // each module stands after the ones that it imports
            let mut new: HashMap<PathBuf, Rc<Module>> = HashMap::new();
            for (i, m) in self.modules.iter().enumerate().filter_map(|(i, m)| Some((i, m.as_ref()?))) {
                let child = |(a, c): (&String, &Rc<Module>)| (a.clone(), new[&c.path].clone());
                let module = Module {
                    path: m.path.clone(),
                    nodes: file(i),
                    src: m.src.clone(),
                    imports: m.imports.iter().map(child).collect(),
                    picks: m.picks.clone(),
                };
                new.insert(m.path.clone(), Rc::new(module));
            }
            resolver.prepared.extend(new);
        }
        Some(Slim { body: cut(body, keep), program: file(0), resolver, touches })
    }
}

/// A shape and its files without the statements that no joint needs, for a compile that is
/// read for its joint rests alone. `None` when no part goes: then the full shape is the one
/// to compile.
///
/// The other shapes lose their statements too, also those of an import, because an instance
/// is read for its joints and its ports. A shape stays complete where a statement that stays
/// reads the geometry of an instance ([`Whole`]).
///
/// This reads names and does not resolve them, so the caller must compare some rests with
/// those of a full compile.
pub fn joints_only(
    body: &[Stmt],
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &Resolver,
    params: &[&str],
) -> Option<Slim> {
    let set: HashSet<String> = params.iter().map(|p| p.to_string()).collect();
    if params.iter().any(|p| body.iter().filter(|st| declares(st, p)).count() != 1) {
        return None;
    }
    let (top, all) = modules_of(program, base_dir, resolver);
    let files = Files::of(program, &top, &all);
    let taint = tainted_params(body, &files, &set);
    let ports = files.ports(body);
    let none = HashSet::new();
    let keep = kept(body, &files.cx(0, body), &Reads::of(body, set.clone()), &none);
    let mut whole = Whole { files: &files, names: HashSet::new() };
    whole.body(0, body, &keep);
    let mut inner = HashMap::new();
    for (key, b) in &files.shapes {
        let k = kept(b, &files.cx(key.0, b), &Reads::of(b, taint.get(key).unwrap_or(&none).clone()), &ports);
        whole.body(key.0, b, &k);
        inner.insert(*key, k);
    }
    let moves = |r: Result<Reach, Blocker>| r.map_or(true, |r| !r.poses.is_empty());
    let touches = moves(dof_only(body, program, params))
        || taint.iter().filter(|(_, p)| !p.is_empty()).any(|(key, p)| {
            let p: Vec<&str> = p.iter().map(String::as_str).collect();
            moves(dof_only(files.shapes[key], files.nodes[key.0], &p))
        });
    files.slim(body, &keep, &whole.names, &inner, touches, resolver)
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
    files: &Files<'p>,
    params: &HashSet<String>,
) -> HashMap<Decl<'p>, HashSet<String>> {
    let mut out: HashMap<Decl<'p>, HashSet<String>> = HashMap::new();
    let mut todo: Vec<(usize, &[Stmt], HashSet<String>)> = vec![(0, body, params.clone())];
    while let Some((file, body, params)) = todo.pop() {
        // each name that a statement binds from one of them, whatever it is
        let mut names = Reads::of(body, params).all();
        loop {
            let before = names.len();
            for st in body {
                let bound = match &st.kind {
                    // the default of a param can read another param
                    StmtKind::Named { name, .. } | StmtKind::Fn { name, .. } | StmtKind::Param { name, .. } => name,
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
            names = Reads::of(body, names).all();
            if names.len() == before {
                break;
            }
        }
        let mut each = |e: &Expr| {
            let ExprKind::Call { head, pos, named } = &e.kind else { return };
            let Some((key, inner)) = files.shape(file, head) else { return };
            let own: Vec<&String> = inner
                .iter()
                .filter_map(|st| match &st.kind {
                    StmtKind::Param { name, .. } => Some(name),
                    _ => None,
                })
                .collect();
            let set = out.entry(key).or_default();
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
                todo.push((key.0, inner, set.clone()));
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
struct Whole<'f, 'a> {
    files: &'f Files<'a>,
    names: HashSet<Decl<'a>>,
}

/// A body, its file, and the names in it that hold an instance.
struct At<'b> {
    file: usize,
    cx: Decls<'b>,
    through: HashSet<String>,
}

impl<'a> Whole<'_, 'a> {
    fn at<'b>(&self, file: usize, body: &'b [Stmt]) -> At<'b>
    where
        'a: 'b,
    {
        let cx = self.files.cx(file, body);
        At { file, through: holders(body, &cx, true), cx }
    }

    fn body(&mut self, file: usize, body: &[Stmt], keep: &[bool]) {
        let at = self.at(file, body);
        for (st, _) in body.iter().zip(keep).filter(|(_, k)| **k) {
            match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, value, .. } => self.placed(value, &at),
                StmtKind::Attach { subject, by: Some(by), to, at: place, roll, .. } => {
                    self.seated(subject, &at);
                    std::iter::once(by).chain(to).chain(place).chain(roll).for_each(|e| self.read(e, &at));
                }
                StmtKind::Joint { of, on, to, by, dof, .. } => {
                    self.seated(of, &at);
                    // `on` names a joint or the part that it moves
                    let _ = on;
                    to.iter().chain(by).for_each(|e| self.read(e, &at));
                    if let Some(Dof::Coupled { expr, .. }) = dof {
                        self.read(expr, &at);
                    }
                }
                StmtKind::Finish { material, inside, .. } => {
                    material.iter().chain(inside).for_each(|e| self.read(e, &at));
                }
                // Its reader says what it needs of the instance: `read` looks through the name.
                StmtKind::Let { value, .. } if at.cx.has_instance(value, &at.through) => {}
                _ => stmt_exprs(st, &mut |e| self.read(e, &at)),
            }
        }
    }

    /// The instances that a statement moves as one body stay complete. `moves` holds the
    /// names whose value a param can change. An argument alone moves no instance.
    fn moved<'b>(&mut self, file: usize, body: &'b [Stmt], keep: &[bool], moves: &HashSet<String>) {
        let at = self.at(file, body);
        let args = Reads { names: moves.clone(), fns: moves.clone() };
        // the value behind a name: of a part, and of a `let`
        let own = |mut e: &'b Expr| {
            for _ in 0..8 {
                let ExprKind::Name(n) = &e.kind else { break };
                let part = body.iter().find_map(|st| match &st.kind {
                    StmtKind::Named { name, value, .. } if name == n => Some(value),
                    _ => None,
                });
                match part.or_else(|| held(body, n)) {
                    Some(v) => e = v,
                    None => break,
                }
            }
            e
        };
        for (st, _) in body.iter().zip(keep).filter(|(_, k)| **k) {
            let (subject, rest) = match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, value, .. } => (value, Vec::new()),
                StmtKind::Attach { subject, to, by, at: place, roll, .. } => {
                    (subject, to.iter().chain(by).chain(place).chain(roll).collect())
                }
                StmtKind::Joint { of, to, by, .. } => (of, to.iter().chain(by).collect()),
                _ => continue,
            };
            let value = own(subject);
            let still = at.cx.instance_args(value, &args) && !rest.into_iter().any(|e: &Expr| reads(e, moves));
            if at.cx.has_instance(value, &at.through) && !still {
                self.read(subject, &at);
                each_expr(value, &mut |x| {
                    if matches!(&x.kind, ExprKind::Name(n) if at.cx.names_shape(x) || at.through.contains(n)) {
                        self.read(x, &at);
                    }
                });
            }
        }
    }

    fn seated(&mut self, e: &Expr, at: &At<'_>) {
        if !matches!(&e.kind, ExprKind::Name(_)) {
            self.placed(e, at);
        }
    }

    /// `e` is the value of a part.
    fn placed(&mut self, e: &Expr, at: &At<'_>) {
        match &e.kind {
            _ if !at.cx.has_instance(e, &at.through) => {}
            ExprKind::Pipe(l, r) => {
                self.read(r, at);
                if pose_word(r).is_some() { self.placed(l, at) } else { self.read(l, at) }
            }
            ExprKind::Call { head, pos, named } if at.cx.names_shape(head) => {
                pos.iter().chain(named.iter().map(|(_, x)| x)).for_each(|x| self.read(x, at));
            }
            ExprKind::Name(_) if at.cx.names_shape(e) => {}
            // `let left = arm() |> scale((-1, 1, 1))`, and then `part l = left`
            ExprKind::Name(n) if held(at.cx.body, n).is_some() => {
                held(at.cx.body, n).into_iter().for_each(|v| self.placed(v, at))
            }
            ExprKind::Clause { word, head, arg } if word == "of" => {
                self.read(head, at);
                match &arg.kind {
                    ExprKind::List(items) => items.iter().for_each(|x| self.placed(x, at)),
                    ExprKind::Closure { body, .. } => {
                        for st in &body.locals {
                            stmt_exprs(st, &mut |x| self.read(x, at));
                        }
                        self.placed(&body.result, at);
                    }
                    _ => self.read(arg, at),
                }
            }
            _ => self.read(e, at),
        }
    }

    /// `e` reads the value of each instance in it, but for `part.port`.
    fn read(&mut self, e: &Expr, at: &At<'_>) {
        if let ExprKind::Field(b, _) = &e.kind {
            let mut base = b;
            while let ExprKind::Field(b, _) = &base.kind {
                base = b;
            }
            // the member of an import is a value, and the member of an instance is a port
            let member = self.files.named(at.file, e).is_some();
            if !member && matches!(&base.kind, ExprKind::Name(n) if at.through.contains(n)) {
                return;
            }
        }
        match self.files.named(at.file, e) {
            Some((f, n)) if f != at.file => self.reach(vec![(f, n.to_string())]),
            Some((_, n)) if at.through.contains(n) => {
                // the shapes behind a name of this body
                let (mut todo, mut seen) = (vec![n.to_string()], HashSet::new());
                while let Some(n) = todo.pop() {
                    if !seen.insert(n.clone()) {
                        continue;
                    }
                    let mut own = at.cx.body.iter().filter(|st| declares(st, &n)).peekable();
                    if own.peek().is_none() {
                        self.reach(vec![(at.file, n)]);
                        continue;
                    }
                    let mut refs = Vec::new();
                    own.for_each(|st| self.refs(at.file, st, &mut refs));
                    let (here, there): (Vec<_>, Vec<_>) = refs.into_iter().partition(|r| r.0 == at.file);
                    self.reach(there);
                    todo.extend(here.into_iter().map(|r| r.1));
                }
            }
            Some((f, n)) if self.files.find(f, n).is_some() => self.reach(vec![(f, n.to_string())]),
            _ => kids(e, &mut |x| self.read(x, at)),
        }
    }

    /// Each name that `st` reads, as a declaration at the top of a file.
    fn refs(&self, file: usize, st: &Stmt, out: &mut Vec<(usize, String)>) {
        stmt_exprs(st, &mut |e| {
            each_expr(e, &mut |x| {
                out.extend(self.files.named(file, x).map(|(f, n)| (f, n.to_string())));
            });
        });
    }

    /// Each shape that `todo` reaches stays complete.
    fn reach(&mut self, mut todo: Vec<(usize, String)>) {
        let mut seen: HashSet<(usize, String)> = HashSet::new();
        while let Some((f, n)) = todo.pop() {
            if !seen.insert((f, n.clone())) {
                continue;
            }
            if let Some((key, body)) = self.files.find(f, &n) {
                if self.names.insert(key) {
                    body.iter().for_each(|st| self.refs(f, st, &mut todo));
                }
                continue;
            }
            self.files.nodes[f].iter().filter(|st| declares(st, &n)).for_each(|st| self.refs(f, st, &mut todo));
        }
    }
}

/// A shape and its files without the parts that `params` cannot reach, for a compile that is
/// read for what the params do to the parts. `None` when no part goes.
///
/// Another shape loses its parts in the same way, for the params of it that an argument
/// reaches. It stays complete where a statement reads the geometry of its instance, and
/// where `params` move the instance itself ([`Whole`]): then each part of it moves.
///
/// This reads names and does not resolve them, so the caller must compare some results
/// with those of a full compile.
pub fn parts_only(
    body: &[Stmt],
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &Resolver,
    params: &[&str],
) -> Option<Slim> {
    // no name of `body` shows what the clock of an instance moves
    if params.iter().any(|p| crate::vocab::is_clock_name(p)) {
        return None;
    }
    let params: HashSet<String> = params.iter().map(|p| p.to_string()).collect();
    let (top, all) = modules_of(program, base_dir, resolver);
    let files = Files::of(program, &top, &all);
    let taint = tainted_params(body, &files, &params);
    let ports = files.ports(body);
    let none = HashSet::new();
    let mut whole = Whole { files: &files, names: HashSet::new() };
    let (keep, moves) = reached(body, &params, &none);
    whole.body(0, body, &keep);
    whole.moved(0, body, &keep, &moves);
    let mut inner = HashMap::new();
    for (key, b) in &files.shapes {
        let (keep, moves) = reached(b, taint.get(key).unwrap_or(&none), &ports);
        whole.body(key.0, b, &keep);
        whole.moved(key.0, b, &keep, &moves);
        inner.insert(*key, keep);
    }
    files.slim(body, &keep, &whole.names, &inner, true, resolver)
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

fn dof_exprs(d: &Dof) -> Vec<&Expr> {
    match d {
        Dof::Coupled { expr, .. } => vec![expr],
        Dof::Param { domain, rest, .. } => {
            let bounds = match domain {
                Some(Domain::Range(e)) => std::slice::from_ref(e),
                Some(Domain::Choice(es)) => es.as_slice(),
                None => &[],
            };
            bounds.iter().chain(rest).collect()
        }
    }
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
        StmtKind::Sequence { .. } => {}
        StmtKind::Rangeset { axes, .. } | StmtKind::Loadout { entries: axes, .. } => axes.iter().flat_map(crate::ast::RangesetAxis::exprs).for_each(f),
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
pub(crate) fn words(e: &Expr, out: &mut HashSet<String>) {
    each_expr(e, &mut |x| {
        if let ExprKind::Str(s) | ExprKind::Sort(s) | ExprKind::Name(s) = &x.kind {
            out.insert(s.clone());
        }
    });
}

/// The `let`s of a stamp block that read one of `names`, or call one, added to `names`.
fn block_reach(locals: &[Stmt], names: &mut HashSet<String>) {
    for st in locals {
        if let StmtKind::Let { name, value, .. } = &st.kind {
            if reads(value, names) {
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
    /// Is `e` arithmetic where it reads the params? That is `+ - * /`, a sign, an angle unit,
    /// a vector and its component, a block of `let`s, the builtins that read their arguments
    /// and nothing else, and the `fn`s whose bodies are the same. A comparison is not. It can
    /// refuse a value (`exactnum`), and no DOF needs one.
    ///
    /// What reads no param is the same at each value, whatever it is. A part that a param
    /// moves is no exception, because nothing may read its place ([`place_unread`]).
    ///
    /// `open` holds the `fn`s around `e`: a recursive `fn` is not arithmetic.
    fn arithmetic(&self, e: &Expr, reads: &Reads, open: &mut Vec<String>) -> bool {
        if !reads.expr(e) {
            return true;
        }
        let Ok(_in) = crate::depth::stack_level() else { return false };
        match &e.kind {
            ExprKind::Num(_) | ExprKind::Name(_) => true,
            ExprKind::Unary(op, x) => {
                matches!(op.as_str(), "-" | "neg" | "√" | "°" | "◌") && self.arithmetic(x, reads, open)
            }
            ExprKind::Bin(op, l, r) => {
                matches!(op.as_str(), "+" | "-" | "*" | "/")
                    && self.arithmetic(l, reads, open)
                    && self.arithmetic(r, reads, open)
            }
            ExprKind::Vec(items) => items.iter().all(|x| self.arithmetic(x, reads, open)),
            ExprKind::Field(v, n) => matches!(n.as_str(), "x" | "y" | "z") && self.arithmetic(v, reads, open),
            ExprKind::Closure { params, body } if params.is_empty() => {
                let Block { locals, result } = body.as_ref();
                let mut inner = reads.clone();
                for st in locals {
                    if !matches!(&st.kind, StmtKind::Let { value, .. } if self.arithmetic(value, &inner, open)) {
                        return false;
                    }
                    inner.block(std::slice::from_ref(st));
                }
                self.arithmetic(result, &inner, open)
            }
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(h) = &head.kind else { return false };
                if !pos.iter().chain(named.iter().map(|(_, x)| x)).all(|x| self.arithmetic(x, reads, open)) {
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
                let StmtKind::Fn { params, body: fn_body, .. } = &decl.kind else { return false };
                if open.contains(h) {
                    return false;
                }
                // an argument can bring a param into the body
                let mut inner = reads.clone();
                inner.names.extend(params.iter().map(|(p, _)| p.clone()));
                open.push(h.clone());
                let ok = self.arithmetic(fn_body, &inner, open);
                open.pop();
                ok
            }
            _ => false,
        }
    }

    /// Does `e` read the params in the arguments of an instance and nowhere else? `e`
    /// is a part value: `sub(args)`, a pipe from it, or a stamp `… of { … }` of it.
    /// The harvest of the compile takes the same forms (`compile::instance_of`,
    /// `compile::combinator_of`), and it confirms each statement that it harvests.
    fn instance_args(&self, e: &Expr, reads: &Reads) -> bool {
        if !reads.expr(e) {
            return true;
        }
        match &e.kind {
            ExprKind::Pipe(l, r) => !reads.expr(r) && self.instance_args(l, reads),
            ExprKind::Clause { word, head, arg } if word == "of" && !reads.expr(head) => match &arg.kind {
                ExprKind::List(items) => items.iter().all(|x| self.instance_args(x, reads)),
                ExprKind::Closure { params, body } => {
                    let Block { locals, result } = body.as_ref();
                    // Each local name is new, and no `let` reads itself or a later
                    // one. A second meaning of a name inside the block is not
                    // decided here.
                    let mut unbound: HashSet<String> = HashSet::new();
                    for (n, _) in params {
                        if reads.names.contains(n) || !unbound.insert(n.clone()) {
                            return false;
                        }
                    }
                    for st in locals {
                        let StmtKind::Let { name, .. } = &st.kind else { return false };
                        if reads.names.contains(name) || !unbound.insert(name.clone()) {
                            return false;
                        }
                    }
                    for (n, _) in params {
                        unbound.remove(n);
                    }
                    let mut inner = reads.clone();
                    for st in locals {
                        let StmtKind::Let { name, value, .. } = &st.kind else { return false };
                        if expr_mentions(value, &unbound)
                            || !self.arithmetic(value, &inner, &mut Vec::new())
                        {
                            return false;
                        }
                        unbound.remove(name);
                        inner.block(std::slice::from_ref(st));
                    }
                    self.instance_args(result, &inner)
                }
                _ => false,
            },
            ExprKind::Call { head, pos, named } => {
                self.names_shape(head)
                    && !reads.expr(head)
                    && pos
                        .iter()
                        .chain(named.iter().map(|(_, x)| x))
                        .all(|x| self.arithmetic(x, reads, &mut Vec::new()))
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
                if self.program.iter().any(|st| matches!(&st.kind, StmtKind::Import { alias, path }
                    if *a == alias_of(alias.as_deref(), path)))),
            _ => false,
        }
    }
}

/// The value of the one `let` with this name, where nothing else declares it.
fn held<'b>(body: &'b [Stmt], name: &str) -> Option<&'b Expr> {
    let mut own = body.iter().filter(|st| declares(st, name));
    match (own.next().map(|st| &st.kind), own.next()) {
        (Some(StmtKind::Let { value, .. }), None) => Some(value),
        _ => None,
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
        | StmtKind::Animate { .. }
        | StmtKind::Sequence { .. } | StmtKind::Rangeset { .. } | StmtKind::Loadout { .. } => false,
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
        StmtKind::Import { .. } | StmtKind::Sequence { .. } => false,
        StmtKind::Rangeset { axes, .. } | StmtKind::Loadout { entries: axes, .. } => axes.iter().flat_map(crate::ast::RangesetAxis::exprs).any(e),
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
