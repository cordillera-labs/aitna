//! The semantic checker — the *typed-IR* slice of the CHECKER layer
//! (`grammar_freeze/classify.py` SEMANTIC rows). Where `checker.rs` owns the
//! four AST-shape rules (decidable from the parse tree alone), this module owns
//! the rules that need the **symbol table** and **sort inference**: E-NAME
//! (name resolution), and — as later increments extend the `infer` engine —
//! E-SORT (dimension-by-sort), E-DOF (dof-unit consistency), and planar-weld
//! coplanarity.
//!
//! This is a faithful port of the corresponding machinery in `aitna/checker.py`:
//! the `Checker` scope stack (`push`/`pop`/`bind`/`lookup`), the two-pass
//! top-level driver (`run`, lines 611-670: pre-bind top-level fn/let/shape names
//! so order doesn't matter, then check each), the per-member scope construction
//! (`check_member`, 2027+), and the `infer` dispatch (3984+). It produces
//! [`Type`]s from [`crate::types`] and emits [`SemDiag`]s with the reference's
//! string codes.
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
//! This increment targets **E-NAME over import-free programs** (the module
//! system — disk-loading `use` + `mod.member` typing — is a later slice). Files
//! that import are handled conservatively: the alias binds to `Any` so member
//! accesses degrade rather than false-positive; the conformance harness excludes
//! import-using corpus files explicitly (no silent cap).

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::{Block, Dof, Domain, Expr, NamedTag, Stmt};
use crate::types::{group_of, t, Type, ANY, AXIS, EASE, FRAME, GROUP, MATERIAL,
                   PATH, SCALAR, SOLID, SURFACE, TEXTURE};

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
    diags: Vec<SemDiag>,
}

