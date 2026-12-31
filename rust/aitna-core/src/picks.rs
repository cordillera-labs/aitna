//! A `param` that picks a named thing: `param handle: Solid in <knob, lever> = knob`.
//!
//! The meaning is SUBSTITUTION (`DECISIONS.md`, 2026-12-30): a build with the option `v` is
//! the program in which the param is `v`. This module does that substitution on the AST,
//! before the checker and the evaluator read the program, so no later stage knows a pick:
//!
//! - In each shape, each read of a pick becomes the chosen option. The `param` statement
//!   stays, because it is the interface of the shape ([`meta`] reads the names from it).
//! - An instance of a shape with picks names a VARIANT: `drawer(handle: lever, w: 2)` becomes
//!   `drawer‹1›(w: 2)`, and the file gets the shape `drawer‹1›`, which has no pick. The number
//!   is the place of the option in the choice set, one for each pick. [`plain`] removes it
//!   again from a message or a wire id. No source can write such a name.
//! - An imported file gets the variants that the importing files name. The [`Resolver`] that
//!   comes back holds the elaborated modules, and [`crate::modules::load`] reads them first.
//!
//! [`prepare`] is the entry of a build, and [`plan`] is the entry of the checker, which checks
//! each option. The Python twin is `aitna/picks.py`. The two files keep the same rules, the
//! same messages and the same order.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{json, Map, Value};

use crate::ast::{Block, Domain, Dof, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::fn_defaults;
use crate::modules::{self, Module, Resolver};
use crate::sem::{field_path, finish_entries, finish_lets, peel_transforms, OPERATOR_HEADS};
use crate::token::Span;

/// The members that a value has without a port (`f.up`, `ribbon.front`, `p.x`).
const FIELDS: &[&str] =
    &["front", "back", "x", "y", "z", "origin", "pos", "normal", "axis", "up", "right"];
/// The heads that build plain geometry (`vocab.prim_kind`).
const PRIM_HEADS: &[&str] = &[
    "annulus", "box", "circle", "cone", "cube", "cyl", "disc", "ngon", "plane", "polygon", "prism",
    "quad", "rect", "sector", "sphere", "square",
];

pub(crate) type Names = HashSet<String>;
/// The option of each pick of a shape, in the order of the picks.
type Chosen = Vec<Option<usize>>;

/// In a [`Chosen`], `OPEN + k` is the pick `k` of [`Open::picks`]: it has no option.
const OPEN: usize = 1_000_000;

/// `text` with the name of each variant changed back to the name of its shape.
pub fn plain(text: &str) -> String {
    if !text.contains('‹') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('‹') {
        let (before, mark) = rest.split_at(i);
        out.push_str(before);
        let inner = &mark['‹'.len_utf8()..];
        match inner.find(|c: char| !c.is_ascii_digit() && c != ',') {
            Some(j) if inner[j..].starts_with('›') => rest = &inner[j + '›'.len_utf8()..],
            _ => {
                out.push('‹');
                rest = inner;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `Material`, `Vec3`, `Solid` or `Shape` when `kind` is the kind of a param that picks.
pub fn pick_kind(kind: Option<&str>) -> Option<&'static str> {
    Some(match kind?.to_ascii_lowercase().as_str() {
        "material" => "Material",
        "vec3" => "Vec3",
        "solid" => "Solid",
        "shape" => "Shape",
        _ => return None,
    })
}

/// [`pick_kind`] of a statement.
pub fn kind_of(st: &Stmt) -> Option<&'static str> {
    match &st.kind {
        StmtKind::Param { kind, .. } => pick_kind(kind.as_deref()),
        _ => None,
    }
}

// ------------------------------------------------------------ the name of an option

fn is_unit(op: &str) -> bool {
    matches!(op, "°" | "◌")
}

/// The name of an option: its text. `None` when the expression has no short text.
pub fn text_of(e: &Expr) -> Option<String> {
    let wrapped = |x: &Expr| {
        let t = text_of(x)?;
        Some(if matches!(x.kind, ExprKind::Bin(..)) { format!("({t})") } else { t })
    };
    let list = |xs: &[Expr]| Some(xs.iter().map(text_of).collect::<Option<Vec<_>>>()?.join(", "));
    Some(match &e.kind {
        ExprKind::Name(n) => n.clone(),
        ExprKind::Num(n) => n.clone(),
        ExprKind::Str(s) => format!("\"{s}\""),
        ExprKind::Field(b, m) => format!("{}.{m}", text_of(b)?),
        ExprKind::Unary(op, x) if is_unit(op) => format!("{}{op}", wrapped(x)?),
        ExprKind::Unary(op, x) if op == "neg" => format!("-{}", wrapped(x)?),
        ExprKind::Unary(op, x) => format!("{op}{}", wrapped(x)?),
        ExprKind::Bin(op, a, b) => format!("{} {op} {}", wrapped(a)?, wrapped(b)?),
        ExprKind::Vec(xs) => format!("({})", list(xs)?),
        ExprKind::List(xs) => format!("[{}]", list(xs)?),
        ExprKind::Call { head, pos, named } => {
            let mut xs = pos.iter().map(text_of).collect::<Option<Vec<_>>>()?;
            for (k, v) in named {
                xs.push(format!("{k}: {}", text_of(v)?));
            }
            format!("{}({})", text_of(head)?, xs.join(", "))
        }
        _ => return None,
    })
}

/// A name, a member or a call has a name of its own; a literal has none.
fn name_text(e: &Expr) -> Option<String> {
    matches!(e.kind, ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Call { .. })
        .then(|| text_of(e))
        .flatten()
}

// ------------------------------------------------------------ the picks of a shape

#[derive(Clone)]
struct Opt {
    name: String,
    expr: Expr,
    usable: bool,
}

/// One pick of a shape.
#[derive(Clone)]
struct Pick {
    name: String,
    kind: &'static str,
    /// Its place among the params of the shape.
    index: usize,
    span: Span,
    set: bool,
    written: Option<Expr>,
    options: Vec<Opt>,
    default: Option<usize>,
    /// A statement of the shape reads it.
    used: bool,
    /// `(port, the text that reads it, where)`.
    ports: Vec<(String, String, Span)>,
}

impl Pick {
    fn of(st: &Stmt, index: usize) -> Option<Pick> {
        let kind = kind_of(st)?;
        let StmtKind::Param { name, domain, default, .. } = &st.kind else { return None };
        let items: &[Expr] = match domain {
            Some(Domain::Choice(v)) => v,
            _ => &[],
        };
        let mut seen = HashSet::new();
        let options = items
            .iter()
            .map(|e| {
                let t = name_text(e);
                let usable = t.as_ref().is_some_and(|t| !seen.contains(t));
                seen.extend(t.clone());
                Opt { name: t.unwrap_or_default(), expr: e.clone(), usable }
            })
            .collect();
        Some(Pick {
            name: name.clone(),
            kind,
            index,
            span: st.span,
            set: !items.is_empty(),
            written: default.clone(),
            options,
            default: None,
            used: false,
            ports: Vec::new(),
        })
    }

    /// Choose the default: the option it names, else the first usable one.
    fn settle(&mut self) {
        let t = self.written.as_ref().and_then(text_of);
        self.default = t.and_then(|t| self.find(&t)).or(self.options.iter().position(|o| o.usable));
    }

    fn names(&self) -> Vec<String> {
        self.options.iter().filter(|o| o.usable).map(|o| o.name.clone()).collect()
    }

    fn listed(&self) -> String {
        self.names().iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.options.iter().position(|o| o.usable && o.name == name)
    }

    /// The index of the option that a caller sets with the JSON value `v`.
    fn value(&self, v: &Value) -> Result<usize, String> {
        if let Some(i) = v.as_str().and_then(|s| self.find(s)) {
            return Ok(i);
        }
        let said = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), |x| x.to_string()),
            _ => "this value".to_string(),
        };
        Err(format!(
            "param '{}' picks a {}, and `{said}` is not one of its options. Set it to a name: {}",
            self.name,
            self.kind,
            self.listed()
        ))
    }
}

/// The picks of a shape body, with their defaults.
fn picks_of(body: &[Stmt]) -> Vec<Pick> {
    let params = body.iter().filter(|s| matches!(s.kind, StmtKind::Param { .. }));
    let mut out: Vec<Pick> = params.enumerate().filter_map(|(i, s)| Pick::of(s, i)).collect();
    out.iter_mut().for_each(Pick::settle);
    out
}

/// The record of a pick in the interface of a shape (`AssetIR.params`).
pub fn meta(st: &Stmt) -> Option<Value> {
    let mut p = Pick::of(st, 0)?;
    p.settle();
    Some(json!({
        "kind": p.kind,
        "domain": null,
        "default": p.default.map(|i| p.options[i].name.clone()),
        "options": p.names(),
    }))
}

// ------------------------------------------------------------ a scoped walk

/// The name that a statement gives to a value of its scope.
fn declared(st: &Stmt) -> Option<&str> {
    match &st.kind {
        StmtKind::Let { name, .. }
        | StmtKind::Def { name, .. }
        | StmtKind::Fn { name, .. }
        | StmtKind::Param { name, .. }
        | StmtKind::Named { name, .. } => Some(name),
        _ => None,
    }
}

pub(crate) fn binds(stmts: &[Stmt]) -> Names {
    stmts.iter().filter_map(declared).map(str::to_string).collect()
}

/// A walk that can change what it reads, with the names of the inner scopes in hand.
pub(crate) trait Walk {
    /// `true` when the walk is finished with this expression.
    fn expr(&mut self, _e: &mut Expr, _bound: &Names) -> bool {
        false
    }
    fn stmt(&mut self, st: &mut Stmt, _bound: &Names) -> bool {
        kind_of(st).is_some()
    }
}

// One walk for all: a copy for each `Walk` would be code that the browser downloads.
pub(crate) fn go(w: &mut dyn Walk, e: &mut Expr, bound: &Names) {
    if !w.expr(e, bound) {
        kids(w, e, bound);
    }
}

