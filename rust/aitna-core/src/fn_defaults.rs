//! The default values of the params of a `fn` (`fn_defaults.py`, op-sem §16.1).
//!
//! One pass over the AST, after the picks ([`crate::picks`]) and before the checker and the
//! compiler. A call that leaves out params with a default calls a VARIANT of the `fn`. The variant
//! stands beside the `fn`, so it has the same scope. Its params are the given ones, and a `let` in
//! its body holds each default: `fn walnut‹›() = { let trunk = along_x  result … }`. A bare name of
//! a `fn` whose params all have a default is the call with no arguments. At the right side of a
//! pipe, a bare name stays the function.
//!
//! The name of a variant holds the indexes of the given params. [`crate::picks::plain`] removes the
//! mark, so no message and no id has it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast::{Block, Dof, Expr, ExprKind, Stmt, StmtKind};
use crate::modules::{self, Module, Resolver};
use crate::picks::{self, Names, Walk};

/// `f @ center`: here a name is a word.
const AT_WORDS: &[&str] = &["center", "centre", "centroid", "axis"];
const KEY_WORDS: &[&str] = &[
    "corner", "cap", "ends", "facing", "pattern", "front", "back", "dist", "yaw", "made", "decode",
    "filter", "axis",
];
const HEAD_WORDS: &[&str] = &["pattern", "strut", "texture", "fracture"];

pub(crate) type Defaults = Vec<(String, Expr)>;
type Params = Vec<(String, Option<String>)>;

pub(crate) fn is_variant(name: &str) -> bool {
    name.ends_with('›')
}

fn of<'a>(defaults: &'a Defaults, param: &str) -> Option<&'a Expr> {
    defaults.iter().find(|(p, _)| p == param).map(|(_, e)| e)
}

/// For each param with a default, in order: the params with a default that it reads.
fn reads<'a>(params: &'a Params, defaults: &'a Defaults) -> Vec<(&'a str, Vec<&'a str>)> {
    let own: Vec<&str> =
        params.iter().map(|(p, _)| p.as_str()).filter(|p| of(defaults, p).is_some()).collect();
    own.iter()
        .map(|p| {
            let read = of(defaults, p).map(picks::free).unwrap_or_default();
            let mut read: Vec<&str> = own.iter().copied().filter(|q| read.contains(*q)).collect();
            read.sort_unstable();
            (*p, read)
        })
        .collect()
}

/// The first circle of defaults that read each other, in their order; else empty.
pub(crate) fn circle(params: &Params, defaults: &Defaults) -> Vec<String> {
    let edges = reads(params, defaults);
    let next = |p: &str| edges.iter().find(|(q, _)| *q == p).map_or(&[][..], |(_, r)| r);
    for (start, _) in &edges {
        let (mut way, mut seen) = (vec![*start], HashSet::from([*start]));
        while let Some(last) = way.last() {
            match next(last).iter().find(|p| *p == start || !seen.contains(*p)) {
                Some(p) if p == start => return way.iter().map(|p| p.to_string()).collect(),
                Some(p) => {
                    seen.insert(p);
                    way.push(p);
                }
                None => {
                    way.pop();
                }
            }
        }
    }
    Vec::new()
}

/// What the pass must know of a `fn`.
struct Sig {
    params: Vec<String>,
    /// The param has a default.
    optional: Vec<bool>,
}

/// The names that one scope declares. `wanted` holds the variants that a call needs.
#[derive(Default)]
struct Frame {
    names: Names,
    fns: HashMap<String, Sig>,
    wanted: Vec<(String, Vec<usize>)>,
}

impl Frame {
    fn new(names: Names, stmts: &[Stmt]) -> Frame {
        let sig = |s: &Stmt| match &s.kind {
            StmtKind::Fn { name, params, defaults, .. } => {
                let optional = params.iter().map(|(p, _)| of(defaults, p).is_some()).collect();
                let params = params.iter().map(|(p, _)| p.clone()).collect();
                Some((name.clone(), Sig { params, optional }))
            }
            _ => None,
        };
        Frame { names, fns: stmts.iter().filter_map(sig).collect(), wanted: Vec::new() }
    }

