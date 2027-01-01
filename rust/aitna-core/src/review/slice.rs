//! The part of a program that reads the frame law, for the compiles of `W-FRAME-JUMP`.
//!
//! The rule asks one model at up to a hundred values of its params. Most of a model makes no
//! frame, and most frames read no param. So [`Slices::reads`] compiles only the statements that
//! can read the law AND that one of the changed params reaches, with all that they need. The
//! other reads are those of the full model at rest.
//!
//! [`Scope::site`] is the list of the places that read the law, one for each `note` of
//! [`crate::frame_reads`]. The slice is a static read of names, and a doubt keeps a statement.
//! It resolves no scope, so each slice is compiled at rest first. Where its reads are not reads
//! of the full model, the full model answers.
//!
//! One thing differs from the full model: a value at which only a statement outside the slice
//! does not build gives an answer here. For example, a `param` feeds a frame and also a part with a
//! narrower domain. The caller builds the full model before such an answer becomes a row.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::dof_reach::{each_expr, stmt_exprs, words};
use crate::frame_reads::Read;
use crate::modules::Module;

use super::coverage::Motion;

type Names = HashSet<String>;

fn declared(st: &Stmt) -> Option<&str> {
    match &st.kind {
        StmtKind::Named { name, .. }
        | StmtKind::Let { name, .. }
        | StmtKind::Def { name, .. }
        | StmtKind::Fn { name, .. }
        | StmtKind::Param { name, .. }
        | StmtKind::Joint { name, .. }
        | StmtKind::Shape { name, .. } => Some(name),
        _ => None,
    }
}

fn is_part(st: &Stmt) -> bool {
    matches!(&st.kind, StmtKind::Named { tag: NamedTag::Part, .. })
}

fn stmt_words(st: &Stmt) -> Names {
    let mut out = Names::new();
    stmt_exprs(st, &mut |e| words(e, &mut out));
    out
}

/// The subject that a statement seats, moves or marks.
fn subject(st: &Stmt) -> Option<&Expr> {
    match &st.kind {
        StmtKind::Attach { subject: e, .. }
        | StmtKind::Joint { of: e, .. }
        | StmtKind::Relief { subject: e, .. }
        | StmtKind::Finish { subject: e, .. } => Some(e),
        _ => None,
    }
}

/// The names of the closures, the `fn`s and the blocks. One of them can hide a declaration.
fn hidden(stmts: &[Stmt], out: &mut Names) {
    for st in stmts {
        match &st.kind {
            StmtKind::Fn { params, .. } => out.extend(params.iter().map(|p| p.0.clone())),
            StmtKind::Shape { body, .. } => hidden(body, out),
            _ => {}
        }
        if matches!(st.kind, StmtKind::Shape { .. }) {
            continue;
        }
        stmt_exprs(st, &mut |e| {
            each_expr(e, &mut |x| {
                if let ExprKind::Closure { params, body } = &x.kind {
                    out.extend(params.iter().map(|p| p.0.clone()));
                    out.extend(body.locals.iter().filter_map(declared).map(str::to_string));
                }
            })
        });
    }
}

/// The shapes that a file can call, `leg` or `lib.leg`: `None` for a shape that never reads the law,
/// else the params that can change what it reads.
type Shapes = HashMap<String, Option<Names>>;

fn shape_key(head: &Expr) -> Option<String> {
    match &head.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Field(of, n) => match &of.kind {
            ExprKind::Name(a) => Some(format!("{a}.{n}")),
            _ => None,
        },
        _ => None,
    }
}

/// The declarations that the names of one body can mean.
struct Scope<'a> {
    body: &'a [Stmt],
    file: &'a [Stmt],
    hidden: &'a Names,
    shapes: &'a Shapes,
}