fn kids(w: &mut dyn Walk, e: &mut Expr, bound: &Names) {
    match &mut e.kind {
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_) => {}
        ExprKind::Unary(_, a) | ExprKind::Field(a, _) => go(w, a, bound),
        ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b)
        | ExprKind::Clause { head: a, arg: b, .. } => {
            go(w, a, bound);
            go(w, b, bound);
        }
        ExprKind::Call { head, pos, named } => {
            go(w, head, bound);
            pos.iter_mut().for_each(|x| go(w, x, bound));
            named.iter_mut().for_each(|(_, x)| go(w, x, bound));
        }
        ExprKind::Vec(v) | ExprKind::List(v) => v.iter_mut().for_each(|x| go(w, x, bound)),
        ExprKind::Closure { params, body } => {
            let Block { locals, result } = &mut **body;
            let mut inner = bound.clone();
            inner.extend(params.iter().map(|(p, _)| p.clone()));
            inner.extend(binds(locals));
            locals.iter_mut().for_each(|s| go_stmt(w, s, &inner));
            go(w, result, &inner);
        }
    }
}

pub(crate) fn go_domain(w: &mut dyn Walk, d: &mut Domain, bound: &Names) {
    match d {
        Domain::Range(e) => go(w, e, bound),
        Domain::Choice(v) => v.iter_mut().for_each(|x| go(w, x, bound)),
    }
}

pub(crate) fn go_stmt(w: &mut dyn Walk, st: &mut Stmt, bound: &Names) {
    if w.stmt(st, bound) {
        return;
    }
    let mut each = |xs: Vec<Option<&mut Expr>>| {
        xs.into_iter().flatten().for_each(|e| go(w, e, bound));
    };
    match &mut st.kind {
        StmtKind::Let { value: e, .. }
        | StmtKind::Named { value: e, .. }
        | StmtKind::Def { value: e, .. }
        | StmtKind::Where(e)
        | StmtKind::Emit(e) => go(w, e, bound),
        StmtKind::Fn { params, body, defaults, .. } => {
            let mut inner = bound.clone();
            inner.extend(params.iter().map(|(p, _)| p.clone()));
            defaults.iter_mut().for_each(|(_, e)| go(w, e, &inner));
            go(w, body, &inner);
        }
        StmtKind::Param { domain, default, .. } => {
            if let Some(d) = domain {
                go_domain(w, d, bound);
            }
            if let Some(e) = default {
                go(w, e, bound);
            }
        }
        StmtKind::Finish { subject, material, inside, .. } => {
            each(vec![Some(subject), material.as_mut(), inside.as_mut()]);
        }
        StmtKind::Break { subject, fracture } => each(vec![Some(subject), Some(fracture)]),
        StmtKind::Relief { subject, depth, material, .. } => {
            each(vec![Some(subject), depth.as_mut(), material.as_mut()]);
        }
        StmtKind::Attach { subject, to, by, at, roll, .. } => {
            each(vec![Some(subject), to.as_mut(), by.as_mut(), at.as_mut(), roll.as_mut()]);
        }
        StmtKind::Joint { of, on, to, by, dof, .. } => {
            each(vec![Some(of), on.as_mut(), to.as_mut(), by.as_mut()]);
            match dof {
                Some(Dof::Coupled { expr, .. }) => go(w, expr, bound),
                Some(Dof::Param { domain, rest, .. }) => {
                    if let Some(d) = domain {
                        go_domain(w, d, bound);
                    }
                    if let Some(e) = rest {
                        go(w, e, bound);
                    }
                }
                None => {}
            }
        }
        StmtKind::Animate { domain, period, rate, ease, .. } => {
            each(vec![domain.as_mut(), period.as_mut(), rate.as_mut(), ease.as_mut()]);
        }
        StmtKind::Import { .. } | StmtKind::Shape { .. } => {}
    }
}

/// The names that `e` reads, call heads included.
pub(crate) fn free(e: &Expr) -> BTreeSet<String> {
    struct Free(BTreeSet<String>);
    impl Walk for Free {
        fn expr(&mut self, e: &mut Expr, bound: &Names) -> bool {
            if let ExprKind::Name(n) = &e.kind {
                if !bound.contains(n) {
                    self.0.insert(n.clone());
                }
            }
            false
        }
    }
    let mut w = Free(BTreeSet::new());
    go(&mut w, &mut e.clone(), &Names::new());
    w.0
}

/// The option `e` at the place that reads the pick. A name takes the position of the read. A
/// call keeps its own, because its arguments are written in the choice set.
fn at(e: &Expr, span: Span) -> Expr {
    let mut new = e.clone();
    let mut cur = &mut new;
    loop {
        if matches!(cur.kind, ExprKind::Call { .. }) {
            return new;
        }
        cur.span = span;
        match &mut cur.kind {
            ExprKind::Field(b, _) => cur = b,
            _ => return new,
        }
    }
}

/// A row that this module reports: code, text, place, and the shape it is in.
#[derive(Clone, Debug)]
pub struct Row {
    pub code: &'static str,
    pub msg: String,
    pub span: Span,
}

#[derive(Default)]
struct Rows(Vec<Row>);

impl Rows {
    fn add(&mut self, code: &'static str, msg: String, span: Span) {
        let msg = plain(&msg);
        if !self.0.iter().any(|r| r.code == code && r.msg == msg && r.span.start == span.start) {
            self.0.push(Row { code, msg, span });
        }
    }
}

/// Put the chosen option in the place of each pick.
struct Subst<'a> {
    /// The name of a pick → `(option name, expression)`.
    chosen: &'a BTreeMap<String, (String, Expr)>,
    rows: &'a mut Rows,
    /// The picks whose option a local name would hide.
    kept: BTreeSet<String>,
}

/// The `let` that holds the option of a pick, away from the local names. [`plain`] gives the
/// name of the pick again.
fn use_name(pick: &str) -> String {
    format!("{pick}‹›")
}

impl Subst<'_> {
    /// The option in the place of the read. A binder can have a name that the option reads, and
    /// the option must keep its meaning. It then gets a `let` of its own in the shape
    /// ([`build`]), with a name that no source can write.
    fn take(&mut self, name: &str, span: Span, bound: &Names) -> Expr {
        let (_, e) = &self.chosen[name];
        if free(e).iter().any(|v| bound.contains(v)) {
            self.kept.insert(name.to_string());
            return ExprKind::Name(use_name(name)).spanned(span);
        }
        at(e, span)
    }
}

impl Walk for Subst<'_> {
    fn expr(&mut self, e: &mut Expr, bound: &Names) -> bool {
        let span = e.span;
        match &mut e.kind {
            ExprKind::Name(n) if self.chosen.contains_key(n.as_str()) && !bound.contains(n) => {
                let n = n.clone();
                *e = self.take(&n, span, bound);
                true
            }
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(n) = &head.kind else { return false };
                let n = n.clone();
                if bound.contains(&n) || !self.chosen.contains_key(&n) {
                    return false;
                }
                // `ring(…)` stays the head, also when a pick has the name `ring`
                let builtin = OPERATOR_HEADS.contains(&n.as_str());
                let (opt, option) = &self.chosen[&n];
                if !builtin && matches!(option.kind, ExprKind::Call { .. }) {
                    self.rows.add(
                        "E-CALL",
                        format!(
                            "`{n}(…)`: the option `{opt}` already has its arguments. Write `{n}` \
                             without arguments, or put the arguments in the choice set (§11)"
                        ),
                        span,
                    );
                    *e = at(option, span);
                    return true;
                }
                if let Some(v) = free(option).into_iter().find(|v| !builtin && bound.contains(v)) {
                    self.rows.add(
                        "E-BIND",
                        format!(
                            "`{n}(…)` calls the option `{opt}` at a place where `{v}` names a local \
                             value. Give the local value another name (§11)"
                        ),
                        span,
                    );
                } else if !builtin {
                    **head = at(option, head.span);
                }
                pos.iter_mut().for_each(|x| go(self, x, bound));
                named.iter_mut().for_each(|(_, x)| go(self, x, bound));
                true
            }
            _ => false,
        }
    }
}

// ------------------------------------------------------------ the files of a program

#[derive(Clone)]
struct Wanted {
    name: String,
    shape: String,
    chosen: Chosen,
}

struct File {
    path: Option<PathBuf>,
    src: String,
    nodes: Vec<Stmt>,
    imports: BTreeMap<String, usize>,
    /// The picks of each shape that has one, in the order of the file.
    picks: Vec<(String, Vec<Pick>)>,
    /// Shape → the names that hold a pick.
    units: HashMap<String, Names>,
    rows: Rows,
    wanted: Vec<Wanted>,
    variants: Vec<Stmt>,
    /// The picks of the entry shape that have no option ([`leave_open`]).
    open: Rc<Vec<OpenPick>>,
}

/// What the check of an imported file needs ([`Module::picks`]).
pub struct FilePicks {
    pub rows: Vec<Row>,
    /// The name of each variant → the options that are not the defaults, for a message.
    pub variants: BTreeMap<String, String>,
    pub shapes: Rc<Vec<ShapePicks>>,
}

/// The picks of one shape, as the checker reads them.
pub struct ShapePicks {
    pub shape: String,
    /// `(name, name of the default option, a statement reads it)`.
    pub picks: Vec<(String, String, bool)>,
    /// The names that hold a pick: the picks, and each part or `let` that is one.
    pub units: HashSet<String>,
}

fn body_of<'a>(nodes: &'a [Stmt], shape: &str) -> Option<&'a [Stmt]> {
    nodes.iter().find_map(|n| match &n.kind {
        StmtKind::Shape { name, body } if name == shape => Some(body.as_slice()),
        _ => None,
    })
}

impl File {
    fn picks(&self, shape: &str) -> &[Pick] {
        self.picks.iter().find(|(n, _)| n == shape).map_or(&[], |(_, p)| p)
    }

    fn defaults(&self, shape: &str) -> Chosen {
        self.picks(shape).iter().map(|p| p.default).collect()
    }

    /// The name of the variant of `shape` with the options `chosen`.
    fn demand(&mut self, shape: &str, chosen: Chosen) -> String {
        let nums: Vec<String> =
            chosen.iter().map(|i| i.map(|i| i.to_string()).unwrap_or_default()).collect();
        let name = format!("{shape}‹{}›", nums.join(","));
        if !self.wanted.iter().any(|w| w.name == name) {
            self.wanted.push(Wanted { name: name.clone(), shape: shape.to_string(), chosen });
        }
        name
    }

