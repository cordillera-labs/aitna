//! The semantic checker — the *typed-IR* slice of the CHECKER layer
//! (`grammar_freeze/classify.py` SEMANTIC rows). Where `checker.rs` owns the
//! four AST-shape rules (decidable from the parse tree alone), this module owns
//! the rules that need the **symbol table** and **sort inference**:
//!
//! - **E-NAME** (name resolution) — an unbound / wrong-context reference.
//! - **E-SORT** (dimension-by-sort) — the `infer` engine gives each build op an
//!   *exact* result sort (a Path outline extrudes to a Surface, a Surface fill to
//!   a Solid, …), and every arg-sort slot that the reference guards emits E-SORT
//!   on a wrong sort (`extrude` of a Solid, `cyl((1,2,3), …)`, `a + b` on two
//!   solids, a Surface∪Solid boolean, a non-numeric range bound, …).
//! - **E-DOF** (dof-unit consistency) — `check_dof_units`: a `hinge` rotates, so
//!   an absolute-translation DOF kind (distance/length) is a proven conflict;
//!   plus the joint-kind ↔ anchor-sort law (`check_joint`) and the attach
//!   DOF-by-dimension accounting (`check_attach`).
//! - **E-CAP** (capability-facet) — the companion to E-SORT: the operand has the
//!   right *sort* but the wrong *facet* for the op — `extrude`/`round` of a
//!   curved (non-`Planar`) Surface, `bevel`/`faces` of a smoothed solid with no
//!   `Edges`/`Faces`, `fill` of an open Path, `smoothmin`/rounded-`weld` without
//!   `Field`, a charted mark used as a free operand, and the 2-D-CSG plane guard.
//!
//! The fourth SEMANTIC row, **planar-weld coplanarity**, is deferred *by design*:
//! the reference itself treats coplanarity as a build-time side-condition the
//! static checker cannot see (checker.py 4282 / 5271) — it needs symbolic
//! coordinate evaluation — so neither engine emits a static code for it and this
//! module matches by also deferring.
//!
//! This is a faithful port of the corresponding machinery in `aitna/checker.py`:
//! the `Checker` scope stack (`push`/`pop`/`bind`/`lookup`), the two-pass
//! top-level driver (`run`, lines 611-670: pre-bind top-level fn/let/shape names
//! so order doesn't matter, then check each), the per-member scope construction
//! (`check_member`, 2027+), the `infer` dispatch (3984+) with its exact per-head
//! sort table (`_inf_Call`, 4711+), and the joint/attach DOF checks (3345+,
//! 3820+). It produces [`Type`]s from [`crate::types`] and emits [`SemDiag`]s
//! with the reference's string codes.
//!
//! ## Diagnostic scope
//!
//! This module emits E-NAME, E-SORT, E-DOF, and E-CAP (coplanarity deferred). The
//! co-located E-ARG / E-BIND / E-REL-* / E-CONSTR / W-* / N-* / I-* diagnostics in
//! the reference's shared branches belong to other CHECKER rows; their control
//! flow is preserved (so E-SORT/E-CAP never fire where the reference would emit
//! one of those) but they are not raised here.
//!
//! ## Tree-shape bridge (Rust AST vs Python AST)
//!
//! The Python `A.Call` carries `head` as a **string** plus `clause_expr`/`blocks`
//! fields; the Rust parser produces `Expr::Call { head: Box<Expr>, pos, named }`
//! (head is an `Expr`) and represents trailing relation clauses as a **separate**
//! `Expr::Clause { word, head, arg }` that nests *around* the base call (postfix
//! ops fold left-to-right). So `cyl(1) on face` is
//! `Clause{ "on", Call{ Name("cyl"), [1] }, Name("face") }`. Clause words are the
//! closed set `{of, on, along, from, with}`; named args attach only via a
//! glued-paren call. [`peel_clauses`] recovers the Python `(head, pos, named,
//! clauses)` view the dispatch is written against.
//!
//! ## Scope
//!
//! E-NAME / E-SORT / E-DOF / E-CAP over **import-free programs** (the module
//! system — disk-loading `use` + `mod.member` typing — is a later slice). Files
//! that import are handled conservatively: the alias binds to `Any` so member
//! accesses degrade rather than false-positive. The conformance harness
//! (`grammar_freeze/gen_sem.py` → `tests/sem_parity.rs`) pins the port against the
//! Python reference three ways: E-NAME clean over the corpus, the reference's
//! per-asset E-SORT/E-DOF/E-CAP verdict (`tests/corpus/SEM_EXPECT`) reproduced
//! file for file, and each boundary fixture emitting its target code.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::{Block, Dof, Domain, Expr, NamedTag, Stmt};
use crate::types::{group_of, is_numeric, range_of, t, Type, ANY, AXIS, CLOSED, EASE, EDGES,
                   FACES, FIELD, FRAME, FRAMED, FRAMESET, GROUP, INCIDENT, MATERIAL, ONESIDED,
                   PATH, PLANAR, POINT, RANGE, RIGGED, SCALAR, SOLID, SPINE, STRING, SURFACE,
                   TEXTURE, TWOSIDED, UNIFORM, VEC};

/// A semantic diagnostic. Codes are the reference's strings (`"E-NAME"`, …) —
/// the growing semantic code-set is kept as strings (matching `checker.py`)
/// rather than an enum, so new rows add codes without churning a type.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SemDiag {
    /// The wire code, identical to the Python `Diagnostic.code` string.
    pub code: &'static str,
    /// Human-facing message. Not pinned by conformance (which keys on `code`);
    /// kept concise and close to the reference intent.
    pub msg: String,
}

/// The binding form recorded alongside a name's type in scope. Mirrors the
/// Python `(form, ty)` tuple's first element.
type Form = &'static str;

/// Run the semantic checker over a parsed program, returning every diagnostic
/// in source order. This slice emits only `E-NAME`.
pub fn check(program: &[Stmt]) -> Vec<SemDiag> {
    let mut s = Sem::new();
    s.run(program);
    s.diags
}

struct Sem {
    /// The scope stack: innermost last. Each frame maps a name to its
    /// `(form, type)`.
    scopes: Vec<HashMap<String, (Form, Type)>>,
    /// Shape name → its drivable param/DOF names (for per-instance E-NAME on a
    /// bad `leg(hip:…)` key). Populated in the pre-bind pass.
    shape_sigs: HashMap<String, HashSet<String>>,
    /// Import aliases in scope (member access off these degrades to `Any`).
    imports: HashSet<String>,
    /// Top-level shape name → its body (for the instance-port anchor resolution:
    /// `gantry.track` types through the shape `gantry` instances). Populated in
    /// the top-level pre-bind pass.
    shape_defs: HashMap<String, Vec<Stmt>>,
    /// The shape body currently being checked (E-DOF `check_dof_units` reads the
    /// sibling param/let/joint declarations to resolve a coupled DOF's kind).
    /// `None` at top level.
    shape_body: Option<Vec<Stmt>>,
    /// Per-node element-type override for the group functor-map (`_elem_override`
    /// in the reference, `_inf_Call` 4744): when a per-element unary op is mapped
    /// over a `Group{Uniform}`, the group operand's node is temporarily forced to
    /// the element type so the op re-types on the element. Keyed by expression
    /// address (stable while the AST is borrowed).
    elem_override: HashMap<usize, Type>,
    diags: Vec<SemDiag>,
}

/// The stable identity of an expression node — its address, matching the
/// reference's `id(e)` keying of `_elem_override`. Valid only while the AST is
/// borrowed (which it is throughout a `check` call).
fn expr_id(e: &Expr) -> usize {
    e as *const Expr as usize
}

impl Sem {
    fn new() -> Sem {
        Sem {
            scopes: vec![HashMap::new()],
            shape_sigs: HashMap::new(),
            imports: HashSet::new(),
            shape_defs: HashMap::new(),
            shape_body: None,
            elem_override: HashMap::new(),
            diags: Vec::new(),
        }
    }

    fn err(&mut self, code: &'static str, msg: String) {
        self.diags.push(SemDiag { code, msg });
    }

    fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn pop(&mut self) {
        self.scopes.pop();
    }
    fn bind(&mut self, name: &str, form: Form, ty: Type) {
        self.scopes
            .last_mut()
            .expect("scope stack never empty")
            .insert(name.to_string(), (form, ty));
    }
    fn lookup(&self, name: &str) -> Option<(Form, Type)> {
        for sc in self.scopes.iter().rev() {
            if let Some(b) = sc.get(name) {
                return Some((b.0, b.1.clone()));
            }
        }
        None
    }

    // ===================== top level =====================

    /// The two-pass driver (`checker.py` `run`, 611-670). Pass 1 pre-binds every
    /// top-level fn/let/shape/import so references resolve regardless of order;
    /// pass 2 checks each statement, re-binding lets with their inferred type.
    fn run(&mut self, stmts: &[Stmt]) {
        // pass 1 — pre-bind top-level names
        for st in stmts {
            match st {
                Stmt::Import { alias, path } => {
                    let a = import_alias(alias.as_deref(), path);
                    self.imports.insert(a.clone());
                    self.bind(&a, "import", Type::new(ANY));
                }
                Stmt::Fn { name, .. } => self.bind(name, "fn", Type::new(ANY)),
                Stmt::Let { name, .. } | Stmt::Def { name, .. } => {
                    self.bind(name, "let", Type::new(ANY))
                }
                Stmt::Shape { name, body } => {
                    self.shape_sigs.insert(name.clone(), shape_drivable(body));
                    self.shape_defs.insert(name.clone(), body.clone());
                    self.bind(name, "shape", group_of(Type::new(ANY), &[]));
                }
                _ => {}
            }
        }
        // pass 2 — check bodies
        for st in stmts {
            match st {
                Stmt::Shape { body, .. } => self.check_shape(body),
                Stmt::Fn { params, body, .. } => self.check_fn(params, body),
                Stmt::Let { name, value } | Stmt::Def { name, value } => {
                    let ty = self.infer(value);
                    // rebind at scope 0 with the inferred type
                    self.scopes[0].insert(name.clone(), ("let", ty));
                }
                Stmt::Import { .. } => {}
                Stmt::Emit(e) | Stmt::Where(e) => {
                    self.infer(e);
                }
                // any other statement appearing at top level: resolve its parts
                other => self.walk_member(other),
            }
        }
    }

    /// Check a shape body (`check_shape`, 823): a fresh scope in which **all**
    /// named members are pre-bound so declaration order is irrelevant (§12), then
    /// each member is typed (re-binding lets/parts with their inferred type). A
    /// forward reference to a later member therefore resolves — matching the
    /// reference, which pre-binds before `check_member`.
    fn check_shape(&mut self, body: &[Stmt]) {
        let prev = self.shape_body.replace(body.to_vec());
        self.push();
        for st in body {
            self.prebind_member(st);
        }
        for st in body {
            self.walk_member(st);
        }
        // E-DOF dof-unit-consistency (`check_dof_units`, checker.py 1122): a
        // `hinge` rotates, so an ABSOLUTE-translation DOF kind (distance/length)
        // is a proven unit conflict. Runs after members are bound so a coupled
        // DOF's driver kind resolves.
        self.check_dof_units(body);
        self.pop();
        self.shape_body = prev;
    }

    /// `check_dof_units` (checker.py 1122) — the dof-unit-consistency SEMANTIC row.
    /// A `hinge` rotates, so a DOF whose numeric kind is an ABSOLUTE translation
    /// (`distance`/`length`) is a proven unit conflict → E-DOF. An unprovable kind
    /// (unset, unitless, opaque expression) passes — only a proven conflict errors.
    /// (The slide/travel W-DOF-UNITS nudge is a warning row, not ported here.)
    fn check_dof_units(&mut self, body: &[Stmt]) {
        for st in body {
            let Stmt::Joint { name, kind, dof, .. } = st else {
                continue;
            };
            if kind != "hinge" {
                continue;
            }
            // the DOF kind: an explicit `param`-form kind, else the coupled
            // expression's resolved kind (`dof_expr_kind`).
            let k = match dof {
                Some(Dof::Param { kind: Some(k), .. }) => Some(k.clone()),
                Some(Dof::Param { kind: None, .. }) | None => None,
                Some(Dof::Coupled { expr, .. }) => self.dof_expr_kind(body, expr, 0),
            };
            if let Some(k) = k {
                if k == "distance" || k == "length" {
                    self.err(
                        "E-DOF",
                        format!(
                            "joint '{name}': a `hinge` rotates — its DOF can't be a `{k}` \
                             (absolute translation along a rail). Use `angle` (radians) or \
                             `ratio`; for a linear stroke use `slide`."
                        ),
                    );
                }
            }
        }
    }

