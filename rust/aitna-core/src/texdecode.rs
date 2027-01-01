//! The decode elaboration for image leaves (texture-sort plan §2.6, ruling R15).
//! The twin of `aitna/texdecode.py`; keep the two equivalent.
//!
//! An image leaf `texture(image: "x.png")` owns its DECODE: `srgb` reads the
//! bytes through the sRGB curve, `linear` reads them as data. When the author
//! states no `decode:`, [`elaborate`] infers it from the uses of the leaf in its
//! own file. It is ONE pure function: a list of top-level statements and the
//! elaboration of each imported module go in; the leaves and the `E-DECODE`
//! diagnostics come out.
//!
//! The rules, per leaf, in its own file:
//!
//! | uses                  | decode   | how        |
//! |-----------------------|----------|------------|
//! | `decode:` stated      | stated   | `stated`   |
//! | all COLOUR            | `srgb`   | `inferred` |
//! | all SCALAR            | `linear` | `inferred` |
//! | COLOUR and SCALAR     | error `E-DECODE` at the leaf | |
//! | none in this file     | `srgb`   | `defaulted`|
//!
//! The cross-file guard: a SCALAR use, in the importing file, of an imported
//! leaf whose decode is `defaulted` is an `E-DECODE` in the importing file.
//!
//! A USE is a position that reads a texture value. COLOUR: a `material`
//! `base_colour:` or `emission:`, a `finish` or relief `with:` value, and each
//! entry of a `with: [ … ]` list. SCALAR: a `material` `metallic:`,
//! `roughness:` or `normal:`.
//!
//! The walk is CONSERVATIVE. `visit` follows a texture call, a `Name` bound by
//! a `let` (an alias chain included) and a qualified member of an imported
//! module. Any other expression records nothing: a `fn` parameter, a `fn` call
//! result, a list element reached by an index. A leaf reached only by those
//! paths takes the default, so the mixed-use error is never a false positive.
//!
//! An OPERATION passes the use of its node to its operands, with two
//! exceptions: the mask of `mix(a, b, mask: m)` and the field `t` of
//! `smoothstep(t, lo, hi)` and `clamp(t, lo, hi)` are SCALAR uses, whatever the
//! slot. `a` and `b` of `mix`, the field of `remap(t, lo, hi)` and both
//! operands of the infix `*`, `+` and `-` inherit the use of their node.
//! `Walk::visit` follows an operation through a `let` alias. A number operand
//! records nothing.
//!
//! A leaf is keyed by the byte offset of its `texture` call (`Span::start`);
//! the Python twin keys by `(line, col)`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::modules::Module;
use crate::token::Span;

pub const COLOUR: &str = "colour";
pub const SCALAR: &str = "scalar";

pub const STATED: &str = "stated";
pub const INFERRED: &str = "inferred";
pub const DEFAULTED: &str = "defaulted";

/// `material` channels by use kind.
const COLOUR_CHANS: &[&str] = &["base_colour", "emission"];
const SCALAR_CHANS: &[&str] = &["metallic", "roughness", "normal"];

/// The elaborated decode of one `texture(image: …)` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    /// `"srgb"` or `"linear"`.
    pub decode: &'static str,
    /// [`STATED`], [`INFERRED`] or [`DEFAULTED`].
    pub how: &'static str,
    /// The base name of the file that holds the leaf; empty for the root file.
    pub file: String,
}

/// One `E-DECODE` diagnostic of the elaboration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub code: &'static str,
    pub msg: String,
    pub span: Span,
}

/// The elaboration of one file.
#[derive(Clone, Debug, Default)]
pub struct Elab {
    /// One record per image leaf, keyed by the `Span::start` of its call.
    pub leaves: HashMap<u32, Leaf>,
    pub diagnostics: Vec<Diag>,
    /// The leaf that each top-level `let` of this file denotes, for an importer.
    pub exports: HashMap<String, Leaf>,
}

/// A binding in a lexical scope. `Opaque` is a parameter, a part name, a `fn`:
/// the walk cannot see through it.
enum Bind<'a> {
    Opaque,
    Let(&'a Expr),
}

type Scopes<'a> = Vec<HashMap<&'a str, Bind<'a>>>;

/// What a use resolves to: a leaf of this file, or a leaf of an imported file.
enum Target {
    Local(u32),
    Imported(Leaf),
}