    fn picks_info(&self) -> FilePicks {
        let said = |w: &Wanted| {
            let each = self.picks(&w.shape).iter().zip(&w.chosen);
            each.filter(|(p, i)| i.is_some() && **i != p.default)
                .filter_map(|(p, i)| Some(format!("`{}` = `{}`", p.name, p.options.get((*i)?)?.name)))
                .collect::<Vec<_>>()
                .join(" and ")
        };
        let default = |p: &Pick| p.default.map_or_else(String::new, |i| p.options[i].name.clone());
        FilePicks {
            rows: self.rows.0.clone(),
            variants: self.wanted.iter().map(|w| (w.name.clone(), said(w))).collect(),
            shapes: self
                .picks
                .iter()
                .map(|(shape, ps)| ShapePicks {
                    shape: shape.clone(),
                    picks: ps.iter().map(|p| (p.name.clone(), default(p), p.used)).collect(),
                    units: self.units.get(shape).cloned().unwrap_or_default(),
                })
                .collect::<Vec<_>>()
                .into(),
        }
    }

    /// `nodes` with the variants. A caller with no name takes the first or the last shape, so
    /// a variant is neither.
    fn assemble<'a>(&self, nodes: Vec<Stmt>, variants: impl Iterator<Item = &'a Stmt>) -> Vec<Stmt> {
        let is_shape = |s: &&Stmt| matches!(s.kind, StmtKind::Shape { .. });
        let first = nodes.iter().position(|s| is_shape(&s));
        let many = nodes.iter().filter(is_shape).count() > 1;
        let split = first.map_or(0, |i| i + usize::from(many));
        let mut out = nodes;
        let tail = out.split_off(split);
        out.extend(variants.cloned());
        out.extend(tail);
        crate::level::mark(&out);
        out
    }
}

/// `{pick: (option name, expression)}` with each pick inside an option replaced too.
fn settled(picks: &[Pick], chosen: &Chosen, rows: &mut Rows) -> BTreeMap<String, (String, Expr)> {
    fn settle(
        i: usize,
        picks: &[Pick],
        chosen: &Chosen,
        rows: &mut Rows,
        out: &mut BTreeMap<String, (String, Expr)>,
    ) {
        let p = &picks[i];
        let Some(k) = chosen[i].filter(|_| !out.contains_key(&p.name)) else { return };
        if k >= OPEN {
            let name = open_name(k - OPEN);
            out.insert(p.name.clone(), (name.clone(), ExprKind::Name(name).spanned(p.span)));
            return;
        }
        let opt = &p.options[k];
        for name in free(&opt.expr) {
            if let Some(j) = picks.iter().position(|q| q.name == name).filter(|j| *j != i) {
                settle(j, picks, chosen, rows, out);
            }
        }
        let mut e = opt.expr.clone();
        go(&mut Subst { chosen: out, rows, kept: BTreeSet::new() }, &mut e, &Names::new());
        out.insert(p.name.clone(), (opt.name.clone(), e));
    }
    let mut out = BTreeMap::new();
    for i in 0..picks.len() {
        settle(i, picks, chosen, rows, &mut out);
    }
    out
}

/// Name the variant that each instance of a shape with picks builds.
struct Variants<'a> {
    files: &'a mut [File],
    file: usize,
    /// The shape that the walk is in.
    shape: Option<&'a str>,
}

/// Where the value of `name` is written: its file and its statement. It goes through a `let`
/// that gives another name to a value. `None` for a name with no value.
fn origin(files: &[File], file: usize, shape: Option<&str>, name: &str) -> Option<(usize, u32)> {
    let (mut file, mut name) = (file, name);
    let mut body = shape.and_then(|s| body_of(&files[file].nodes, s));
    let find = |b: &'_ [Stmt], n: &str| b.iter().position(|s| stmt_name(s) == Some(n));
    let mut at = None;
    for _ in 0..32 {
        let local = body.and_then(|b| find(b, name).map(|i| &b[i]));
        if local.is_none() {
            body = None;
        }
        let nodes = &files[file].nodes;
        let st = local.or_else(|| find(nodes, name).map(|i| &nodes[i]))?;
        at = Some((file, st.span.start));
        let (StmtKind::Let { value, .. } | StmtKind::Def { value, .. }) = &st.kind else { break };
        match reference(value) {
            Some((None, n)) => name = n,
            Some((Some(a), n)) if body.is_none_or(|b| find(b, a).is_none()) => {
                let Some(f) = files[file].imports.get(a) else { break };
                (file, body, name) = (*f, None, n);
            }
            _ => break,
        }
    }
    at
}

impl Variants<'_> {
    /// The file whose shape `name` a reference names, when that shape has picks.
    fn target(&self, alias: Option<&str>, name: &str, bound: &Names) -> Option<usize> {
        if bound.contains(alias.unwrap_or(name)) {
            return None;
        }
        let f = match alias {
            None => self.file,
            Some(a) => *self.files[self.file].imports.get(a)?,
        };
        (!self.files[f].picks(name).is_empty()).then_some(f)
    }

    fn refuse(&mut self, code: &'static str, msg: String, span: Span) {
        self.files[self.file].rows.add(code, msg, span);
    }

    /// The argument `e` reads a pick with no option. The callee then has none either, when the
    /// callee knows EACH option of that pick, as the same thing. `None` for another argument.
    fn choose_open(
        &mut self,
        f: usize,
        p: &Pick,
        e: &Expr,
        alias: Option<&str>,
        shape: &str,
        bound: &Names,
    ) -> Option<Option<usize>> {
        let open = self.files[self.file].open.clone();
        let read: Vec<usize> = (0..open.len()).filter(|k| free(e).contains(&open_name(*k))).collect();
        let k = *read.first()?;
        let whole = matches!(&e.kind, ExprKind::Name(_));
        let known = |(_, x): &(String, Expr)| {
            // the text of a member has a meaning in the file of the entry shape only
            let member = alias.zip(text_of(x)).is_some_and(|(a, t)| {
                t.strip_prefix(a).and_then(|r| r.strip_prefix('.')).is_some_and(|r| p.find(r).is_some())
            });
            let plain = matches!(x.kind, ExprKind::Name(_)) || (self.file == 0 && (f == 0 || member));
            plain && self.choose(f, p, x, alias, shape, bound).is_some()
        };
        if whole && open[k].options.iter().all(known) {
            return Some(Some(OPEN + k));
        }
        read.iter().for_each(|k| open[*k].failed.set(true));
        Some(None)
    }

    /// The argument `e` names an option of the shape that the call builds. An importer can
    /// also write the member: `cab.lever` is the option `lever` of a shape in `cab`.
    fn choose(
        &mut self,
        f: usize,
        p: &Pick,
        e: &Expr,
        alias: Option<&str>,
        shape: &str,
        bound: &Names,
    ) -> Option<usize> {
        if let Some(open) = self.choose_open(f, p, e, alias, shape, bound) {
            return open;
        }
        let t = text_of(e);
        // a binder has no value that the text shows; a name of the shape or of the file has one
        let own = self.shape.and_then(|s| body_of(&self.files[self.file].nodes, s));
        let own = own.map(binds).unwrap_or_default();
        let local = free(e).iter().any(|n| bound.contains(n) && !own.contains(n));
        let mut i = t.as_ref().filter(|_| !local).and_then(|t| p.find(t));
        if let (Some(_), Some(t)) = (i, &t) {
            // a name with no value here can only be the option
            let two_things = |n: &String| {
                let here = origin(self.files, self.file, self.shape, n);
                here.is_some() && here != origin(self.files, f, Some(shape), n)
            };
            if let Some(other) = free(e).into_iter().find(two_things) {
                let fix = match alias {
                    Some(a) => format!("Write `{a}.{t}` for the option"),
                    None => "Give one of the two another name".to_string(),
                };
                let msg = format!(
                    "`{shape}({0}: …)`: `{t}` is an option of '{0}', and `{other}` names another \
                     thing here. {fix} (§11)",
                    p.name
                );
                self.refuse("E-CONSTR", msg, e.span);
                return None;
            }
        }
        if let (None, Some(a), Some(t)) = (i, alias.filter(|a| !bound.contains(*a)), &t) {
            i = t.strip_prefix(a).and_then(|r| r.strip_prefix('.')).and_then(|r| p.find(r));
        }
        if i.is_none() && !p.names().is_empty() {
            let said = t.map_or_else(|| "this value".to_string(), |t| format!("`{t}`"));
            let msg = format!(
                "`{shape}({}: …)`: {said} is not an option of '{}'. A pick takes the name of one \
                 of its options: {} (§11)",
                p.name,
                p.name,
                p.listed()
            );
            self.refuse("E-CONSTR", msg, e.span);
        }
        i
    }
}

/// `(alias, name)` of a name or of a member of an import.
fn reference(e: &Expr) -> Option<(Option<&str>, &str)> {
    match &e.kind {
        ExprKind::Name(n) => Some((None, n)),
        ExprKind::Field(b, m) => match &b.kind {
            ExprKind::Name(a) => Some((Some(a), m)),
            _ => None,
        },
        _ => None,
    }
}

fn rename(e: &mut Expr, to: String) {
    if let ExprKind::Name(n) | ExprKind::Field(_, n) = &mut e.kind {
        *n = to;
    }
}

impl Walk for Variants<'_> {
    fn expr(&mut self, e: &mut Expr, bound: &Names) -> bool {
        let span = e.span;
        if let Some((alias, name)) = reference(e) {
            let Some(f) = self.target(alias, name, bound) else { return false };
            let name = name.to_string();
            let chosen = self.files[f].defaults(&name);
            let to = self.files[f].demand(&name, chosen);
            rename(e, to);
            return true;
        }
        let ExprKind::Call { head, pos, named } = &mut e.kind else { return false };
        let Some((alias, name)) = reference(head) else { return false };
        let Some(f) = self.target(alias, name, bound) else { return false };
        let (alias, name) = (alias.map(str::to_string), name.to_string());
        let alias = alias.as_deref();
        let picks = self.files[f].picks(&name).to_vec();
        let mut chosen = self.files[f].defaults(&name);
        // take the arguments of the picks out of the call
        let mut keep = Vec::with_capacity(pos.len());
        for (i, x) in std::mem::take(pos).into_iter().enumerate() {
            let Some(k) = picks.iter().position(|p| p.index == i) else {
                keep.push(x);
                continue;
            };
            let p = &picks[k];
            if named.iter().any(|(n, _)| *n == p.name) {
                let msg = format!("`{name}` gets '{}' two times. Give it once (§11)", p.name);
                self.refuse("E-ARG", msg, span);
            } else if let Some(o) = self.choose(f, p, &x, alias, &name, bound) {
                chosen[k] = Some(o);
            }
        }
        *pos = keep;
        for (k, p) in picks.iter().enumerate() {
            if let Some(j) = named.iter().position(|(n, _)| *n == p.name) {
                let (_, x) = named.remove(j);
                if let Some(o) = self.choose(f, p, &x, alias, &name, bound) {
                    chosen[k] = Some(o);
                }
            }
        }
        pos.iter_mut().for_each(|x| go(self, x, bound));
        named.iter_mut().for_each(|(_, x)| go(self, x, bound));
        let to = self.files[f].demand(&name, chosen);
        rename(head, to);
        true
    }
}