impl<'a> Scope<'a> {
    fn decls(&self) -> impl Iterator<Item = &'a Stmt> {
        let value = |st: &&Stmt| !matches!(st.kind, StmtKind::Shape { .. });
        self.body.iter().chain(self.file.iter().filter(value))
    }

    /// The one value that a name means, through `let`s, or the expression itself.
    fn value<'e>(&self, e: &'e Expr) -> Option<&'e Expr>
    where
        'a: 'e,
    {
        let mut e = e;
        for _ in 0..8 {
            let ExprKind::Name(n) = &e.kind else { return Some(e) };
            if self.hidden.contains(n) {
                return None;
            }
            let mut found = self.decls().filter(|st| declared(st) == Some(n));
            let (Some(st), None) = (found.next(), found.next()) else { return None };
            let (StmtKind::Let { value, .. } | StmtKind::Def { value, .. } | StmtKind::Named { value, .. }) =
                &st.kind
            else {
                return None;
            };
            e = value;
        }
        None
    }

    /// The head of the call that `e` means.
    fn head<'e>(&self, e: &'e Expr) -> Option<&'e str>
    where
        'a: 'e,
    {
        let ExprKind::Call { head, .. } = &self.value(e)?.kind else { return None };
        let ExprKind::Name(head) = &head.kind else { return None };
        Some(head)
    }

    /// Can this expression, without those inside it, read the frame law?
    fn site(&self, e: &Expr) -> bool {
        let states_up = |named: &[(String, Expr)]| named.iter().any(|(k, _)| k == "up");
        match &e.kind {
            ExprKind::Call { head, pos, named } => match &head.kind {
                ExprKind::Name(h) if h == "pivot" || h == "bend" => true,
                ExprKind::Name(h) if h == "frame" => !states_up(named),
                ExprKind::Name(h) if h == "sweep" => {
                    let profile = pos.first().or(named.iter().find(|(k, _)| k == "profile").map(|(_, v)| v));
                    let round = profile.and_then(|p| self.head(p)).is_some_and(|h| matches!(h, "disc" | "annulus"));
                    states_up(named) || !round
                }
                _ => false,
            },
            ExprKind::Clause { word, head, .. } if word == "along" => {
                let mut head = head;
                while let ExprKind::Clause { head: inner, .. } = &head.kind {
                    head = inner;
                }
                match &head.kind {
                    ExprKind::Call { head, named, .. } => {
                        !matches!(&head.kind, ExprKind::Name(h) if h == "sweep") && !states_up(named)
                    }
                    _ => true,
                }
            }
            // `path @ 0.5` reads the law. A pair is a place of a face, and a face has its own axes.
            ExprKind::At(base, at) => match &at.kind {
                ExprKind::Vec(_) => false,
                ExprKind::Name(n) if n == "center" || n == "axis" => false,
                _ => {
                    let face = |e: &Expr| matches!(&e.kind, ExprKind::Clause { word, .. } if word == "on");
                    !self.value(base).is_some_and(face)
                }
            },
            _ => false,
        }
    }

    /// The words of `e`. A shape that it calls gives its own name only with `reads`, and only when
    /// it can read the law. Without `reads`, an argument that no read of the shape needs is left out.
    fn gist(&self, e: &Expr, reads: bool, out: &mut Names) {
        let mut kids = Vec::new();
        crate::sem::expr_children(e, &mut kids);
        match &e.kind {
            ExprKind::Str(s) | ExprKind::Sort(s) | ExprKind::Name(s) => {
                out.insert(s.clone());
            }
            ExprKind::Call { head, pos, named } => {
                match shape_key(head).filter(|_| pos.is_empty()).and_then(|k| self.shapes.get_key_value(&k)) {
                    Some((key, Some(_))) if reads => {
                        out.insert(key.clone());
                    }
                    Some((_, needs)) if !reads => {
                        let needed = |k: &str| needs.as_ref().is_some_and(|n| n.contains(k));
                        kids = named.iter().filter(|(k, _)| needed(k)).map(|(_, v)| v).collect();
                    }
                    Some(_) => {}
                    None => self.gist(head, reads, out),
                }
            }
            _ => {}
        }
        kids.into_iter().for_each(|k| self.gist(k, reads, out));
    }

    /// The words of a statement that reads the law, for the question which params change the reads.
    fn asks(&self, st: &Stmt, readers: &Names) -> Names {
        let mut called = Names::new();
        stmt_exprs(st, &mut |e| self.gist(e, true, &mut called));
        let inside = |w: &String| self.shapes.contains_key(w) || !readers.contains(w);
        if self.has_site(st) || !called.iter().all(inside) {
            return stmt_words(st);
        }
        let mut out = Names::new();
        stmt_exprs(st, &mut |e| self.gist(e, false, &mut out));
        out
    }

    /// Can this statement read the law?
    fn reads(&self, st: &Stmt, readers: &Names) -> bool {
        let mut called = Names::new();
        stmt_exprs(st, &mut |e| self.gist(e, true, &mut called));
        self.has_site(st) || called.iter().any(|w| readers.contains(w))
    }

    fn has_site(&self, st: &Stmt) -> bool {
        let mut yes = false;
        stmt_exprs(st, &mut |e| each_expr(e, &mut |x| yes |= self.site(x)));
        yes
    }

    fn expr_reads(&self, e: &Expr, readers: &Names) -> bool {
        let (mut yes, mut called) = (false, Names::new());
        each_expr(e, &mut |x| yes |= self.site(x));
        self.gist(e, true, &mut called);
        yes || called.iter().any(|w| readers.contains(w))
    }

    /// The names whose value can read the law. A part is none of them: its own statement gives its
    /// reads, and a second evaluation of its value gives the same reads again. `opaque` holds the imports that nobody looked into.
    fn readers(&self, opaque: &Names) -> Names {
        let mut out = opaque.clone();
        out.extend(self.shapes.iter().filter(|(_, n)| n.is_some()).map(|(k, _)| k.clone()));
        let decls: Vec<(&str, bool, Names)> =
            (self.decls().filter(|st| !is_part(st)))
                .filter_map(|st| {
                    let mut called = Names::new();
                    stmt_exprs(st, &mut |e| self.gist(e, true, &mut called));
                    Some((declared(st)?, self.has_site(st), called))
                })
                .collect();
        loop {
            let before = out.len();
            for (name, site, words) in &decls {
                if *site || words.iter().any(|w| out.contains(w)) {
                    out.insert(name.to_string());
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// The statements that `seeds` need, and all the names that these read.
    /// `ports` holds the names that something outside this body reads.
    fn need(&self, seeds: &[bool], ports: &Names) -> (Vec<bool>, Names) {
        self.need_from(seeds, self.body.iter().map(stmt_words).collect(), ports)
    }

    /// [`Scope::need`] with these words for each statement.
    fn need_from(&self, seeds: &[bool], words: Vec<Names>, ports: &Names) -> (Vec<bool>, Names) {
        let file: Vec<(&str, Names)> = self
            .file
            .iter()
            .filter(|st| !matches!(st.kind, StmtKind::Shape { .. }))
            .filter_map(|st| Some((declared(st)?, stmt_words(st))))
            .collect();
        let deep = |i: usize| {
            let mut out = words[i].clone();
            loop {
                let before = out.len();
                for (k, st) in self.body.iter().enumerate() {
                    if declared(st).is_some_and(|n| out.contains(n)) {
                        out.extend(words[k].iter().cloned());
                    }
                }
                if out.len() == before {
                    return out;
                }
            }
        };
        let marks: Vec<(usize, Names)> = (self.body.iter().enumerate())
            .filter(|(_, st)| matches!(st.kind, StmtKind::Relief { .. }))
            .map(|(i, _)| (i, deep(i)))
            .collect();
        let mut keep = seeds.to_vec();
        let mut names = ports.clone();
        loop {
            let before = (keep.clone(), names.len());
            for i in (0..keep.len()).filter(|&i| before.0[i]) {
                names.extend(words[i].iter().cloned());
            }
            for (name, words) in &file {
                if names.contains(*name) {
                    names.extend(words.iter().cloned());
                }
            }
            for (i, st) in self.body.iter().enumerate() {
                keep[i] |= declared(st).is_some_and(|n| names.contains(n));
                // what seats a part belongs to it, where something reads the part
                if let StmtKind::Attach { subject: e, .. } | StmtKind::Joint { of: e, .. } = &st.kind {
                    let mut of = Names::new();
                    crate::dof_reach::words(e, &mut of);
                    keep[i] |= self.read_part(&names, &of);
                }
            }
            for (i, of) in &marks {
                keep[*i] |= self.read_part(&names, of);
            }
            if keep == before.0 && names.len() == before.1 {
                return (keep, names);
            }
        }
    }

    /// The names that can change what the statement `i` reads of the law.
    fn reached(&self, i: usize, readers: &Names) -> Names {
        let mut one = vec![false; self.body.len()];
        one[i] = true;
        let mut words: Vec<Names> = self.body.iter().map(stmt_words).collect();
        words[i] = self.asks(&self.body[i], readers);
        self.need_from(&one, words, &Names::new()).1
    }

    /// Does one of `of` mean a part that `names` reads?
    fn read_part(&self, names: &Names, of: &Names) -> bool {
        let read = |st: &Stmt| is_part(st) && declared(st).is_some_and(|n| of.contains(n) && names.contains(n));
        self.body.iter().any(read)
    }

    /// `e` without the members of a `group([…])` that read no frame.
    fn thin(&self, e: &Expr, readers: &Names) -> Expr {
        let kind = match &e.kind {
            ExprKind::Pipe(l, r) => {
                let posed = matches!(&r.kind, ExprKind::Call { head, .. }
                    if matches!(&head.kind, ExprKind::Name(h) if matches!(h.as_str(), "move" | "rotx" | "roty" | "rotz" | "scale")));
                if !posed {
                    return e.clone();
                }
                ExprKind::Pipe(Box::new(self.thin(l, readers)), r.clone())
            }
            ExprKind::Call { head, pos, named } if matches!(&head.kind, ExprKind::Name(h) if h == "group") => {
                let [list] = &pos[..] else { return e.clone() };
                let ExprKind::List(items) = &list.kind else { return e.clone() };
                let items = items.iter().filter(|x| self.expr_reads(x, readers)).map(|x| self.thin(x, readers)).collect();
                let pos = vec![Expr { kind: ExprKind::List(items), ..list.clone() }];
                ExprKind::Call { head: head.clone(), pos, named: named.clone() }
            }
            _ => return e.clone(),
        };
        Expr { kind, ..e.clone() }
    }

    /// The statements that stay, and `names` as [`Scope::need`] gives them.
    fn slice(&self, seeds: &[bool], readers: &Names, ports: &Names) -> (Vec<bool>, Vec<Stmt>) {
        let (keep, names) = self.need(seeds, ports);
        let body = (self.body.iter().zip(&keep))
            .filter(|(st, k)| **k || value(st))
            .map(|(st, _)| match &st.kind {
                // nothing reads the value of this part
                StmtKind::Named { tag: tag @ NamedTag::Part, name, value } if !names.contains(name) => {
                    let value = self.thin(value, readers);
                    Stmt { kind: StmtKind::Named { tag: *tag, name: name.clone(), value }, span: st.span }
                }
                _ => st.clone(),
            })
            .collect();
        (keep, body)
    }
}

/// The file, where each shape has lost the statements that no read of the law needs. A shape loses
/// parts only where no value reads one of its copies, for example `legs @ center`.
fn trimmed(program: &[Stmt], hidden: &Names, calls: &Calls) -> Vec<Stmt> {
    let shapes: Vec<(&str, Scope<'_>, Names)> = (program.iter())
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => {
                let scope = Scope { body, file: program, hidden, shapes: &calls.shapes };
                let readers = scope.readers(&calls.opaque);
                Some((name.as_str(), scope, readers))
            }
            _ => None,
        })
        .collect();
    let (mut ports, mut whole) = (Names::new(), Names::new());
    loop {
        // the statements that stay, and what they read of the shapes that they call
        let kept: Vec<(Vec<bool>, Vec<Stmt>)> = shapes
            .iter()
            .map(|(name, scope, readers)| {
                if whole.contains(*name) {
                    return (vec![true; scope.body.len()], scope.body.to_vec());
                }
                scope.slice(&scope.body.iter().map(|st| scope.reads(st, readers)).collect::<Vec<_>>(), readers, &ports)
            })
            .collect();
        let mut stay: Vec<&Stmt> = program.iter().filter(|st| value(st)).collect();
        for ((_, scope, _), (keep, _)) in shapes.iter().zip(&kept) {
            stay.extend(scope.body.iter().zip(keep).filter(|(st, k)| **k || value(st)).map(|(st, _)| st));
        }
        let before = (ports.len(), whole.len());
        let mut read = Names::new();
        for st in &stay {
            let seat = subject(st).map(|e| e.span);
            stmt_exprs(st, &mut |e| {
                words(e, &mut ports);
                each_expr(e, &mut |x| {
                    if let ExprKind::Field(_, port) = &x.kind {
                        ports.insert(port.clone());
                    }
                });
                if !(matches!(e.kind, ExprKind::Name(_)) && Some(e.span) == seat) {
                    words(e, &mut read);
                }
            });
        }
        for st in &stay {
            if !(is_part(st) && declared(st).is_some_and(|n| !read.contains(n))) {
                whole.extend(stmt_words(st));
            }
        }
        if (ports.len(), whole.len()) != before {
            continue;
        }
        let mut bodies = kept.into_iter();
        return program
            .iter()
            .map(|st| {
                let StmtKind::Shape { name, .. } = &st.kind else { return st.clone() };
                let (_, body) = bodies.next().expect("one body for each shape");
                // a shape that reads no law stays as it is, where a slice needs it
                if whole.contains(name) || calls.shapes.get(name).is_none_or(Option::is_none) {
                    return st.clone();
                }
                Stmt { kind: StmtKind::Shape { name: name.clone(), body }, span: st.span }
            })
            .collect();
    }
}

/// What a file can call, and the imports that nobody looked into.
#[derive(Default)]
struct Calls {
    shapes: Shapes,
    opaque: Names,
}

/// The shapes that `nodes` can call. `imports` gives the modules by alias.
fn calls<'x>(nodes: &[Stmt], hidden_names: &Names, imports: &dyn Fn(&str) -> Option<&'x Module>, depth: usize) -> Calls {
    let mut out = Calls::default();
    for st in nodes {
        let StmtKind::Import { path, alias } = &st.kind else { continue };
        let name = crate::modules::alias_of(alias.as_deref(), path);
        let Some(m) = imports(&name).filter(|_| depth < 8) else {
            out.opaque.insert(name);
            continue;
        };
        let mut names = Names::new();
        hidden(&m.nodes, &mut names);
        let inner = calls(&m.nodes, &names, &|a| m.imports.get(a).map(|m| &**m), depth + 1);
        let scope = Scope { body: &[], file: &m.nodes, hidden: &names, shapes: &inner.shapes };
        // a value of the module that reads the law makes each use of the alias a doubt
        let value = |st: &&Stmt| !matches!(st.kind, StmtKind::Shape { .. } | StmtKind::Import { .. });
        let readers = scope.readers(&inner.opaque);
        if m.nodes.iter().filter(value).any(|st| scope.reads(st, &readers)) {
            out.opaque.insert(name.clone());
        }
        for (shape, needs) in inner.shapes.into_iter().filter(|(k, _)| !k.contains('.')) {
            out.shapes.insert(format!("{name}.{shape}"), needs);
        }
    }
    let shapes = || {
        nodes.iter().filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name, body)),
            _ => None,
        })
    };
    out.shapes.extend(shapes().map(|(name, _)| (name.clone(), None)));
    // a shape that calls another one reads what that one reads
    loop {
        let mut next = out.shapes.clone();
        for (name, body) in shapes() {
            let scope = Scope { body, file: nodes, hidden: hidden_names, shapes: &out.shapes };
            let readers = scope.readers(&out.opaque);
            let mut needs: Option<Names> = None;
            for (i, st) in body.iter().enumerate().filter(|(_, st)| !lazy(st)) {
                if scope.reads(st, &readers) {
                    let reached = scope.reached(i, &readers);
                    let param = |st: &Stmt| matches!(st.kind, StmtKind::Param { .. });
                    let params = body.iter().filter(|st| param(st)).filter_map(declared);
                    needs.get_or_insert_default().extend(params.filter(|p| reached.contains(*p)).map(str::to_string));
                }
            }
            next.insert(name.clone(), needs);
        }
        if next == out.shapes {
            return out;
        }
        out.shapes = next;
    }
}