    fn want(&mut self, name: &str, given: Vec<usize>) -> String {
        let said = variant_name(name, &given);
        if !self.wanted.iter().any(|(n, g)| n == name && *g == given) {
            self.wanted.push((name.to_string(), given));
        }
        said
    }

    /// Put each variant after its `fn`. Of two `fn`s with one name (E-BIND) a call reads the
    /// last one, so its variants come from that one alone.
    fn close(&self, stmts: &mut Vec<Stmt>) {
        if self.wanted.is_empty() {
            return;
        }
        let name_of = |s: &Stmt| match &s.kind {
            StmtKind::Fn { name, .. } => Some(name.clone()),
            _ => None,
        };
        let last: HashMap<String, usize> =
            stmts.iter().enumerate().filter_map(|(i, s)| Some((name_of(s)?, i))).collect();
        for (i, s) in std::mem::take(stmts).into_iter().enumerate() {
            let at = stmts.len();
            stmts.push(s);
            let StmtKind::Fn { name, .. } = &stmts[at].kind else { continue };
            if last.get(name) != Some(&i) {
                continue;
            }
            let given = self.wanted.iter().filter(|(n, _)| n == name);
            let new: Vec<Stmt> = given.map(|(_, g)| variant(&stmts[at], g)).collect();
            stmts.extend(new);
        }
    }
}

fn variant_name(name: &str, given: &[usize]) -> String {
    let nums: Vec<String> = given.iter().map(usize::to_string).collect();
    format!("{name}‹{}›", nums.join(","))
}

fn variant(st: &Stmt, given: &[usize]) -> Stmt {
    let mut new = st.clone();
    let StmtKind::Fn { name, params, defaults, body, .. } = &mut new.kind else { return new };
    *name = variant_name(name, given);
    let all: Names = params.iter().map(|(p, _)| p.clone()).collect();
    let edges = reads(params, defaults);
    // each default after the defaults that it reads
    let mut todo: Vec<&str> = params
        .iter()
        .enumerate()
        .filter(|(i, _)| !given.contains(i))
        .map(|(_, (p, _))| p.as_str())
        .collect();
    let mut order: Vec<&str> = Vec::new();
    while !todo.is_empty() {
        let waits = |p: &str| {
            edges.iter().any(|(q, read)| *q == p && read.iter().any(|r| todo.contains(r)))
        };
        let mut ready: Vec<&str> = todo.iter().copied().filter(|p| !waits(p)).collect();
        if ready.is_empty() {
            ready = todo.clone(); // a circle: the checker refuses it
        }
        todo.retain(|p| !ready.contains(p));
        order.extend(ready);
    }
    let lets: Vec<Stmt> = order
        .iter()
        .filter_map(|p| of(defaults, p).map(|e| (p.to_string(), e.clone())))
        .map(|(name, value)| {
            let span = value.span;
            StmtKind::Let { name, ann: None, value }.spanned(span)
        })
        .collect();
    let left: Params = given.iter().map(|i| params[*i].clone()).collect();
    *params = left;
    defaults.clear();
    if lets.is_empty() {
        return new;
    }
    if let ExprKind::Closure { params: none, body: block } = &mut body.kind {
        if none.is_empty() && picks::binds(&block.locals).is_disjoint(&all) {
            block.locals.splice(0..0, lets);
            return new;
        }
    }
    let span = body.span;
    let result = Box::new(body.clone());
    let block = Box::new(Block { locals: lets, result });
    *body = ExprKind::Closure { params: Vec::new(), body: block }.spanned(span);
    new
}

struct File {
    imports: BTreeMap<String, usize>,
    top: Frame,
    module: Option<Rc<Module>>,
}

/// Where a `fn` is declared: a scope around the walk, or the top of a file.
#[derive(Clone, Copy)]
enum Place {
    Inner(usize),
    File(usize),
}

struct Expand<'a> {
    files: &'a mut [File],
    file: usize,
    inner: Vec<Frame>,
}