/// What the shape does with its picks: the reads, the ports, and `animate`, which has no
/// meaning for a pick. Each other use is legal when it is legal for the option.
struct Uses<'a> {
    picks: &'a mut Vec<Pick>,
    /// A name that holds a pick → the index of the pick.
    units: HashMap<String, usize>,
    rows: &'a mut Rows,
}

impl Uses<'_> {
    fn pick(&self, e: &Expr, bound: &Names) -> Option<usize> {
        let ExprKind::Name(n) = &e.kind else { return None };
        self.picks.iter().position(|p| p.name == *n).filter(|_| !bound.contains(n))
    }
}

impl Walk for Uses<'_> {
    fn expr(&mut self, e: &mut Expr, bound: &Names) -> bool {
        if let Some(k) = self.pick(e, bound) {
            self.picks[k].used = true;
        }
        if let ExprKind::Field(b, m) = &e.kind {
            if let ExprKind::Name(n) = &b.kind {
                let unit = self.units.get(n).filter(|_| !bound.contains(n)).copied();
                if let Some(k) = unit.filter(|_| !FIELDS.contains(&m.as_str())) {
                    self.picks[k].ports.push((m.clone(), format!("{n}.{m}"), e.span));
                }
            }
        }
        false
    }

    fn stmt(&mut self, st: &mut Stmt, _bound: &Names) -> bool {
        if kind_of(st).is_some() {
            return true;
        }
        match &st.kind {
            StmtKind::Animate { name, .. } => {
                if self.picks.iter().any(|p| p.name == *name) {
                    let msg = format!(
                        "animate '{name}': a pick has no value between two options, so it cannot \
                         move. Animate a joint or a number param, and set '{name}' for each build \
                         (§11)"
                    );
                    self.rows.add("E-ANIM", msg, st.span);
                }
            }
            StmtKind::Attach { subject, by: Some(by), .. }
            | StmtKind::Joint { of: subject, by: Some(by), .. } => {
                if let (ExprKind::Name(s), ExprKind::Name(port)) = (&subject.kind, &by.kind) {
                    if let Some(k) = self.units.get(s) {
                        self.picks[*k].ports.push((port.clone(), format!("by: {port}"), by.span));
                    }
                }
            }
            _ => {}
        }
        false
    }
}

/// Each name that `e` reads in the shape, through its bindings and the options of its picks.
fn reach(body: &[Stmt], e: &Expr) -> BTreeSet<String> {
    let mut defs: HashMap<&str, Vec<BTreeSet<String>>> = HashMap::new();
    for s in body {
        match &s.kind {
            StmtKind::Let { name, value, .. } | StmtKind::Named { name, value, .. } => {
                defs.insert(name, vec![free(value)]);
            }
            StmtKind::Fn { name, params, body, defaults, .. } => {
                let mut names = free(body);
                defaults.iter().for_each(|(_, e)| names.extend(free(e)));
                params.iter().for_each(|(p, _)| {
                    names.remove(p);
                });
                defs.insert(name, vec![names]);
            }
            StmtKind::Param { name, domain: Some(Domain::Choice(v)), .. } if kind_of(s).is_some() => {
                defs.insert(name, v.iter().map(free).collect());
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    let mut todo = vec![free(e)];
    while let Some(names) = todo.pop() {
        for n in names {
            if let Some(more) = defs.get(n.as_str()).filter(|_| !out.contains(&n)) {
                todo.extend(more.iter().cloned());
            }
            out.insert(n);
        }
    }
    out
}

/// Does the formula of the joint `st` read a pick, also through the range of a param? Then no
/// one option gives the range of the joint (AF-433).
fn formula_picks(body: &[Stmt], st: &Stmt, picks: &[Pick]) -> bool {
    let StmtKind::Joint { dof: Some(Dof::Coupled { expr, .. }), .. } = &st.kind else { return false };
    let mut names = reach(body, expr);
    for s in body {
        match &s.kind {
            StmtKind::Param { name, domain: Some(Domain::Range(e)), .. } if names.contains(name) => {
                names.extend(reach(body, e));
            }
            _ => {}
        }
    }
    picks.iter().any(|p| names.contains(&p.name))
}

/// What a name means in a shape, or in its file.
enum Scope<'a> {
    File,
    Body(&'a [Stmt]),
    /// The body of a `fn`: its params hide the names around it.
    Fn(&'a [(String, Option<String>)], &'a Scope<'a>),
}

impl<'a> Scope<'a> {
    fn hides(&self, name: &str) -> bool {
        match self {
            Scope::File => false,
            Scope::Body(b) => b.iter().any(|s| stmt_name(s) == Some(name)),
            Scope::Fn(ps, up) => ps.iter().any(|(p, _)| p == name) || up.hides(name),
        }
    }
}

pub(crate) fn stmt_name(st: &Stmt) -> Option<&str> {
    match &st.kind {
        StmtKind::Joint { name, .. } | StmtKind::Animate { name, .. } | StmtKind::Shape { name, .. } => {
            Some(name)
        }
        _ => declared(st),
    }
}

/// A file whose names [`ports`] reads: one of an elaboration, or one of the checker.
#[derive(Clone, Copy)]
enum Source<'a> {
    Files(&'a [File], usize),
    Root(&'a [Stmt], &'a HashMap<String, Rc<Module>>),
    Module(&'a Module),
}

impl<'a> Source<'a> {
    fn nodes(self) -> &'a [Stmt] {
        match self {
            Source::Files(files, i) => &files[i].nodes,
            Source::Root(nodes, _) => nodes,
            Source::Module(m) => &m.nodes,
        }
    }

    fn import(self, alias: &str) -> Option<Source<'a>> {
        match self {
            Source::Files(files, i) => files[i].imports.get(alias).map(|k| Source::Files(files, *k)),
            Source::Root(_, modules) => modules.get(alias).map(|m| Source::Module(m)),
            Source::Module(m) => m.imports.get(alias).map(|m| Source::Module(m)),
        }
    }
}

/// The ports of the instance that `e` builds, in their order, with no port for plain geometry.
/// `None` when the text does not show what `e` builds.
fn ports(src: Source, scope: &Scope, e: &Expr, depth: usize) -> Option<Vec<String>> {
    members(src, scope, e, depth, NamedTag::Anchor, &[])
}

/// The heads that build copies of their `of` body.
const ARRAYS: &[&str] =
    &["grid", "linear", "ring", "radial", "place", "map", "mirror", "scatter"];

/// The array call `e` and its `of` body.
fn array_of(e: &Expr) -> Option<&Expr> {
    let mut of = None;
    let mut e = e;
    while let ExprKind::Clause { word, head, arg } = &e.kind {
        if word == "of" {
            of = Some(&**arg);
        }
        e = head;
    }
    let ExprKind::Call { head, .. } = &e.kind else { return None };
    let ExprKind::Name(h) = &head.kind else { return None };
    of.filter(|_| ARRAYS.contains(&h.as_str()))
}

/// These make one body of what they read, so the result has no parts.
const ONE_PIECE: &[&str] = &["extrude", "thicken", "revolve", "shell"];

/// These change each part and keep its name.
const EACH_PIECE: &[&str] = &["bevel", "round", "offset", "double_sided"];

/// The ports, or with [`NamedTag::Part`] the parts. An array has the parts of its copies.
/// `path` goes down to a part of a part first: `["inner"]` gives the parts of the part `inner`.
fn members(
    src: Source,
    scope: &Scope,
    e: &Expr,
    depth: usize,
    tag: NamedTag,
    path: &[&str],
) -> Option<Vec<String>> {
    if depth > 32 {
        return None;
    }
    let e = peel_transforms(e);
    if let ExprKind::Bin(op, ..) = &e.kind {
        return matches!(op.as_str(), "∪" | "∩" | "∖").then(Vec::new); // `a - b` can be a vector
    }
    let op = if let ExprKind::Pipe(_, right) = &e.kind { right.as_ref() } else { e };
    let head = match &op.kind {
        ExprKind::Call { head, .. } => Some(head.as_ref()),
        ExprKind::Name(_) if !std::ptr::eq(op, e) => Some(op),
        _ => None,
    };
    if let (NamedTag::Part, Some(ExprKind::Name(h))) = (tag, head.map(|h| &h.kind)) {
        if ONE_PIECE.contains(&h.as_str()) && !scope.hides(h) {
            return Some(Vec::new());
        }
        if let (ExprKind::Pipe(left, _), true) = (&e.kind, EACH_PIECE.contains(&h.as_str()) && !scope.hides(h)) {
            return members(src, scope, left, depth + 1, tag, path);
        }
    }
    if let Some(copy) = array_of(e).filter(|_| tag == NamedTag::Part) {
        return match &copy.kind {
            ExprKind::Closure { params, body } if body.locals.is_empty() => {
                members(src, &Scope::Fn(params, scope), &body.result, depth + 1, tag, path)
            }
            ExprKind::Closure { .. } | ExprKind::List(_) => None,
            _ => members(src, scope, copy, depth + 1, tag, path),
        };
    }
    let (called, target) = match &e.kind {
        ExprKind::Call { head, .. } => (true, head.as_ref()),
        _ => (false, e),
    };
    let (alias, name) = reference(target)?;
    if let Some(a) = alias {
        let f = src.import(a).filter(|_| !scope.hides(a))?;
        return members_named(f, &Scope::File, name, depth, tag, path);
    }
    let got = members_named(src, scope, name, depth, tag, path);
    got.or_else(|| (called && PRIM_HEADS.contains(&name)).then(Vec::new))
}

fn members_named(
    src: Source,
    scope: &Scope,
    name: &str,
    depth: usize,
    tag: NamedTag,
    path: &[&str],
) -> Option<Vec<String>> {
    let local = match scope {
        Scope::File => None,
        Scope::Fn(ps, _) if ps.iter().any(|(p, _)| p == name) => return None,
        Scope::Fn(_, up) => {
            if up.hides(name) {
                return members_named(src, up, name, depth, tag, path);
            }
            None
        }
        Scope::Body(b) => b.iter().find(|s| stmt_name(s) == Some(name)),
    };
    let here = local.is_some();
    let st = local.or_else(|| src.nodes().iter().find(|s| stmt_name(s) == Some(name)))?;
    let around = if here { scope } else { &Scope::File };
    match &st.kind {
        StmtKind::Shape { body, .. } if !path.is_empty() => {
            let value = part_value(body, path[0])?;
            members(src, &Scope::Body(body), value, depth + 1, tag, &path[1..])
        }
        StmtKind::Shape { body, .. } => Some(
            body.iter()
                .filter_map(|s| match &s.kind {
                    StmtKind::Named { tag: t, name, .. } if *t == tag => Some(name.clone()),
                    _ => None,
                })
                .collect(),
        ),
        StmtKind::Let { value, .. }
        | StmtKind::Def { value, .. }
        | StmtKind::Named { tag: NamedTag::Part, value, .. } => members(src, around, value, depth + 1, tag, path),
        StmtKind::Fn { params, body, .. } => {
            members(src, &Scope::Fn(params, around), body, depth + 1, tag, path)
        }
        _ => None,
    }
}

/// The parts and the `let`s of a shape: the names that can hold an instance.
fn held(body: &[Stmt]) -> HashMap<&str, &Expr> {
    body.iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Let { name, value, .. }
            | StmtKind::Named { tag: NamedTag::Part, name, value } => Some((name.as_str(), value)),
            _ => None,
        })
        .collect()
}

/// The value of the part `name` of a shape.
fn part_value<'a>(body: &'a [Stmt], name: &str) -> Option<&'a Expr> {
    body.iter().find_map(|s| match &s.kind {
        StmtKind::Named { tag: NamedTag::Part, name: n, value } if n == name => Some(value),
        _ => None,
    })
}