fn scope_of<'a, I: IntoIterator<Item = &'a Stmt>>(stmts: I) -> HashMap<&'a str, Bind<'a>> {
    let mut m: HashMap<&'a str, Bind<'a>> = HashMap::new();
    for st in stmts {
        match &st.kind {
            StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                m.insert(name.as_str(), Bind::Let(value));
            }
            StmtKind::Fn { name, .. }
            | StmtKind::Param { name, .. }
            | StmtKind::Named { name, .. }
            | StmtKind::Joint { name, .. }
            | StmtKind::Shape { name, .. } => {
                m.insert(name.as_str(), Bind::Opaque);
            }
            _ => {}
        }
    }
    m
}

fn params_scope(params: &[(String, Option<String>)]) -> HashMap<&str, Bind<'_>> {
    params
        .iter()
        .map(|(n, _)| (n.as_str(), Bind::Opaque))
        .collect()
}

/// The head name, the positional arguments and the named arguments of a call.
type CallParts<'e> = (&'e str, &'e [Expr], &'e [(String, Expr)]);

/// The `Call` parts of `e`, if it is a call with a plain name head.
fn call_parts(e: &Expr) -> Option<CallParts<'_>> {
    match &e.kind {
        ExprKind::Call { head, pos, named } => match &head.kind {
            ExprKind::Name(h) => Some((h.as_str(), pos.as_slice(), named.as_slice())),
            _ => None,
        },
        _ => None,
    }
}

fn is_image_leaf(e: &Expr) -> bool {
    match call_parts(e) {
        Some(("texture", _, named)) => named.iter().any(|(k, _)| k == "image"),
        _ => false,
    }
}

/// The decode a leaf states, if it states a valid one.
fn stated(e: &Expr) -> Option<&'static str> {
    let (_, _, named) = call_parts(e)?;
    match named
        .iter()
        .find(|(k, _)| k == "decode")
        .map(|(_, v)| &v.kind)
    {
        Some(ExprKind::Name(id)) if id == "srgb" => Some("srgb"),
        Some(ExprKind::Name(id)) if id == "linear" => Some("linear"),
        _ => None,
    }
}