/// What the params of one set reach.
enum Slice {
    /// No read of the law.
    Still,
    /// The body to compile, and which reads at rest are its own.
    Part(Vec<Stmt>, Vec<usize>),
    Full,
}

pub(super) struct Slices<'m, 'a> {
    motion: &'m Motion<'a>,
    rest: Vec<Read>,
    hidden: Names,
    calls: Calls,
    program: Vec<Stmt>,
    known: RefCell<HashMap<Vec<String>, Rc<Slice>>>,
}

impl<'m, 'a> Slices<'m, 'a> {
    pub(super) fn new(motion: &'m Motion<'a>, rest: Vec<Read>) -> Self {
        let mut names = Names::new();
        hidden(motion.program, &mut names);
        let imports = crate::compile::Imports::load(motion.program, motion.base_dir, motion.resolver);
        let calls = calls(motion.program, &names, &|a| imports.all().get(a).map(|m| &**m), 0);
        let program = trimmed(motion.program, &names, &calls);
        Slices { motion, rest, hidden: names, calls, program, known: RefCell::default() }
    }

    fn compile(&self, body: &[Stmt], values: &[(&str, f64)]) -> Result<Vec<Read>, String> {
        Motion { body, program: &self.program, ..*self.motion }.frame_reads(values)
    }