/// For each instance `p` with a `finish p.part`: the parts of `p`, when the text shows them. The
/// key of a part of a part is its path, `p.inner`.
pub(crate) fn finish_parts(
    program: &[Stmt],
    modules: &HashMap<String, Rc<Module>>,
    body: &[Stmt],
) -> HashMap<String, Vec<String>> {
    let src = Source::Root(program, modules);
    let lets = finish_lets(body);
    let mut out = HashMap::new();
    for s in body {
        let StmtKind::Finish { subject, .. } = &s.kind else { continue };
        for (target, _) in finish_entries(subject, None, &lets).1 {
            let Some(path) = field_path(target) else { continue };
            let Some(value) = part_value(body, path[0]) else { continue };
            for i in 1..path.len() {
                let down = &path[1..i];
                let has = members(src, &Scope::Body(body), value, 0, NamedTag::Part, down);
                let Some(has) = has else { break };
                out.insert(path[..i].join("."), has);
            }
        }
    }
    out
}

/// The entries of a list, `let t = [p.lid, p.base]`, or the one expression.
fn entries(e: &Expr) -> &[Expr] {
    match &e.kind {
        ExprKind::List(items) => items,
        _ => std::slice::from_ref(e),
    }
}

/// `planar(…) on p.body`, `faces(p.body, …)`, and a mark on one of them: a `finish` reads `p.body`.
fn faced(mut e: &Expr) -> &Expr {
    for _ in 0..16 {
        e = match &e.kind {
            ExprKind::At(base, _) => base, // a mark, `disc(r) on S @ (u, v)`
            ExprKind::Clause { word, arg, .. } if word == "on" => arg,
            // `grid(…) on S of { … }`: the `on` is inside of the `of`
            ExprKind::Clause { word, head, .. } if word == "of" => head,
            ExprKind::Call { head, pos, .. }
                if !pos.is_empty()
                    && matches!(&head.kind, ExprKind::Name(h) if h == "faces" || h == "caps") =>
            {
                &pos[0]
            }
            // `p.inner.lid` reads `p.inner` first
            ExprKind::Field(base, _) if matches!(base.kind, ExprKind::Field(..)) => base,
            _ => break,
        };
    }
    e
}

fn listed(names: &[String]) -> String {
    names.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")
}

pub(crate) fn member_text(name: &str, member: &str, has: &[String]) -> String {
    if has.is_empty() {
        return format!(
            "`finish {name}.{member}`: '{name}' is one piece, and it has no part `{member}`. Write \
             `finish {name}`, or select a face: `finish (planar(normal: (0, 0, 1)) on {name})` (§10)"
        );
    }
    let list = listed(has);
    format!("`finish {name}.{member}`: '{name}' has no part `{member}`. Its parts: {list} (§10)")
}

/// `(message, place)` for each `inst.port` in a value of the shape `body` that `inst` does not
/// have. `picked` answers for a name that holds a pick, and `role` for a side or an edge that a
/// surface names.
pub(crate) fn missing_ports(
    program: &[Stmt],
    modules: &HashMap<String, Rc<Module>>,
    body: &[Stmt],
    picked: &dyn Fn(&str) -> bool,
    role: &dyn Fn(&str) -> bool,
) -> Vec<(String, Span)> {
    struct Reads<'a> {
        src: Source<'a>,
        body: &'a [Stmt],
        held: HashMap<&'a str, &'a Expr>,
        picked: &'a dyn Fn(&str) -> bool,
        role: &'a dyn Fn(&str) -> bool,
        /// A name for `finish t`, which has no other use: `let t = p.body`, or a face of it.
        painted: HashMap<&'a str, (String, Span)>,
        out: Vec<(String, Span)>,
    }
    impl Walk for Reads<'_> {
        fn expr(&mut self, e: &mut Expr, bound: &Names) -> bool {
            if let ExprKind::Name(n) = &e.kind {
                let row = self.painted.get(n.as_str()).filter(|_| !bound.contains(n));
                self.out.extend(row.cloned());
            }
            let ExprKind::Field(b, port) = &e.kind else { return false };
            let ExprKind::Name(name) = &b.kind else { return false };
            let value = self.held.get(name.as_str());
            let Some(value) = value.filter(|_| !bound.contains(name) && !(self.picked)(name)) else {
                return false;
            };
            if !(self.role)(port) {
                let has = ports(self.src, &Scope::Body(self.body), value, 0);
                if let Some(has) = has.filter(|h| !h.contains(port)) {
                    self.out.push((port_text(name, port, &has), e.span));
                }
            }
            false
        }
    }
    let src = Source::Root(program, modules);
    let held = held(body);
    let mut painted = HashMap::new();
    let names: HashMap<&str, &Expr> = (body.iter())
        .filter_map(|st| match &st.kind {
            StmtKind::Let { name, value, .. }
            | StmtKind::Named { tag: NamedTag::Surface, name, value } => Some((name.as_str(), value)),
            _ => None,
        })
        .collect();
    for (own, value) in &names {
        for e in entries(value).iter().map(faced) {
            let ExprKind::Field(b, member) = &e.kind else { continue };
            let ExprKind::Name(name) = &b.kind else { continue };
            let Some(value) = held.get(name.as_str()).filter(|_| !picked(name)) else { continue };
            let of = |tag| members(src, &Scope::Body(body), value, 0, tag, &[]);
            let Some(has) = of(NamedTag::Anchor).filter(|h| !h.contains(member)) else { continue };
            if of(NamedTag::Part).is_some_and(|p| p.contains(member)) {
                painted.entry(*own).or_insert((port_text(name, member, &has), e.span));
            }
        }
    }
    // `let u = t`, in any order
    loop {
        let more: Vec<_> = names
            .iter()
            .filter(|(n, _)| !painted.contains_key(*n))
            .filter_map(|(n, e)| {
                let row = entries(e).iter().map(faced).find_map(|x| match &x.kind {
                    ExprKind::Name(t) => painted.get(t.as_str()),
                    ExprKind::Field(b, _) => match &b.kind {
                        ExprKind::Name(t) => painted.get(t.as_str()), // `t.lid`
                        _ => None,
                    },
                    _ => None,
                });
                Some((*n, row?.clone()))
            })
            .collect();
        if more.is_empty() {
            break;
        }
        painted.extend(more);
    }
    let mut w = Reads { src, body, held, picked, role, painted, out: Vec::new() };
    let none = Names::new();
    for st in body {
        if matches!(&st.kind, StmtKind::Let { name, .. }
            | StmtKind::Named { tag: NamedTag::Surface, name, .. } if w.painted.contains_key(name.as_str()))
        {
            continue;
        }
        let seat = |subject: &Expr, by: &Option<Expr>| {
            // a port of another part is E-PORT-SUBJECT
            by.clone().filter(|by| match &by.kind {
                ExprKind::Field(b, _) => match (&b.kind, &subject.kind) {
                    (ExprKind::Name(b), ExprKind::Name(s)) => b == s,
                    (ExprKind::Name(_), _) => false,
                    _ => true,
                },
                _ => true,
            })
        };
        let reads = match &st.kind {
            StmtKind::Attach { subject, to, by, at, roll, .. } => {
                vec![to.clone(), seat(subject, by), at.clone(), roll.clone()]
            }
            StmtKind::Joint { of, to, by, dof, .. } => {
                let driver = match dof {
                    Some(Dof::Coupled { expr, .. }) => Some(expr.clone()),
                    _ => None,
                };
                vec![to.clone(), seat(of, by), driver]
            }
            // a mark on a part of an instance can be painted, and not raised
            StmtKind::Relief { subject, .. } => vec![Some(subject.clone())],
            StmtKind::Let { .. } | StmtKind::Named { .. } | StmtKind::Fn { .. } => {
                go_stmt(&mut w, &mut st.clone(), &none);
                continue;
            }
            _ => continue,
        };
        for mut e in reads.into_iter().flatten() {
            go(&mut w, &mut e, &none);
        }
    }
    w.out
}

fn port_text(name: &str, port: &str, has: &[String]) -> String {
    if has.is_empty() {
        return format!(
            "`{name}.{port}`: '{name}' has no ports. Select a place on it instead, for example \
             `(planar(normal: (0, 0, 1)) on {name}) @ center`, or build it from a shape with \
             `anchor {port} = …` (§10)"
        );
    }
    let list = listed(has);
    format!(
        "`{name}.{port}`: '{name}' has no port `{port}`. Its ports: {list}. Read one of these, or \
         add `anchor {port} = …` to its shape (§10)"
    )
}