impl Expand<'_> {
    fn frame(&mut self, at: Place) -> &mut Frame {
        match at {
            Place::Inner(i) => &mut self.inner[i],
            Place::File(f) => &mut self.files[f].top,
        }
    }

    /// The `fn` that `head` (`f` or `alias.f`) stands for.
    fn find(&self, head: &Expr) -> Option<(Place, String)> {
        match &head.kind {
            ExprKind::Name(n) => {
                for (i, f) in self.inner.iter().enumerate().rev() {
                    if f.names.contains(n) {
                        return f.fns.contains_key(n).then(|| (Place::Inner(i), n.clone()));
                    }
                }
                let top = &self.files[self.file].top;
                top.fns.contains_key(n).then(|| (Place::File(self.file), n.clone()))
            }
            ExprKind::Field(base, n) => {
                let ExprKind::Name(alias) = &base.kind else { return None };
                if self.inner.iter().any(|f| f.names.contains(alias)) {
                    return None;
                }
                let f = *self.files[self.file].imports.get(alias)?;
                self.files[f].top.fns.contains_key(n).then(|| (Place::File(f), n.clone()))
            }
            _ => None,
        }
    }

    /// Name the variant that a call needs. The call stays as it is when it gives each param, and
    /// when the checker refuses it.
    fn name(&mut self, head: &mut Expr, npos: usize, named: &[(String, Expr)]) {
        let Some((at, name)) = self.find(head) else { return };
        let frame = self.frame(at);
        let sig = &frame.fns[&name];
        let index = |k: &str| sig.params.iter().position(|p| p == k);
        if npos > sig.params.len() || named.iter().any(|(k, _)| index(k).is_none_or(|i| i < npos)) {
            return;
        }
        let is_given = |i: &usize| *i < npos || named.iter().any(|(k, _)| *k == sig.params[*i]);
        let (given, left): (Vec<usize>, Vec<usize>) = (0..sig.params.len()).partition(is_given);
        if left.is_empty() || left.iter().any(|i| !sig.optional[*i]) {
            return;
        }
        let new = frame.want(&name, given);
        if let ExprKind::Name(n) | ExprKind::Field(_, n) = &mut head.kind {
            *n = new;
        }
    }

    /// Write a name as the call with no arguments.
    fn apply(e: &mut Expr) {
        let head = Box::new(e.clone());
        e.kind = ExprKind::Call { head, pos: Vec::new(), named: Vec::new() };
    }

    /// The right side of a pipe.
    fn piped(&mut self, r: &mut Expr) {
        if matches!(r.kind, ExprKind::Field(..)) && self.find(r).is_some() {
            Self::apply(r);
        }
        match &mut r.kind {
            ExprKind::Name(_) => self.name(r, 1, &[]),
            ExprKind::Call { .. } => self.call(r, 1),
            ExprKind::Clause { head, arg, .. } => {
                self.piped(head);
                self.go(arg);
            }
            _ => self.go(r),
        }
    }

    /// A call, with `more` operands from a pipe.
    fn call(&mut self, e: &mut Expr, more: usize) {
        let ExprKind::Call { head, pos, named } = &mut e.kind else { return };
        if self.find(head).is_some() {
            self.name(head, pos.len() + more, named);
        } else if !matches!(head.kind, ExprKind::Name(_) | ExprKind::Field(..)) {
            self.go(head);
        }
        let words = matches!(&head.kind, ExprKind::Name(h) if HEAD_WORDS.contains(&h.as_str()));
        for (i, x) in pos.iter_mut().enumerate() {
            if !(i == 0 && words && matches!(x.kind, ExprKind::Name(_))) {
                self.go(x);
            }
        }
        for (k, x) in named {
            let word = matches!(&x.kind, ExprKind::Name(w) if KEY_WORDS.contains(&k.as_str())
                || (k == "ease" && crate::sem::is_ease_family(w)));
            if !word {
                self.go(x);
            }
        }
    }

    fn go(&mut self, e: &mut Expr) {
        picks::go(self, e, &Names::new());
    }

    fn some(&mut self, e: &mut Option<Expr>) {
        if let Some(e) = e {
            self.go(e);
        }
    }

    fn scoped(&mut self, f: Frame, walk: impl FnOnce(&mut Self)) -> Frame {
        self.inner.push(f);
        walk(self);
        self.inner.pop().unwrap_or_default()
    }

    fn params(params: &Params) -> Frame {
        Frame::new(params.iter().map(|(p, _)| p.clone()).collect(), &[])
    }

    fn shape(&mut self, body: &mut Vec<Stmt>, seeds: &[(String, Vec<usize>)]) {
        let mut f = self.scoped(shape_frame(body), |w| {
            body.iter_mut().for_each(|s| picks::go_stmt(w, s, &Names::new()));
        });
        for (name, given) in seeds {
            f.want(name, given.clone());
        }
        f.close(body);
    }
}