    fn slice(&self, names: &[String]) -> Slice {
        let shapes = &self.calls.shapes;
        let scope = Scope { body: self.motion.body, file: self.motion.program, hidden: &self.hidden, shapes };
        let readers = scope.readers(&self.calls.opaque);
        let mut seeds = vec![false; scope.body.len()];
        for (i, st) in scope.body.iter().enumerate() {
            if lazy(st) {
                continue;
            }
            if scope.reads(st, &readers) {
                let reached = scope.reached(i, &readers);
                seeds[i] = names.iter().any(|n| reached.contains(n));
            }
        }
        if !seeds.contains(&true) {
            return Slice::Still;
        }
        let body = scope.slice(&seeds, &readers, &Names::new()).1;
        match self.compile(&body, &[]).ok().and_then(|own| self.places(&own)) {
            Some(at) => Slice::Part(body, at),
            None => Slice::Full,
        }
    }

    /// The places in the reads of the full model at rest of the reads `own` of a slice at rest.
    fn places(&self, own: &[Read]) -> Option<Vec<usize>> {
        let mut free = vec![true; self.rest.len()];
        own.iter()
            .map(|r| {
                let at = (0..free.len()).find(|&i| free[i] && same(&self.rest[i], r))?;
                free[at] = false;
                Some(at)
            })
            .collect()
    }