/// The rules that the program text shows, for each shape of the file with picks.
fn check_file(files: &mut [File], file: usize) {
    let mut rows = Rows::default();
    for s in 0..files[file].picks.len() {
        let (shape, mut picks) = files[file].picks[s].clone();
        let body = body_of(&files[file].nodes, &shape).unwrap_or(&[]).to_vec();
        for p in &mut picks {
            check_set(&body, p, &mut rows);
        }
        for p in &mut picks {
            p.settle();
            check_default(p, &mut rows);
        }
        let defs = held(&body);
        let mut units: HashMap<String, usize> = HashMap::new();
        for start in defs.keys() {
            let mut seen = HashSet::from([*start]);
            let mut e = defs.get(start).copied();
            while let Some(ExprKind::Name(n)) = e.map(|e| &peel_transforms(e).kind) {
                if let Some(k) = picks.iter().position(|p| p.name == *n) {
                    units.insert(start.to_string(), k);
                    break;
                }
                if !seen.insert(n) {
                    break;
                }
                e = defs.get(n.as_str()).copied();
            }
        }
        units.extend(picks.iter().enumerate().map(|(k, p)| (p.name.clone(), k)));
        files[file].units.insert(shape.clone(), units.keys().cloned().collect());
        let mut uses = Uses { picks: &mut picks, units, rows: &mut rows };
        for st in &body {
            go_stmt(&mut uses, &mut st.clone(), &Names::new());
        }
        for p in &picks {
            check_ports(files, file, &body, p, &mut rows);
        }
        files[file].picks[s].1 = picks;
    }
    files[file].rows = rows;
}

fn check_set(body: &[Stmt], p: &mut Pick, rows: &mut Rows) {
    let n = &p.name;
    if !p.set {
        let msg = format!(
            "param '{n}' picks a {0}, so it needs a choice set of names: `param {n}: {0} in <a, b> \
             = a` (§11)",
            p.kind
        );
        return rows.add("E-DELIM", msg, p.span);
    }
    for (i, o) in p.options.iter_mut().enumerate() {
        let name = &o.name;
        if name.is_empty() {
            let msg = format!(
                "param '{n}': option {} has no name. Give it one with `let`, and write that name in \
                 the choice set (§11)",
                i + 1
            );
            rows.add("E-CONSTR", msg, o.expr.span);
        } else if !o.usable {
            let msg = format!(
                "param '{n}' has two options with the name `{name}`. Remove one, or give one another \
                 name with `let` (§11)"
            );
            rows.add("E-CONSTR", msg, o.expr.span);
        } else if reach(body, &o.expr).contains(n) {
            let msg = format!(
                "param '{n}': the option `{name}` reads '{n}', so the pick depends on itself. Write \
                 the option without '{n}' (§11)"
            );
            rows.add("E-CONSTR", msg, o.expr.span);
            o.usable = false;
        }
    }
}

fn check_default(p: &Pick, rows: &mut Rows) {
    let names = p.names();
    let Some(first) = names.first() else { return };
    let Some(written) = &p.written else {
        let msg = format!(
            "param '{}' has no default. Write one of its options after the choice set: `= {first}` \
             (§11)",
            p.name
        );
        return rows.add("E-CONSTR", msg, p.span);
    };
    let t = text_of(written);
    if t.as_ref().and_then(|t| p.find(t)).is_none() {
        let said = t.map_or_else(|| "this value".to_string(), |t| format!("`{t}`"));
        let msg = format!(
            "param '{}': the default {said} is not one of its options: {}. Write one of these names, \
             or add it to the choice set (§11)",
            p.name,
            p.listed()
        );
        rows.add("E-CONSTR", msg, p.span);
    }
}

/// Each option has each port that the shape reads.
fn check_ports(files: &[File], file: usize, body: &[Stmt], p: &Pick, rows: &mut Rows) {
    for o in p.options.iter().filter(|o| o.usable && !p.ports.is_empty()) {
        let Some(has) = ports(Source::Files(files, file), &Scope::Body(body), &o.expr, 0) else { continue };
        let mut told = HashSet::new();
        for (port, said, span) in &p.ports {
            if has.contains(port) || !told.insert(port) {
                continue;
            }
            let list = has.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ");
            let list = if list.is_empty() { "none".to_string() } else { list };
            let name = &o.name;
            let msg = format!(
                "param '{}': the option `{name}` has no port `{port}`, and `{said}` reads it. The \
                 ports of `{name}`: {list}. Add `anchor {port} = …` to its shape, or take the option \
                 out of the choice set (§11)",
                p.name
            );
            rows.add("E-PORT-MISSING", msg, *span);
        }
    }
}

// ------------------------------------------------------------ the elaboration

/// The shape with the options `chosen`. With a `name` it is a variant, and it has no pick in
/// its interface.
fn build(files: &mut [File], file: usize, shape: &str, chosen: &Chosen, name: Option<&str>) -> Stmt {
    let f = &mut files[file];
    let node = f.nodes.iter().find(|n| matches!(&n.kind, StmtKind::Shape { name, .. } if name == shape));
    let mut node = node.expect("the shape is in the file").clone();
    let StmtKind::Shape { name: own, body } = &mut node.kind else { unreachable!() };
    let names = binds(body);
    let picks = f.picks(shape).to_vec();
    if !picks.is_empty() {
        let opts = settled(&picks, chosen, &mut f.rows);
        let read: Vec<bool> = body.iter().map(|st| formula_picks(body, st, &picks)).collect();
        for (st, read) in body.iter_mut().zip(read) {
            if let StmtKind::Joint { dof: Some(Dof::Coupled { picked, .. }), .. } = &mut st.kind {
                *picked = read;
            }
        }
        let mut w = Subst { chosen: &opts, rows: &mut f.rows, kept: BTreeSet::new() };
        body.iter_mut().for_each(|st| go_stmt(&mut w, st, &Names::new()));
        body.extend(w.kept.iter().map(|n| {
            let value = opts[n].1.clone();
            let span = value.span;
            StmtKind::Let { name: use_name(n), ann: None, value }.spanned(span)
        }));
    }
    if let Some(n) = name {
        body.retain(|st| kind_of(st).is_none());
        *own = n.to_string();
    }
    let mut w = Variants { files, file, shape: Some(shape) };
    body.iter_mut().for_each(|st| go_stmt(&mut w, st, &names));
    node
}

/// Build each variant that a program names. A variant can name others.
fn finish(files: &mut [File], file: usize) {
    let mut done = 0;
    while let Some(w) = files[file].wanted.get(done).cloned() {
        let node = build(files, file, &w.shape, &w.chosen, Some(&w.name));
        files[file].variants.push(node);
        done += 1;
    }
}

/// The nodes of a file: `top` gives the options of one shape, and the others keep the defaults.
fn stmts(files: &mut [File], file: usize, top: Option<(&str, &Chosen)>) -> Vec<Stmt> {
    let nodes = files[file].nodes.clone();
    nodes
        .into_iter()
        .map(|mut n| {
            if let StmtKind::Shape { name, .. } = &n.kind {
                let chosen = match top {
                    Some((t, c)) if t == name => c.clone(),
                    _ => files[file].defaults(name),
                };
                return build(files, file, name, &chosen, None);
            }
            go_stmt(&mut Variants { files, file, shape: None }, &mut n, &Names::new());
            n
        })
        .collect()
}

struct Graph {
    /// The program is the first file, and each importer is before the files that it imports.
    files: Vec<File>,
    /// The modules as they are on the disk.
    raw: HashMap<PathBuf, Rc<Module>>,
}

/// The program and each file that it imports. An import that fails stays as it is: the
/// checker reports it.
fn graph(program: &[Stmt], base_dir: Option<&Path>, resolver: &Resolver) -> Graph {
    struct Visit<'r> {
        resolver: &'r Resolver,
        cache: HashMap<PathBuf, Rc<Module>>,
        /// Finished files, the imported files first.
        order: Vec<File>,
        ids: HashMap<PathBuf, usize>,
    }
    impl Visit<'_> {
        fn file(&mut self, nodes: &[Stmt], base: Option<&Path>, path: Option<&Path>, src: &str) -> usize {
            let mut imports = BTreeMap::new();
            for st in nodes {
                let (StmtKind::Import { path: spec, alias }, Some(base)) = (&st.kind, base) else { continue };
                let Ok(p) = modules::resolve_path(spec, base, self.resolver) else { continue };
                let Ok(m) = modules::load(&p, &mut self.cache, &mut Vec::new(), self.resolver) else {
                    continue;
                };
                let id = match self.ids.get(&p) {
                    Some(id) => *id,
                    None => {
                        let id = self.file(&m.nodes, p.parent(), Some(&p), &m.src);
                        self.ids.insert(p, id);
                        id
                    }
                };
                imports.insert(modules::alias_of(alias.as_deref(), spec), id);
            }
            let picks = nodes
                .iter()
                .filter_map(|n| match &n.kind {
                    StmtKind::Shape { name, body } => Some((name.clone(), picks_of(body))),
                    _ => None,
                })
                .filter(|(_, p)| !p.is_empty())
                .collect();
            self.order.push(File {
                path: path.map(Path::to_path_buf),
                src: src.to_string(),
                nodes: nodes.to_vec(),
                imports,
                picks,
                units: HashMap::new(),
                rows: Rows::default(),
                wanted: Vec::new(),
                variants: Vec::new(),
                open: Rc::default(),
            });
            self.order.len() - 1
        }
    }
    let mut v = Visit { resolver, cache: HashMap::new(), order: Vec::new(), ids: HashMap::new() };
    v.file(program, base_dir, None, "");
    let n = v.order.len();
    let mut files = v.order;
    files.reverse();
    for f in &mut files {
        f.imports.values_mut().for_each(|i| *i = n - 1 - *i);
    }
    Graph { files, raw: v.cache }
}

impl Graph {
    /// Elaborate the imported files, and give the resolver that serves their modules.
    fn modules(&mut self, resolver: &Resolver) -> Resolver {
        let files = &mut self.files;
        let mut built: Vec<Vec<Stmt>> = vec![Vec::new()];
        for i in 1..files.len() {
            let base = stmts(files, i, None);
            finish(files, i);
            built.push(files[i].assemble(base, files[i].variants.iter()));
        }
        let mut out = resolver.clone();
        let mut done: HashMap<usize, Rc<Module>> = HashMap::new();
        for i in (1..files.len()).rev() {
            let (f, path) = (&files[i], files[i].path.clone().unwrap_or_default());
            let m = Rc::new(Module {
                path: path.clone(),
                nodes: std::mem::take(&mut built[i]),
                src: f.src.clone(),
                imports: f.imports.iter().map(|(a, k)| (a.clone(), done[k].clone())).collect(),
                picks: Some(Rc::new(f.picks_info())),
            });
            done.insert(i, m.clone());
            out.prepared.insert(path, m);
        }
        out
    }
}