fn dof_name(d: &Dof) -> &str {
    match d {
        Dof::Coupled { name, .. } | Dof::Param { name, .. } => name,
    }
}

fn shape_frame(body: &[Stmt]) -> Frame {
    let mut names: Names = body.iter().filter_map(picks::stmt_name).map(str::to_string).collect();
    names.extend(body.iter().filter_map(|s| match &s.kind {
        StmtKind::Joint { dof: Some(d), .. } => Some(dof_name(d).to_string()),
        _ => None,
    }));
    Frame::new(names, body)
}

impl Walk for Expand<'_> {
    fn expr(&mut self, e: &mut Expr, _bound: &Names) -> bool {
        match &mut e.kind {
            ExprKind::Name(_) | ExprKind::Field(..) => {
                let Some((at, name)) = self.find(e) else { return false };
                let ready = self.frame(at).fns[&name].optional.iter().all(|o| *o);
                if ready {
                    Self::apply(e);
                    self.call(e, 0);
                }
                true
            }
            ExprKind::Call { .. } => {
                self.call(e, 0);
                true
            }
            ExprKind::Pipe(l, r) => {
                self.go(l);
                self.piped(r);
                true
            }
            ExprKind::At(base, coord) => {
                self.go(base);
                if !matches!(&coord.kind, ExprKind::Name(w) if AT_WORDS.contains(&w.as_str())) {
                    self.go(coord);
                }
                true
            }
            ExprKind::Closure { params, body } => {
                let Block { locals, result } = &mut **body;
                self.scoped(Self::params(params), |w| {
                    let f = w.scoped(Frame::new(picks::binds(locals), locals), |w| {
                        locals.iter_mut().for_each(|s| picks::go_stmt(w, s, &Names::new()));
                        w.go(result);
                    });
                    f.close(locals);
                });
                true
            }
            _ => false,
        }
    }

    fn stmt(&mut self, st: &mut Stmt, _bound: &Names) -> bool {
        let is_name = |e: &Expr| matches!(e.kind, ExprKind::Name(_));
        if picks::kind_of(st).is_some() {
            return true; // a pick keeps the text of its options
        }
        match &mut st.kind {
            StmtKind::Fn { params, body, defaults, .. } => {
                self.scoped(Self::params(params), |w| {
                    defaults.iter_mut().for_each(|(_, e)| w.go(e));
                    w.go(body);
                });
            }
            StmtKind::Emit(_) => {}
            StmtKind::Finish { subject, material, inside, .. } => {
                if !is_name(subject) {
                    self.go(subject);
                }
                self.some(material);
                self.some(inside);
            }
            StmtKind::Relief { subject, depth, material, .. } => {
                if !is_name(subject) {
                    self.go(subject);
                }
                self.some(depth);
                self.some(material);
            }
            StmtKind::Attach { subject, to, by, at, roll, .. } => {
                if !is_name(subject) {
                    self.go(subject);
                }
                self.some(to);
                if !by.as_ref().is_some_and(is_name) {
                    self.some(by);
                }
                self.some(at);
                self.some(roll);
            }
            StmtKind::Joint { of, on, to, by, dof, .. } => {
                if !is_name(of) {
                    self.go(of);
                }
                if !on.as_ref().is_some_and(is_name) {
                    self.some(on);
                }
                self.some(to);
                if !by.as_ref().is_some_and(is_name) {
                    self.some(by);
                }
                match dof {
                    Some(Dof::Coupled { expr, .. }) => self.go(expr),
                    Some(Dof::Param { domain, rest, .. }) => {
                        if let Some(d) = domain {
                            picks::go_domain(self, d, &Names::new());
                        }
                        self.some(rest);
                    }
                    None => {}
                }
            }
            StmtKind::Animate { domain, period, rate, ease, .. } => {
                [domain, period, rate].into_iter().for_each(|e| self.some(e));
                let word = matches!(ease, Some(Expr { kind: ExprKind::Name(w), .. })
                    if crate::sem::is_ease_family(w));
                if !word {
                    self.some(ease);
                }
            }
            _ => return false,
        }
        true
    }
}