struct Walk<'a, 'm> {
    imports: &'m HashMap<String, Rc<Elab>>,
    /// The image leaves in first-seen order.
    calls: Vec<(u32, &'a Expr)>,
    seen_calls: HashSet<u32>,
    /// leaf key → [(kind, byte offset of the use)] in walk order
    uses: HashMap<u32, Vec<(&'static str, u32)>>,
    /// cross-file SCALAR uses: (imported leaf, alias, member, use span)
    imported_scalar: Vec<(Leaf, String, String, Span)>,
}

impl<'a, 'm> Walk<'a, 'm> {
    // ---- resolution -------------------------------------------------------
    /// The leaf that `e` denotes, looking names up in `scopes[..=upto]`.
    fn resolve(
        &self,
        e: &'a Expr,
        scopes: &Scopes<'a>,
        upto: usize,
        seen: &mut HashSet<*const Expr>,
    ) -> Option<Target> {
        if is_image_leaf(e) {
            return Some(Target::Local(e.span.start));
        }
        match &e.kind {
            ExprKind::Name(id) => {
                let (idx, bind) = lookup(scopes, upto, id)?;
                match bind {
                    Bind::Opaque => None,
                    Bind::Let(x) => {
                        let x: &'a Expr = x;
                        if !seen.insert(x as *const Expr) {
                            return None;
                        }
                        self.resolve(x, scopes, idx, seen)
                    }
                }
            }
            ExprKind::Field(base, member) => {
                let ExprKind::Name(alias) = &base.kind else {
                    return None;
                };
                if lookup(scopes, upto, alias).is_some() {
                    return None;
                }
                let other = self.imports.get(alias)?;
                other.exports.get(member).cloned().map(Target::Imported)
            }
            _ => None,
        }
    }

    // ---- use sites --------------------------------------------------------
    /// Record that `e` is read as `kind`. A `mix(a, b, mask: m)` visits `a` and
    /// `b` with `kind` and `m` with SCALAR.
    fn visit(&mut self, e: &'a Expr, kind: &'static str, scopes: &Scopes<'a>) {
        let upto = scopes.len().saturating_sub(1);
        self.visit_at(e, kind, scopes, upto, HashSet::new());
    }

    /// `visit` with the scope depth `upto` that `e` is read in. `seen` holds the
    /// `let` bindings of the alias chain, to stop a cycle; each argument of a
    /// `mix` gets its own copy.
    fn visit_at(
        &mut self,
        e: &'a Expr,
        kind: &'static str,
        scopes: &Scopes<'a>,
        upto: usize,
        mut seen: HashSet<*const Expr>,
    ) {
        // follow a `let` alias chain to a texture operation
        let (mut cur, mut cur_upto) = (e, upto);
        while let ExprKind::Name(id) = &cur.kind {
            match lookup(scopes, cur_upto, id) {
                Some((idx, Bind::Let(x))) => {
                    let x: &'a Expr = x;
                    if !seen.insert(x as *const Expr) {
                        break;
                    }
                    cur = x;
                    cur_upto = idx;
                }
                _ => break,
            }
        }
        // A texture operation (plan step 2): its operands, each with its use.
        // An Ease `remap` is also followed; it holds no image leaf.
        if let ExprKind::Bin(op, l, r) = &cur.kind {
            if matches!(op.as_str(), "*" | "+" | "-") {
                self.visit_at(l, kind, scopes, cur_upto, seen.clone());
                self.visit_at(r, kind, scopes, cur_upto, seen.clone());
                return;
            }
        }
        match call_parts(cur) {
            Some(("mix", pos, named)) => {
                for a in pos.iter().take(2) {
                    self.visit_at(a, kind, scopes, cur_upto, seen.clone());
                }
                if let Some((_, m)) = named.iter().find(|(k, _)| k == "mask") {
                    self.visit_at(m, SCALAR, scopes, cur_upto, seen.clone());
                }
                return;
            }
            Some(("texture" | "pattern", _, named)) if named.iter().any(|(k, _)| k == "phase") => {
                for (_, f) in named.iter().filter(|(k, _)| k == "phase") {
                    self.visit_at(f, SCALAR, scopes, cur_upto, seen.clone());
                }
                return;
            }
            Some((h @ ("smoothstep" | "clamp" | "remap"), pos, _)) => {
                if let Some(t) = pos.first() {
                    let k = if h == "remap" { kind } else { SCALAR };
                    self.visit_at(t, k, scopes, cur_upto, seen.clone());
                }
                return;
            }
            _ => {}
        }
        match self.resolve(e, scopes, upto, &mut HashSet::new()) {
            Some(Target::Local(key)) => {
                self.uses.entry(key).or_default().push((kind, e.span.start));
            }
            Some(Target::Imported(leaf)) if kind == SCALAR => {
                let (alias, member) = match &e.kind {
                    ExprKind::Field(b, m) => match &b.kind {
                        ExprKind::Name(a) => (a.clone(), m.clone()),
                        _ => (String::new(), m.clone()),
                    },
                    _ => (String::new(), String::new()),
                };
                self.imported_scalar.push((leaf, alias, member, e.span));
            }
            _ => {}
        }
    }

    /// A `finish … with:` or relief `with:` value: a Texture is a COLOUR use; a
    /// list holds one use per entry.
    fn with_value(&mut self, v: &'a Expr, scopes: &Scopes<'a>) {
        if let ExprKind::List(items) = &v.kind {
            for it in items {
                self.visit(it, COLOUR, scopes);
            }
        } else {
            self.visit(v, COLOUR, scopes);
        }
    }

    // ---- the walk ---------------------------------------------------------
    fn stmt(&mut self, st: &'a Stmt, scopes: &mut Scopes<'a>) {
        match &st.kind {
            StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => self.expr(value, scopes),
            StmtKind::Named { value, .. } => self.expr(value, scopes),
            StmtKind::Where(e) | StmtKind::Emit(e) => self.expr(e, scopes),
            StmtKind::Fn { params, body, defaults, .. } => {
                scopes.push(params_scope(params));
                defaults.iter().for_each(|(_, e)| self.expr(e, scopes));
                self.expr(body, scopes);
                scopes.pop();
            }
            StmtKind::Param {
                domain, default, ..
            } => {
                if let Some(d) = domain {
                    self.domain(d, scopes);
                }
                if let Some(e) = default {
                    self.expr(e, scopes);
                }
            }
            StmtKind::Sequence { .. } => {}
            StmtKind::Rangeset { .. } | StmtKind::Loadout { .. } => {} // a number, or the name of an option
            StmtKind::Break { subject, fracture } => {
                self.expr(subject, scopes);
                self.expr(fracture, scopes);
            }
            StmtKind::Finish {
                subject, material, inside, ..
            } => {
                for m in [material, inside].into_iter().flatten() {
                    self.with_value(m, scopes);
                    self.expr(m, scopes);
                }
                self.expr(subject, scopes);
            }
            StmtKind::Relief {
                subject,
                depth,
                material,
                ..
            } => {
                if let Some(m) = material {
                    self.with_value(m, scopes);
                    self.expr(m, scopes);
                }
                self.expr(subject, scopes);
                if let Some(d) = depth {
                    self.expr(d, scopes);
                }
            }
            StmtKind::Attach {
                subject,
                to,
                by,
                at,
                roll,
                ..
            } => {
                self.expr(subject, scopes);
                for e in [to, by, at, roll].into_iter().flatten() {
                    self.expr(e, scopes);
                }
            }
            StmtKind::Joint {
                of,
                on,
                to,
                by,
                dof,
                ..
            } => {
                self.expr(of, scopes);
                for e in [on, to, by].into_iter().flatten() {
                    self.expr(e, scopes);
                }
                match dof {
                    Some(Dof::Coupled { expr, .. }) => self.expr(expr, scopes),
                    Some(Dof::Param { domain, rest, .. }) => {
                        if let Some(d) = domain {
                            self.domain(d, scopes);
                        }
                        if let Some(e) = rest {
                            self.expr(e, scopes);
                        }
                    }
                    None => {}
                }
            }
            StmtKind::Animate {
                domain,
                period,
                rate,
                ease,
                ..
            } => {
                for e in [domain, period, rate, ease].into_iter().flatten() {
                    self.expr(e, scopes);
                }
            }
            StmtKind::Import { .. } => {}
            StmtKind::Shape { body, .. } => {
                scopes.push(scope_of(body));
                for s in body {
                    self.stmt(s, scopes);
                }
                scopes.pop();
            }
        }
    }

    fn domain(&mut self, d: &'a Domain, scopes: &mut Scopes<'a>) {
        match d {
            Domain::Range(e) => self.expr(e, scopes),
            Domain::Choice(items) => {
                for e in items {
                    self.expr(e, scopes);
                }
            }
        }
    }

    fn block(&mut self, b: &'a Block, scopes: &mut Scopes<'a>) {
        scopes.push(scope_of(&b.locals));
        for s in &b.locals {
            self.stmt(s, scopes);
        }
        self.expr(&b.result, scopes);
        scopes.pop();
    }

    fn expr(&mut self, e: &'a Expr, scopes: &mut Scopes<'a>) {
        if is_image_leaf(e) {
            if self.seen_calls.insert(e.span.start) {
                self.calls.push((e.span.start, e));
            }
        } else if let Some(("material", _, named)) = call_parts(e) {
            for (k, v) in named {
                if COLOUR_CHANS.contains(&k.as_str()) {
                    self.visit(v, COLOUR, scopes);
                } else if SCALAR_CHANS.contains(&k.as_str()) {
                    self.visit(v, SCALAR, scopes);
                } else if k == "inside" {
                    self.with_value(v, scopes);
                }
            }
            // a `mix` is reached through `visit` from the channel that reads it.
        }
        match &e.kind {
            ExprKind::Num(_)
            | ExprKind::Str(_)
            | ExprKind::Sort(_)
            | ExprKind::Empty(_)
            | ExprKind::Name(_) => {}
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) => self.expr(x, scopes),
            ExprKind::Bin(_, a, b)
            | ExprKind::Range(a, b)
            | ExprKind::At(a, b)
            | ExprKind::Pipe(a, b)
            | ExprKind::Subscript(a, b) => {
                self.expr(a, scopes);
                self.expr(b, scopes);
            }
            ExprKind::Call { head, pos, named } => {
                self.expr(head, scopes);
                for p in pos {
                    self.expr(p, scopes);
                }
                for (_, v) in named {
                    self.expr(v, scopes);
                }
            }
            ExprKind::Clause { head, arg, .. } => {
                self.expr(head, scopes);
                self.expr(arg, scopes);
            }
            ExprKind::Vec(items) | ExprKind::List(items) => {
                for it in items {
                    self.expr(it, scopes);
                }
            }
            ExprKind::Closure { params, body } => {
                scopes.push(params_scope(params));
                self.block(body, scopes);
                scopes.pop();
            }
        }
    }
}

/// Search `scopes[..=upto]` from the innermost scope outwards.
fn lookup<'s, 'a>(
    scopes: &'s Scopes<'a>,
    upto: usize,
    name: &str,
) -> Option<(usize, &'s Bind<'a>)> {
    if scopes.is_empty() {
        return None;
    }
    let top = upto.min(scopes.len() - 1);
    for i in (0..=top).rev() {
        if let Some(b) = scopes[i].get(name) {
            return Some((i, b));
        }
    }
    None
}

pub(crate) fn position(src: Option<&str>, start: u32) -> String {
    match src {
        Some(s) => format!("line {}", crate::token::byte_to_linecol(s, start).0),
        None => format!("byte offset {start}"),
    }
}

/// The elaboration of one file. `stmts` is the file's top-level statements;
/// `imports` maps each import alias to the elaboration of the imported module.
/// `file` names the file in the elaboration of an importer (the base name, or
/// empty for a root file); `src` is the source text, for the line numbers of a
/// message.
pub fn elaborate(
    stmts: &[Stmt],
    imports: &HashMap<String, Rc<Elab>>,
    file: &str,
    src: Option<&str>,
) -> Elab {
    let mut w = Walk {
        imports,
        calls: Vec::new(),
        seen_calls: HashSet::new(),
        uses: HashMap::new(),
        imported_scalar: Vec::new(),
    };
    let mut scopes: Scopes<'_> = vec![scope_of(stmts)];
    for st in stmts {
        w.stmt(st, &mut scopes);
    }
    let mut out = Elab::default();
    let mk = |decode: &'static str, how: &'static str| Leaf {
        decode,
        how,
        file: file.to_string(),
    };
    for (key, call) in &w.calls {
        let uses = w.uses.get(key).map(Vec::as_slice).unwrap_or(&[]);
        let first = |kind: &str| uses.iter().filter(|u| u.0 == kind).map(|u| u.1).min();
        let (c, s) = (first(COLOUR), first(SCALAR));
        let leaf = if let Some(d) = stated(call) {
            mk(d, STATED)
        } else if let (Some(c), Some(s)) = (c, s) {
            out.diagnostics.push(Diag {
                code: "E-DECODE",
                msg: format!(
                    "this image is read as a colour at {} and as a scalar at {}, so its \
                     decode is ambiguous — state `decode: srgb` or `decode: linear` on \
                     the image",
                    position(src, c),
                    position(src, s)
                ),
                span: call.span,
            });
            mk("srgb", INFERRED)
        } else if c.is_some() {
            mk("srgb", INFERRED)
        } else if s.is_some() {
            mk("linear", INFERRED)
        } else {
            mk("srgb", DEFAULTED)
        };
        out.leaves.insert(*key, leaf);
    }
    for (leaf, alias, name, span) in &w.imported_scalar {
        if leaf.how == DEFAULTED {
            let lib = if leaf.file.is_empty() {
                alias.as_str()
            } else {
                leaf.file.as_str()
            };
            out.diagnostics.push(Diag {
                code: "E-DECODE",
                msg: format!(
                    "`{alias}.{name}` is read as a scalar here, but its image in {lib} \
                     states no decode and is used nowhere in {lib}, so it defaults to \
                     srgb — state `decode: linear` on the image in {lib}"
                ),
                span: *span,
            });
        }
    }
    // the export table: each top-level `let` that denotes a leaf
    for st in stmts {
        let (StmtKind::Let { name, value, .. } | StmtKind::Def { name, value }) = &st.kind else {
            continue;
        };
        let got = w.resolve(value, &scopes, 0, &mut HashSet::new());
        let leaf = match got {
            Some(Target::Local(key)) => out.leaves.get(&key).cloned(),
            Some(Target::Imported(l)) => Some(l),
            None => None,
        };
        if let Some(l) = leaf {
            out.exports.insert(name.clone(), l);
        }
    }
    out
}

/// The elaboration of a loaded module, with its own imports elaborated first.
/// `cache` keeps one elaboration per module path.
pub fn of_module(m: &Module, cache: &mut HashMap<PathBuf, Rc<Elab>>) -> Rc<Elab> {
    if let Some(e) = cache.get(&m.path) {
        return e.clone();
    }
    let subs: BTreeMap<&String, Rc<Elab>> = m
        .imports
        .iter()
        .map(|(alias, child)| (alias, of_module(child, cache)))
        .collect();
    let imports: HashMap<String, Rc<Elab>> =
        subs.into_iter().map(|(a, e)| (a.clone(), e)).collect();
    let file = m
        .path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let e = Rc::new(elaborate(&m.nodes, &imports, &file, Some(&m.src)));
    cache.insert(m.path.clone(), e.clone());
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn run(src: &str) -> (Vec<Stmt>, Elab) {
        let stmts = parse(src).expect("parses");
        let e = elaborate(&stmts, &HashMap::new(), "", Some(src));
        (stmts, e)
    }

    fn decodes(e: &Elab) -> Vec<(&'static str, &'static str)> {
        let mut v: Vec<_> = e
            .leaves
            .iter()
            .map(|(k, l)| (*k, l.decode, l.how))
            .collect();
        v.sort();
        v.into_iter().map(|(_, d, h)| (d, h)).collect()
    }

    #[test]
    fn a_scalar_use_infers_linear_and_a_colour_use_srgb() {
        let (_, e) = run("w = shape {\n  part p = cube(1)\n  \
                          finish p with: material(roughness: texture(image: \"r.png\"))\n}\n");
        assert_eq!(decodes(&e), [("linear", INFERRED)]);
        let (_, e) = run("w = shape {\n  part p = cube(1)\n  \
                          finish p with: material(base_colour: texture(image: \"a.png\"))\n}\n");
        assert_eq!(decodes(&e), [("srgb", INFERRED)]);
    }

    #[test]
    fn a_bare_texture_finish_is_a_colour_use() {
        let (_, e) = run("w = shape {\n  part p = cube(1)\n  \
                          finish p with: texture(image: \"a.png\")\n}\n");
        assert_eq!(decodes(&e), [("srgb", INFERRED)]);
    }

    #[test]
    fn an_unused_image_defaults_to_srgb() {
        let (_, e) = run("let k = texture(image: \"k.png\")\nw = shape {\n  part p = cube(1)\n}\n");
        assert_eq!(decodes(&e), [("srgb", DEFAULTED)]);
        assert_eq!(e.exports.get("k").map(|l| l.how), Some(DEFAULTED));
    }

    #[test]
    fn mixed_uses_are_an_error_unless_the_decode_is_stated() {
        let body = "w = shape {\n  let t = texture(image: \"a.png\"%s)\n  part p = cube(1)\n  \
                    finish p with: material(base_colour: t, roughness: t)\n}\n";
        let (_, e) = run(&body.replace("%s", ""));
        assert_eq!(e.diagnostics.len(), 1);
        assert_eq!(e.diagnostics[0].code, "E-DECODE");
        assert!(e.diagnostics[0].msg.contains("decode: linear"));
        let (_, e) = run(&body.replace("%s", ", decode: linear"));
        assert!(e.diagnostics.is_empty());
        assert_eq!(decodes(&e), [("linear", STATED)]);
    }

    #[test]
    fn an_alias_chain_and_a_shadowing_parameter() {
        let (_, e) = run(
            "w = shape {\n  let t = texture(image: \"a.png\")\n  let u = t\n  \
                          part p = cube(1)\n  \
                          finish p with: material(base_colour: t, normal: u)\n}\n",
        );
        assert_eq!(e.diagnostics.len(), 1);
        // a `fn` parameter hides the file-scope binding of the same name
        let (_, e) = run("let t = texture(image: \"a.png\")\n\
                          fn f(t) = material(roughness: t)\n");
        assert_eq!(decodes(&e), [("srgb", DEFAULTED)]);
    }

    #[test]
    fn a_scalar_use_of_a_defaulted_imported_leaf_is_an_error() {
        let lib_src = "let rough = texture(image: \"r.png\")\n";
        let lib_stmts = parse(lib_src).unwrap();
        let lib = Rc::new(elaborate(
            &lib_stmts,
            &HashMap::new(),
            "lib.aitna",
            Some(lib_src),
        ));
        let mut imports = HashMap::new();
        imports.insert("t".to_string(), lib);
        let user = |chan: &str| {
            let src = format!(
                "import \"lib\" as t\nw = shape {{\n  part p = cube(1)\n  \
                 finish p with: material({chan}: t.rough)\n}}\n"
            );
            let stmts = parse(&src).unwrap();
            elaborate(&stmts, &imports, "", Some(&src))
        };
        let e = user("roughness");
        assert_eq!(e.diagnostics.len(), 1);
        assert!(e.diagnostics[0].msg.contains("decode: linear"));
        assert!(e.diagnostics[0].msg.contains("lib.aitna"));
        assert!(user("base_colour").diagnostics.is_empty());
    }
}