/// The program that a build reads, and the resolver of its imports.
pub struct Prepared {
    pub program: Vec<Stmt>,
    pub resolver: Resolver,
    /// The values that are not picks.
    pub values: Map<String, Value>,
}

/// The program that a build of `shape` with `values` reads. A program with no pick comes back
/// as it is.
pub fn prepare(
    program: Vec<Stmt>,
    base_dir: Option<&Path>,
    resolver: &Resolver,
    shape: Option<&str>,
    values: &Map<String, Value>,
) -> Result<Prepared, String> {
    let picks = shape.and_then(|s| body_of(&program, s)).map(picks_of).unwrap_or_default();
    let mut chosen: Chosen = picks.iter().map(|p| p.default).collect();
    let mut numbers = Map::new();
    for (k, v) in values {
        match picks.iter().position(|p| p.name == *k) {
            Some(i) => chosen[i] = Some(picks[i].value(v)?),
            None => {
                let body = shape.and_then(|s| body_of(&program, s)).unwrap_or_default();
                let own = body.iter().find(|st| {
                    matches!(&st.kind, StmtKind::Param { name, .. } if name == k)
                });
                let v = match (own, v) {
                    (Some(st), Value::String(t)) => named_number(st, t, &program, body, base_dir, resolver)?,
                    _ => v.clone(),
                };
                numbers.insert(k.clone(), v);
            }
        }
    }
    let g = graph(&program, base_dir, resolver);
    Ok(elaborate(program, g, base_dir, resolver, shape, (&picks, &chosen), numbers))
}

/// The program of `g` with the options `chosen` of `shape`.
#[inline(never)] // one copy in the bundle of the browser
fn elaborate(
    program: Vec<Stmt>,
    mut g: Graph,
    base_dir: Option<&Path>,
    resolver: &Resolver,
    shape: Option<&str>,
    (picks, chosen): (&[Pick], &Chosen),
    numbers: Map<String, Value>,
) -> Prepared {
    if g.files.iter().all(|f| f.picks.is_empty()) {
        let mut resolver = resolver.clone();
        resolver.prepared.extend(g.raw);
        return with_defaults(program, base_dir, resolver, numbers);
    }
    for i in 0..g.files.len() {
        check_file(&mut g.files, i);
    }
    let base = stmts(&mut g.files, 0, shape.filter(|_| !picks.is_empty()).map(|s| (s, chosen)));
    finish(&mut g.files, 0);
    let resolver = g.modules(resolver);
    with_defaults(g.files[0].assemble(base, g.files[0].variants.iter()), base_dir, resolver, numbers)
}

/// A pick of the entry shape that has no option.
pub(crate) struct OpenPick {
    pub name: String,
    /// The name of each option, and its expression in the entry shape.
    pub options: Vec<(String, Expr)>,
    /// The option of the build.
    pub chosen: usize,
    /// An instance takes this pick, and does not know each option.
    failed: Cell<bool>,
}

/// The program of a build in which some picks have no option: a read of the pick `k` is the
/// name [`open_name`]. No source can write that name, and only a tape gives it a value
/// ([`crate::link`]). The program is the same one for EACH option, because nothing in the
/// elaboration reads which option it is.
pub(crate) struct Open {
    pub program: Vec<Stmt>,
    pub resolver: Resolver,
    pub picks: Vec<OpenPick>,
}

/// The name in the place of the pick `k` of an [`Open`] program.
fn open_name(k: usize) -> String {
    format!("‹{k}›")
}

/// The `k` of an [`open_name`].
pub(crate) fn open_index(name: &str) -> Option<usize> {
    name.strip_prefix('‹')?.strip_suffix('›')?.parse().ok()
}

/// The program of the build of `shape` with `values`, with each `Vec3` pick left open that
/// can be: no option of it reads another pick, and each instance that takes it knows all its
/// options, and `skip` does not name it. `None` when there is no such pick.
pub(crate) fn leave_open(
    src: &str,
    shape: &str,
    values: &str,
    base_dir: Option<&Path>,
    resolver: &Resolver,
    skip: &[String],
) -> Option<Open> {
    let values = values_from_json(values).ok()?;
    let program = crate::parser::parse(src).ok()?;
    // the modules as the author wrote them, and not those of the build
    let resolver = Resolver { prepared: HashMap::new(), ..resolver.clone() };
    let body = body_of(&program, shape)?;
    let picks = picks_of(body);
    let named = |e: &Expr| reach(body, e).iter().any(|n| picks.iter().any(|p| p.name == *n));
    let chosen: Option<Chosen> = (picks.iter())
        .map(|p| values.get(&p.name).map_or(Some(p.default), |v| p.value(v).ok().map(Some)))
        .collect();
    let chosen = chosen?;
    let mut left: Vec<usize> = (0..picks.len())
        .filter(|i| {
            let p = &picks[*i];
            p.kind == "Vec3" && !skip.contains(&p.name) && p.options.iter().all(|o| o.usable && !named(&o.expr))
        })
        .collect();
    while !left.is_empty() {
        let open: Option<Vec<OpenPick>> = (left.iter())
            .map(|i| {
                Some(OpenPick {
                    name: picks[*i].name.clone(),
                    options: picks[*i].options.iter().map(|o| (o.name.clone(), o.expr.clone())).collect(),
                    chosen: chosen[*i]?,
                    failed: Cell::new(false),
                })
            })
            .collect();
        let open = Rc::new(open?);
        let mut with = chosen.clone();
        left.iter().enumerate().for_each(|(k, i)| with[*i] = Some(OPEN + k));
        let mut g = graph(&program, base_dir, &resolver);
        g.files.iter_mut().for_each(|f| f.open = open.clone());
        let p = elaborate(program.clone(), g, base_dir, &resolver, Some(shape), (&picks, &with), Map::new());
        if open.iter().all(|o| !o.failed.get()) {
            let picks = Rc::into_inner(open)?;
            return Some(Open { program: p.program, resolver: p.resolver, picks });
        }
        left = (left.iter().zip(open.iter())).filter(|(_, o)| !o.failed.get()).map(|(i, _)| *i).collect();
    }
    None
}

/// The program with the default values of its `fn`s in place ([`crate::fn_defaults`]).
fn with_defaults(
    program: Vec<Stmt>,
    base_dir: Option<&Path>,
    resolver: Resolver,
    values: Map<String, Value>,
) -> Prepared {
    let new = fn_defaults::expand(&[&program], &[], base_dir, &resolver, &mut HashMap::new());
    match new {
        Some(mut e) => Prepared { program: e.roots.remove(0), resolver: e.resolver, values },
        None => Prepared { program, resolver, values },
    }
}

/// Why [`open`] refuses. The text has no prefix.
pub enum Refusal {
    /// The values are not JSON, or one of them does not fit its param.
    Params(String),
    /// The source does not parse.
    Parse(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Params(e) => write!(f, "params: {e}"),
            Refusal::Parse(e) => write!(f, "parse: {e}"),
        }
    }
}

/// What a build of one source reads: the program with its picks in place, the resolver of its
/// imports, and the number params.
pub struct Build {
    pub program: Vec<Stmt>,
    pub resolver: Resolver,
    pub params: crate::compile::Params,
}

/// The map `{ name: value }` of the values that a caller sets. An empty text sets none.
pub fn values_from_json(text: &str) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(text)
        .map_err(|e| format!("the values are JSON, for example '{{\"size\": 2, \"finish\": \"oak\"}}' ({e})"))
}

/// The value of a param of numbers that a caller sets with a text: the name of an option
/// (`size: index in <small, large>`), or a rational number (`"1/10"`), which stays as it is.
fn named_number(
    st: &Stmt,
    text: &str,
    program: &[Stmt],
    body: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &Resolver,
) -> Result<Value, String> {
    let StmtKind::Param { name, domain, .. } = &st.kind else { return Ok(json!(text)) };
    let options: &[Expr] = match domain {
        Some(Domain::Choice(v)) => v,
        _ => &[],
    };
    if let Some(e) = options.iter().find(|e| name_text(e).as_deref() == Some(text)) {
        return crate::compile::option_value(e, program, body, base_dir, resolver)
            .map_err(|why| format!("param '{name}': the option `{text}`: {why}"));
    }
    if crate::exact::parse_rat(text).is_ok() {
        return Ok(json!(text));
    }
    let names: Vec<String> = options.iter().filter_map(name_text).collect();
    Err(match names.is_empty() {
        true => format!("param '{name}' takes a number, and `{text}` is none"),
        false => format!("param '{name}' has no option `{text}`. Set it to a name: {}", listed(&names)),
    })
}

/// Read one source for a build: parse it, find its entry shape
/// ([`crate::ide::pick_shape`]), and put the picks and the numbers of `values` in place. A
/// pick takes the NAME of an option (`"handle": "lever"`). Each caller that builds a model
/// comes through here.
pub fn open(
    src: &str,
    path: &str,
    want: Option<&str>,
    values: &str,
    base_dir: Option<&Path>,
    resolver: &Resolver,
) -> Result<Build, Refusal> {
    let values = values_from_json(values).map_err(Refusal::Params)?;
    let program = crate::parser::parse(src).map_err(|e| Refusal::Parse(e.message()))?;
    let entry = crate::ide::pick_shape(&program, path, want).ok().map(|(n, _)| n.to_string());
    let p = prepare(program, base_dir, resolver, entry.as_deref(), &values).map_err(Refusal::Params)?;
    let params = crate::compile::params_from_map(&p.values).map_err(Refusal::Params)?;
    Ok(Build { program: p.program, resolver: p.resolver, params })
}

/// Does a shape of this source have a pick?
pub fn has_picks(src: &str) -> bool {
    crate::parser::parse(src).is_ok_and(|p| {
        p.iter().any(|s| matches!(&s.kind, StmtKind::Shape { body, .. } if body.iter().any(|s| kind_of(s).is_some())))
    })
}