    /// `units.dof_expr_kind` (units.py 23): the best-effort numeric KIND of a
    /// coupled-DOF expression — `ratio`/`distance`/`length`/`angle`/`unitless`, or
    /// `None` (undecidable). Mirrors the reference's small numeric-kind algebra:
    /// unitless literals coerce, ratio×distance is a distance, distance/distance a
    /// ratio; anything opaque (fn calls, mixed kinds) is `None`.
    fn dof_expr_kind(&self, body: &[Stmt], node: &Expr, depth: u32) -> Option<String> {
        if depth > 24 {
            return None;
        }
        match node {
            Expr::Num(_) => Some("unitless".into()),
            Expr::Name(id) => {
                for m in body {
                    match m {
                        Stmt::Param { name, kind, .. } if name == id => {
                            return kind.clone();
                        }
                        Stmt::Let { name, value } | Stmt::Def { name, value } if name == id => {
                            return self.dof_expr_kind(body, value, depth + 1);
                        }
                        Stmt::Joint { dof: Some(Dof::Param { name, kind: Some(k), .. }), .. }
                            if name == id =>
                        {
                            return Some(k.clone());
                        }
                        _ => {}
                    }
                }
                const_kind(id)
            }
            Expr::Bin(op, l, r) => {
                let a = self.dof_expr_kind(body, l, depth + 1);
                let b = self.dof_expr_kind(body, r, depth + 1);
                let is = |x: &Option<String>, v: &str| x.as_deref() == Some(v);
                match op.as_str() {
                    "+" | "-" => {
                        let kinds: BTreeSet<&str> = [a.as_deref(), b.as_deref()]
                            .into_iter()
                            .flatten()
                            .filter(|k| *k != "unitless")
                            .collect();
                        if kinds.len() == 1 {
                            return Some(kinds.into_iter().next().unwrap().to_string());
                        }
                        if is(&a, "unitless") && is(&b, "unitless") {
                            Some("unitless".into())
                        } else {
                            None
                        }
                    }
                    "*" => {
                        let (a, b) = (a?, b?);
                        if a == "unitless" {
                            return Some(b);
                        }
                        if b == "unitless" {
                            return Some(a);
                        }
                        if a == "ratio" && b == "ratio" {
                            return Some("ratio".into());
                        }
                        let has_ratio = a == "ratio" || b == "ratio";
                        let has_abs = matches!(a.as_str(), "distance" | "length")
                            || matches!(b.as_str(), "distance" | "length");
                        if has_ratio && has_abs {
                            Some("distance".into())
                        } else {
                            None
                        }
                    }
                    "/" => {
                        let (a, b) = (a?, b?);
                        if b == "unitless" {
                            return Some(a);
                        }
                        if a == b && matches!(a.as_str(), "distance" | "length" | "ratio" | "angle")
                        {
                            Some("ratio".into())
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Pre-bind the name(s) a shape member introduces (`check_shape`'s first
    /// pass): the member name at a coarse type, plus a joint's DOF name.
    fn prebind_member(&mut self, st: &Stmt) {
        match st {
            Stmt::Param { name, .. } => self.bind(name, "param", Type::new(SCALAR)),
            Stmt::Let { name, .. } | Stmt::Def { name, .. } => {
                self.bind(name, "let", Type::new(ANY))
            }
            Stmt::Fn { name, .. } => self.bind(name, "fn", Type::new(ANY)),
            Stmt::Named { tag, name, .. } => {
                let ty = if matches!(tag, NamedTag::Surface) {
                    t(SURFACE, &[])
                } else {
                    Type::new(ANY)
                };
                self.bind(name, named_form(*tag), ty);
            }
            Stmt::Joint { name, dof, .. } => {
                self.bind(name, "joint", Type::new(ANY));
                if let Some(d) = dof {
                    let dof_name = match d {
                        Dof::Coupled { name, .. } | Dof::Param { name, .. } => name,
                    };
                    self.bind(dof_name, "dof", Type::new(SCALAR));
                }
            }
            _ => {}
        }
    }

    /// Check a function: params bind in a fresh scope, then the body is inferred.
    fn check_fn(&mut self, params: &[String], body: &Expr) {
        self.push();
        for p in params {
            self.bind(p, "param", Type::new(ANY));
        }
        self.infer(body);
        self.pop();
    }

    /// One shape-body / block-local statement: infer its expression(s) for name
    /// resolution and bind any name it introduces (mirrors `check_member`, 2027+
    /// — the sort-specific lints there belong to later rows; here we only build
    /// scope and resolve references).
    fn walk_member(&mut self, st: &Stmt) {
        match st {
            Stmt::Let { name, value } | Stmt::Def { name, value } => {
                let ty = self.infer(value);
                self.bind(name, "let", ty);
            }
            Stmt::Named { tag, name, value } => {
                let ty = self.infer(value);
                // `check_member` (2076/2082): an anchor/surface member must denote
                // an anchorable / surface-region sort → else E-SORT.
                match tag {
                    NamedTag::Anchor => {
                        if !matches!(ty.sort.as_str(),
                            s if s == FRAME || s == PATH || s == AXIS || s == SURFACE
                                || s == POINT || s == ANY || s == crate::types::EMPTY)
                        {
                            self.err(
                                "E-SORT",
                                format!("anchor '{name}' must be Frame/Axis/Path/Surface, got {}", ty.sort),
                            );
                        }
                    }
                    NamedTag::Surface => {
                        if !matches!(ty.sort.as_str(),
                            s if s == SURFACE || s == GROUP || s == ANY || s == crate::types::EMPTY)
                        {
                            self.err(
                                "E-SORT",
                                format!("surface '{name}' must denote a Surface region, got {}", ty.sort),
                            );
                        }
                    }
                    NamedTag::Part => {
                        if ty.has(crate::types::CHARTED) {
                            self.err(
                                "E-CAP",
                                format!("part '{name}' is a charted mark — it lives in its host face's chart; name it with `surface {name} = …` and raise it with `emboss {name} depth:…`"),
                            );
                        }
                    }
                }
                self.bind(name, named_form(*tag), ty);
            }
            Stmt::Param { name, domain, default, .. } => {
                if let Some(d) = domain {
                    self.walk_domain(d);
                }
                if let Some(e) = default {
                    self.infer(e);
                }
                self.bind(name, "param", Type::new(SCALAR));
            }
            Stmt::Fn { name, params, body } => {
                self.bind(name, "fn", Type::new(ANY));
                self.check_fn(params, body);
            }
            Stmt::Where(e) | Stmt::Emit(e) => {
                self.infer(e);
            }
            Stmt::Finish { subject, material, .. } => {
                // `check_finish` (4538): `finish all` — `all` is a shape-wide region
                // keyword, not a reference. Else the target must be a Solid/Surface/
                // Group region (E-SORT), and `with:` a Material/Texture (or a list).
                if !matches!(subject, Expr::Name(n) if n == "all") {
                    let tt = self.infer(subject);
                    if !matches!(tt.sort.as_str(),
                        s if s == SOLID || s == SURFACE || s == GROUP || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err(
                            "E-SORT",
                            format!("finish target must be a part or surface region (Solid/Surface), got {}", tt.sort),
                        );
                    }
                }
                // material is None → E-FINISH-NOWITH (other row); only sort-check
                // a present material.
                if let Some(m) = material {
                    match m {
                        Expr::List(items) => {
                            for it in items {
                                let mt = self.infer(it);
                                if !matches!(mt.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY)
                                {
                                    self.err(
                                        "E-SORT",
                                        format!("each entry of a `finish with:[…]` list must be a Material or Texture, got {}", mt.sort),
                                    );
                                }
                            }
                        }
                        other => {
                            let mt = self.infer(other);
                            if !matches!(mt.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY)
                            {
                                self.err(
                                    "E-SORT",
                                    format!("finish `with:` must be a Material or Texture, got {}", mt.sort),
                                );
                            }
                        }
                    }
                }
            }
            Stmt::Relief { kind, subject, depth, material } => {
                // `check_relief` (4611): depth None → E-RELIEF-NODEPTH (other row).
                // A non-NAMED target is E-SORT; the depth must be numeric; a present
                // `with:` must be a Material/Texture. (The charted-binding target
                // check needs the def graph and is left to a later increment.)
                if depth.is_none() {
                    self.infer(subject);
                    return;
                }
                if !matches!(subject, Expr::Name(_)) {
                    self.err(
                        "E-SORT",
                        format!("{kind} takes a NAMED charted mark — bind it first"),
                    );
                    self.infer(subject);
                    return;
                }
                self.infer(subject);
                if let Some(d) = depth {
                    let dt = self.infer(d);
                    if dt.sort != ANY && !is_numeric(&dt.sort) {
                        self.err(
                            "E-SORT",
                            format!("{kind} depth: must be a number (a distance along the host normal), got {}", dt.sort),
                        );
                    }
                }
                if let Some(m) = material {
                    let mt = self.infer(m);
                    if !matches!(mt.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY) {
                        self.err(
                            "E-SORT",
                            format!("{kind} `with:` must be a Material or Texture, got {}", mt.sort),
                        );
                    }
                }
            }
            Stmt::Attach { subject, to, at, roll, .. } => {
                // `check_attach` (3820) resolves the subject and the `to:` target,
                // then accounts for the anchor's DOF by its DIMENSION: 3-D solid →
                // E-SORT; 1-D path → E-DOF (needs articulation); 2-D surface → E-DOF
                // unless `at:`/`roll:` pin its 3 DOF. `by:` is a port name (not
                // resolved locally); `at:`/`roll:` are chart coords/angles.
                let sh = self.infer(subject);
                if sh.has(crate::types::CHARTED) {
                    self.err(
                        "E-CAP",
                        "a charted mark is already ON its host face — `emboss`/`engrave` it; attach seats an independent part".into(),
                    );
                }
                if let Some(e) = to {
                    self.infer(e);
                }
                self.check_attach_dof(to.as_ref(), at.as_ref(), roll.as_ref());
            }
            Stmt::Joint { name, kind, of, on, to, by, reversed, dof } => {
                // `check_joint` (3345) resolves `of`, `to`, `on`; `by:` is a port
                // name (like attach), never resolved locally.
                self.infer(of);
                for e in [on, to].into_iter().flatten() {
                    self.infer(e);
                }
                // the joint-kind ↔ anchor-sort law (E-DOF / E-SORT): travel follows
                // a Path, hinge/spin rotate about an Axis/Frame, slide moves along a
                // Path/Frame; plus the freed-DOF accounting.
                self.check_joint_dof(name, kind, to.as_ref(), by.as_ref(), *reversed, dof.as_ref());
                // bind the joint name and its DOF name so later members resolve.
                self.bind(name, "joint", Type::new(ANY));
                if let Some(d) = dof {
                    self.walk_dof(d);
                }
            }
            Stmt::Animate { domain, period, rate, ease, .. } => {
                for e in [domain, period, rate, ease].into_iter().flatten() {
                    self.infer(e);
                }
            }
            Stmt::Shape { body, .. } => self.check_shape(body),
            Stmt::Import { .. } => {}
        }
    }

    fn walk_dof(&mut self, d: &Dof) {
        match d {
            Dof::Coupled { name, expr } => {
                self.infer(expr);
                self.bind(name, "dof", Type::new(SCALAR));
            }
            Dof::Param { name, domain, rest, .. } => {
                if let Some(dm) = domain {
                    self.walk_domain(dm);
                }
                if let Some(r) = rest {
                    self.infer(r);
                }
                self.bind(name, "dof", Type::new(SCALAR));
            }
        }
    }

    fn walk_domain(&mut self, d: &Domain) {
        match d {
            Domain::Range(e) => {
                self.infer(e);
            }
            Domain::Choice(es) => {
                for e in es {
                    self.infer(e);
                }
            }
        }
    }

    /// `anchor_type` (checker.py 3287): the best-effort sort of an anchor target.
    /// A bound Name resolves through the symbol table; a `.port` field access
    /// resolves through role-name heuristics (`.rail`→Path, `.axis`→Axis, …); any
    /// other expression is inferred. `None` = unknown (the caller stays silent —
    /// the reference's safety valve against a false E-DOF).
    fn anchor_type(&mut self, expr: &Expr) -> Option<Type> {
        match expr {
            Expr::Name(id) => self.lookup(id).map(|(_, ty)| ty),
            Expr::Field(base, name) => {
                // a DECLARED port read off a local instance resolves to its
                // declaration's sort — naming a Frame port `rail` must not re-sort
                // it. (`gantry.track` → the `track` anchor of the shape `gantry`
                // instances.) Selectors on raw solids fall to the name heuristics.
                if let Expr::Name(bid) = base.as_ref() {
                    if let Some(body) = self.instance_shape_def(bid) {
                        if let Some(srt) = body.iter().find_map(|m| match m {
                            Stmt::Named { tag: NamedTag::Anchor, name: an, value }
                                if an == name =>
                            {
                                anchor_decl_sort(value)
                            }
                            _ => None,
                        }) {
                            return Some(if srt == AXIS || srt == PATH {
                                t(srt, &[FRAMED])
                            } else {
                                Type::new(srt)
                            });
                        }
                    }
                }
                Some(match name.as_str() {
                    "front" | "back" => t(SURFACE, &[ONESIDED]),
                    "track" | "rail" | "seam" | "edge" | "spine" => t(PATH, &[FRAMED]),
                    "axis" | "normal" | "up" | "right" => t(AXIS, &[FRAMED]),
                    "rim" => t(PATH, &[CLOSED]),
                    _ => Type::new(FRAME),
                })
            }
            other => Some(self.infer(other)),
        }
    }

    /// `_instance_shape_def` (3236): the body of the shape that the local part
    /// `part_name` instances (head resolved through pipes), or `None` when the
    /// part is opaque / not an instance.
    fn instance_shape_def(&self, part_name: &str) -> Option<Vec<Stmt>> {
        let body = self.shape_body.as_ref()?;
        let value = body.iter().find_map(|m| match m {
            Stmt::Named { tag: NamedTag::Part, name, value } if name == part_name => Some(value),
            _ => None,
        })?;
        // unwrap pipes: `X() |> move(…)` — ports ride pipes.
        let mut e = value;
        while let Expr::Pipe(l, _) = e {
            e = l;
        }
        let head = match e {
            Expr::Name(h) => Some(h.as_str()),
            Expr::Call { head, .. } => match head.as_ref() {
                Expr::Name(h) => Some(h.as_str()),
                _ => None,
            },
            _ => None,
        }?;
        self.shape_defs.get(head).cloned()
    }

    /// `anchor_dim` (3230): the topological dimension of an anchor target's sort,
    /// or `None` (unknown / `Any`).
    fn anchor_dim(&mut self, expr: &Expr) -> Option<u8> {
        let ty = self.anchor_type(expr)?;
        if ty.sort == ANY {
            return None;
        }
        crate::types::dim(&ty.sort)
    }

    /// `check_attach` (3820) — the DOF-by-dimension accounting: 3-D → E-SORT (a
    /// solid is not an anchor); 1-D → E-DOF (needs articulation); 2-D → E-DOF
    /// unless `at:`/`roll:` pin its 3 DOF; 0-D (Frame/Point) is rigid + complete.
    fn check_attach_dof(&mut self, to: Option<&Expr>, at: Option<&Expr>, roll: Option<&Expr>) {
        let to = match to {
            Some(e) => e,
            None => {
                self.err("E-DOF", "attach needs a `to:` target anchor".into());
                return;
            }
        };
        let adim = match self.anchor_dim(to) {
            Some(d) => d,
            None => return,
        };
        if adim >= 3 {
            self.err(
                "E-SORT",
                "attach `to:` must be an anchor — a Frame, a Path, or a Surface — NOT a Solid".into(),
            );
        } else if adim == 1 {
            self.err(
                "E-DOF",
                "attach over a 1-D (Path) anchor must be an articulated relation (hinge/slide/travel)".into(),
            );
        } else if adim == 2 {
            let mut have = 0;
            if at.is_some() {
                have += 2;
            }
            if roll.is_some() {
                have += 1;
            }
            // ergonomic carve-out: a fully pinned `at:(u,v)` may omit `roll:`.
            if at.is_some() && roll.is_none() && have == 2 {
                return;
            }
            if have < 3 {
                self.err(
                    "E-DOF",
                    "attach over a 2-D (Surface) anchor must account for 3 DOF: `at:(u,v) roll:θ`".into(),
                );
            }
        }
    }

    /// `check_joint` (3345) — the joint-kind ↔ anchor-sort law (E-DOF / E-SORT)
    /// plus the freed-DOF accounting. `travel` follows a Path; `slide` moves along
    /// a Path (or mates a Frame / — as a `by:` mount — an Axis); `hinge`/`spin`
    /// rotate about an Axis or Frame. A `by:` travel mount is E-DOF (travel has no
    /// mate seat). The relational port-spelling and `on <joint>` checks belong to
    /// other rows and are not emitted here.
    fn check_joint_dof(
        &mut self,
        name: &str,
        kind: &str,
        to: Option<&Expr>,
        by: Option<&Expr>,
        reversed: bool,
        dof: Option<&Dof>,
    ) {
        if by.is_some() && kind == "travel" {
            self.err(
                "E-DOF",
                format!("joint '{name}': `by:` mounts are for rotating/sliding joints — travel follows a Path and has no mount seat"),
            );
            return;
        }
        if reversed && kind == "travel" {
            self.err(
                "E-DOF",
                format!("joint '{name}': `reversed` flips a rotation/slide sense — travel has none"),
            );
        }
        let asort = to.and_then(|e| self.anchor_type(e)).map(|ty| ty.sort);
        let asort = asort.as_deref();
        match kind {
            "travel" => {
                if let Some(s) = asort {
                    if s != ANY && s != PATH {
                        self.err(
                            "E-DOF",
                            format!("joint '{name}': travel follows a Path; got {s}. For a straight axis use `slide`"),
                        );
                    }
                }
                if let Some(Dof::Param { kind: Some(k), .. }) = dof {
                    if k != "ratio" {
                        self.err(
                            "E-DOF",
                            format!("joint '{name}': travel's DOF is an arc-length fraction (a `ratio`), not `{k}`"),
                        );
                    }
                }
            }
            "slide" => {
                if by.is_some() {
                    // slide-as-MOUNT: mates against a LINE — an Axis port or a Frame.
                    if let Some(s) = asort {
                        if s == PATH {
                            self.err(
                                "E-SORT",
                                format!("joint '{name}': a `by:` slide MOUNT seats against a LINE — a Path rail has nothing to mate; spell the track as an Axis port"),
                            );
                        } else if s != ANY && s != AXIS && s != FRAME {
                            self.err(
                                "E-DOF",
                                format!("joint '{name}': a `by:` slide mount takes an Axis port or a Frame anchor, target is {s}"),
                            );
                        }
                    }
                } else if let Some(s) = asort {
                    if s == AXIS {
                        self.err(
                            "E-SORT",
                            format!("joint '{name}': a slide moves ALONG a translation Path — author the rail as a `segment …`; an `axis(…)` is a rotation line"),
                        );
                    } else if s != ANY && s != PATH && s != FRAME {
                        self.err(
                            "E-DOF",
                            format!("joint '{name}': slide needs a Path rail (`segment …`) or a Frame anchor, target is {s}"),
                        );
                    }
                }
            }
            _ => {
                // hinge / spin — rotate ABOUT an Axis or Frame.
                if let Some(s) = asort {
                    if s == PATH {
                        self.err(
                            "E-SORT",
                            format!("joint '{name}': {kind} rotates ABOUT an Axis — a Path is a translation curve, not a rotation line"),
                        );
                    } else if s != ANY && s != AXIS && s != FRAME {
                        self.err(
                            "E-DOF",
                            format!("joint '{name}': {kind} needs an Axis (`axis(segment …)`) or a Frame anchor, target is {s}"),
                        );
                    }
                }
            }
        }
        // freed-DOF accounting (3463): an independent `-> name: kind in domain` or
        // a derived (coupled) `-> name = expr` — one must account for the DOF.
        let has_param = matches!(dof, Some(Dof::Param { domain: Some(_), .. }));
        let has_derived = matches!(dof, Some(Dof::Coupled { .. }));
        if !has_param && !has_derived {
            self.err(
                "E-DOF",
                format!("joint '{name}': hinge/slide MUST account for its freed DOF — either an independent `-> name: kind in domain` or a derived `-> name = expr`"),
            );
        } else if has_param {
            // the DOF domain must be a Range (3480).
            if let Some(Dof::Param { domain: Some(Domain::Range(e)), .. }) = dof {
                let dt = self.infer(e);
                if dt.sort != RANGE && dt.sort != ANY && dt.sort != crate::types::EMPTY {
                    self.err(
                        "E-SORT",
                        format!("joint '{name}': DOF domain must be a range (`lo..hi`), got {}", dt.sort),
                    );
                }
            }
        }
    }

    // ===================== inference =====================

    /// Infer the [`Type`] of an expression, resolving every value reference along
    /// the way (the E-NAME sites). Sorts are faithful for the constant-return
    /// heads and coarse (marked) for the arg-dependent builds — E-NAME does not
    /// depend on the latter, and the E-SORT slice will refine them.
    fn infer(&mut self, e: &Expr) -> Type {
        // group functor-map: force the element type for this node (`_elem_override`,
        // checker.py `infer` 3985).
        if let Some(ov) = self.elem_override.get(&expr_id(e)) {
            return ov.clone();
        }
        match e {
            Expr::Num(_) => Type::new(SCALAR),
            Expr::Str(_) => Type::new(crate::types::STRING),
            Expr::Sort(_) => Type::new(ANY),
            Expr::Empty(s) => {
                let mut ty = Type::new(crate::types::EMPTY);
                if let Some(sort) = s {
                    ty.elem = Some(Box::new(Type::new(sort)));
                }
                ty
            }
            Expr::Name(id) => self.infer_name(id),
            Expr::Unary(op, x) => self.infer_unary(op, x),
            Expr::Bin(op, l, r) => self.infer_bin(op, l, r),
            Expr::At(base, coord) => self.infer_at(base, coord),
            Expr::Pipe(l, r) => self.infer_pipe(l, r),
            Expr::Field(base, name) => self.infer_field(base, name),
            Expr::Subscript(base, index) => {
                let bt = self.infer(base);
                self.infer(index);
                if bt.sort == GROUP {
                    if let Some(elem) = bt.elem {
                        return *elem;
                    }
                }
                Type::new(ANY)
            }
            Expr::Call { head, pos, named } => self.infer_call(head, pos, named, &[]),
            Expr::Clause { .. } => {
                let (head, _pos, _named, clauses) = peel_clauses(e);
                match head {
                    Some(Expr::Call { head: h, pos: p, named: n }) => {
                        self.infer_call(h, p, n, &clauses)
                    }
                    // a clause on a bare head (`scatter on S`) — treat the head
                    // Name as the call head with no positional args.
                    Some(h) => self.infer_call_expr(h, &[], &[], &clauses),
                    None => Type::new(ANY),
                }
            }
            Expr::Vec(xs) => {
                for x in xs {
                    self.infer(x);
                }
                Type::new(crate::types::VEC)
            }
            Expr::List(xs) => {
                let mut elem = Type::new(ANY);
                for (i, x) in xs.iter().enumerate() {
                    let t = self.infer(x);
                    if i == 0 {
                        elem = t;
                    }
                }
                group_of(elem, &[])
            }
            Expr::Closure { params, body } => self.infer_closure(params, body),
        }
    }

    /// `_inf_Name` (4004): resolve a value reference. A declared name shadows a
    /// built-in constant; `x`/`y`/`z` are axis specifiers; the easing families
    /// and `true`/`false` are values; `material`/`texture` argless are reserved
    /// constructors (guided, not "unresolved"); otherwise E-NAME.
    fn infer_name(&mut self, id: &str) -> Type {
        if id == "x" || id == "y" || id == "z" {
            return Type::new(SCALAR); // axis specifier, not a variable
        }
        if let Some((_, ty)) = self.lookup(id) {
            return ty; // a DECLARED name shadows built-ins
        }
        if BOOLS.contains(&id) {
            return Type::new(crate::types::BOOL);
        }
        if CONSTS.contains(&id) {
            return Type::new(SCALAR);
        }
        if EASING_FAMILIES.contains(&id) {
            return Type::new(EASE);
        }
        if id == "material" {
            return Type::new(MATERIAL); // reserved constructor — E-ARG in the reference
        }
        if id == "texture" {
            return Type::new(TEXTURE);
        }
        self.err("E-NAME", format!("unresolved name '{id}'"));
        Type::new(ANY)
    }

    /// `_inf_Unary` (4067): `neg` keeps the operand's numeric type; `∂`
    /// (boundary) lowers dimension by sort — a Solid's boundary is a closed
    /// Surface, a surface's rim a Path, a path's ends a Point. `√`/other → coarse.
    fn infer_unary(&mut self, op: &str, x: &Expr) -> Type {
        let t = self.infer(x);
        match op {
            "neg" | "-" => t,
            "∂" | "boundary" => match t.sort.as_str() {
                s if s == SOLID => Type::new(SURFACE).with_facets([CLOSED, INCIDENT]),
                s if s == SURFACE => {
                    if t.has(CLOSED) {
                        Type::new(crate::types::EMPTY)
                    } else if t.has(INCIDENT) {
                        Type::new(PATH).with_facets([CLOSED, INCIDENT, FRAMED])
                    } else {
                        Type::new(PATH).with_facets([CLOSED, FRAMED])
                    }
                }
                s if s == PATH => {
                    if t.has(CLOSED) {
                        Type::new(crate::types::EMPTY)
                    } else {
                        Type::new(POINT)
                    }
                }
                _ => Type::new(ANY),
            },
            _ => Type::new(ANY),
        }
    }

    /// `_inf_Bin` (4224) + `_inf_Range` (4038) + `_inf_range_arith` (4329): the
    /// set-ops (`∪`/`∩`/`∖` with their word twins), comparisons, arithmetic
    /// (numeric vs geometry E-SORT), and range constructor / range arithmetic.
    fn infer_bin(&mut self, op: &str, left: &Expr, right: &Expr) -> Type {
        // the range constructor `lo..hi` (`_inf_Range`).
        if op == ".." {
            let lt = self.infer(left);
            let rt = self.infer(right);
            for (side, ty) in [("lower", &lt), ("upper", &rt)] {
                if !is_numeric(&ty.sort) && ty.sort != ANY && ty.sort != crate::types::EMPTY {
                    self.err(
                        "E-SORT",
                        format!("a range's {side} bound must be numeric — got {}", ty.sort),
                    );
                }
            }
            return range_of(Some(num_kind_join(&lt, &rt)));
        }
        let lt = self.infer(left);
        let rt = self.infer(right);
        // a charted mark is not a free operand — it lives in its host's chart.
        if lt.has(crate::types::CHARTED) || rt.has(crate::types::CHARTED) {
            self.err(
                "E-CAP",
                "a charted mark is not a free operand — it lives in its host's chart; `emboss`/`engrave` it into the host instead".into(),
            );
            return if lt.has(crate::types::CHARTED) { lt } else { rt };
        }
        // a boolean set op (symbol or word form).
        if let Some(sym) = boolean_op(op) {
            return self.infer_boolean(sym, &lt, &rt);
        }
        if matches!(op, "<" | ">" | "<=" | ">=" | "==" | "!=") {
            return Type::new(crate::types::BOOL);
        }
        if matches!(op, "+" | "-" | "*" | "/") {
            let (lr, rr) = (lt.sort == RANGE, rt.sort == RANGE);
            if lr || rr {
                return self.infer_range_arith(op, &lt, &rt, lr, rr);
            }
            // arithmetic over numerics → Scalar. A geometric operand is a mistake:
            // a CSG op spelled with an arithmetic symbol, or the juxtaposed-call
            // misparse where the infix bound outside the intended call.
            let geo = [SOLID, SURFACE, PATH, GROUP, FRAME, AXIS];
            let lg = geo.contains(&lt.sort.as_str());
            let rg = geo.contains(&rt.sort.as_str());
            if lg || rg {
                if lg && rg {
                    let hint = match op {
                        "-" => " — for CSG use `∖` (or the word `difference`)",
                        "+" => " — for CSG use `∪` (or `union`)",
                        _ => "",
                    };
                    self.err(
                        "E-SORT",
                        format!(
                            "'{op}' is numeric arithmetic — it isn't defined on {} × {}{hint}",
                            lt.sort, rt.sort
                        ),
                    );
                } else {
                    self.err(
                        "E-SORT",
                        format!(
                            "'{op}' mixes {} and {} — arithmetic needs numeric operands.",
                            lt.sort, rt.sort
                        ),
                    );
                }
            }
            return Type::new(SCALAR);
        }
        Type::new(ANY)
    }

    /// A boolean `∪`/`∩`/`∖` over two inferred operand types (`_inf_Bin` boolean
    /// arm). Group broadcast, Path ∩, Surface/Solid mix, and the require_solid /
    /// require_planar operand checks — all E-SORT.
    fn infer_boolean(&mut self, op: &str, lt: &Type, rt: &Type) -> Type {
        // broadcast over a Group{Uniform} (subject on the LEFT).
        if (lt.sort == GROUP) ^ (rt.sort == GROUP) {
            if lt.sort == GROUP {
                if !lt.has(UNIFORM) || lt.elem.is_none() {
                    self.err(
                        "E-SORT",
                        format!(
                            "'{op}' broadcasts only over a Group{{Uniform}} (from \
                             radial/grid/linear/place); a heterogeneous group can't map \
                             element-wise"
                        ),
                    );
                    return lt.clone();
                }
                let elem = (*lt.elem.clone().unwrap()).clone();
                let inner = self.infer_boolean(op, &elem, rt);
                return group_of(inner, &[UNIFORM]);
            }
            // group on the RIGHT — a fold, not a map.
            self.err(
                "E-SORT",
                format!(
                    "`x {op} G` over a Group is a FOLD, not a map — aggregate the group \
                     first: `x {op} weld(G)` (the group must be the left/subject)"
                ),
            );
            return lt.clone();
        }
        // Path ∩ Path — the shared edge where two face rims meet.
        if lt.sort == PATH || rt.sort == PATH {
            if op != "∩" {
                self.err(
                    "E-SORT",
                    format!("'{op}' isn't defined on Paths — only ∩ (the shared edge)"),
                );
            } else if !matches!(lt.sort.as_str(), s if s == PATH || s == ANY || s == crate::types::EMPTY)
                || !matches!(rt.sort.as_str(), s if s == PATH || s == ANY || s == crate::types::EMPTY)
            {
                self.err(
                    "E-SORT",
                    "∩ on a Path needs both operands Paths — the two face rims".to_string(),
                );
            }
            let incident = lt.has(INCIDENT) && rt.has(INCIDENT);
            return if incident {
                Type::new(PATH).with_facets([FRAMED, INCIDENT])
            } else {
                Type::new(PATH).with_facets([FRAMED])
            };
        }
        let (a_surf, b_surf) = (lt.sort == SURFACE, rt.sort == SURFACE);
        let (a_sol, b_sol) = (lt.sort == SOLID, rt.sort == SOLID);
        if (a_surf && b_sol) || (a_sol && b_surf) {
            self.err(
                "E-SORT",
                format!(
                    "'{op}' mixes a Surface and a Solid — a boolean needs both operands \
                     the same sort"
                ),
            );
            return Type::new(SOLID).with_facets([FACES, EDGES]);
        }
        if a_surf || b_surf {
            self.require_planar(lt, op);
            self.require_planar(rt, op);
            return Type::new(SURFACE).with_facets([PLANAR, ONESIDED, EDGES]);
        }
        self.require_solid(lt, op);
        self.require_solid(rt, op);
        let field = lt.has(FIELD) && rt.has(FIELD);
        let mut facets: Vec<&str> = vec![FACES, EDGES];
        if field {
            facets.push(FIELD);
        }
        Type::new(SOLID).with_facets(facets)
    }

    /// `require_solid` (4379): a boolean operand must be a Solid.
    fn require_solid(&mut self, ty: &Type, op: &str) {
        if !matches!(ty.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY) {
            self.err("E-SORT", format!("'{op}' needs Solid operands, got {}", ty.sort));
        }
    }

    /// `require_planar` (4383): a surface-boolean operand must be a Planar
    /// Surface — a non-Surface is E-SORT, a curved (non-Planar) Surface is E-CAP.
    fn require_planar(&mut self, ty: &Type, op: &str) {
        if ty.sort == ANY || ty.sort == crate::types::EMPTY {
            return;
        }
        if ty.sort != SURFACE {
            self.err(
                "E-SORT",
                format!("'{op}' on surfaces needs Planar Surface operands, got {}", ty.sort),
            );
        } else if !ty.has(PLANAR) {
            self.err(
                "E-CAP",
                format!("'{op}' needs a Planar Surface — a curved patch has no shared plane for 2-D CSG"),
            );
        }
    }

    /// `_inf_range_arith` (4329): `+ - * /` where at least one operand is a Range.
    fn infer_range_arith(&mut self, op: &str, lt: &Type, rt: &Type, lr: bool, rr: bool) -> Type {
        let le = lt.elem.as_deref().cloned().unwrap_or_else(|| Type::new(SCALAR));
        let re = rt.elem.as_deref().cloned().unwrap_or_else(|| Type::new(SCALAR));
        match op {
            "+" | "-" => {
                if lr && rr {
                    if !kind_compat(&le, &re) {
                        self.err(
                            "E-SORT",
                            format!(
                                "'{op}' adds ranges endpoint-wise but their element kinds \
                                 differ ({} vs {})",
                                le.sort, re.sort
                            ),
                        );
                        return range_of(Some(Type::new(SCALAR)));
                    }
                    return range_of(Some(num_kind_join(&le, &re)));
                }
                let other = if lr { &rt.sort } else { &lt.sort };
                self.err(
                    "E-SORT",
                    format!("'{op}' isn't defined on a Range and a {other}"),
                );
                range_of(Some(if lr { le } else { re }))
            }
            "*" => {
                if lr && rr {
                    self.err("E-SORT", "'*' can't multiply two ranges".to_string());
                    return range_of(Some(le));
                }
                let other = if lr { rt } else { lt };
                if !is_numeric(&other.sort) && other.sort != ANY && other.sort != crate::types::EMPTY {
                    self.err(
                        "E-SORT",
                        format!("'*' scales a range by a scalar — got a {}", other.sort),
                    );
                }
                range_of(Some(if lr { le } else { re }))
            }
            _ => {
                // op == "/"
                if lr && !rr {
                    if !is_numeric(&rt.sort) && rt.sort != ANY && rt.sort != crate::types::EMPTY {
                        self.err(
                            "E-SORT",
                            format!("'/' divides a range by a scalar — got a {}", rt.sort),
                        );
                    }
                    return range_of(Some(le));
                }
                self.err("E-SORT", "'/' can't divide by a range".to_string());
                range_of(Some(re))
            }
        }
    }

    /// `_inf_At` (4139): `subject @ coord`. A charted mark stays a charted mark
    /// (its `@ (u%,v%)` anchors it in the host chart); `solid @ center`/`@ axis`
    /// and `surface @ center` are derived Frames; a coord BAND (`a..b`) keeps a
    /// Path/Surface base (a sub-region); a single coord samples an oriented source
    /// to a Frame (or a Point on a bare Path/Solid). Coord names like `center`/
    /// `axis` are derived anchors, never references (they must not resolve E-NAME).
    fn infer_at(&mut self, base: &Expr, coord: &Expr) -> Type {
        let bt = self.infer(base);
        if bt.has(crate::types::CHARTED) {
            // anchoring the mark in its host chart — resolve non-center coords for
            // E-NAME, but `@ center`/`@ (u%,v%)` are chart coords, not references.
            match coord {
                Expr::Name(c) if c == "center" || c == "centre" => {}
                _ => {
                    self.infer(coord);
                }
            }
            return bt;
        }
        if let Expr::Name(cid) = coord {
            if SOLID_AT_COORDS.contains(&cid.as_str())
                && matches!(bt.sort.as_str(), s if s == SOLID || s == GROUP || s == ANY || s == crate::types::EMPTY)
            {
                return Type::new(FRAME);
            }
            if (cid == "center" || cid == "centre") && bt.sort == SURFACE {
                return Type::new(FRAME);
            }
        }
        let ctype = self.infer(coord);
        // a coord band is a Range (spelled `a..b` or a bound range name); a surface
        // sub-rect `(a..b, c..d)` needs BOTH axes to be bands.
        let is_range = match coord {
            Expr::Vec(items) => {
                let rc: Vec<bool> = items.iter().map(|i| self.is_range_component(i)).collect();
                !rc.is_empty() && rc.iter().all(|b| *b)
            }
            _ => matches!(coord, Expr::Bin(op, _, _) if op == "..") || ctype.sort == RANGE,
        };
        if is_range {
            return if bt.sort == PATH || bt.sort == SURFACE {
                bt
            } else {
                Type::new(ANY)
            };
        }
        // single coord → Frame on an oriented source, else Point.
        if bt.sort == PATH && bt.has(FRAMED) {
            return Type::new(FRAME);
        }
        if bt.has(SPINE) {
            return Type::new(FRAME);
        }
        if bt.sort == SURFACE {
            return Type::new(FRAME);
        }
        if bt.sort == PATH || bt.sort == SOLID {
            return Type::new(POINT);
        }
        Type::new(ANY)
    }

    /// `_range_component` (3179): is a surface/path coord component a Range band —
    /// a literal `a..b` or a name/expr whose inferred sort is Range?
    fn is_range_component(&mut self, it: &Expr) -> bool {
        matches!(it, Expr::Bin(op, _, _) if op == "..") || self.infer(it).sort == RANGE
    }

    /// `_inf_Pipe` (4395): `a |> f(args)` == `f(a, args)` — inject the left as the
    /// call's first positional and re-dispatch, so `f`'s head resolution and arg
    /// sorts see the subject.
    fn infer_pipe(&mut self, left: &Expr, right: &Expr) -> Type {
        match right {
            Expr::Call { head, pos, named } => {
                let mut p2 = Vec::with_capacity(pos.len() + 1);
                p2.push(left.clone());
                p2.extend(pos.iter().cloned());
                self.infer_call(head, &p2, named, &[])
            }
            Expr::Clause { .. } => {
                let (head, pos, named, clauses) = peel_clauses(right);
                let mut p2 = vec![left.clone()];
                p2.extend(pos.iter().cloned());
                match head {
                    Some(Expr::Call { head: h, .. }) => {
                        self.infer_call(h, &p2, named, &clauses)
                    }
                    Some(h) => self.infer_call_expr(h, &p2, &[], &clauses),
                    None => {
                        self.infer(left);
                        Type::new(ANY)
                    }
                }
            }
            Expr::Name(_) => {
                // `a |> foo` — foo applied to a; resolve foo as a call head.
                self.infer_call_expr(right, std::slice::from_ref(left), &[], &[])
            }
            _ => {
                self.infer(left);
                self.infer(right)
            }
        }
    }

    /// `_inf_FieldAcc` (4064): `p.tank` where `p` is an import alias is a module
    /// member (Any, import-free slice); otherwise the base is inferred and `.name`
    /// is a field, never a value reference.
    fn infer_field(&mut self, base: &Expr, name: &str) -> Type {
        if let Expr::Name(bid) = base {
            if self.imports.contains(bid) {
                return Type::new(ANY); // module member — resolved in the imports slice
            }
        }
        self.infer(base);
        let _ = name;
        Type::new(ANY)
    }

    /// Infer a closure `{ params -> locals; result }`: a fresh scope with the
    /// params bound, block locals walked in-order (stamp bodies can bind parts),
    /// then the result inferred.
    fn infer_closure(&mut self, params: &[String], body: &Block) -> Type {
        self.push();
        for p in params {
            self.bind(p, "param", Type::new(ANY));
        }
        for st in &body.locals {
            self.walk_member(st);
        }
        let ty = self.infer(&body.result);
        self.pop();
        ty
    }

    /// Dispatch a call whose head is an arbitrary `Expr` (Name / Field / …).
    fn infer_call_expr(
        &mut self,
        head: &Expr,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Type {
        if let Expr::Call { head: h, pos: p, named: n } = head {
            // a call applied further (rare) — flatten one level
            let base = self.infer_call(h, p, n, &[]);
            for a in pos {
                self.infer(a);
            }
            for (_, v) in named {
                self.infer(v);
            }
            for (_, a) in clauses {
                self.infer(a);
            }
            return base;
        }
        // Boxed to reuse the Name-headed path.
        let head_box = Box::new(head.clone());
        self.infer_call(&head_box, pos, named, clauses)
    }

    /// The head dispatch (`_inf_Call`, 4711). Resolves the head against the
    /// builtin vocabulary first (so no builtin false-positives E-NAME), then the
    /// symbol table (user fn / shape instance), then the statement-keyword and
    /// unknown-head E-NAME tails. Every positional / named-value / clause-arg is
    /// recursed for nested name resolution.
    fn infer_call(
        &mut self,
        head: &Expr,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Type {
        // A non-Name head (`(expr)(args)`, `p.fn(args)`) — infer the head as a
        // value/member and the args; no head-string dispatch.
        let h = match head {
            Expr::Name(h) => h.as_str(),
            other => {
                self.infer(other);
                for a in pos {
                    self.infer(a);
                }
                for (_, v) in named {
                    self.infer(v);
                }
                for (_, a) in clauses {
                    self.infer(a);
                }
                return Type::new(ANY);
            }
        };

        // A builtin head: the faithful per-head dispatch (`_inf_Call`) computes the
        // exact return sort (dimension-by-sort) and emits E-SORT, recursing into
        // args exactly once each. `None` → not a builtin, fall through to the
        // symbol table / E-NAME tails. `cap`/`caps` are shadowable, so a bound
        // `cap` is a call resolved below, not the selector.
        let shadowed = matches!(h, "cap" | "caps") && self.lookup(h).is_some();
        if !shadowed {
            if let Some(ty) = self.infer_builtin_call(h, pos, named, clauses) {
                return ty;
            }
        }

        // A bound name: user fn, shape instance, or a non-callable (E-CALL, not
        // E-NAME — out of this slice).
        if let Some((form, ty)) = self.lookup(h) {
            if form == "shape" {
                // per-instance DOF/param binding — a bad key is E-NAME.
                let drivable = self.shape_sigs.get(h).cloned().unwrap_or_default();
                for (k, v) in named {
                    if !drivable.contains(k) {
                        self.err(
                            "E-NAME",
                            format!("'{k}' is not a param/DOF of shape '{h}'"),
                        );
                    }
                    self.infer(v);
                }
                for a in pos {
                    self.infer(a);
                }
                for (_, a) in clauses {
                    self.infer(a);
                }
                return group_of(Type::new(ANY), &[]);
            }
            // fn or other binding: recurse args, return the binding's type.
            self.infer_call_args(pos, named, clauses, &[]);
            return ty;
        }

        // A statement keyword used in expression position → E-NAME (specific).
        if STMT_KEYWORD_HEADS.contains(&h) {
            self.err(
                "E-NAME",
                format!("'{h}' is a shape-body statement, not an expression"),
            );
            self.infer_call_args(pos, named, clauses, &[]);
            return Type::new(ANY);
        }

        // Unknown head — a typo or an undefined fn/shape.
        self.err("E-NAME", format!("unknown operator or function '{h}'"));
        self.infer_call_args(pos, named, clauses, &[]);
        Type::new(ANY)
    }

    /// `parg(i)` (`_inf_Call` 4737): infer the `i`-th positional (resolving names)
    /// and return its type, or `Any` when the slot is absent.
    fn parg(&mut self, pos: &[Expr], i: usize) -> Type {
        if i < pos.len() {
            self.infer(&pos[i])
        } else {
            Type::new(ANY)
        }
    }

    /// The clause arg for `word`, if present (peeled clause list).
    fn clause<'a>(clauses: &'a [(String, Expr)], word: &str) -> Option<&'a Expr> {
        clauses.iter().find(|(w, _)| w == word).map(|(_, a)| a)
    }

    /// The faithful per-head builtin dispatch (`_inf_Call`, checker.py 4711): the
    /// exact return sort (dimension-by-sort) plus the E-SORT arg-sort checks.
    /// Returns `None` when `h` is not a builtin head (→ user fn / shape / E-NAME
    /// tail in `infer_call`). Every positional / named / clause arg is inferred
    /// (name resolution) as the reference does. E-ARG / E-CAP / W-* / N-* / I-*
    /// diagnostics belong to other rows and are intentionally not emitted here;
    /// their control flow is preserved so E-SORT never fires in their place.
    fn infer_builtin_call(
        &mut self,
        h: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Option<Type> {
        let skip_named: &[&str] = if h == "double_sided" { &["front", "back"] } else { &[] };

        // group functor-map (§3.5): a per-element unary op over a Group{Uniform}
        // re-types on the element and re-wraps; a heterogeneous group is E-SORT.
        if DISTRIBUTIVE_UNARY.contains(&h)
            && !pos.is_empty()
            && !self.elem_override.contains_key(&expr_id(&pos[0]))
        {
            let p0 = self.infer(&pos[0]);
            if p0.sort == GROUP {
                if p0.has(UNIFORM) && p0.elem.is_some() {
                    let elem = (*p0.elem.clone().unwrap()).clone();
                    self.elem_override.insert(expr_id(&pos[0]), elem);
                    let inner = self.infer_builtin_call(h, pos, named, clauses);
                    self.elem_override.remove(&expr_id(&pos[0]));
                    let inner = inner.unwrap_or_else(|| Type::new(ANY));
                    let keep = p0.has(RIGGED) && RIG_PRESERVING_UNARY.contains(&h);
                    let facets: &[&str] = if keep { &[UNIFORM, RIGGED] } else { &[UNIFORM] };
                    return Some(group_of(inner, facets));
                }
                self.err(
                    "E-SORT",
                    format!(
                        "'{h}' over a heterogeneous Group isn't automatic — only a \
                         Group{{Uniform}} maps element-wise; apply '{h}' to each part first"
                    ),
                );
                return Some(p0);
            }
        }

        let ty = match h {
            // ---- ease constructors + curve algebra ----
            "bezier" => {
                for p in pos {
                    let pt = self.infer(p);
                    if pt.sort != ANY && !is_numeric(&pt.sort) {
                        self.err("E-SORT", "bezier control points must be numbers".into());
                    }
                }
                Type::new(EASE)
            }
            "steps" | "stops" => {
                for p in pos {
                    self.infer(p);
                }
                Type::new(EASE)
            }
            "reverse" | "remap" | "then" => {
                for (ix, p) in pos.iter().enumerate() {
                    let pt = self.infer(p);
                    let ease_arg = h == "then" || ix == 0;
                    if ease_arg && pt.sort != ANY && pt.sort != EASE {
                        self.err("E-SORT", format!("'{h}' takes an Ease curve"));
                    }
                }
                Type::new(EASE)
            }
            // ---- appearance constructors ----
            "material" => self.infer_material(pos, named),
            "texture" => self.infer_texture(pos, named),
            // ---- solid primitives ----
            "cube" | "box" | "cyl" | "cone" | "prism" => {
                self.check_prim_arg_sorts(h, pos, named);
                for p in pos {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, skip_named);
                t(SOLID, &[FIELD, FACES, EDGES])
            }
            "sphere" | "superfrustum" => {
                if h == "sphere" {
                    self.check_prim_arg_sorts(h, pos, named);
                    self.infer_named_and_clauses(named, clauses, skip_named);
                }
                for p in pos {
                    self.infer(p);
                }
                t(SOLID, &[FIELD])
            }
            "halfspace" => {
                for p in pos {
                    self.infer(p);
                }
                for (k, v) in named {
                    if k == "normal" || k == "at" {
                        let kt = self.infer(v);
                        if !matches!(kt.sort.as_str(), s if s == VEC || s == POINT || s == ANY || s == crate::types::EMPTY)
                        {
                            self.err(
                                "E-SORT",
                                format!("halfspace {k}: expects a vector/point, got {}", kt.sort),
                            );
                        }
                    }
                }
                t(SOLID, &[FIELD, FACES])
            }
            // ---- surface / path prims ----
            "disc" | "quad" | "square" | "ngon" | "polygon" | "plane" | "annulus" | "sector" => {
                if Self::clause(clauses, "on").is_some() {
                    // charted mark (§3.9): embeds in the host face's chart.
                    return Some(self.infer_charted_embed(pos, named, clauses));
                }
                for p in pos {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, skip_named);
                t(SURFACE, &[PLANAR, ONESIDED, EDGES])
            }
            "circle" | "rect" => {
                for p in pos {
                    self.infer(p);
                }
                t(PATH, &[CLOSED, PLANAR, FRAMED])
            }
            "polyline" | "catmull" | "arc" | "elbow" => {
                if matches!(h, "polyline" | "catmull") {
                    if let Some(Expr::List(items)) = pos.first() {
                        for it in items {
                            let st = self.infer(it);
                            if !matches!(st.sort.as_str(), s if s == VEC || s == POINT || s == ANY || s == crate::types::EMPTY)
                            {
                                self.err(
                                    "E-SORT",
                                    format!("{h} points must be (x,y,z) vectors, got {}", st.sort),
                                );
                            }
                        }
                    }
                }
                for p in pos {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, skip_named);
                t(PATH, &[FRAMED])
            }
            "point" => {
                for p in pos {
                    self.infer(p);
                }
                Type::new(FRAME)
            }
            "frame" | "pivot" => {
                for p in pos {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, skip_named);
                Type::new(FRAME)
            }
            "segment" => {
                for p in pos {
                    self.infer(p);
                }
                t(PATH, &[FRAMED])
            }
            "axis" => {
                for p in pos {
                    self.infer(p);
                }
                t(AXIS, &[FRAMED])
            }
            "path" => {
                let at = self.parg(pos, 0);
                if !matches!(at.sort.as_str(), s if s == AXIS || s == PATH || s == ANY || s == crate::types::EMPTY)
                {
                    self.err(
                        "E-SORT",
                        format!("path(…) coerces an Axis to a translation Path — got {}", at.sort),
                    );
                }
                t(PATH, &[FRAMED])
            }
            // ---- transforms (positional only) ----
            "move" | "rotx" | "roty" | "rotz" | "rotate" | "world" | "local" | "align" => {
                let subj = self.parg(pos, 0);
                self.no_named_esort(h, named, clauses);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                if h == "align" && pos.len() > 1 {
                    let at = self.infer(&pos[1]);
                    if !matches!(at.sort.as_str(), s if s == FRAME || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err(
                            "E-SORT",
                            format!("`align` needs a Frame, got {}. For a plain translate use `move`", at.sort),
                        );
                    }
                }
                subj
            }
            "scale" => {
                let subj = self.parg(pos, 0);
                self.no_named_esort(h, named, clauses);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                subj
            }
            // ---- scalar math ----
            "deg" | "cos" | "sin" | "tan" | "asin" | "acos" | "atan" | "sqrt" | "abs"
            | "atan2" | "min" | "max" | "mod" | "hash" | "rand" => {
                let argts: Vec<Type> = pos.iter().map(|p| self.infer(p)).collect();
                for pt in &argts {
                    if pt.sort != ANY && pt.sort != crate::types::EMPTY && !is_numeric(&pt.sort) {
                        self.err("E-SORT", format!("`{h}` takes scalar args, got {}", pt.sort));
                        break;
                    }
                }
                Type::new(SCALAR)
            }
            // ---- bevel ----
            "bevel" => {
                let subj = self.parg(pos, 0);
                let sel = if pos.len() > 1 { Some(self.parg(pos, 1)) } else { None };
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                let selective = sel.as_ref().is_some_and(|s| s.sort == PATH || s.sort == GROUP);
                if let Some(sel) = &sel {
                    if !matches!(sel.sort.as_str(), s if s == PATH || s == GROUP || s == SCALAR || s == ANY || s == crate::types::EMPTY)
                        && !is_numeric(&sel.sort)
                    {
                        self.err("E-SORT", "bevel's edge selector must be a Path or Group of Paths, or a radius number".into());
                    } else if selective && !solid_edge_ok(sel) {
                        self.err("E-CAP", "bevel's edge selector must be a solid edge (from `edges`/`∂`/`∩` of a Solid) — a free Path or a bare Surface's rim isn't on the solid".into());
                    }
                }
                if subj.sort == SOLID && !subj.has(EDGES) && !selective {
                    self.err("E-CAP", "bevel needs Edges (a smoothed/field solid has none) — or pass an explicit edge selector".into());
                }
                t(SOLID, &[FACES])
            }
            // ---- build up (dimension-by-sort) ----
            "extrude" => {
                let subj = self.parg(pos, 0);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                if subj.has(crate::types::CHARTED) {
                    self.err("E-CAP", "a charted mark raises into relief with `emboss <mark> depth:…` (or `engrave`), not `extrude`".into());
                    t(SOLID, &[FIELD, FACES, EDGES])
                } else if subj.sort == PATH {
                    t(SURFACE, &[ONESIDED, EDGES])
                } else {
                    if subj.sort == SURFACE && !subj.has(PLANAR) {
                        self.err("E-CAP", "extrude needs a Planar Surface".into());
                    } else if !matches!(subj.sort.as_str(), s if s == SURFACE || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err("E-SORT", format!("extrude needs a Surface or a Path, got {}", subj.sort));
                    }
                    t(SOLID, &[FIELD, FACES, EDGES])
                }
            }
            "thicken" => {
                let subj = self.parg(pos, 0);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                if !matches!(subj.sort.as_str(), s if s == SURFACE || s == ANY || s == crate::types::EMPTY)
                {
                    self.err("E-SORT", format!("thicken needs a Surface, got {}", subj.sort));
                }
                t(SOLID, &[FIELD, FACES, EDGES])
            }
            "shell" => {
                let subj = self.parg(pos, 0);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                if subj.sort == SURFACE {
                    self.err("E-SORT", "shell hollows a Solid; a Surface has no interior — use `thicken` or `offset`".into());
                } else if !matches!(subj.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY)
                {
                    self.err("E-SORT", format!("shell needs a Solid (to hollow), got {}", subj.sort));
                }
                subj
            }
            "offset" | "round" => {
                let subj = self.parg(pos, 0);
                let sel = if pos.len() > 1 { Some(self.parg(pos, 1)) } else { None };
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                if let Some(sel) = &sel {
                    if !matches!(sel.sort.as_str(), s if s == PATH || s == GROUP || s == SCALAR || s == ANY || s == crate::types::EMPTY)
                        && !is_numeric(&sel.sort)
                    {
                        self.err("E-SORT", format!("{h}'s edge selector must be a Path or Group of Paths, or a radius number"));
                    } else if (sel.sort == PATH || sel.sort == GROUP) && !solid_edge_ok(sel) {
                        self.err("E-CAP", format!("{h}'s edge selector must be a solid edge (from `edges`/`∂`/`∩` of a Solid) — a free Path or a bare Surface's rim isn't on the solid"));
                    }
                }
                if h == "round" && subj.sort == SURFACE && !subj.has(PLANAR) {
                    self.err("E-CAP", "round of a Surface needs it Planar — a curved sheet has no in-plane edges to fillet; to thicken use `thicken`/`shell`".into());
                } else if !matches!(subj.sort.as_str(), s if s == SOLID || s == SURFACE || s == ANY || s == crate::types::EMPTY)
                {
                    self.err("E-SORT", format!("{h} needs a Solid or Surface, got {}", subj.sort));
                }
                subj
            }
            "revolve" => {
                let subj = self.parg(pos, 0);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                if subj.sort == PATH {
                    if subj.has(CLOSED) {
                        t(SURFACE, &[EDGES])
                    } else {
                        t(SURFACE, &[ONESIDED, EDGES])
                    }
                } else {
                    t(SOLID, &[FIELD, EDGES])
                }
            }
            "loft" => {
                let a = self.parg(pos, 0);
                let b = self.parg(pos, 1);
                for p in pos.iter().skip(2) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                if a.sort == SURFACE && b.sort == SURFACE {
                    t(SOLID, &[FIELD, EDGES])
                } else {
                    t(SURFACE, &[ONESIDED, EDGES])
                }
            }
            "bridge" => {
                let a = self.parg(pos, 0);
                let b = self.parg(pos, 1);
                for (x, nm) in [(&a, "first"), (&b, "second")] {
                    if !matches!(x.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err("E-SORT", format!("bridge needs two built solids (got {} as the {nm} arg)", x.sort));
                    }
                }
                t(SOLID, &[FIELD])
            }
            "sweep" => {
                let prof = named
                    .iter()
                    .find(|(k, _)| k == "profile")
                    .map(|(_, v)| v)
                    .or_else(|| pos.first());
                let pt = prof.map(|p| self.infer(p)).unwrap_or_else(|| Type::new(ANY));
                if let Some(rail) = Self::clause(clauses, "along") {
                    let rt = self.infer(rail);
                    if rt.sort == PATH && !rt.has(FRAMED) {
                        self.err("E-CAP", "sweep rail (along …) must be a Framed Path".into());
                    }
                } else {
                    self.err("E-SORT", "sweep needs `along <path>`".into());
                }
                if pt.sort == PATH {
                    t(SURFACE, &[ONESIDED, EDGES, SPINE])
                } else {
                    t(SOLID, &[FIELD, SPINE])
                }
            }
            "fill" => {
                let subj = self.parg(pos, 0);
                if subj.sort == PATH {
                    if !(subj.has(CLOSED) && subj.has(PLANAR)) {
                        self.err("E-CAP", "fill of a Path needs Closed+Planar".into());
                    }
                    t(SURFACE, &[PLANAR, ONESIDED, EDGES])
                } else if subj.sort == SURFACE {
                    if !subj.has(CLOSED) {
                        self.err("E-CAP", "fill of a Surface needs it Closed".into());
                    }
                    t(SOLID, &[FIELD, FACES, EDGES])
                } else {
                    Type::new(ANY)
                }
            }
            // ---- extract down ----
            "faces" => {
                if let Some(src) = Self::clause(clauses, "from") {
                    let st = self.infer(src);
                    if !matches!(st.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err("E-SORT", "`faces from X` needs X a Solid".into());
                    }
                    self.infer_named_and_clauses(named, &[], &[]);
                    group_of(t(SURFACE, &[ONESIDED, EDGES, INCIDENT]), &[])
                } else {
                    let subj = self.parg(pos, 0);
                    self.infer_named_and_clauses(named, clauses, &[]);
                    if subj.sort == SOLID && !subj.has(FACES) {
                        self.err("E-CAP", "faces needs a Solid with Faces (a smoothed solid has none)".into());
                    }
                    group_of(t(SURFACE, &[ONESIDED, EDGES, INCIDENT]), &[])
                }
            }
            "edges" => {
                let subj = self.parg(pos, 0);
                self.infer_named_and_clauses(named, clauses, &[]);
                if matches!(subj.sort.as_str(), s if s == SOLID || s == SURFACE) && !subj.has(EDGES) {
                    self.err("E-CAP", "edges needs Edges".into());
                }
                let incident = subj.sort == SOLID || subj.has(INCIDENT);
                let elem = if incident {
                    t(PATH, &[FRAMED, INCIDENT])
                } else {
                    t(PATH, &[FRAMED])
                };
                group_of(elem, &[])
            }
            "cylindrical" | "conical" | "spherical" | "tubular" => {
                let host = Self::clause(clauses, "on").cloned();
                self.infer_named_and_clauses(named, clauses, skip_named);
                for p in pos {
                    self.infer(p);
                }
                if let Some(host) = host {
                    let ht = self.infer(&host);
                    if !matches!(ht.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err("E-SORT", format!("`{h} on …` selects a curved face of a Solid"));
                    }
                } else {
                    self.err("E-SORT", format!("`{h}` needs `on <solid>`"));
                }
                t(SURFACE, &[ONESIDED, EDGES, INCIDENT])
            }
            "section" => {
                for p in pos {
                    self.infer(p);
                }
                t(SURFACE, &[PLANAR, ONESIDED])
            }
            // ---- coercions ----
            "mesh" => {
                self.parg(pos, 0);
                t(SOLID, &[FACES, EDGES])
            }
            "field" => {
                self.parg(pos, 0);
                t(SOLID, &[FIELD])
            }
            "hull" => {
                self.parg(pos, 0);
                t(SOLID, &[FIELD, FACES, EDGES])
            }
            "weld" => {
                self.infer_named_and_clauses(named, clauses, &[]);
                let rounded = named.iter().any(|(k, _)| k == "fillet" || k == "k");
                let ops = self.weld_operand_types(pos);
                let sorts: BTreeSet<String> = ops
                    .iter()
                    .map(|o| o.sort.clone())
                    .filter(|s| *s != ANY && *s != crate::types::EMPTY)
                    .collect();
                if sorts.is_empty() {
                    t(SOLID, &[FIELD, FACES, EDGES])
                } else if sorts.len() > 1 {
                    self.err(
                        "E-SORT",
                        format!("weld needs a UNIFORM group — got a mix of {}", sorts.iter().cloned().collect::<Vec<_>>().join(", ")),
                    );
                    t(SOLID, &[FIELD, FACES, EDGES])
                } else {
                    let s = sorts.iter().next().unwrap().clone();
                    if s == SURFACE {
                        if ops.iter().any(|o| o.sort == SURFACE && !o.has(PLANAR)) {
                            self.err("E-CAP", "weld of surfaces folds coplanar PLANAR surfaces — a curved surface can't ∪-fold".into());
                        }
                        t(SURFACE, &[PLANAR, ONESIDED, EDGES])
                    } else if s != SOLID {
                        self.err("E-SORT", format!("weld ∪-folds solids or coplanar planar surfaces, not {s}"));
                        t(SOLID, &[FIELD, FACES, EDGES])
                    } else if rounded {
                        if ops.iter().any(|o| o.sort == SOLID && !o.has(FIELD)) {
                            self.err("E-CAP", "a rounded weld (`fillet:`) needs Field elements".into());
                        }
                        t(SOLID, &[FIELD])
                    } else {
                        let field = ops.iter().all(|o| o.has(FIELD));
                        if field {
                            t(SOLID, &[FACES, EDGES, FIELD])
                        } else {
                            t(SOLID, &[FACES, EDGES])
                        }
                    }
                }
            }
            "bounds" => {
                self.parg(pos, 0);
                t(SOLID, &[FIELD, FACES, EDGES])
            }
            "smoothmin" => {
                let a = self.parg(pos, 0);
                self.parg(pos, 1);
                self.infer_named_and_clauses(named, clauses, &[]);
                if a.sort == SOLID && !a.has(FIELD) {
                    self.err("E-CAP", "smoothmin needs Field operands".into());
                }
                t(SOLID, &[FIELD])
            }
            "fuse" => {
                for p in pos {
                    self.infer(p);
                }
                t(SURFACE, &[PLANAR, ONESIDED, EDGES])
            }
            "cap" | "caps" => {
                let host = Self::clause(clauses, "on").cloned().or_else(|| pos.first().cloned());
                for (k, v) in named {
                    if k == "at" && matches!(v, Expr::Name(_)) {
                        continue;
                    }
                    self.infer(v);
                }
                if let Some(host) = host {
                    let ht = self.infer(&host);
                    if ht.sort == GROUP {
                        self.err(
                            "E-SORT",
                            format!("`{h}` cannot reach inside a sub-shape INSTANCE — an instance is mounted/measured by its PORTS"),
                        );
                    } else if !matches!(ht.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err("E-SORT", format!("`{h}` selects an end cap of a Solid"));
                    }
                } else {
                    self.err("E-SORT", format!("`{h}` needs a host solid"));
                }
                t(SURFACE, &[PLANAR, ONESIDED, EDGES, INCIDENT])
            }
            // ---- surface region constructors ----
            "planar" => {
                let host = Self::clause(clauses, "on").cloned();
                self.infer_named_and_clauses(named, clauses, &[]);
                if let Some(host) = host {
                    let ht = self.infer(&host);
                    if ht.sort == SOLID && !ht.has(FACES) {
                        self.err("E-CAP", "planar on … needs a Solid with Faces".into());
                    }
                }
                t(SURFACE, &[PLANAR, ONESIDED, EDGES, INCIDENT])
            }
            "skin" => {
                for p in pos {
                    self.infer(p);
                }
                Type::new(SURFACE)
            }
            "mate" => {
                self.infer_named_and_clauses(named, clauses, &[]);
                t(SURFACE, &[ONESIDED])
            }
            "group" => {
                let mut first: Option<Type> = None;
                if let (1, Some(Expr::List(items))) = (pos.len(), pos.first()) {
                    let inner: Vec<Type> = items.iter().map(|x| self.infer(x)).collect();
                    return Some(group_of(inner.into_iter().next().unwrap_or_else(|| Type::new(ANY)), &[]));
                }
                for p in pos {
                    let ptt = self.infer(p);
                    if first.is_none() {
                        first = Some(ptt);
                    }
                }
                group_of(first.unwrap_or_else(|| Type::new(ANY)), &[])
            }
            "on" => {
                if let Some(p0) = pos.first() {
                    self.infer(p0)
                } else {
                    Type::new(ANY)
                }
            }
            // ---- arrays / pose (coarse group return sorts) ----
            "scatter" | "fracture" => {
                self.infer_call_args(pos, named, clauses, &[]);
                group_of(t(SOLID, &[FIELD, FACES, EDGES]), &[])
            }
            "radial" | "grid" | "linear" | "map" | "place" | "chain" | "connect" => {
                self.infer_call_args(pos, named, clauses, &[]);
                group_of(Type::new(ANY), &[UNIFORM])
            }
            "ring" => {
                self.infer_call_args(pos, named, clauses, &[]);
                if Self::clause(clauses, "of").is_some() {
                    group_of(Type::new(ANY), &[UNIFORM])
                } else {
                    Type::new(FRAMESET)
                }
            }
            "mirror" => {
                self.infer_call_args(pos, named, clauses, &[]);
                group_of(Type::new(ANY), &[])
            }
            "panel" | "inset" => {
                let host = Self::clause(clauses, "on").cloned();
                for (k, v) in named {
                    if k != "dist" {
                        self.infer(v);
                    }
                }
                for p in pos {
                    self.infer(p);
                }
                if let Some(host) = host {
                    let ht = self.infer(&host);
                    if ht.sort == SURFACE && !ht.has(PLANAR) {
                        self.err("E-CAP", format!("{h} needs a Planar Surface host"));
                    }
                }
                group_of(t(SOLID, &[FIELD, FACES, EDGES]), &[])
            }
            "strut" => {
                for p in pos {
                    if !matches!(p, Expr::Name(_)) {
                        self.infer(p);
                    }
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                t(SOLID, &[FIELD, FACES, EDGES])
            }
            "double_sided" => {
                let subj = self.parg(pos, 0);
                for (k, v) in named {
                    if k != "front" && k != "back" {
                        self.infer(v);
                    }
                }
                for (_, a) in clauses {
                    self.infer(a);
                }
                if subj.sort == SURFACE {
                    t(SURFACE, &[PLANAR, TWOSIDED, EDGES])
                } else {
                    subj
                }
            }
            "@apply" => {
                for p in pos {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                Type::new(ANY)
            }
            _ => return None,
        };
        Some(ty)
    }

    /// `_no_named` (5597): a transform takes no named/clause args — any present is
    /// E-SORT. The values are still resolved (nested names).
    fn no_named_esort(&mut self, head: &str, named: &[(String, Expr)], clauses: &[(String, Expr)]) {
        let mut bad: BTreeSet<String> = named.iter().map(|(k, _)| k.clone()).collect();
        bad.extend(clauses.iter().map(|(w, _)| w.clone()));
        if !bad.is_empty() {
            self.err(
                "E-SORT",
                format!("'{head}' takes no named args (got {}:)", bad.iter().cloned().collect::<Vec<_>>().join(", ")),
            );
        }
        for (_, v) in named {
            self.infer(v);
        }
        for (_, a) in clauses {
            self.infer(a);
        }
    }

    /// `_check_prim_arg_sorts` (1879): a primitive arg must carry the sort its slot
    /// expects (a number for a radius/height/size, a point for a box corner).
    fn check_prim_arg_sorts(&mut self, h: &str, pos: &[Expr], named: &[(String, Expr)]) {
        let spec = match prim_arg_spec(h) {
            Some(s) => s,
            None => return,
        };
        let params = prim_params(h);
        let mut pairs: Vec<(&str, &Expr)> = Vec::new();
        for (i, p) in pos.iter().enumerate() {
            if i < params.len() {
                pairs.push((params[i], p));
            }
        }
        for (n, v) in named {
            if spec.iter().any(|(k, _)| *k == n.as_str()) {
                pairs.push((n.as_str(), v));
            }
        }
        for (name, node) in pairs {
            let cat = match spec.iter().find(|(k, _)| *k == name) {
                Some((_, c)) => *c,
                None => continue,
            };
            let st = self.infer(node).sort;
            if st == ANY || st == crate::types::EMPTY {
                continue;
            }
            let num_ok = is_numeric(&st);
            let vec_ok = matches!(st.as_str(), s if s == VEC || s == POINT || s == FRAME || s == FRAMESET);
            match cat {
                "num" if !num_ok => {
                    self.err("E-SORT", format!("'{h}' {name} must be a number, got {st}."));
                    return;
                }
                "vec" if !vec_ok => {
                    self.err("E-SORT", format!("'{h}' {name} must be a corner point (x,y,z), got {st}."));
                    return;
                }
                "num|vec" if !(num_ok || vec_ok) => {
                    self.err("E-SORT", format!("'{h}' {name} must be a number or an (x,y,z) size, got {st}."));
                    return;
                }
                _ => {}
            }
        }
    }

    /// The operand types of a `weld` (`_weld_operands` 5250, simplified): the
    /// positional operands, unwrapping a single list literal or group element.
    fn weld_operand_types(&mut self, pos: &[Expr]) -> Vec<Type> {
        if let (1, Some(Expr::List(items))) = (pos.len(), pos.first()) {
            return items.iter().map(|x| self.infer(x)).collect();
        }
        if pos.len() == 1 {
            let t0 = self.infer(&pos[0]);
            if t0.sort == GROUP {
                return match &t0.elem {
                    Some(elem) => vec![(**elem).clone()],
                    None => vec![],
                };
            }
            return vec![t0];
        }
        pos.iter().map(|p| self.infer(p)).collect()
    }

    /// `_inf_material` (4411): material channels are colon-named; a colour channel
    /// takes a Vec (rgb) or Texture, unit channels are numbers. E-SORT on a
    /// wrong-sort channel value (E-ARG on an unknown channel is a different row).
    fn infer_material(&mut self, pos: &[Expr], named: &[(String, Expr)]) -> Type {
        let _ = pos;
        for (k, v) in named {
            if k == "name" {
                if !matches!(self.infer(v).sort.as_str(), s if s == STRING || s == ANY) {
                    self.err("E-SORT", "material 'name' must be a string".into());
                }
                continue;
            }
            if !MATERIAL_CHANS.contains(&k.as_str()) {
                self.infer(v);
                continue; // unknown channel is E-ARG (other row)
            }
            let vt = self.infer(v);
            if MATERIAL_COLOR_CHANS.contains(&k.as_str()) {
                if !matches!(vt.sort.as_str(), s if s == VEC || s == TEXTURE || s == ANY) {
                    self.err("E-SORT", format!("material '{k}' must be a colour (r,g,b) or a Texture, got {}", vt.sort));
                }
            } else if MATERIAL_TEX_CHANS.contains(&k.as_str()) {
                if !matches!(vt.sort.as_str(), s if s == TEXTURE || s == ANY) {
                    self.err("E-SORT", format!("material '{k}' must be a Texture, got {}", vt.sort));
                }
            } else if MATERIAL_SCALAR_TEX_CHANS.contains(&k.as_str()) && vt.sort == TEXTURE {
                // roughness/metallic driven by a grayscale texture — ok.
            } else if vt.sort != ANY && !is_numeric(&vt.sort) {
                let kind = if MATERIAL_SCALAR_TEX_CHANS.contains(&k.as_str()) {
                    "a number or a Texture"
                } else {
                    "a number"
                };
                self.err("E-SORT", format!("material '{k}' must be {kind}, got {}", vt.sort));
            }
        }
        Type::new(MATERIAL)
    }

    /// `_inf_texture` (4459): `image:"path"` or `pattern:checker …` → Texture.
    /// E-SORT on a non-string image, a non-name pattern, or a non-numeric
    /// scale/pitch (E-ARG on unknown channels / missing source is a different row).
    fn infer_texture(&mut self, pos: &[Expr], named: &[(String, Expr)]) -> Type {
        let _ = pos;
        let get = |key: &str| named.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        if let Some(img) = get("image") {
            if !matches!(self.infer(img).sort.as_str(), s if s == STRING || s == ANY) {
                self.err("E-SORT", "texture image: must be a quoted string".into());
            }
        }
        if let Some(pat) = get("pattern") {
            if !matches!(pat, Expr::Name(_)) {
                self.err("E-SORT", "texture pattern: must be a bare name".into());
            }
        }
        if let Some(sc) = get("scale") {
            if !matches!(self.infer(sc).sort.as_str(), s if is_numeric(s) || s == ANY) {
                self.err("E-SORT", "texture scale: must be a number".into());
            }
        }
        if let Some(pv) = get("pitch") {
            if !matches!(self.infer(pv).sort.as_str(), s if is_numeric(s) || s == ANY) {
                self.err("E-SORT", "texture pitch: must be a length in meters".into());
            }
        }
        // resolve any other channel values (name resolution) without a sort check.
        for (k, v) in named {
            if !matches!(k.as_str(), "image" | "pattern" | "scale" | "pitch") {
                self.infer(v);
            }
        }
        Type::new(TEXTURE)
    }

    /// `_inf_charted_embed` (462): a `disc/quad … on <face>` charted mark. The
    /// value is the profile carrying the `Charted` facet (§3.9). The host + coord
    /// resolution + E-SORT on a non-surface host is a mark-specific concern; we
    /// resolve names and tag Charted so downstream `emboss`/`finish` type right.
    fn infer_charted_embed(
        &mut self,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Type {
        for p in pos {
            self.infer(p);
        }
        self.infer_named_and_clauses(named, clauses, &[]);
        t(SURFACE, &[PLANAR, ONESIDED, EDGES, crate::types::CHARTED])
    }

    /// Recurse into a call's positional args, named-arg *values* (keys are never
    /// references), and clause args — skipping any named keys in `skip_named`
    /// (label-not-reference values like `double_sided front:`).
    fn infer_call_args(
        &mut self,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        skip_named: &[&str],
    ) {
        for a in pos {
            self.infer(a);
        }
        self.infer_named_and_clauses(named, clauses, skip_named);
    }

    /// Recurse into named-arg values and clause args, skipping any **enum-keyword
    /// value** — a bare `Name` under a policy/enum key (`facing:outward`,
    /// `cap(at:end)`, `texture(pattern:checker)`, `double_sided front:red`). The
    /// reference reads those literally (`_infer_named_policy` + the per-head
    /// `continue`s), never as a value reference. `skip_named` adds head-specific
    /// keys skipped unconditionally.
    fn infer_named_and_clauses(
        &mut self,
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        skip_named: &[&str],
    ) {
        for (k, v) in named {
            if skip_named.contains(&k.as_str()) {
                continue;
            }
            if NAMED_ENUM_KEYS.contains(&k.as_str()) && matches!(v, Expr::Name(_)) {
                continue; // an enum word, not a reference
            }
            self.infer(v);
        }
        for (_, a) in clauses {
            self.infer(a);
        }
    }
}

// ===================== the tree-shape bridge =====================

/// The Python `A.Call` view peeled from a Rust `Expr::Clause` chain: the
/// innermost non-clause head, its positional args, its named args, and the
/// clause `(word, arg)` pairs (outermost-first).
type PeeledCall<'a> = (Option<&'a Expr>, &'a [Expr], &'a [(String, Expr)], Vec<(String, Expr)>);

/// Peel an `Expr::Clause` chain into the [`PeeledCall`] view.
///
/// `cyl(1) on face along rail` parses as
/// `Clause{along, Clause{on, Call{cyl,[1]}, face}, rail}`, which peels to
/// `(Some(Call{cyl,[1]}), [1], [], [("on",face), ("along",rail)])`.
fn peel_clauses(e: &Expr) -> PeeledCall<'_> {
    let mut clauses: Vec<(String, Expr)> = Vec::new();
    let mut cur = e;
    loop {
        match cur {
            Expr::Clause { word, head, arg } => {
                clauses.push((word.clone(), (**arg).clone()));
                cur = head;
            }
            Expr::Call { pos, named, .. } => {
                clauses.reverse();
                return (Some(cur), pos, named, clauses);
            }
            other => {
                clauses.reverse();
                return (Some(other), &[], &[], clauses);
            }
        }
    }
}

/// `_solid_edge_ok` (5611): a bevel/round edge selector must be a solid edge
/// (`Incident`) — or unresolved. A free Path or a bare Surface's rim isn't on
/// the solid, so there's no edge to bevel.
fn solid_edge_ok(sel: &Type) -> bool {
    if sel.sort == PATH {
        return sel.has(INCIDENT);
    }
    if sel.sort == GROUP {
        return match &sel.elem {
            None => true,
            Some(e) => e.sort == ANY || e.sort == crate::types::EMPTY || e.has(INCIDENT),
        };
    }
    true
}

/// `_anchor_decl_sort` (3265): the best-effort syntactic sort of an anchor
/// declaration's expr — its port's kind as its interface. `None` = opaque.
fn anchor_decl_sort(expr: &Expr) -> Option<&'static str> {
    let mut e = expr;
    while let Expr::Pipe(l, _) = e {
        e = l; // ports ride pipes; transforms keep sort
    }
    if let Expr::At(..) = e {
        return Some(FRAME); // sampling a chart/path → a placement
    }
    if let Expr::Call { head, .. } = e {
        if let Expr::Name(h) = head.as_ref() {
            return match h.as_str() {
                "axis" => Some(AXIS),
                "segment" | "polyline" | "catmull" | "arc" | "circle" | "rect" | "elbow"
                | "path" => Some(PATH),
                "frame" | "pivot" => Some(FRAME),
                "point" => Some(POINT),
                "planar" | "cylindrical" | "spherical" | "tubular" => Some(SURFACE),
                _ => None,
            };
        }
    }
    None
}

/// The numeric KIND of a built-in constant (`units.CONST_KINDS`): the circle
/// constants are angles, the proportion/growth constants unitless.
fn const_kind(id: &str) -> Option<String> {
    match id {
        "pi" | "π" | "tau" | "τ" => Some("angle".into()),
        "euler" | "ℯ" | "phi" | "φ" | "plastic" | "supergolden" | "varpi" | "ϖ" => {
            Some("unitless".into())
        }
        _ => None,
    }
}

/// Normalize a binary-op string to its boolean-set symbol (`∪`/`∩`/`∖`), or
/// `None` if it is not a set op. The word twins (`union`/`intersect`/
/// `difference`) fold onto the same symbol the reference dispatches on.
fn boolean_op(op: &str) -> Option<&'static str> {
    match op {
        "∪" | "union" => Some("∪"),
        "∩" | "intersect" => Some("∩"),
        "∖" | "difference" => Some("∖"),
        _ => None,
    }
}

/// `_num_kind_join` (4049): the element kind of a Range from its two endpoint
/// types — a tagged numeric kind wins over untagged Scalar; disagreeing tags
/// collapse to Scalar.
fn num_kind_join(lt: &Type, rt: &Type) -> Type {
    let a = if is_numeric(&lt.sort) { Some(lt.sort.as_str()) } else { None };
    let b = if is_numeric(&rt.sort) { Some(rt.sort.as_str()) } else { None };
    match (a, b) {
        (None, None) => Type::new(SCALAR),
        (None, Some(b)) => Type::new(b),
        (Some(a), None) => Type::new(a),
        (Some(a), Some(b)) if a == b => Type::new(a),
        (Some(a), Some(b)) => {
            if a == SCALAR {
                Type::new(b)
            } else if b == SCALAR {
                Type::new(a)
            } else {
                Type::new(SCALAR)
            }
        }
    }
}

/// `_kind_compat` (4373): two numeric element kinds match for R±R — equal, or
/// either untagged `Scalar` (or non-numeric, which tolerates).
fn kind_compat(a: &Type, b: &Type) -> bool {
    a.sort == b.sort
        || a.sort == SCALAR
        || b.sort == SCALAR
        || !is_numeric(&a.sort)
        || !is_numeric(&b.sort)
}

// ===================== the builtin head vocabulary =====================

/// Statement keywords that, used as an expression head, get the specific E-NAME
/// ("… is a shape-body statement, not an expression").
const STMT_KEYWORD_HEADS: &[&str] = &["attach", "joint", "anchor", "surface", "emit", "part"];

/// Coord names that denote a derived anchor on a solid/group/surface base
/// (`SOLID_AT_COORDS` + `center`/`centre`), never a value reference.
const SOLID_AT_COORDS: &[&str] = &["center", "centre", "centroid", "axis"];

/// Named-arg keys whose bare-`Name` value is an ENUM WORD, not a reference —
/// `POLICY_ENUM_KEYS` (`corner`/`cap`/`ends`/`facing`, via `_infer_named_policy`)
/// plus the per-head enum slots the reference reads literally: `pattern:`
/// (texture), `at:` (cap start/end), `front:`/`back:` (double_sided side names).
/// The value is skipped only when it is a bare `Name` (an expression still
/// resolves), so over-skipping cannot invent or hide an error on a valid asset.
const NAMED_ENUM_KEYS: &[&str] = &[
    "corner", "cap", "ends", "facing", "pattern", "front", "back", "at",
    // distribution / mode enum words: `dist:` (grid|voronoi|poisson, on
    // fracture/panel/inset/scatter) and `yaw:` (free|quarter, on scatter).
    "dist", "yaw",
];

/// Named numeric constants usable as values (`vocab.CONSTS` keys).
const CONSTS: &[&str] = &[
    "pi", "π", "tau", "τ", "phi", "φ", "euler", "ℯ", "plastic", "supergolden", "varpi", "ϖ",
];
/// Boolean literals also accepted as names (`vocab.BOOLS`).
const BOOLS: &[&str] = &["true", "false"];
/// Easing family names — a bare use is an `Ease` value (`easing.FAMILIES`).
const EASING_FAMILIES: &[&str] = &[
    "linear", "sine", "quad", "cubic", "quart", "quint", "expo", "circ", "back", "elastic",
    "bounce", "spring",
];
/// Per-element unary ops that functor-map over a `Group{Uniform}`
/// (`checker.DISTRIBUTIVE_UNARY`).
const DISTRIBUTIVE_UNARY: &[&str] = &[
    "thicken", "shell", "extrude", "round", "revolve", "double_sided", "offset", "bevel",
];
/// The subset of [`DISTRIBUTIVE_UNARY`] that preserves the rig when mapped
/// (`checker.RIG_PRESERVING_UNARY`).
const RIG_PRESERVING_UNARY: &[&str] = &["double_sided", "offset", "bevel", "round"];

/// Material channel names (`checker.MATERIAL_CHANS`).
const MATERIAL_CHANS: &[&str] = &[
    "alpha", "base_color", "emission", "emission_strength", "flow", "flow_width", "ior",
    "metallic", "normal", "roughness", "transmission",
];
/// Colour channels — take a Vec (rgb) or a Texture.
const MATERIAL_COLOR_CHANS: &[&str] = &["base_color", "emission"];
/// Texture-only channels.
const MATERIAL_TEX_CHANS: &[&str] = &["normal"];
/// Scalar channels that also accept a grayscale Texture.
const MATERIAL_SCALAR_TEX_CHANS: &[&str] = &["metallic", "roughness"];

/// A primitive's positional parameter names (`_PRIM_PARAMS`), stripped of the
/// optional `?` marker.
fn prim_params(h: &str) -> &'static [&'static str] {
    match h {
        "cube" => &["size"],
        "box" => &["min", "max"],
        "cyl" => &["radius", "height"],
        "cone" => &["r_base", "height", "r_top"],
        "prism" => &["sides", "radius", "height"],
        "sphere" => &["radius"],
        _ => &[],
    }
}

/// The per-param sort category of a primitive (`_PRIM_ARG_SORT`): "num", "vec",
/// or "num|vec". `None` for a primitive with no arg-sort spec.
fn prim_arg_spec(h: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match h {
        "sphere" => Some(&[("radius", "num")]),
        "cube" => Some(&[("size", "num|vec")]),
        "box" => Some(&[("min", "vec"), ("max", "vec")]),
        "cyl" => Some(&[("radius", "num"), ("height", "num")]),
        "cone" => Some(&[("r_base", "num"), ("height", "num"), ("r_top", "num")]),
        "prism" => Some(&[("sides", "num"), ("radius", "num"), ("height", "num")]),
        _ => None,
    }
}

// ===================== small helpers =====================

/// The import alias: an explicit `as` alias, else the path's stem.
fn import_alias(alias: Option<&str>, path: &str) -> String {
    if let Some(a) = alias {
        return a.to_string();
    }
    let stem = path.rsplit(['/', '\\']).next().unwrap_or(path);
    stem.strip_suffix(".aitna").unwrap_or(stem).to_string()
}

/// The binding form recorded for a `part`/`anchor`/`surface` member.
fn named_form(tag: NamedTag) -> Form {
    match tag {
        NamedTag::Part => "part",
        NamedTag::Anchor => "anchor",
        NamedTag::Surface => "surface",
    }
}

/// A shape's drivable signature: its param names plus jointed DOF names. Used for
/// the per-instance E-NAME on a bad `leg(hip:…)` key. (Approximates the
/// reference's `relation_resolution` filter — it includes all jointed DOF names;
/// over-inclusion only *misses* an E-NAME, never invents one.)
fn shape_drivable(body: &[Stmt]) -> HashSet<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    for m in body {
        match m {
            Stmt::Param { name, .. } => {
                set.insert(name.clone());
            }
            Stmt::Joint { dof: Some(d), .. } => {
                let dof_name = match d {
                    Dof::Coupled { name, .. } => name,
                    Dof::Param { name, .. } => name,
                };
                set.insert(dof_name.clone());
            }
            _ => {}
        }
    }
    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn codes(src: &str) -> Vec<&'static str> {
        let prog = parse(src).expect("fixture parses");
        check(&prog).into_iter().map(|d| d.code).collect()
    }

    #[test]
    fn unresolved_name_flagged() {
        assert_eq!(codes("d = wibble"), vec!["E-NAME"]);
    }

    #[test]
    fn constants_and_bools_resolve() {
        assert!(codes("d = tau").is_empty());
        assert!(codes("d = pi * 2").is_empty());
        assert!(codes("d = true").is_empty());
        assert!(codes("d = euler").is_empty());
    }

    #[test]
    fn builtin_heads_do_not_false_positive() {
        assert!(codes("d = cyl(1, 2)").is_empty());
        assert!(codes("d = sphere(1)").is_empty());
        assert!(codes("d = cube(1) |> bevel(0.1)").is_empty());
    }

    #[test]
    fn bare_builtin_head_as_value_is_unresolved() {
        // `cyl` not called is not a value — matches the reference.
        assert_eq!(codes("d = cyl"), vec!["E-NAME"]);
    }

    #[test]
    fn top_level_forward_reference_ok() {
        // `a` references `b` declared later — pre-bind pass makes this clean.
        assert!(codes("a = b\nb = cyl(1)").is_empty());
    }

    #[test]
    fn shape_members_resolve_in_order() {
        let src = "s = shape {\n  part base = cyl(1, 2)\n  part top = base |> move((0,0,1))\n}";
        assert!(codes(src).is_empty());
    }

    #[test]
    fn shape_member_forward_ref_resolves() {
        // `top` references `base` declared LATER — shapes PRE-BIND all members
        // (declaration order irrelevant, §12), so this is clean (matches the
        // Python reference, which returns no E-NAME here).
        let src = "s = shape {\n  part top = base |> move((0,0,1))\n  part base = cyl(1, 2)\n}";
        assert!(codes(src).is_empty());
    }

    #[test]
    fn genuinely_unbound_in_shape_is_unresolved() {
        // no member named `nope` anywhere → E-NAME.
        let src = "s = shape {\n  part top = nope |> move((0,0,1))\n  part base = cyl(1, 2)\n}";
        assert_eq!(codes(src), vec!["E-NAME"]);
    }

    #[test]
    fn at_center_coord_not_resolved() {
        // `part @ center` — `center` is a derived anchor, not a reference.
        let src = "s = shape {\n  part b = cyl(1)\n  anchor a = b @ center\n}";
        assert!(codes(src).is_empty());
    }

    #[test]
    fn axis_specifier_x_not_unresolved() {
        assert!(codes("d = cube(1) |> mirror(x)").is_empty());
    }

    #[test]
    fn fn_param_in_scope() {
        assert!(codes("fn f(r: distance): Solid = cyl(r, r)").is_empty());
    }

    // ---- E-SORT (dimension-by-sort + arg-sort) ----

    #[test]
    fn extrude_dimension_by_sort() {
        // Path outline → Surface (no error); Surface fill → Solid (no error);
        // a Solid operand is neither → E-SORT.
        assert!(codes("d = extrude(circle(1))").is_empty());
        assert!(codes("d = extrude(disc(1))").is_empty());
        assert_eq!(codes("d = extrude(cube(1))"), vec!["E-SORT"]);
    }

    #[test]
    fn arithmetic_on_geometry_is_esort() {
        // `+` is numeric arithmetic — not a CSG operator.
        assert_eq!(codes("d = cube(1) + cube(2)"), vec!["E-SORT"]);
        // the boolean union is fine.
        assert!(codes("d = cube(1) ∪ cube(2)").is_empty());
    }

    #[test]
    fn boolean_mixes_surface_and_solid() {
        assert_eq!(codes("d = disc(1) ∪ cube(1)"), vec!["E-SORT"]);
    }

    #[test]
    fn prim_arg_sort_checked() {
        // a radius must be a number, not an (x,y,z).
        assert_eq!(codes("d = cyl((1,2,3), 2)"), vec!["E-SORT"]);
        assert!(codes("d = cyl(1, 2)").is_empty());
    }

    #[test]
    fn range_bound_must_be_numeric() {
        assert_eq!(codes("d = cube(1)..2"), vec!["E-SORT"]);
        assert!(codes("d = 0..1").is_empty());
    }

    #[test]
    fn shell_of_surface_is_esort() {
        assert_eq!(codes("d = shell(disc(1))"), vec!["E-SORT"]);
        assert!(codes("d = shell(cube(1))").is_empty());
    }

    // ---- E-DOF ----

    #[test]
    fn hinge_distance_dof_is_edof() {
        // dof-unit-consistency: a hinge rotates, so an absolute-translation kind
        // (distance) is a proven conflict.
        let src = "s = shape {\n  param len: distance in 0..1 = 0.2\n  \
                   part b = cyl(1, 2)\n  \
                   anchor pin = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint sw = hinge b to:pin -> t = len\n}";
        assert_eq!(codes(src), vec!["E-DOF"]);
    }

    #[test]
    fn hinge_angle_dof_is_clean() {
        let src = "s = shape {\n  param a: angle in 0..1 = 0.2\n  \
                   part b = cyl(1, 2)\n  \
                   anchor pin = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint sw = hinge b to:pin -> t = a\n}";
        assert!(codes(src).is_empty());
    }

    #[test]
    fn attach_over_1d_anchor_needs_articulation() {
        let src = "s = shape {\n  part b = cyl(1, 2)\n  \
                   anchor rail = segment((0,0,0), (0,0,1))\n  attach b to:rail\n}";
        assert_eq!(codes(src), vec!["E-DOF"]);
    }

    // ---- E-CAP (capability facets on the inferred sort) ----

    #[test]
    fn extrude_nonplanar_surface_is_ecap() {
        // a curved (non-Planar) Surface has the right SORT but wrong FACET.
        assert_eq!(codes("d = extrude(cylindrical on cyl(1,2))"), vec!["E-CAP"]);
        // a planar surface extrudes cleanly.
        assert!(codes("d = extrude(disc(1))").is_empty());
    }

    #[test]
    fn round_of_curved_surface_is_ecap() {
        assert_eq!(codes("d = round(cylindrical on cyl(1,2))"), vec!["E-CAP"]);
    }

    #[test]
    fn fill_open_path_is_ecap() {
        assert_eq!(codes("d = fill(arc(1, 0, 1))"), vec!["E-CAP"]);
    }

    #[test]
    fn bevel_and_faces_need_facets() {
        // a sphere is a Field solid with no Faces/Edges.
        assert_eq!(codes("d = bevel(sphere(1), 0.1)"), vec!["E-CAP"]);
        assert_eq!(codes("d = faces(sphere(1))"), vec!["E-CAP"]);
        // a cube has Faces + Edges — clean.
        assert!(codes("d = bevel(cube(1), 0.1)").is_empty());
        assert!(codes("d = faces(cube(1))").is_empty());
    }

    #[test]
    fn charted_mark_stays_surface_not_frame() {
        // a `disc … on <face> @ (u,v)` is a charted mark (Surface), so a
        // `surface` member holding it is clean — not a Frame (E-SORT regression).
        let src = "s = shape {\n  part base = cube(1)\n  \
                   surface m = disc(0.1) on base @ (50%, 50%)\n}";
        assert!(codes(src).is_empty());
    }
}