    /// The reads of the law at `values`.
    pub(super) fn reads(&self, values: &[(&str, f64)]) -> Result<Vec<Read>, String> {
        let mut key: Vec<String> = values.iter().map(|v| v.0.to_string()).collect();
        key.sort();
        let known = self.known.borrow().get(&key).cloned();
        let slice = known.unwrap_or_else(|| {
            let s = Rc::new(self.slice(&key));
            self.known.borrow_mut().insert(key, s.clone());
            s
        });
        match &*slice {
            Slice::Still => Ok(self.rest.clone()),
            Slice::Full => self.motion.frame_reads(values),
            Slice::Part(body, at) => {
                let now = self.compile(body, values)?;
                let mut out = self.rest.clone();
                if now.len() == at.len() {
                    for (i, r) in at.iter().zip(now) {
                        out[*i] = r;
                    }
                } else {
                    let own: HashSet<usize> = at.iter().copied().collect();
                    out = out.into_iter().enumerate().filter(|(i, _)| !own.contains(i)).map(|(_, r)| r).collect();
                    out.extend(now);
                }
                Ok(out)
            }
        }
    }
}

/// A declaration that a name evaluates.
fn value(st: &Stmt) -> bool {
    lazy(st) && !matches!(st.kind, StmtKind::Animate { .. } | StmtKind::Where(_) | StmtKind::Emit(_))
}