impl Sem {
    fn new() -> Sem {
        Sem {
            scopes: vec![HashMap::new()],
            shape_sigs: HashMap::new(),
            imports: HashSet::new(),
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
        self.push();
        for st in body {
            self.prebind_member(st);
        }
        for st in body {
            self.walk_member(st);
        }
        self.pop();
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
                // `finish all …` — `all` is a shape-wide region keyword, not a
                // reference (`check_finish`, 4551); any other subject is a region
                // and resolves.
                if !matches!(subject, Expr::Name(n) if n == "all") {
                    self.infer(subject);
                }
                if let Some(m) = material {
                    self.infer(m);
                }
            }
            Stmt::Relief { subject, depth, material, .. } => {
                self.infer(subject);
                if let Some(d) = depth {
                    self.infer(d);
                }
                if let Some(m) = material {
                    self.infer(m);
                }
            }
            Stmt::Attach { subject, to, .. } => {
                // `check_attach` (3820) resolves only the subject and the `to:`
                // target. `by:` is an anchor PORT name of the subject (checked
                // against its interface, not the local scope); `at:`/`roll:` are
                // chart coords / angles it does not name-resolve.
                self.infer(subject);
                if let Some(e) = to {
                    self.infer(e);
                }
            }
            Stmt::Joint { name, of, on, to, dof, .. } => {
                // `check_joint` (3345) resolves `of`, `to`, `on`; `by:` is a port
                // name (like attach), never resolved locally.
                self.infer(of);
                for e in [on, to].into_iter().flatten() {
                    self.infer(e);
                }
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

    // ===================== inference =====================

    /// Infer the [`Type`] of an expression, resolving every value reference along
    /// the way (the E-NAME sites). Sorts are faithful for the constant-return
    /// heads and coarse (marked) for the arg-dependent builds — E-NAME does not
    /// depend on the latter, and the E-SORT slice will refine them.
    fn infer(&mut self, e: &Expr) -> Type {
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
            Expr::Unary(op, x) => {
                self.infer(x);
                // ∂/√/neg/boundary — coarse; refined in the E-SORT slice.
                let _ = op;
                Type::new(ANY)
            }
            Expr::Bin(op, l, r) => {
                self.infer(l);
                let rt = self.infer(r);
                // set ops keep the (left) operand's shape; arithmetic → coarse.
                let _ = op;
                rt
            }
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

    /// `_inf_At` (4139). Crucial for E-NAME: coord names like `center`/`axis` on
    /// a solid/group/surface base are *derived anchors*, not references — they
    /// must not be resolved (else `center` false-positives E-NAME).
    fn infer_at(&mut self, base: &Expr, coord: &Expr) -> Type {
        let bt = self.infer(base);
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
        self.infer(coord);
        Type::new(FRAME)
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

        // `double_sided` front:/back: values INTRODUCE side names (not references).
        let skip_named: &[&str] = if h == "double_sided" { &["front", "back"] } else { &[] };

        // A builtin head: recurse into args + clauses (each inferred exactly
        // once), return its sort. Pose/transform heads (`move`/`rot*`/`scale`/…)
        // carry the injected subject's type — `t = parg(0)` in the reference — so
        // the subject determines the return sort.
        if let Some(sort) = builtin_head_sort(h, pos, named) {
            if RIGID_HEADS.contains(&h) || h == "scale" {
                let subj = pos.first().map(|a| self.infer(a)).unwrap_or(Type::new(ANY));
                for a in pos.iter().skip(1) {
                    self.infer(a);
                }
                self.infer_named_and_clauses(named, clauses, skip_named);
                return subj;
            }
            if h == "strut" {
                // first positional is a cross-section style word (box/cyl), not a
                // reference — skip bare-Name positionals (`strut`, 5740).
                for a in pos {
                    if !matches!(a, Expr::Name(_)) {
                        self.infer(a);
                    }
                }
                self.infer_named_and_clauses(named, clauses, skip_named);
                return sort;
            }
            self.infer_call_args(pos, named, clauses, skip_named);
            return sort;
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

// ===================== the builtin head vocabulary =====================

/// The (coarse-but-faithful) return sort of a builtin head, or `None` if `head`
/// is not a builtin (→ user fn / shape / E-NAME). Constant-return heads (prims,
/// paths, frames, ease, material/texture) are exact; arg-dependent builds
/// (extrude/revolve/loft/sweep/weld/…) are approximated by their dominant sort —
/// E-NAME does not depend on the approximation, and the E-SORT slice refines it.
fn builtin_head_sort(head: &str, _pos: &[Expr], _named: &[(String, Expr)]) -> Option<Type> {
    let ty = match head {
        // solid primitives
        "cube" | "box" | "cyl" | "cone" | "prism" => {
            t(SOLID, &["Field", "Faces", "Edges"])
        }
        "sphere" | "superfrustum" => t(SOLID, &["Field"]),
        "halfspace" => t(SOLID, &["Field", "Faces"]),
        // surface primitives + outlines
        "disc" | "quad" | "square" | "ngon" | "polygon" | "plane" | "annulus" | "sector" => {
            t(SURFACE, &["Planar", "OneSided", "Edges"])
        }
        "circle" | "rect" => t(PATH, &["Closed", "Planar", "Framed"]),
        // path / frame constructors
        "polyline" | "catmull" | "arc" | "elbow" | "segment" | "path" => t(PATH, &["Framed"]),
        "axis" => t(AXIS, &["Framed"]),
        "point" | "frame" | "pivot" => Type::new(FRAME),
        // ease constructors + curve algebra
        "bezier" | "steps" | "stops" | "reverse" | "remap" | "then" => Type::new(EASE),
        // appearance constructors
        "material" => Type::new(MATERIAL),
        "texture" => Type::new(TEXTURE),
        // scalar math
        "deg" => Type::new(SCALAR),
        // unary builds (coarse: dominant sort)
        "bevel" => t(SOLID, &["Faces"]),
        "extrude" | "thicken" | "hull" | "bounds" | "strut" => {
            t(SOLID, &["Field", "Faces", "Edges"])
        }
        "shell" | "offset" | "round" | "revolve" | "loft" | "bridge" | "sweep" | "weld"
        | "smoothmin" | "field" | "mesh" | "fuse" => t(SOLID, &["Field"]),
        "fill" | "section" | "planar" | "skin" | "mate" | "cap" | "caps"
        | "cylindrical" | "conical" | "spherical" | "tubular" => {
            t(SURFACE, &["OneSided"])
        }
        "double_sided" => t(SURFACE, &["Planar", "TwoSided", "Edges"]),
        // face/edge selectors → groups of faces/edges
        "faces" | "edges" => group_of(t(SURFACE, &["OneSided", "Edges", "Incident"]), &[]),
        // grouping + stamping combinators → groups (coarse)
        "group" | "scatter" | "radial" | "grid" | "linear" | "map" | "place" | "chain"
        | "connect" => group_of(Type::new(ANY), &["Uniform"]),
        "ring" => Type::new(crate::types::FRAMESET),
        // pose/transform heads carry the subject's type (handled in infer_call);
        // a placeholder sort here just marks them recognized.
        "move" | "rotx" | "roty" | "rotz" | "rotate" | "align" | "world" | "local"
        | "scale" | "mirror" => Type::new(ANY),
        // named-only pipe ops (coarse solid group)
        "panel" | "inset" | "fracture" => group_of(t(SOLID, &["Field", "Faces", "Edges"]), &[]),
        "on" | "@apply" => Type::new(ANY),
        _ => {
            // scalar math fns (cos/sin/…/hash/rand) — a closed name set.
            if SCALAR_FNS.contains(&head) {
                Type::new(SCALAR)
            } else {
                return None;
            }
        }
    };
    Some(ty)
}

/// Rigid isometry heads (`vocab.RIGID_HEADS`) — pose without changing sort, so
/// they return the (piped) subject's type.
const RIGID_HEADS: &[&str] = &["move", "rotx", "roty", "rotz", "rotate", "align", "mirror",
                               "world", "local"];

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
/// Scalar math function heads (`vocab.SCALAR_FNS` = MATH1 ∪ MATH2 ∪ MATHV).
const SCALAR_FNS: &[&str] = &[
    "cos", "sin", "tan", "asin", "acos", "atan", "sqrt", "abs", "deg", "atan2", "min", "max",
    "mod", "hash", "rand",
];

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
}