/// Is there something to do? A `fn` with a default, or a name of a `fn` that is no call.
fn is_needed<'a>(files: impl Iterator<Item = &'a [Stmt]>) -> bool {
    let mut exprs: Vec<&Expr> = Vec::new();
    let mut fns: HashSet<&str> = HashSet::new();
    let mut found = false;
    let mut declare = |stmts: &'a [Stmt], fns: &mut HashSet<&'a str>| {
        for s in stmts {
            if let StmtKind::Fn { name, defaults, .. } = &s.kind {
                fns.insert(name);
                found |= !defaults.is_empty();
            }
        }
    };
    for nodes in files {
        declare(nodes, &mut fns);
        for s in nodes {
            if let StmtKind::Shape { body, .. } = &s.kind {
                declare(body, &mut fns);
            }
            crate::rewrite::walk_stmt(s, &mut exprs);
        }
    }
    let mut called: HashSet<*const Expr> = HashSet::new();
    for e in &exprs {
        match &e.kind {
            ExprKind::Closure { body, .. } => declare(&body.locals, &mut fns),
            ExprKind::Call { head, .. } => {
                called.insert(&**head);
            }
            ExprKind::Pipe(_, r) if matches!(r.kind, ExprKind::Name(_)) => {
                called.insert(&**r);
            }
            _ => {}
        }
    }
    let bare = |e: &&Expr| match &e.kind {
        ExprKind::Name(n) | ExprKind::Field(_, n) => {
            fns.contains(n.as_str()) && !called.contains(&(*e as *const Expr))
        }
        _ => false,
    };
    found || exprs.iter().any(bare)
}

/// What [`expand`] gives.
pub(crate) struct Expanded {
    pub roots: Vec<Vec<Stmt>>,
    /// The values, in the order of the call.
    pub values: Vec<Expr>,
    pub resolver: Resolver,
}