/// A statement that builds nothing by itself.
fn lazy(st: &Stmt) -> bool {
    matches!(
        st.kind,
        StmtKind::Let { .. } | StmtKind::Def { .. } | StmtKind::Fn { .. } | StmtKind::Param { .. } | StmtKind::Import { .. }
            | StmtKind::Animate { .. } | StmtKind::Where(_) | StmtKind::Emit(_)
    )
}

fn same(a: &Read, b: &Read) -> bool {
    let path = |r: &Read| r.file.as_ref().and_then(|f| f.path.clone());
    a.kind == b.kind && a.span == b.span && a.t == b.t && a.part == b.part && path(a) == path(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn key(reads: &[Read]) -> HashSet<String> {
        reads.iter().map(|r| format!("{:?} {:?} {:?}", r.span, r.kind, r.t)).collect()
    }

    /// Compare the slice with the full model at `at`. The answer: the parts that the slice compiles.
    fn check(src: &str, path: Option<&Path>, at: &[(&str, f64)]) -> Vec<String> {
        let program = crate::parse(src).unwrap();
        let (shape, body) = crate::ide::pick_shape(&program, path.map_or("t.aitna", |p| p.to_str().unwrap()), None).unwrap();
        let (params, resolver) = Default::default();
        let motion =
            Motion { shape, body, src, source: None, params: &params, program: &program,
                base_dir: path.and_then(Path::parent), resolver: &resolver, reads: None };
        let slices = Slices::new(&motion, motion.frame_reads(&[]).unwrap());
        let (now, full) = (slices.reads(at).unwrap(), motion.frame_reads(at).unwrap());
        assert_eq!(key(&full).difference(&key(&now)).collect::<Vec<_>>(), Vec::<&String>::new(), "{at:?}");
        let names: Vec<String> = at.iter().map(|v| v.0.to_string()).collect();
        match slices.slice(&names) {
            Slice::Full => panic!("the slice does not agree with the model at rest"),
            Slice::Still => Vec::new(),
            Slice::Part(body, _) => body.iter().filter(|s| is_part(s)).filter_map(declared).map(str::to_string).collect(),
        }
    }

    const FILE: &str = "fn bar(x: Scalar): Solid = sweep(quad(0.1, 0.02)) along segment((0, 0, 0), (x, 0, 1))\n\
        arm = shape {\n  param lean: distance = 0.1\n  param size: distance = 0.2\n  part body = cube(size)\n  \
        part rod = bar(lean)\n  anchor tip = frame(origin: (0, 0, 1), normal: (lean, 0, 1))\n}\n";

    fn parts(body: &str, at: &[(&str, f64)]) -> Vec<String> {
        check(&format!("{FILE}t = shape {{\n  param a: distance = 0.1\n  param b: distance = 0.2\n{body}\n}}\n"), None, at)
    }

    #[test]
    fn a_param_that_reaches_no_frame_compiles_nothing() {
        let body = "part p = bar(a)\npart q = cube(b)";
        assert_eq!(parts(body, &[("b", 0.5)]), Vec::<String>::new());
        assert_eq!(parts(body, &[("a", 2.0), ("b", 0.5)]), ["p"]);
        // `up:`, a disc and a place of a face read no law
        let quiet = "part p = sweep(disc(0.1)) along segment((0, 0, 0), (a, 0, 1))\n\
            part q = cube(0.1) |> align((planar(normal: (0, 0, 1)) on p2) @ (a, 0.5))\npart p2 = cube(1)\n\
            part r = cube(0.1) |> align(frame(origin: (0, 0, a), normal: (a, 0, 1), up: (0, 1, 0)))";
        assert_eq!(parts(quiet, &[("a", 0.3)]), Vec::<String>::new());
    }

    #[test]
    fn an_argument_counts_only_where_a_frame_of_the_shape_reads_it() {
        let body = "part p = arm(lean: a, size: b)";
        assert_eq!(parts(body, &[("b", 0.5)]), Vec::<String>::new());
        assert_eq!(parts(body, &[("a", 2.0)]), ["p"]);
        let copies = "part p = map(count: 1 + ceil(b)) of { i: index -> arm(size: 0.1) }";
        assert_eq!(parts(copies, &[("b", 2.5)]), ["p"], "the count of the copies is a change too");
    }

    #[test]
    fn a_frame_that_reads_another_part_keeps_it_and_its_seat() {
        let body = "part base = cube(b)\npart q = arm(size: 0.1)\npart far = cube(1) |> move((9, 0, 0))\n\
            attach q to: ((planar(normal: (1, 0, 0)) on base) @ center) by: q.tip\n\
            part r = sweep(quad(0.1, 0.02)) along segment((0, 0, 3), q.tip.origin)";
        assert_eq!(parts(body, &[("b", 2.5)]), ["base", "q", "r"]);
    }

    #[test]
    fn the_group_of_a_part_keeps_the_members_with_a_frame() {
        let src = "g = shape {\n  part p = group([cube(1), sweep(quad(0.1, 0.02)) along segment((0, 0, 0), (1, 0, 1))]) |> move((1, 0, 0))\n}\n";
        let program = crate::parse(src).unwrap();
        let StmtKind::Shape { body, .. } = &program[0].kind else { unreachable!() };
        let (hidden, shapes) = Default::default();
        let scope = Scope { body, file: &program, hidden: &hidden, shapes: &shapes };
        let StmtKind::Named { value, .. } = &body[0].kind else { unreachable!() };
        let ExprKind::Pipe(group, _) = scope.thin(value, &Names::new()).kind else { unreachable!() };
        let ExprKind::Call { pos, .. } = group.kind else { unreachable!() };
        assert!(matches!(&pos[0].kind, ExprKind::List(items) if items.len() == 1));
    }

    /// Real models, with instances, imports and copies. The slice must miss no read of the model.
    #[test]
    fn the_slices_of_the_corpus_give_the_reads_of_the_full_model() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna");
        for (file, at, some) in [
            ("eval/programs/hexapod.aitna", &[("femur_length", 0.63), ("drive", 1.3)][..], true),
            ("eval/programs/hexapod.aitna", &[("drive", 1.3)], false),
            ("eval/programs/octopod_strider.aitna", &[("drive", 2.0)], true),
            ("eval/programs/octopod_strider.aitna", &[("lamp_power", 0.9)], false),
            ("eval/programs/solar_concentrator.aitna", &[("mirror_height", 0.6)], true),
            ("gallery/portal_harbor_crane.aitna", &[("outreach", 0.2)], true),
        ] {
            let path = root.join(file);
            let src = std::fs::read_to_string(&path).unwrap();
            assert_eq!(!check(&src, Some(&path), at).is_empty(), some, "{file} {at:?}");
        }
    }
}