/// `(pick, option)` for each option that a build of the entry shape with `values` does not
/// have, one pick at a time and in the order of the source.
pub fn other_options(
    src: &str,
    path: &str,
    want: Option<&str>,
    values: &Map<String, Value>,
) -> Vec<(String, String)> {
    let Ok(program) = crate::parser::parse(src) else { return Vec::new() };
    let Ok((_, body)) = crate::ide::pick_shape(&program, path, want) else { return Vec::new() };
    let mut out = Vec::new();
    for p in picks_of(body) {
        let now = values.get(&p.name).and_then(|v| p.value(v).ok()).or(p.default);
        for (i, o) in p.options.iter().enumerate().filter(|(_, o)| o.usable) {
            if Some(i) != now {
                out.push((p.name.clone(), o.name.clone()));
            }
        }
    }
    out
}

/// The text that sets the pick `st` to the value `v`: the name of an option. `None` when `st`
/// is no pick.
pub fn written_value(st: &Stmt, v: &Value) -> Option<Result<String, String>> {
    let p = picks_of(std::slice::from_ref(st)).pop()?;
    Some(p.value(v).map(|i| p.options[i].name.clone()))
}

/// The source of a model that shows ONE option of a pick of the entry shape, for the picture
/// of that option in an editor. The entry shape keeps its name, its params, its `let`s and its
/// `fn`s, and its one part is the option. A material or a colour paints a ball.
pub fn preview_source(src: &str, path: &str, param: &str, option: &str) -> Result<String, String> {
    let program = crate::parser::parse(src).map_err(|e| e.message())?;
    let (_, body) = crate::ide::pick_shape(&program, path, None)?;
    let p = picks_of(body).into_iter().find(|p| p.name == param);
    let p = p.ok_or_else(|| format!("the shape has no pick '{param}'"))?;
    p.value(&json!(option))?;
    let show = match p.kind {
        "Material" => format!("part option_shown = sphere(0.5)\n  finish option_shown with: {option}"),
        "Vec3" => format!(
            "part option_shown = sphere(0.5)\n  finish option_shown with: material(base_colour: {option})"
        ),
        _ => format!("part option_shown = {option}"),
    };
    let keeps =
        |s: &&Stmt| matches!(s.kind, StmtKind::Let { .. } | StmtKind::Fn { .. } | StmtKind::Param { .. });
    // A `let` can read a part, a surface or an anchor. Such a value stays, as a `let`.
    let mut read: BTreeSet<String> = BTreeSet::new();
    for s in body.iter().filter(keeps) {
        match &s.kind {
            StmtKind::Let { value: e, .. } | StmtKind::Fn { body: e, .. } => read.extend(reach(body, e)),
            StmtKind::Param { domain: Some(Domain::Choice(v)), .. } => {
                v.iter().for_each(|e| read.extend(reach(body, e)));
            }
            _ => {}
        }
    }
    let mut out = src.to_string();
    // from the end to the start, so that each span stays right
    let end = body.iter().map(|s| s.span.end as usize).max().unwrap_or(0);
    out.insert_str(end, &format!("\n  {show}\n"));
    for s in body.iter().rev().filter(|s| !keeps(s)) {
        let value = match &s.kind {
            StmtKind::Named { name, value, .. } if read.contains(name) => {
                format!("let {name} = ({})", &src[value.span.start as usize..value.span.end as usize])
            }
            _ => String::new(),
        };
        out.replace_range(s.span.start as usize..s.span.end as usize, &value);
    }
    crate::parser::parse(&out).map_err(|e| e.message())?;
    Ok(out)
}

/// One more check of one shape: the pick `name` has the option `option`.
pub struct Run {
    pub shape: String,
    pub name: String,
    pub option: String,
    pub nodes: Vec<Stmt>,
    pub value: Expr,
}

/// What the checker checks for a program with picks. `nodes` has the defaults, and each
/// [`Run`] changes one pick of one shape.
pub struct Plan {
    pub nodes: Vec<Stmt>,
    pub runs: Vec<Run>,
    /// `(shape, pick)` → the default option.
    pub values: HashMap<(String, String), Expr>,
    pub file: FilePicks,
    pub resolver: Resolver,
}

fn shape_name(st: &Stmt) -> Option<&str> {
    match &st.kind {
        StmtKind::Shape { name, .. } => Some(name),
        _ => None,
    }
}

/// Each name that a statement of a file reads. A name of an inner scope counts too, so the
/// set can be too large, and never too small.
fn reads(st: &Stmt) -> BTreeSet<String> {
    struct All(BTreeSet<String>);
    impl Walk for All {
        fn expr(&mut self, e: &mut Expr, _bound: &Names) -> bool {
            if let ExprKind::Name(n) = &e.kind {
                self.0.insert(n.clone());
            }
            false
        }
        fn stmt(&mut self, _st: &mut Stmt, _bound: &Names) -> bool {
            false
        }
    }
    let mut w = All(BTreeSet::new());
    match st.clone().kind {
        StmtKind::Shape { mut body, .. } => {
            body.iter_mut().for_each(|s| go_stmt(&mut w, s, &Names::new()));
        }
        _ => go_stmt(&mut w, &mut st.clone(), &Names::new()),
    }
    w.0
}

/// The shapes that the check of ONE shape can read. A [`Run`] holds no other one: with `n`
/// shapes that pass a pick down, each of the `n` runs would hold each variant of each shape.
struct Reach<'a> {
    /// A shape or a variant → the names that it reads.
    shapes: HashMap<&'a str, BTreeSet<String>>,
    /// The names that the other statements of the file read. Each run checks these.
    file: BTreeSet<String>,
}

impl<'a> Reach<'a> {
    fn of(base: &'a [Stmt], variants: &'a [Stmt]) -> Reach<'a> {
        let (mut shapes, mut file) = (HashMap::new(), BTreeSet::new());
        for st in base.iter().chain(variants) {
            match shape_name(st) {
                Some(n) => {
                    shapes.insert(n, reads(st));
                }
                None => file.extend(reads(st)),
            }
        }
        Reach { shapes, file }
    }

    fn from<'b>(&'b self, names: impl Iterator<Item = &'b String>) -> HashSet<&'b str> {
        let mut todo: Vec<&'b str> = names.chain(&self.file).map(String::as_str).collect();
        let mut seen = HashSet::new();
        while let Some(n) = todo.pop() {
            let Some(next) = self.shapes.get(n) else { continue };
            if seen.insert(n) {
                todo.extend(next.iter().map(String::as_str));
            }
        }
        seen
    }
}

/// The [`Plan`] of a program, or the modules that the search for picks loaded when no file has
/// one.
pub fn plan(
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &Resolver,
) -> Result<Plan, HashMap<PathBuf, Rc<Module>>> {
    let mut g = graph(program, base_dir, resolver);
    if g.files.iter().all(|f| f.picks.is_empty()) {
        return Err(g.raw);
    }
    for i in 0..g.files.len() {
        check_file(&mut g.files, i);
    }
    let files = &mut g.files;
    let base = stmts(files, 0, None);
    let mut values = HashMap::new();
    let mut raw = Vec::new();
    for (shape, picks) in files[0].picks.clone() {
        let dflt = files[0].defaults(&shape);
        let bound = binds(body_of(&files[0].nodes, &shape).unwrap_or(&[]));
        for (k, p) in picks.iter().enumerate() {
            for (i, o) in p.options.iter().enumerate().filter(|(_, o)| o.usable) {
                let mut chosen = dflt.clone();
                chosen[k] = Some(i);
                let mut value = settled(&picks, &chosen, &mut Rows::default())
                    .remove(&p.name)
                    .map_or_else(|| o.expr.clone(), |(_, e)| e);
                go(&mut Variants { files, file: 0, shape: None }, &mut value, &bound);
                if Some(i) == p.default {
                    values.insert((shape.clone(), p.name.clone()), value);
                    continue;
                }
                let node = build(files, 0, &shape, &chosen, None);
                raw.push((shape.clone(), p.name.clone(), o.name.clone(), node, value));
            }
        }
    }
    finish(files, 0);
    let resolver = g.modules(resolver);
    let f = &g.files[0];
    let reach = Reach::of(&base, &f.variants);
    let runs = raw
        .into_iter()
        .map(|(shape, name, option, node, value)| {
            let mut from = vec![reads(&node)];
            from.extend(values.iter().filter(|(k, _)| k.0 == shape).map(|(_, e)| free(e)));
            from.push(free(&value));
            let keep = reach.from(from.iter().flatten());
            let nodes = base.iter().map(|n| match &n.kind {
                StmtKind::Shape { name, .. } if *name == shape => node.clone(),
                StmtKind::Shape { name, .. } if !keep.contains(name.as_str()) => {
                    StmtKind::Shape { name: name.clone(), body: Vec::new() }.spanned(n.span)
                }
                _ => n.clone(),
            });
            let variants = f.variants.iter().filter(|v| shape_name(v).is_some_and(|n| keep.contains(n)));
            let nodes = f.assemble(nodes.collect(), variants);
            Run { shape, name, option, nodes, value }
        })
        .collect();
    let nodes = f.assemble(base, f.variants.iter());
    let mut plan = Plan { nodes, runs, values, file: f.picks_info(), resolver };
    let roots: Vec<&[Stmt]> =
        std::iter::once(&plan.nodes).chain(plan.runs.iter().map(|r| &r.nodes)).map(Vec::as_slice).collect();
    let keys: Vec<(String, String)> = plan.values.keys().cloned().collect();
    let said: Vec<(&str, &Expr)> = keys
        .iter()
        .map(|k| (k.0.as_str(), &plan.values[k]))
        .chain(plan.runs.iter().map(|r| (r.shape.as_str(), &r.value)))
        .collect();
    let new = fn_defaults::expand(&roots, &said, base_dir, &plan.resolver, &mut HashMap::new());
    if let Some(e) = new {
        let (mut roots, mut said) = (e.roots.into_iter(), e.values.into_iter());
        plan.nodes = roots.next().unwrap_or_default();
        plan.values = keys.into_iter().zip(said.by_ref()).collect();
        for ((r, nodes), value) in plan.runs.iter_mut().zip(roots).zip(said) {
            (r.nodes, r.value) = (nodes, value);
        }
        plan.resolver = e.resolver;
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_removes_the_mark_of_a_variant_only() {
        assert_eq!(plain("a drawer‹1,0› and x‹›."), "a drawer and x.");
        assert_eq!(plain("no mark"), "no mark");
        assert_eq!(plain("‹a› drawer‹2›"), "‹a› drawer");
    }
}