/// Elaborate the `roots`: one program with other options of its picks, so they share the imports.
/// `values` holds expressions in the scope of a shape. `None` when there is nothing to do.
pub(crate) fn expand(
    roots: &[&[Stmt]],
    values: &[(&str, &Expr)],
    base_dir: Option<&Path>,
    resolver: &Resolver,
    cache: &mut HashMap<PathBuf, Rc<Module>>,
) -> Option<Expanded> {
    // the files, each importer before the files that it imports
    let mut order: Vec<File> = Vec::new();
    let mut ids: HashMap<PathBuf, usize> = HashMap::new();
    fn visit(
        nodes: &[Stmt],
        child: &mut dyn FnMut(&str, &str) -> Option<Rc<Module>>,
        module: Option<Rc<Module>>,
        order: &mut Vec<File>,
        ids: &mut HashMap<PathBuf, usize>,
    ) -> usize {
        let mut imports = BTreeMap::new();
        for st in nodes {
            let StmtKind::Import { path, alias } = &st.kind else { continue };
            let alias = modules::alias_of(alias.as_deref(), path);
            let Some(m) = child(path, &alias) else { continue };
            let id = match ids.get(&m.path) {
                Some(id) => *id,
                None => {
                    let mut kids = |_: &str, a: &str| m.imports.get(a).cloned();
                    let id = visit(&m.nodes, &mut kids, Some(m.clone()), order, ids);
                    ids.insert(m.path.clone(), id);
                    id
                }
            };
            imports.insert(alias, id);
        }
        order.push(File { imports, top: Frame::new(Names::new(), nodes), module });
        order.len() - 1
    }
    let mut load = |spec: &str, _: &str| {
        let p = modules::resolve_path(spec, base_dir?, resolver).ok()?;
        modules::load(&p, cache, &mut Vec::new(), resolver).ok()
    };
    let root = visit(roots[0], &mut load, None, &mut order, &mut ids);
    let mut files = order;

    let said: Vec<Vec<Stmt>> = values
        .iter()
        .map(|(_, e)| vec![StmtKind::Emit((*e).clone()).spanned(e.span)])
        .collect();
    let mods: Vec<Rc<Module>> = files.iter().filter_map(|f| f.module.clone()).collect();
    let all = roots.iter().copied().chain(mods.iter().map(|m| m.nodes.as_slice()));
    if !is_needed(all.chain(said.iter().map(Vec::as_slice))) {
        return None;
    }

    let shape_of = |name: &str| {
        roots[0].iter().find_map(|s| match &s.kind {
            StmtKind::Shape { name: n, body } if n == name => Some(body.as_slice()),
            _ => None,
        })
    };
    let mut seeds: HashMap<String, Vec<(String, Vec<usize>)>> = HashMap::new();
    let mut out_values = Vec::new();
    for (shape, e) in values {
        let mut e = (*e).clone();
        if let Some(body) = shape_of(shape) {
            let mut w = Expand { files: &mut files, file: root, inner: Vec::new() };
            let f = w.scoped(shape_frame(body), |w| w.go(&mut e));
            seeds.entry(shape.to_string()).or_default().extend(f.wanted);
        }
        out_values.push(e);
    }
    let walk = |files: &mut [File], file: usize, nodes: &[Stmt], seeds: &HashMap<_, Vec<_>>| {
        let mut nodes = nodes.to_vec();
        let mut w = Expand { files, file, inner: Vec::new() };
        for st in &mut nodes {
            match &mut st.kind {
                StmtKind::Shape { name, body } => {
                    let seed = seeds.get(name.as_str()).map_or(&[][..], Vec::as_slice);
                    w.shape(body, seed);
                }
                _ => picks::go_stmt(&mut w, st, &Names::new()),
            }
        }
        nodes
    };
    // Each root needs the variants of its own calls. One more variant in a root has no effect.
    let mut out_roots: Vec<Vec<Stmt>> =
        roots.iter().map(|r| walk(&mut files, root, r, &seeds)).collect();
    for r in &mut out_roots {
        files[root].top.close(r);
        crate::level::mark(r);
    }
    // `visit` puts a file after its imports, so the reverse order has each importer first
    let mut built: Vec<Vec<Stmt>> = vec![Vec::new(); files.len()];
    let none = HashMap::new();
    for i in (0..files.len()).rev().filter(|i| *i != root) {
        let Some(m) = files[i].module.clone() else { continue };
        built[i] = walk(&mut files, i, &m.nodes, &none);
    }
    let mut resolver = resolver.clone();
    let mut done: HashMap<usize, Rc<Module>> = HashMap::new();
    for (i, mut nodes) in built.into_iter().enumerate() {
        let Some(m) = &files[i].module else { continue };
        files[i].top.close(&mut nodes);
        crate::level::mark(&nodes);
        let new = Rc::new(Module {
            path: m.path.clone(),
            nodes,
            src: m.src.clone(),
            imports: files[i].imports.iter().map(|(a, k)| (a.clone(), done[k].clone())).collect(),
            picks: m.picks.clone(),
        });
        done.insert(i, new.clone());
        resolver.prepared.insert(m.path.clone(), new);
    }
    Some(Expanded { roots: out_roots, values: out_values, resolver })
}
