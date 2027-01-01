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
//! - **E-ARG** (argument shape) — arity, unknown named channel, positional value
//!   where a named one is expected, and enum-word slots. Covers the primitive
//!   arg contract (`_check_prim_args`: clause/unknown/dup/count), the frame-
//!   combinator + named-only pipe-op key sets, transform + scalar-math + bezier/
//!   steps arities, the `material`/`texture` channel vocabularies (including the
//!   inline `data:` image-URI shape + base64 magic), the `facing`/`at`/pattern
//!   enum words, `chain`'s single-body fold, the charted-mark point-anchor rule,
//!   and the `polyline`/`catmull` single-list contract.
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
//! This module emits E-NAME, E-SORT, E-DOF, E-CAP, E-ARG, E-CALL, and
//! E-POLYGON-FLAT (a `polygon` point with a non-zero/non-literal z — `polygon`
//! FORCES z to 0, so such a point cannot have meant what it says; refused
//! outright, not just warned — a literal `(x,y,0)` or a bare 2-tuple stays
//! legal), E-SHADOW-HEAD (a callable binding named after a head), plus the
//! WARNING nudges W-NAME-CONST / W-RESULT-NAME
//! (binding-name shadows), W-RANGE (a param/DOF domain endpoint outside its
//! kind's natural band, or a material unit channel outside [0,1]), W-CONST (a
//! param pinned to a single value — steer to `let`; param statements only, not
//! joint DOFs), W-EASE (a literal `bezier` control-point time outside [0,1]),
//! W-FRAMESET-PART (a part whose sort is a FrameSet — a bare
//! `ring`/`grid`/`radial`/`linear` makes poses, no geometry, and renders
//! nothing), W-PATH-PART (a part whose sort is a Path — an outline
//! renders to zero geometry; steered to the filled Surface sibling when the
//! base call has one, else to giving it a body via `sweep`), W-DOF-UNITS (a
//! slide/travel DOF whose units can't be read off the driver — an undecidable
//! kind builds with the historic default, a typed-but-railless kind has no rail
//! units; the paired I-REVOLVE-BAND / rail-unit cases stay clean), and
//! W-REVOLVE-FLAT (a `revolve` of a FLAT XY-plane profile lathes a flat washer;
//! the off-axis known-offset band routes to the I-REVOLVE-BAND advisory and a
//! z-bearing `polygon` instead yields to the HARD E-POLYGON-FLAT — the program
//! is already refused for that profile, so no advisory piles on) — coplanarity
//! deferred. The remaining co-located E-BIND / E-REL-*
//! / E-CONSTR / other W-* / N-* / I-* diagnostics in the reference's shared
//! branches belong to other CHECKER rows; their control flow is preserved (so
//! the emitted codes never fire where the reference would emit one of those)
//! but they are not raised here.
//!
//! **E-CALL** flags a non-callable binding (a `let` / `param` value) applied to
//! POSITIONAL arguments — the evaluator has no head to apply, so the part is
//! silently dropped. Note the corpus's one reference E-CALL (`parts_drawer`'s
//! `height-wall`) is a PRE-freeze reparse (`height (-wall)`) that the frozen
//! grammar this crate parses eliminates, so it is verified by a common-subset
//! boundary fixture + unit tests, not reproduced over the corpus.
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
//! E-NAME / E-SORT / E-DOF / E-CAP / E-ARG / E-CALL / E-POLYGON-FLAT /
//! E-SHADOW-HEAD + the warning nudges (W-NAME-CONST / W-RESULT-NAME shadows,
//! W-RANGE domain bands, W-CONST pinned-domain, W-EASE bezier time),
//! plus the **module system**: with a
//! filesystem root ([`check_in`]) an `import` resolves, loads, and recursively
//! checks the imported file ([`crate::modules`]), qualified member accesses
//! (`p.tank`) type against its export surface, an imported instance's driver
//! keys (`r.scanner(az:…)`) validate against the imported shape's authoring
//! signature (params + independent joint DOFs — a bad key is `E-NAME`, symmetric
//! with a local instance), and a missing file / parse error / cycle / broken
//! module is an `E-IMPORT`. [`check_in_with`] additionally takes a
//! [`modules::Resolver`] for import-root confinement and in-memory source
//! overlays (a hosted server / editor policy). The static-only [`check`] has no
//! root, so — matching the reference with `base_dir=None` on a program that
//! never touches its imports — an alias binds to `Any` and member accesses
//! degrade rather than false-positive. The conformance harness
//! (`grammar_freeze/gen_sem.py` → `tests/sem_parity.rs`) pins the port against the
//! Python reference five ways: E-NAME clean over the corpus, the reference's
//! per-asset E-SORT/E-DOF/E-CAP/E-ARG verdict (`tests/corpus/SEM_EXPECT`)
//! reproduced file for file, its per-asset WARNING verdict
//! (`tests/corpus/W_EXPECT`, filtered to the ported W-codes) reproduced likewise,
//! each boundary fixture emitting its target code, and each `tests/sem_modules/`
//! entry program reproducing the reference's module verdict via `check_in`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::modules;
use crate::parser::unit_fn;
use crate::texdecode;
use crate::token::Span;
use crate::fn_defaults;
use crate::units;
use crate::relations::{self, ReplacedKind};
use crate::rigmath::DEFAULT_PERIOD;
use crate::signature_table::{ANGLE_ARGS, PLACE_HEADS, RESHAPES_FLAT, RESIZES, RESIZES_FLAT};
use crate::signatures::{domain_error, result_sort_error, sort_name_error, angle_in_degrees, arg_sort_error, of_error, OF_HEADS, degrees_repair, needs_error, builds_mesh_named, builds_mesh_operand, fn_args_error, lone_list_error, operand_names, resizes_named, resizes_operand, signature_error, strut_error, two_sizes,
    count_slot_error, distance_slots, INSET_SIZE, NO_SIZE, UserCall, LONE_LIST, connect_error, minus_error, maybe_fraction, not_whole, number_for_vector, whole_args, whole_slot, Loose, two_sides_error, rotate_axis_error, vector_args, MIRROR_AXIS, word_error, WITH_STRUT,
};
use crate::vecnorm::hypot2;
use crate::types::{group_of, is_numeric, range_of, t, Type, ANY, AXIS, CLOSED, COUNT, COUNTED, DISTANCE, EASE, WHOLE_PARTS,
                   EDGES, EMPTY, FACES, FRAME, FRAMED, FRAMESET, GROUP, INCIDENT, LENGTH,
                   MATERIAL, NUMERIC, ONESIDED, PATH, PLANAR, POINT, RANGE, RATIO, RIGGED, SCALAR, SOLID,
                   INTEGRAL, SPINE, STRING, SURFACE, TEXTURE, TWOSIDED, UNBOUNDED, UNIFORM, VEC, WHOLE};

/// A semantic diagnostic. Codes are the reference's strings (`"E-NAME"`, …) —
/// the growing semantic code-set is kept as strings (matching `checker.py`)
/// rather than an enum, so new rows add codes without churning a type.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SemDiag {
    /// The wire code, identical to the Python `Diagnostic.code` string.
    pub code: &'static str,
    /// Human-facing message. Not pinned by conformance (which keys on `code`);
    /// kept concise and close to the reference intent.
    pub msg: String,
    /// The source range this diagnostic points at (byte offsets into the source).
    /// The reference carries `(line, col)`; the byte-`start` is bijective with
    /// that pair, so it reproduces the reference's dedup point-key exactly and
    /// gives an IDE the range to underline. Defaults to the current
    /// inferred/walked node's span (see [`Sem::cur_span`]); sites whose error
    /// points at a specific child override it via [`Sem::err_at`].
    ///
    /// Not on the serde wire yet (Stage 4 owns the CLI/wasm wire change): the
    /// CLI builds its `check --json` object manually from `code`/`msg`, and the
    /// only serde use of `SemDiag` must stay byte-for-byte, so the span is
    /// `skip`ped here and rehydrates to its `Default` on deserialize.
    #[serde(skip)]
    pub span: Span,
    /// The shape that the checker was in, empty outside a shape ([`Sem::run_plan`] reads it).
    #[serde(skip)]
    pub(crate) shape: Rc<str>,
}

impl SemDiag {
    fn key(&self) -> (&'static str, &str, u32) {
        (self.code, &self.msg, self.span.start)
    }

    /// This row, when it is true only with the options that `said` names.
    fn under(mut self, said: &str) -> SemDiag {
        if !said.is_empty() {
            self.msg = format!("with {said}: {}", self.msg);
        }
        self
    }
}

/// The binding form recorded alongside a name's type in scope. Mirrors the
/// Python `(form, ty)` tuple's first element.
type Form = &'static str;

/// Run the semantic checker over a parsed program, returning every diagnostic
/// in source order.
///
/// This is the **static-only** entry point: it has no filesystem context, so an
/// `import` binds its alias to `Any` and member accesses off it degrade rather
/// than false-positive (matching how the reference behaves with `base_dir=None`
/// on a program that never touches the imported members). To actually resolve,
/// type, and check imported modules from disk, use [`check_in`].
pub fn check(program: &[Stmt]) -> Vec<SemDiag> {
    checked(program, None, modules::Resolver::default(), HashSet::new(), None, false).diags
}

/// Check a whole program: the one entry of [`check`] and its siblings. A program with picks
/// is checked for each option ([`Sem::run_plan`]).
fn checked(
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: modules::Resolver,
    styles: HashSet<String>,
    src: Option<&str>,
    want_manifest: bool,
) -> Sem {
    let fresh = |ctx: &Rc<RefCell<ModuleCtx>>| {
        let mut s = match base_dir {
            Some(d) => Sem::with_modules(Some(d.to_path_buf()), ctx.clone()),
            None => Sem::new(),
        };
        s.want_manifest = want_manifest;
        s.styles_on = styles.clone();
        s.root_src = src.map(str::to_string);
        s
    };
    match crate::picks::plan(program, base_dir, &resolver) {
        Err(mut load_cache) => {
            let new = fn_defaults::expand(&[program], &[], base_dir, &resolver, &mut load_cache);
            let (program, resolver) = match &new {
                Some(e) => (e.roots[0].as_slice(), e.resolver.clone()),
                None => (program, resolver),
            };
            let ctx = ModuleCtx { resolver, load_cache, ..ModuleCtx::default() };
            let mut s = fresh(&Rc::new(RefCell::new(ctx)));
            s.run(program);
            s
        }
        Ok(plan) => {
            let ctx = ModuleCtx { resolver: plan.resolver.clone(), ..ModuleCtx::default() };
            let ctx = Rc::new(RefCell::new(ctx));
            let mut s = fresh(&ctx);
            s.run_plan(plan, || fresh(&ctx));
            s
        }
    }
}

/// Expand a style selector into the concrete set of enabled rule slugs — the
/// faithful port of `checker.py`'s `styles` expansion (`Checker.__init__`,
/// 363-371) + `STYLE_PROFILES` (327). Each entry is `"all"`, a PROFILE name
/// (`"art"` → bevel+smooth, `"house"` → the six authoring-hygiene rules), or an
/// individual rule slug (`code[2:].lower()`, e.g. `S-BEVEL` → `"bevel"`).
/// Unknown entries pass through lowercased (a no-op selector — matches nothing).
pub fn expand_styles(styles: &[&str]) -> HashSet<String> {
    let mut out = HashSet::new();
    for r in styles {
        match r.to_ascii_lowercase().as_str() {
            "all" => {
                out.insert("all".to_string());
            }
            "art" => {
                out.insert("bevel".to_string());
            }
            "house" => {
                for s in ["namedargs", "consts", "annotate", "naming", "magic", "sqrt"] {
                    out.insert(s.to_string());
                }
            }
            other => {
                out.insert(other.to_string());
            }
        }
    }
    out
}

/// Like [`check`], but with the named STYLE rules enabled (the reference's
/// `check_text(..., styles=…)`). Style diagnostics (`S-*`, e.g. `S-BEVEL`) are
/// opt-in per rule and stay suppressed under the default [`check`]; pass rule
/// slugs (lowercased, e.g. `"bevel"`), a profile (`"art"`/`"house"`), or `"all"`
/// to surface them. The default gate paths (CLI `check` with no `--styles`,
/// `check_regressions`) never enable styles, so this is exercised only where a
/// caller explicitly asks for the style pass.
pub fn check_styled(program: &[Stmt], styles: &[&str]) -> Vec<SemDiag> {
    checked(program, None, modules::Resolver::default(), expand_styles(styles), None, false).diags
}

pub use crate::vocab::severity;

/// Run the semantic checker with `base_dir` as the import root, so `import`
/// statements resolve, load, and recursively check real files on disk
/// (`checker.py` `run` + `_resolve_import`, `modules.py`). Emits `E-IMPORT` for
/// a missing file / parse failure / import cycle / a module that itself has
/// hard errors, and types qualified member accesses (`p.tank`) against the
/// imported file's export surface (unknown member → `E-NAME`).
pub fn check_in(program: &[Stmt], base_dir: &Path) -> Vec<SemDiag> {
    check_in_with(program, base_dir, modules::Resolver::default())
}

/// Like [`check_in`], but with an explicit import-resolution policy
/// ([`modules::Resolver`]): confine resolution to an import root
/// ([`modules::Resolver::confined`] — a hosted server confines each request to
/// its workspace so no import escapes it) and/or serve in-memory source overlays
/// ([`modules::Resolver::add_overlay`] — resolve unsaved editor buffers or a
/// fully virtual workspace without touching disk). A confinement escape is
/// reported as `E-IMPORT`, like any other unresolvable import.
pub fn check_in_with(
    program: &[Stmt],
    base_dir: &Path,
    resolver: modules::Resolver,
) -> Vec<SemDiag> {
    checked(program, Some(base_dir), resolver, HashSet::new(), None, false).diags
}

/// Like [`check_in_with`], but with the named STYLE rules enabled (see
/// [`check_styled`] / [`expand_styles`] for the selector grammar). This is the
/// import-resolving styled path behind the CLI's `check --json --styles=…` and
/// the wasm `check` styles selector — the only way to surface the `S-*` tier on
/// the differential oracle. `styles = &[]` is identical to [`check_in_with`].
pub fn check_in_with_styles(
    program: &[Stmt],
    base_dir: &Path,
    resolver: modules::Resolver,
    styles: &[&str],
) -> Vec<SemDiag> {
    check_in_with_styles_src(program, base_dir, resolver, styles, None)
}

/// Like [`check_in_with_styles`], with the ROOT file's source text, so a message
/// that names a position in the root file names a line, as the reference does.
pub fn check_in_with_styles_src(
    program: &[Stmt],
    base_dir: &Path,
    resolver: modules::Resolver,
    styles: &[&str],
    src: Option<&str>,
) -> Vec<SemDiag> {
    let s = checked(program, Some(base_dir), resolver, expand_styles(styles), src, false);
    unsilenced(s.diags, src, &s.styles_on)
}

/// The diagnostics that no `# aitna-ignore` directive of the root file covers
/// ([`crate::suppress`]). Each front end reads the checker through an entry that takes the
/// source text, so a directive has the same effect in the CLI and in the IDE.
fn unsilenced(mut diags: Vec<SemDiag>, src: Option<&str>, styles_on: &HashSet<String>) -> Vec<SemDiag> {
    let Some(src) = src else { return diags };
    let sup = crate::suppress::Suppressions::scan(src);
    let ends: Vec<usize> = src.match_indices('\n').map(|(i, _)| i).collect();
    let line = |d: &SemDiag| 1 + ends.partition_point(|&e| e < d.span.start as usize) as u32;
    let row = |d: &crate::suppress::Directive, code, msg| SemDiag {
        code,
        msg,
        span: Span { start: d.at as u32, end: (d.at + "aitna-ignore".len()) as u32 },
        shape: Rc::from(""),
    };
    let bare = sup.directives.iter().filter(|d| d.codes.is_empty());
    let mut extra: Vec<SemDiag> = bare.map(|d| row(d, "E-IGNORE", d.no_code())).collect();
    let rows = diags.iter().map(|d| (d.code.to_string(), line(d))).collect();
    // after an error the checker can stop before a rule, so only a wrong code is a fact then
    let broken = diags.iter().any(|d| severity(d.code) == "error");
    let quiet = |c: &str| {
        broken || c.strip_prefix("S-").is_some_and(|r| {
            !styles_on.contains("all") && !styles_on.contains(&r.to_lowercase())
        })
    };
    let unused = sup.unused(&rows, &["check"], quiet);
    extra.extend(unused.into_iter().map(|(d, msg)| row(d, "W-IGNORE", msg)));
    diags.append(&mut extra);
    diags.retain(|d| !sup.silences(d.code, line(d)));
    diags
}

/// Like [`check`], with the source text: the diagnostics that an author sees.
pub fn check_src(program: &[Stmt], src: &str) -> Vec<SemDiag> {
    check_full_src(program, None, modules::Resolver::default(), &[], Some(src)).diags
}

/// Everything `aitna/service.py`'s `/api/check` publishes about one buffer:
/// the semantic diagnostics, the top-level shape names, and the rig manifest.
///
/// [`check`] and its siblings return the diagnostics alone, because that is all
/// the CLI and the differential gates read. The IDE envelope carries three
/// fields, so the wasm front end needs one call that produces all three from a
/// SINGLE check pass — running the checker twice would double the cost of every
/// keystroke.
pub struct CheckOut {
    pub diags: Vec<SemDiag>,
    /// Top-level shape names in declaration order (`RunResult.shapes`).
    pub shapes: Vec<String>,
    /// `{shape → Rigged interface}` for every RIGGED top-level shape
    /// (`RunResult.rigs`). Sorted by name: the reference's dict is in
    /// declaration order, and no consumer reads the order.
    pub rigs: BTreeMap<String, RigIface>,
}

/// Check a buffer and return the full `/api/check` surface ([`CheckOut`]).
///
/// `base_dir` is `Some` for the import-resolving path ([`check_in_with`]) and
/// `None` for the bare static path ([`check`]). `styles` is the STYLE selector
/// ([`expand_styles`]); `&[]` leaves the `S-*` tier suppressed.
pub fn check_full(
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: modules::Resolver,
    styles: &[&str],
) -> CheckOut {
    check_full_src(program, base_dir, resolver, styles, None)
}

/// Like [`check_full`], with the ROOT file's source text (see
/// [`check_in_with_styles_src`]).
pub fn check_full_src(
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: modules::Resolver,
    styles: &[&str],
    src: Option<&str>,
) -> CheckOut {
    let s = checked(program, base_dir, resolver, expand_styles(styles), src, true);
    CheckOut {
        diags: unsilenced(s.diags, src, &s.styles_on),
        shapes: s.shapes,
        rigs: s.rigs.into_iter().collect(),
    }
}

/// The importer-facing SURFACE a module presents once checked as an import entry
/// — the two things that actually cross the import boundary and that an importer
/// types its qualified accesses / validates its imported instance driver-keys
/// against: the TYPED export surface (`Checker.export_types`, member → canonical
/// [`Type`]) and the drivable authoring signatures (`Checker.shape_sigs`, shape →
/// its params + independent joint DOFs). `diags` rides along so an importing
/// program's `E-IMPORT` verdict is observable through the same envelope.
///
/// Deterministic by construction: both maps are `BTreeMap`/`BTreeSet`, so the
/// serialized surface is stably ordered regardless of the checker's internal
/// `HashMap` iteration — the cross-language `import_equiv` gate compares it as-is.
///
/// This is the emission path behind `aitna module-info --json`. It is the
/// `Type`-level analogue of what `_resolve_import` captures for a sub-module
/// (`sub.export_types` / `sub.shape_sigs`); running it here surfaces those for the
/// entry file itself. Rig-manifest fidelity (name/kind/cyclic/instances) is NOT
/// exposed — the port models only the `coupled` bit, so a cross-language rig
/// comparison is deferred (see DEFERRED.md).
#[derive(Clone, Debug)]
pub struct ModuleSurface {
    /// `{exported member → its canonical [`Type`]}`. Every top-level
    /// `let`/`def`/`fn`/`shape` this file exports, with the type the checker
    /// inferred (the same surface an importer would consult).
    pub exports: BTreeMap<String, Type>,
    /// `{shape → its sorted drivable keys}` (params + independent joint DOFs) —
    /// the keys an imported instance call binds (`r.scanner(az:…)`).
    pub sigs: BTreeMap<String, BTreeSet<String>>,
    /// The diagnostics the module itself carries (notably `E-IMPORT` on a bad
    /// import), so an entry program's import verdict is visible here too.
    pub diags: Vec<SemDiag>,
}

/// Compute a file's [`ModuleSurface`] with `base_dir` as the import root (the
/// default disk-only resolver). Imports resolve, load, and recursively check
/// exactly as under [`check_in`]; the export surface + drivable signatures are
/// then captured. Use this to inspect what a module presents to importers.
pub fn module_surface(program: &[Stmt], base_dir: &Path) -> ModuleSurface {
    module_surface_with(program, base_dir, modules::Resolver::default())
}

/// Like [`module_surface`], but with an explicit [`modules::Resolver`]
/// (import-root confinement / in-memory overlays), mirroring [`check_in_with`].
pub fn module_surface_with(
    program: &[Stmt],
    base_dir: &Path,
    resolver: modules::Resolver,
) -> ModuleSurface {
    let s = checked(program, Some(base_dir), resolver, HashSet::new(), None, false);
    // `export_types` is populated by `run` only when `mod_ctx.is_some()` (this
    // path always is), matching the reference recording its export surface. The
    // drivable `shape_sigs` are populated unconditionally in the pre-bind pass.
    let exports: BTreeMap<String, Type> = s.export_types.iter()
        .filter(|(k, _)| !fn_defaults::is_variant(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let sigs: BTreeMap<String, BTreeSet<String>> = s.shape_sigs.iter()
        .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
        .collect();
    ModuleSurface { exports, sigs, diags: s.diags }
}

/// The `{member-name → export Type}` surface an imported module presents to its
/// importer (the reference's `Checker.export_types` / `self.modules[alias]`).
type Export = HashMap<String, Type>;

/// The `{shape-name → drivable set}` authoring signatures an imported module
/// presents (the reference's `_modsigs` / `Checker.shape_sigs`): each shape's
/// params + independent joint DOFs — the keys an instance call binds. So an
/// imported instance's driver keys (`r.scanner(az:…)`) validate exactly like a
/// local one. Distinct from the runtime rig manifest (joint DOF handles only —
/// params are baked at build time and never cross as drivable knobs).
type ModSig = HashMap<String, HashSet<String>>;

/// What a call of a declared name reads, for a local name and for an imported one.
enum Callee {
    /// The signature and the type of the result.
    Fn(Option<FnSig>, Type),
    Shape {
        params: FnParams,
        /// The names of the params and joints that an instance can drive.
        drivable: HashSet<String>,
        /// The text for a constant argument outside the domain of its param.
        wrong_value: Option<String>,
    },
    /// `x |> unit` with a shape: the build makes no instance from a pipe.
    PipedShape,
    /// The form of the binding (`let`, `param`, `part`) and its type.
    Value(&'static str, Type),
}

impl Callee {
    fn after_a_pipe(self, piped: bool) -> Callee {
        match self {
            Callee::Shape { .. } if piped => Callee::PipedShape,
            other => other,
        }
    }

    fn shape(
        h: &str,
        body: &[Stmt],
        drivable: HashSet<String>,
        pos: &[Expr],
        named: &[(String, Expr)],
    ) -> Callee {
        let wrong_value = shape_values_fault(h, body, pos, named);
        Callee::Shape { params: shape_params(body), drivable, wrong_value }
    }
}

/// One intrinsic DOF handle of a rigged shape's `Rigged` interface
/// (`checker._rig_interface`, checker.py 905). The four fields are the
/// reference's four, in the reference's order, so the serialized manifest the
/// IDE reads off [`CheckOut::rigs`] carries the same record `/api/check` sends.
/// `check_instances`' I-INERT branch reads only `coupled` (`h.get("coupled")`,
/// checker.py 1122); the other three exist for the manifest.
#[derive(Clone, Debug, serde::Serialize)]
pub struct RigHandle {
    /// The DOF name — the `-> dof` name, else the joint's own name.
    pub name: String,
    /// The joint kind word (`hinge`, `slide`, `travel`, …).
    pub kind: String,
    /// The DOF is DRIVEN by an expression (`-> dof = expr`) rather than an
    /// independent free axis (`-> dof: kind …`) — `dof_expr is not None`.
    pub coupled: bool,
    /// A hinge whose angle DOF spans a full turn — a free axle, not a limited
    /// sweep (`checker._handle_cyclic`).
    pub cyclic: bool,
}

/// The `Rigged` interface a shape presents (`checker._rig_interface`): its
/// presence in the manifest map means the shape is rigged (owns a surviving
/// joint, or transitively instances/mounts a rigged sub-shape), `handles` are
/// its surviving intrinsic DOFs, and `instances` names the rigged sub-shapes it
/// stamps (`alias.name` for an imported one).
///
/// `rigged` is a constant `true`: the reference returns `None` for an unrigged
/// shape, so a record only ever exists for a rigged one. It is serialized
/// because `/api/check` sends it and a consumer reads the flag.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct RigIface {
    #[serde(serialize_with = "ser_true")]
    pub rigged: (),
    pub handles: Vec<RigHandle>,
    pub instances: Vec<String>,
}

fn ser_true<S: serde::Serializer>(_: &(), s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bool(true)
}

/// A module's `{shape-name → rig interface}` manifest (`RunResult.rigs` /
/// `Checker.module_rigs[alias]`): every rigged top-level shape of the module.
/// An importer reads `module_rigs[alias][name]` to check an IMPORTED rigged
/// instance (`_instanced_subshape`, checker.py 1034).
type ModRigs = HashMap<String, RigIface>;

/// A resolved shape reference (`instancing.resolve_shape_call`'s return): the
/// `(alias, name)` it names plus the call's named/positional arg expressions.
type ResolvedCall = ((Option<String>, String), Vec<(String, Expr)>, Vec<Expr>);

/// Shared import-resolution state threaded down the recursive module check
/// (`checker.py`'s `_imp_cache` / `_imp_stack` / `_modtypes`). One instance is
/// shared by the root checker and every sub-checker it spawns, so a diamond
/// import loads + checks once and a cycle is caught.
#[derive(Default)]
struct ModuleCtx {
    /// The file-tree loader's memo (`_imp_cache`): absolute path → parsed module.
    load_cache: HashMap<PathBuf, Rc<modules::Module>>,
    /// The active resolution chain for cycle detection (`_imp_stack`).
    load_stack: Vec<PathBuf>,
    /// Absolute path → its captured export types (`_modtypes`); a `{}` sentinel
    /// is inserted before sub-checking to break diamonds / re-entry.
    type_cache: HashMap<PathBuf, Export>,
    /// Absolute path → its captured shape drivable signatures (`_modsigs`),
    /// parallel to `type_cache`. Written only after a module is fully
    /// sub-checked (no sentinel — a mid-recursion re-entry sees no signatures
    /// and degrades, matching the reference's `_modsigs.get(path, {})`).
    sig_cache: HashMap<PathBuf, ModSig>,
    /// Absolute path → its captured rig-interface manifest (`_modrigs`), the
    /// runtime rig surface an importer consults for `E-INSTANCE`/`I-INERT` on an
    /// IMPORTED rigged instance. Parallel to `sig_cache`; written only after a
    /// module is fully sub-checked.
    rig_cache: HashMap<PathBuf, ModRigs>,
    /// Import-resolution policy (import-root confinement + source overlays),
    /// shared read-only down the recursion (the reference's `import_root` /
    /// `source_overlays` thread-locals). Default = unconfined, disk-only.
    resolver: modules::Resolver,
}

/// The reference's `HARD` diagnostic set (`checker.py` 32): a module carrying any
/// of these is reported to its importer as a single `E-IMPORT`. `sem::check`
/// only emits a subset today, but the full set keeps the gate faithful as rows
/// land.
const HARD: &[&str] = &[
    "E-PARSE", "E-DELIM", "E-NAME", "E-BIND", "E-SORT", "E-CAP", "E-DOF",
    "E-DOF-DRIVER",
    "E-CONSTR", "E-ANIM", "E-ARG", "E-IMPORT", "E-INSTANCE", "E-CALL",
    "E-REL-OVERRIDE", "E-REL-CYCLE", "E-REL-AMBIG", "E-PORT-DEFAULT",
    "E-REL-SUBJECT", "E-PORT-MISSING", "E-PORT-SUBJECT", "E-RESEAT", "E-REL-CSG",
    "E-PORT-VARIANT", "E-PORT-PLACED",
    "E-FINISH-NOWITH", "E-RELIEF-NODEPTH", "E-POLYGON-FLAT", "E-DECODE",
    "E-TEX-CHANNEL", "E-TEX-METRIC", "E-SHADOW-HEAD", "E-UNBUILT",
];

struct Sem {
    /// Nonzero while inferring a call the PIPE synthesized (`a |> f(b)` becomes
    /// `f(a, b)` for inference, `infer_pipe`). A refusal about `pos[0]` must then
    /// describe the pipe the author typed, not a positional slot they never wrote
    /// (`body_rides_of_msg`). A depth, not a flag: a piped call's arguments may
    /// contain further pipes.
    piped_call_depth: u32,
    /// Set by `infer_pipe` for the ONE call it synthesizes, and taken at the top of
    /// `infer_call` — so a call nested in the piped call's arguments reads `false`.
    /// The port of the reference's per-node `call._piped`: a pipe never instances a
    /// local shape (`apply_transform` has no shape branch), a plain call does.
    piped_head: bool,
    /// Closures whose PROVIDER supplies an ordinal rather than an element
    /// (DECISIONS.md 2026-08-12, "The closure binder names what the PROVIDER
    /// supplies"). Keyed by `expr_id` like `elem_override`, set at the `block_elem`
    /// chokepoint and read by `infer_closure`, mirroring
    /// `checker.py::_closure_ordinal`.
    closure_ordinal: HashSet<usize>,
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
    /// The file's top-level `let` expressions, by name (`checker.py`
    /// `_top_lets`): the fallback of [`Sem::resolve_let_expr`].
    top_lets: HashMap<String, Expr>,
    /// The params and the body of each `fn` of the file ([`Sem::fn_body`]).
    top_fn_bodies: HashMap<String, (Vec<String>, Expr)>,
    /// The file's top-level `fn` parameters, by fn name, and one frame per
    /// open closure/block body for its local `fn`s (parameter names) and `let`s
    /// (values). The E-SHADOW-HEAD value rules read them (`fn_valued`,
    /// `fn_params`) — the port of `checker.py::_top_fns` / `_block_fns` /
    /// `_block_lets`.
    top_fns: HashMap<String, FnSig>,
    /// `units::declared_kind` of each `let` and `fn` of the file.
    top_kinds: HashMap<String, Option<String>>,
    block_fns: Vec<HashMap<String, FnSig>>,
    block_lets: Vec<HashMap<String, Expr>>,
    /// The source spans of the easing-word `Name`s at an Ease position of the
    /// `ease:` value being checked (`anim::ease_position_words`): `infer` types
    /// each one `Ease` before it consults the scope (`checker.py::_ease_words`).
    /// A span, not an `expr_id`: `infer_pipe` infers a CLONE of the piped
    /// subject, and a clone keeps the span but not the address.
    ease_words: HashSet<(u32, u32)>,
    /// The names of ALL joints declared in the current shape body (`checker.py`
    /// `_joint_names`, 842) — the set a `joint … on <j>` "rides" clause must name.
    /// Every declared joint, not just the surviving ones (a bare `spin`'s DOF
    /// param may clobber the joint binding, but riding it must still resolve).
    shape_joint_names: HashSet<String>,
    /// E-DOF-DRIVER's table: each joint DOF name the current shape declares that
    /// NO value binding also carries, mapped to the joint that declares it (the
    /// FIRST, in body order). The prebind pass binds every value member, so a
    /// `lookup` miss right after it means the name lives in the joint DOF
    /// namespace alone and the value environment never binds it (`checker.py`
    /// `_dof_only`, RESEARCH.md "A joint does NOT bind its name").
    shape_dof_only: HashMap<String, String>,
    /// The last type of each node, by its span (`_types`, for `check_slots`).
    last_types: HashMap<(u32, u32), Type>,
    /// The heads whose call has an error of its own.
    spoke: HashSet<u32>,
    /// Inside a coupled driver, or the `on` of a joint. `check_joint_dof` reported the
    /// DOF names of a driver, and `on` reads the joint, so `infer_name` reports neither
    /// (`checker.py` `_dof_driver`).
    in_dof_driver: bool,
    /// Per-node element-type override for the group functor-map (`_elem_override`
    /// in the reference, `_inf_Call` 4744): when a per-element unary op is mapped
    /// over a `Group{Uniform}`, the group operand's node is temporarily forced to
    /// the element type so the op re-types on the element. Keyed by expression
    /// address (stable while the AST is borrowed).
    elem_override: HashMap<usize, Type>,
    /// The directory imports resolve relative to. `None` = the static-only
    /// entry point ([`check`]): imports degrade to `Any` instead of loading.
    base_dir: Option<PathBuf>,
    /// The source text of the ROOT file, when the caller has it: the decode
    /// elaboration names a line in a message with it (`texdecode::elaborate`).
    /// `None` makes that message name a byte offset.
    root_src: Option<String>,
    /// Shared import-resolution state (loader cache, cycle stack, type cache),
    /// threaded through every sub-checker. `None` in static-only mode.
    mod_ctx: Option<Rc<RefCell<ModuleCtx>>>,
    /// Resolved import alias → its `{member → Type}` export surface
    /// (`self.modules`). Populated only under [`check_in`]; a failed import maps
    /// to an empty surface so member accesses degrade to one unknown-member
    /// error rather than cascading.
    modules: HashMap<String, Export>,
    /// This file's own export surface (top-level `let`/`def`/`fn`/`shape` types),
    /// captured at the end of [`Self::run`] so an importer can type its
    /// qualified member accesses (`checker.py` `export_types`).
    export_types: Export,
    /// Resolved import alias → its `{shape → drivable set}` signatures, so an
    /// imported instance's driver keys validate exactly like a local one
    /// (`checker.py` `module_sigs`). Populated only under [`check_in`].
    module_sigs: HashMap<String, ModSig>,
    /// Resolved import alias → the loaded module (`checker.py` `module_defs`), so
    /// `resolve_shape_call` can peel an IMPORTED transparent-wrapper fn to the
    /// rigged shape it returns (`_lookup_import_fn`). Populated under [`check_in`].
    module_defs: HashMap<String, Rc<modules::Module>>,
    /// Resolved import alias → its rig-interface manifest (`checker.py`
    /// `module_rigs`), read by `check_instances` for an IMPORTED rigged instance.
    /// Populated under [`check_in`]; empty under the static-only [`check`].
    module_rigs: HashMap<String, ModRigs>,
    /// This module's OWN `{shape → rig interface}` manifest (`RunResult.rigs`),
    /// captured at the end of [`Self::run`] so an importer's `module_rigs` can
    /// carry it (`_resolve_import`). Built only when this checker is an imported
    /// sub-module (it is the export surface, never consumed locally).
    rigs: ModRigs,
    /// Build the OWN rig manifest even when this checker is not an imported
    /// sub-module. [`check_full`] sets it: the `/api/check` envelope carries
    /// `rigs`, and a bare buffer is never an import, so the manifest would
    /// otherwise be empty on the one path that publishes it.
    want_manifest: bool,
    /// The top-level shape names, in declaration order (`RunResult.shapes`).
    shapes: Vec<String>,
    /// The enabled STYLE rules (`checker.py` `styles_on`, set from the `styles`
    /// option). Style diagnostics (`S-*`) are OPT-IN per rule: `err` suppresses
    /// an `S-<rule>` unless its lowercased `rule` (or `"all"`) is in this set.
    /// Empty by default — matching `check_text(..., styles=None)`, so the
    /// default [`check`] path suppresses `S-BEVEL` exactly like the reference.
    styles_on: HashSet<String>,
    /// The span of the node currently being inferred / walked — the default
    /// diagnostic span. Set at the top of [`Self::infer`] (`e.span`) and
    /// [`Self::walk_member`] (`st.span`), so a bare [`Self::err`] points at
    /// "the thing being checked right now". Sites that must point at a specific
    /// child use [`Self::err_at`] instead. Faithful to the reference passing the
    /// offending `node` to `Checker.err`.
    cur_span: Span,
    diags: Vec<SemDiag>,
    /// The picks ([`crate::picks`]): the shape that [`Self::emit`] is in, the one shape to
    /// check in one more run, and the chosen option of each pick, by `(shape, pick)`.
    in_shape: Rc<str>,
    only: Option<String>,
    pick_values: HashMap<(String, String), Expr>,
    pick_shapes: Rc<Vec<crate::picks::ShapePicks>>,
    /// The parts of each instance that a `finish` of the shape names (`p` in `finish p.body`).
    finish_parts: HashMap<String, Vec<String>>,
    /// The rows of an option that is wrong by itself: its uses need no row of their own.
    bad_options: HashMap<(String, String), Vec<SemDiag>>,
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
            piped_call_depth: 0,
            piped_head: false,
            closure_ordinal: HashSet::new(),
            scopes: vec![HashMap::new()],
            shape_sigs: HashMap::new(),
            imports: HashSet::new(),
            shape_defs: HashMap::new(),
            shape_body: None,
            top_lets: HashMap::new(),
            top_fn_bodies: HashMap::new(),
            top_fns: HashMap::new(),
            top_kinds: HashMap::new(),
            block_fns: Vec::new(),
            block_lets: Vec::new(),
            ease_words: HashSet::new(),
            shape_joint_names: HashSet::new(),
            shape_dof_only: HashMap::new(),
            last_types: HashMap::new(),
            spoke: HashSet::new(),
            in_dof_driver: false,
            elem_override: HashMap::new(),
            base_dir: None,
            root_src: None,
            mod_ctx: None,
            modules: HashMap::new(),
            export_types: HashMap::new(),
            module_sigs: HashMap::new(),
            module_defs: HashMap::new(),
            module_rigs: HashMap::new(),
            rigs: HashMap::new(),
            want_manifest: false,
            shapes: Vec::new(),
            styles_on: HashSet::new(),
            cur_span: Span::default(),
            diags: Vec::new(),
            in_shape: Rc::from(""),
            only: None,
            pick_values: HashMap::new(),
            pick_shapes: Rc::new(Vec::new()),
            finish_parts: HashMap::new(),
            bad_options: HashMap::new(),
        }
    }

    /// A checker rooted at `base_dir` and sharing `ctx` with its parent — the
    /// constructor a `_resolve_import` sub-check uses so the loader cache, cycle
    /// stack, and type cache carry down the recursion.
    fn with_modules(base_dir: Option<PathBuf>, ctx: Rc<RefCell<ModuleCtx>>) -> Sem {
        let mut s = Sem::new();
        s.base_dir = base_dir;
        s.mod_ctx = Some(ctx);
        s
    }

    /// Emit a diagnostic pointing at the node currently being inferred/walked
    /// ([`Self::cur_span`]). This is the common case — the error is about the
    /// very node the checker is on.
    fn err(&mut self, code: &'static str, msg: String) {
        self.emit(self.cur_span, code, msg);
    }

    /// Emit a diagnostic pointing at a specific `span` — used at sites whose
    /// error is really about a CHILD node (a call argument, a name inside a
    /// larger expression) rather than the whole current node, matching the
    /// reference passing that child `node` to `Checker.err` for its line/col.
    fn err_at(&mut self, span: Span, code: &'static str, msg: String) {
        self.emit(span, code, msg);
    }

    /// The single push+dedup site both [`Self::err`] and [`Self::err_at`] route
    /// through.
    fn emit(&mut self, span: Span, code: &'static str, msg: String) {
        // Style rules are opt-in, per rule (`checker.py` `err`, 394-397): an
        // `S-<rule>` is emitted only when `<rule>` (lowercased) or `"all"` is in
        // the enabled set. `improvements` (I-*) and `notices` (N-*) are ON by
        // default here, matching the reference's default flags.
        if let Some(rule) = code.strip_prefix("S-") {
            let rule = rule.to_ascii_lowercase();
            if !self.styles_on.contains("all") && !self.styles_on.contains(&rule) {
                return;
            }
        }
        // Dedup (`checker.py` `err`, 405-407): an expression re-inferred (e.g.
        // a part expr walked twice, or a group-map preamble that re-infers an
        // operand) would emit the SAME diagnostic twice at the SAME site. The
        // reference keys dedup on `(code, line, col, msg)`; the byte-`start` is
        // bijective with `(line, col)`, so `(code, span.start, msg)` reproduces
        // it exactly. Keying on `start` ONLY (not the full range) matches the
        // reference's point-key and is robust to end-offset differences between
        // two inferences of the same node.
        let msg = crate::picks::plain(&msg); // the name of a variant is not the author's
        if self.diags.iter().any(|d| {
            d.code == code && d.span.start == span.start && d.msg == msg && d.shape == self.in_shape
        }) {
            return;
        }
        self.diags.push(SemDiag { code, msg, span, shape: self.in_shape.clone() });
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
    /// A seating subject (`attach <s> …`, `joint … <s> …`) must name a PART.
    /// Until 2026-08-17 both sites tested the AST NODE KIND alone, so any bare
    /// name passed whatever it was bound to: `attach n …` / `hinge n …` on a
    /// `let n = 0.1` checked clean, `attach` then SKIPPED at build while its
    /// relation edge stayed on the wire, and `joint` had no guard at all and put
    /// a hinge over a number into the rig. Mirrors
    /// `checker.py::_check_seat_subject`. Returns true when the caller must stop.
    fn check_seat_subject(&mut self, node: &Expr, label: &str, has_by: bool) -> bool {
        let ExprKind::Name(id) = &node.kind else {
            return false; // a Call is handled by the caller's own gates
        };
        let role = self.lookup(id).map(|(f, _)| f);
        match role {
            Some("part") => false,
            Some("shape") if has_by => false,
            Some("shape") => {
                self.err(
                    "E-REL-SUBJECT",
                    format!(
                        "{label}: '{id}' is a sub-shape — seat an instance with a mount port \
                         (`… {id}(…) … by:foot`), or declare a part from it first"
                    ),
                );
                true
            }
            other => {
                let what = other.unwrap_or("name");
                self.err(
                    "E-REL-SUBJECT",
                    format!(
                        "{label}: '{id}' is a {what}, not a part — a seat moves a PART. \
                         Declare one (`part {id}_p = …`) and seat that, or use an instance call"
                    ),
                );
                true
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<(Form, Type)> {
        for sc in self.scopes.iter().rev() {
            if let Some(b) = sc.get(name) {
                return Some((b.0, b.1.clone()));
            }
        }
        None
    }

    // ---- DECLARED-WINS (GRAMMAR_SPEC §3.6) — ONE definition, every head test ----
    // "A user binding shadows any unreserved word within its scope." The evaluator
    // implements this structurally (user fns resolve before every primitive /
    // combinator / math head), so ANY rule keyed off a head name — type dispatch,
    // instancing, geometry-taint, port analysis — must ask this first or it reasons
    // about a builtin the program never calls. Port of `checker._head_shadowed`.
    // Two binding forms capture a head in call position: a `fn` (the call runs it)
    // and a file-scope `shape` (the call instances it). A `part`/`let`/param/anchor
    // is not callable, so it captures nothing there.
    fn head_shadowed(&self, name: &str) -> bool {
        matches!(self.lookup(name), Some((form, _)) if form == "fn" || form == "shape")
            || (self.lookup(name).is_none() && self.shape_defs.contains_key(name))
            // AST fallback: the static passes walk a shape body directly, so this must
            // not depend on whether the shape's scope happens to be pushed.
            || self
                .shape_body
                .as_ref()
                .is_some_and(|body| head_shadowed_in(body, name))
    }

    /// A STAMPING combinator head the author has NOT rebound (`mirror` is grouped
    /// with the stampers at several call sites). Port of `checker._is_stamp_head`.
    fn is_stamp_head(&self, h: &str, mirror: bool) -> bool {
        (STAMP_HEADS.contains(&h) || (mirror && h == "mirror")) && !self.head_shadowed(h)
    }

    /// A geometry-GENERATING head the author has NOT rebound.
    fn is_geom_prim_head(&self, h: &str) -> bool {
        GEOM_PRIM_HEADS.contains(&h) && !self.head_shadowed(h)
    }

    // ===================== top level =====================

    /// Check an imported file. With picks, it holds the variants that the importers build, and
    /// each of them is checked (`checker.py::run_module`).
    fn run_module(&mut self, module: &modules::Module) {
        let Some(f) = &module.picks else { return self.run(&module.nodes) };
        self.pick_shapes = f.shapes.clone();
        self.run(&module.nodes);
        let rows = std::mem::take(&mut self.diags);
        for r in &f.rows {
            self.err_at(r.span, r.code, r.msg.clone());
        }
        let (variants, own): (Vec<_>, Vec<_>) =
            rows.into_iter().partition(|d| f.variants.contains_key(&*d.shape));
        self.diags.extend(own);
        for d in variants {
            if !self.diags.iter().any(|x| x.key() == d.key()) {
                let said = &f.variants[&*d.shape];
                self.diags.push(d.under(said));
            }
        }
    }

    /// Check a program with picks: once with the defaults, and one shape again for each other
    /// option. A row that a pick causes names the option (`checker.py::run_plan`). `fresh`
    /// makes a checker for one more run, and it shares the imported modules.
    fn run_plan(&mut self, plan: crate::picks::Plan, fresh: impl Fn() -> Sem) {
        type Runs = Vec<(String, Vec<SemDiag>)>;
        let is_error = |d: &SemDiag| severity(d.code) == "error";
        self.pick_values = plan.values.clone();
        self.pick_shapes = plan.file.shapes.clone();
        self.run(&plan.nodes);
        let rows = std::mem::take(&mut self.diags);
        for r in &plan.file.rows {
            self.err_at(r.span, r.code, r.msg.clone());
        }
        let mut out = std::mem::take(&mut self.diags);
        let mut others: Vec<((String, String), Runs)> = Vec::new();
        for r in plan.runs {
            let key = (r.shape, r.name);
            let mut c = fresh();
            c.pick_values = plan.values.clone();
            c.pick_values.insert(key.clone(), r.value);
            c.pick_shapes = plan.file.shapes.clone();
            c.only = Some(key.0.clone());
            c.run(&r.nodes);
            let seen = c.bad_options.remove(&key).unwrap_or(c.diags);
            match others.iter_mut().find(|(k, _)| *k == key) {
                Some((_, runs)) => runs.push((r.option, seen)),
                None => others.push((key, vec![(r.option, seen)])),
            }
        }
        let variants = &plan.file.variants;
        let (of_variants, rows): (Vec<_>, Vec<_>) =
            rows.into_iter().partition(|d| variants.contains_key(&*d.shape));
        let refused: HashSet<u32> = out.iter().map(|d| d.span.start).collect();
        // `p(…)` for a pick `p` that is hidden: the picks said it with E-BIND
        let twice = |d: &SemDiag| d.code == "E-CALL" && refused.contains(&d.span.start);
        let rows: Vec<SemDiag> = rows.into_iter().filter(|d| !twice(d)).collect();
        for d in &rows {
            if !is_error(d) && refused.contains(&d.span.start) {
                continue;
            }
            let picks = plan.file.shapes.iter().find(|s| s.shape == *d.shape);
            let cause = picks.filter(|_| is_error(d)).and_then(|s| {
                s.picks.iter().find(|(name, _, _)| {
                    others.iter().any(|((shape, n), runs)| {
                        *shape == *d.shape
                            && n == name
                            && runs.iter().any(|(_, seen)| !seen.iter().any(|x| x.key() == d.key()))
                    })
                })
            });
            let said = cause.map_or_else(String::new, |(n, o, _)| format!("`{n}` = `{o}`"));
            out.push(d.clone().under(&said));
        }
        let mut told: Vec<&SemDiag> = rows.iter().collect();
        for ((shape, name), runs) in &others {
            for (option, seen) in runs {
                for d in seen.iter().filter(|d| !twice(d)) {
                    let known = rows.iter().any(|x| {
                        x.key() == d.key()
                            || (!is_error(d) && x.code == d.code && x.span.start == d.span.start)
                    });
                    if known || !(d.shape.is_empty() || *d.shape == **shape) {
                        continue;
                    }
                    out.push(d.clone().under(&format!("`{name}` = `{option}`")));
                }
                told.extend(seen);
            }
        }
        for d in &of_variants {
            if !told.iter().any(|x| x.key() == d.key()) {
                told.push(d);
                out.push(d.clone().under(&variants[&*d.shape]));
            }
        }
        self.diags = out;
        self.shapes.retain(|s| !variants.contains_key(s));
        self.rigs.retain(|s, _| !variants.contains_key(s));
        for r in self.rigs.values_mut() {
            r.instances.iter_mut().for_each(|i| *i = crate::picks::plain(i));
        }
        self.shape_sigs.retain(|s, _| !variants.contains_key(s));
        self.export_types.retain(|s, _| !variants.contains_key(s));
    }

    /// The sort of the chosen option of a pick (`checker.py::_check_pick`). The uses of the
    /// pick are replaced before this check.
    fn check_pick(&mut self, name: &str, kind: &'static str, domain: Option<&Domain>) {
        self.bind(name, "param", Type::new(ANY));
        self.check_param_const(name, domain);
        let key = (self.in_shape.to_string(), name.to_string());
        let Some(e) = self.pick_values.get(&key).cloned() else { return };
        let n = self.diags.len();
        let is_fn = self.fn_valued(&e, 0);
        let ty = if is_fn { Type::new(ANY) } else { self.infer(&e) };
        let want = ann_sort(kind).unwrap_or(ANY);
        if is_fn {
            let said = crate::picks::text_of(&e).unwrap_or_default();
            self.err_at(
                e.span,
                "E-SORT",
                format!(
                    "param '{name}': the option `{said}` is a `fn`, and a pick takes a thing. Call it \
                     in the choice set: `{said}(…)` (§11)"
                ),
            );
        }
        let ok = is_fn
            || ty.sort == ANY
            || ty.sort == crate::types::EMPTY
            || ty.sort == want
            || (want == "Shape" && crate::types::is_shape(&ty));
        if !ok {
            let fix = if want == SOLID && crate::types::is_shape(&ty) {
                "Write `Shape` as the kind: it takes any geometry, also an assembly".to_string()
            } else {
                format!("Each option must be a {kind}")
            };
            self.err_at(
                e.span,
                "E-SORT",
                format!(
                    "param '{name}': the option `{}` is a {}, and the kind is {kind}. {fix} (§11)",
                    crate::picks::text_of(&e).unwrap_or_default(),
                    ty.sort
                ),
            );
        }
        let new = &self.diags[n..];
        if new.iter().any(|d| severity(d.code) == "error") {
            self.bad_options.insert(key, new.to_vec());
        }
    }

    /// `param x: choice in <oak, steel>`, where the names are things and not numbers
    /// (`checker.py::_choice_of_things`).
    fn choice_of_things(&mut self, name: &str, items: &[Expr], default: Option<&Expr>, span: Span) {
        use crate::picks::text_of;
        for it in items {
            if !matches!(it.kind, ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Call { .. }) {
                continue;
            }
            let ty = self.infer_quiet(it);
            let kind = match ty.sort.as_str() {
                s if s == crate::types::MATERIAL => "Material",
                s if s == crate::types::VEC => "Vec3",
                s if s == SOLID => "Solid",
                s if s != ANY && crate::types::is_shape(&ty) => "Shape",
                _ => continue,
            };
            let names: Vec<String> =
                items.iter().map(|x| text_of(x).unwrap_or_else(|| "…".into())).collect();
            let said = text_of(it).unwrap_or_default();
            let dflt = default.and_then(text_of).unwrap_or_else(|| names[0].clone());
            self.err_at(
                span,
                "E-SORT",
                format!(
                    "param '{name}': `choice` takes numbers, and `{said}` is a {}. To pick a named \
                     thing, write its sort as the kind: `param {name}: {kind} in <{}> = {dflt}` (§11)",
                    ty.sort,
                    names.join(", ")
                ),
            );
            return;
        }
    }

    fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.code.starts_with("E-")).count()
    }

    /// `units::declared_kind` of a name of this file, or of an imported one.
    fn outside_kind(&self, alias: Option<&str>, name: &str) -> Option<Option<String>> {
        match alias {
            None => self.top_kinds.get(name).cloned(),
            Some(a) => units::declared_kind(&self.module_defs.get(a)?.nodes, name),
        }
    }

    /// The two-pass driver (`checker.py` `run`, 611-670). Pass 1 pre-binds every
    /// top-level fn/let/shape/import so references resolve regardless of order;
    /// pass 2 checks each statement, re-binding lets with their inferred type.
    fn run(&mut self, stmts: &[Stmt]) {
        let _t = crate::timings::span(crate::timings::Stage::Check);
        for st in stmts {
            if let StmtKind::Let { name, .. } | StmtKind::Fn { name, .. } = &st.kind {
                if let Some(kind) = units::declared_kind(stmts, name) {
                    self.top_kinds.insert(name.clone(), kind);
                }
            }
            match &st.kind {
                StmtKind::Let { name, value, .. } => {
                    self.top_lets.insert(name.clone(), value.clone());
                }
                StmtKind::Fn { name, params, defaults, body, .. } => {
                    let names = params.iter().map(|(p, _)| p.clone()).collect();
                    self.top_fn_bodies.insert(name.clone(), (names, body.clone()));
                    self.top_fns.insert(name.clone(), FnSig::of(params, defaults));
                }
                _ => {}
            }
        }
        // pass 1 — pre-bind top-level names
        //
        // Every FILE-SCOPE binder runs the SAME shadow battery a shape-body member
        // runs (`flag_binding_shadows`). Until 2026-08-17 these four sites ran the
        // hard reserved-word check alone — and the import alias ran nothing — so
        // `let cube = 0.2` and `import "lib/kit" as cube` at file scope were SILENT
        // while the identical name inside a shape body warned. Mirrors
        // `checker.py::run`.
        for st in stmts {
            self.cur_span = st.span;
            match &st.kind {
                StmtKind::Import { alias, path } => {
                    let a = modules::alias_of(alias.as_deref(), path);
                    self.flag_binding_shadows(&a, "import alias");
                    self.imports.insert(a.clone());
                    self.bind(&a, "import", Type::new(ANY));
                    // With a filesystem root, resolve + check the module now so
                    // `alias.member` accesses can be typed (and a bad import
                    // reported). Static-only mode leaves `modules` empty and the
                    // alias degrades to `Any`.
                    if self.base_dir.is_some() {
                        let (exp, sigs) = self.resolve_import(&a, path, st.span);
                        self.modules.insert(a.clone(), exp);
                        self.module_sigs.insert(a, sigs);
                    }
                }
                StmtKind::Fn { name, ret, .. } => {
                    self.flag_binding_shadows(name, "fn");
                    self.bind(name, "fn", ann_type(ret.as_deref()))
                }
                StmtKind::Let { name, .. } | StmtKind::Def { name, .. } => {
                    self.flag_binding_shadows(name, "let");
                    self.bind(name, "let", Type::new(ANY))
                }
                StmtKind::Shape { name, body } => {
                    self.flag_binding_shadows(name, "shape");
                    self.shape_sigs.insert(name.clone(), shape_drivable(body));
                    self.shape_defs.insert(name.clone(), body.clone());
                    self.bind(name, "shape", group_of(Type::new(ANY), &[]));
                }
                _ => {}
            }
        }
        // Capture this file's OWN rig manifest (`checker.py` 652-657:
        // `res.rigs[st.name] = iface`) — needed only when we are an imported
        // sub-module, so an importer's `module_rigs` can carry it. Runs after
        // pass 1 so imported rigs (for transitive rigged-detection) and every
        // local shape body are available. Gated like `export_types`.
        // One more run of a pick (`only`) gives its rows alone.
        if self.only.is_none() && (self.mod_ctx.is_some() || self.want_manifest) {
            for st in stmts {
                if let StmtKind::Shape { name, body } = &st.kind {
                    self.shapes.push(name.clone());
                    if let Some(iface) = self.rig_interface(name, body) {
                        self.rigs.insert(name.clone(), iface);
                    }
                }
            }
        }
        // pass 2 — check bodies
        for st in stmts {
            self.cur_span = st.span;
            match &st.kind {
                StmtKind::Shape { name, body } => {
                    if self.only.as_ref().is_none_or(|o| o == name) {
                        self.in_shape = Rc::from(name.as_str());
                        self.finish_parts =
                            crate::picks::finish_parts(stmts, &self.module_defs, body);
                        self.check_shape(body);
                        self.check_port_reads(body, stmts);
                        self.in_shape = Rc::from("");
                    }
                }
                StmtKind::Fn { name, params, body, defaults, ret } => {
                    self.cur_span = st.span;
                    self.check_fn(name, params, body, defaults, ret.as_deref());
                }
                StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                    self.cur_span = st.span;
                    self.let_fn_shadow(name, value);
                    let ty = self.infer(value);
                    let ann = if let StmtKind::Let { ann, .. } = &st.kind {
                        self.check_let_ann(name, ann, value, &ty);
                        ann.clone()
                    } else {
                        None
                    };
                    // rebind at scope 0 with the inferred (numeric-annotation-minted) type
                    self.scopes[0].insert(name.clone(), ("let", Self::mint_let_sort(&ann, ty)));
                }
                StmtKind::Import { .. } => {}
                StmtKind::Emit(e) | StmtKind::Where(e) => {
                    self.infer(e);
                }
                // any other statement appearing at top level: resolve its parts
                _ => self.walk_member(st),
            }
        }
        self.check_endless(stmts);
        // `let cube = big`: E-SHADOW-HEAD names the fault, and the fault gets one row
        if self.diags.iter().any(|d| d.code == "E-SHADOW-HEAD") {
            self.diags.retain(|d| !d.msg.contains(BARE_FN));
        }
        // the decode elaboration of image leaves (`checker.py::run`, texture-sort
        // plan §2.6): one pure pass per file. A message names a line when the caller
        // gave the root source text (`check_full_src`), else a byte offset.
        {
            let mut cache = HashMap::new();
            let imports: HashMap<String, Rc<texdecode::Elab>> = self
                .module_defs
                .iter()
                .map(|(a, m)| (a.clone(), texdecode::of_module(m, &mut cache)))
                .collect();
            for d in texdecode::elaborate(stmts, &imports, "", self.root_src.as_deref()).diagnostics
            {
                self.err_at(d.span, d.code, d.msg);
            }
        }
        // Record this file's export surface — the inferred types of its
        // top-level `let`/`def`/`fn`/`shape` — so an importer can type its
        // qualified member accesses (`checker.py` `run` 663-668). Only needed
        // when this checker is itself an imported sub-module.
        if self.mod_ctx.is_some() {
            for st in stmts {
                let nm = match &st.kind {
                    StmtKind::Let { name, .. }
                    | StmtKind::Def { name, .. }
                    | StmtKind::Fn { name, .. }
                    | StmtKind::Shape { name, .. } => Some(name),
                    _ => None,
                };
                if let Some(n) = nm {
                    if let Some((_, ty)) = self.scopes[0].get(n) {
                        self.export_types.insert(n.clone(), ty.clone());
                    }
                }
            }
        }
    }

    /// `_resolve_import` (`checker.py` 672): load the imported file (and its
    /// transitive imports — catching a missing file, parse error, or cycle),
    /// recursively check it, and return its `{member → Type}` export surface.
    /// Any failure — or the module carrying a hard error of its own — surfaces as
    /// one `E-IMPORT`; an empty surface is returned so downstream member accesses
    /// degrade to a single unknown-member error rather than cascading.
    fn resolve_import(&mut self, alias: &str, spec: &str, stmt_span: Span) -> (Export, ModSig) {
        let base = self
            .base_dir
            .clone()
            .expect("resolve_import called without a base_dir");
        let ctx = self
            .mod_ctx
            .clone()
            .expect("resolve_import called without a module context");
        // 1. Resolve + load the file tree (memoised, cycle-detected). A failure
        //    here is a missing file / parse error / import cycle / an import that
        //    escapes an active import root.
        let loaded = {
            let mut c = ctx.borrow_mut();
            let ModuleCtx { load_cache, load_stack, resolver, .. } = &mut *c;
            modules::resolve_path(spec, &base, resolver)
                .and_then(|path| modules::load(&path, load_cache, load_stack, resolver))
        };
        let module = match loaded {
            Ok(m) => m,
            Err(f) => {
                self.err_at(stmt_span, "E-IMPORT", f.msg);
                return (Export::new(), ModSig::new());
            }
        };
        // The loaded module def is retained under its alias (`checker.py` 692:
        // `self.module_defs[alias] = mod`, set on any successful load) so
        // `resolve_shape_call` can peel imported transparent-wrapper fns.
        self.module_defs.insert(alias.to_string(), module.clone());

        // 2. Reuse an already-captured export surface (diamond / re-entry);
        //    otherwise stamp a `{}` sentinel, then sub-check to fill it. The
        //    drivable signatures + rig manifest ride alongside (absent
        //    mid-recursion → `{}`).
        {
            let c = ctx.borrow();
            if let Some(exp) = c.type_cache.get(&module.path) {
                let sigs = c.sig_cache.get(&module.path).cloned().unwrap_or_default();
                let rigs = c.rig_cache.get(&module.path).cloned().unwrap_or_default();
                self.module_rigs.insert(alias.to_string(), rigs);
                return (exp.clone(), sigs);
            }
        }
        ctx.borrow_mut()
            .type_cache
            .insert(module.path.clone(), Export::new());
        let mut sub = Sem::with_modules(
            module.path.parent().map(Path::to_path_buf),
            ctx.clone(),
        );
        sub.run_module(&module);
        let exports = sub.export_types.clone();
        let sigs = sub.shape_sigs.clone();
        let rigs = sub.rigs.clone();
        {
            let mut c = ctx.borrow_mut();
            c.type_cache.insert(module.path.clone(), exports.clone());
            c.sig_cache.insert(module.path.clone(), sigs.clone());
            c.rig_cache.insert(module.path.clone(), rigs.clone());
        }
        self.module_rigs.insert(alias.to_string(), rigs);

        // 3. A module with a hard error of its own is reported to the importer.
        if let Some(first) = sub.diags.iter().find(|d| HARD.contains(&d.code)) {
            let name = module
                .path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| module.path.display().to_string());
            self.err_at(
                stmt_span,
                "E-IMPORT",
                format!(
                    "imported module '{name}' has errors (first: {}: {})",
                    first.code, first.msg
                ),
            );
        }
        (exports, sigs)
    }

    /// Check a shape body (`check_shape`, 823): a fresh scope in which **all**
    /// named members are pre-bound so declaration order is irrelevant (§12), then
    /// each member is typed (re-binding lets/parts with their inferred type). A
    /// forward reference to a later member therefore resolves — matching the
    /// reference, which pre-binds before `check_member`.
    fn check_shape(&mut self, body: &[Stmt]) {
        let at = self.cur_span;
        let prev = self.shape_body.replace(body.to_vec());
        let prev_jn = std::mem::replace(
            &mut self.shape_joint_names,
            body.iter()
                .filter_map(|st| match &st.kind {
                    StmtKind::Joint { name, .. } => Some(name.clone()),
                    _ => None,
                })
                .collect(),
        );
        self.push();
        for st in body {
            self.prebind_member(st);
        }
        // E-DOF-DRIVER's table (`checker.py` `_dof_only`, built at the same point
        // — right after the prebind loop, before any member is walked).
        let mut dof_only: HashMap<String, String> = HashMap::new();
        for st in body {
            if let StmtKind::Joint { name, dof: Some(d), .. } = &st.kind {
                let dof_name = match d {
                    Dof::Coupled { name, .. } | Dof::Param { name, .. } => name,
                };
                if !dof_name.is_empty()
                    && !dof_only.contains_key(dof_name)
                    // a joint is no value, so its name does not hide the DOF
                    && self.lookup(dof_name).is_none_or(|(form, _)| form == "joint")
                {
                    dof_only.insert(dof_name.clone(), name.clone());
                }
            }
        }
        let prev_do = std::mem::replace(&mut self.shape_dof_only, dof_only);
        for st in body {
            self.walk_member(st);
        }
        // E-CONSTR value-binding-cycle detection (`check_binding_cycles`,
        // checker.py 3893, call site 875): a let/part/surface whose defining
        // expression transitively references its own name is a cyclic definition.
        // Runs EARLY (right after members are typed, before the suggestion/anim
        // block) to mirror the reference call order (875 < 876..891).
        self.check_binding_cycles(body);
        // E-DOF dof-unit-consistency (`check_dof_units`, checker.py 1122): a
        // `hinge` rotates, so an ABSOLUTE-translation DOF kind (distance/length)
        // is a proven unit conflict. Runs after members are bound so a coupled
        // DOF's driver kind resolves.
        self.check_dof_units(body);
        // I-COUPLE (`suggest_couplings`, checker.py 1785, call site 876): several
        // joints driving structurally-parallel geometry with separate independent
        // DOF params — suggest coupling them to one driver. Runs BEFORE
        // `suggest_unused_params` (876 < 877), mirroring the reference order.
        self.suggest_couplings(body);
        // I-UNUSED-PARAM (`suggest_unused_params`, checker.py 1741, call site
        // 877): a declared `param` referenced nowhere in the body is dead. Runs
        // in the reference's slot — after `suggest_couplings` (876, I-COUPLE) and
        // before `suggest_joint_mounts` (883).
        self.suggest_unused_params(body);
        // I-ARRAY / I-MIRROR / I-DOUBLE-SIDED / S-BEVEL / I-LET
        // (`suggest_structure`, checker.py 1255, call site 878): static
        // structure-improving suggestions. Runs after `suggest_unused_params`
        // (877) and before `suggest_planar_csg` (879), mirroring the reference.
        self.suggest_structure(body);
        // I-PLANAR-CSG (`suggest_planar_csg`, checker.py 1319, call site 879):
        // the equal-height coaxial `cyl ∖ cyl` flat-ring idiom.
        self.suggest_planar_csg(body);
        // I-HOLLOW (`suggest_hollow`, checker.py 1528, call site 880): a
        // concentric same-kind boolean inset that should be a `shell`. Runs
        // before `suggest_joint_mounts` (883), mirroring the reference.
        self.suggest_hollow(body);
        // N-FINISH-OVERRIDE (`suggest_finish_override`, checker.py 1451, call
        // site 881): two `finish` statements with the identical target — the
        // later wins, the earlier is dead. Runs after `suggest_hollow` (880)
        // and before `suggest_joint_mounts` (883), mirroring the reference.
        self.suggest_finish_override(body);
        // N-SINGLETON-ARRAY (`suggest_singleton_array`, checker.py 1510, call
        // site 882): a replication combinator with a literal `count:1`.
        self.suggest_singleton_array(body);
        // I-MOUNT (`suggest_joint_mounts`, checker.py 2854) then I-CARRY
        // (`suggest_carry`, 2908): symbolic rig-connectivity suggestions — two
        // joints that share a coordinate dependency but sit in separate subtrees,
        // and a part/attach that depends on a moving target but isn't in the
        // membership chain. Run before `check_relation_resolution` to mirror the
        // reference call order (883, 884 < 885).
        self.suggest_joint_mounts(body);
        self.suggest_carry(body);
        // W-REL-OVERRIDE / E-RESEAT / E-REL-OVERRIDE (`check_relation_resolution`,
        // checker.py 2959): same-part attach/joint override resolution. Runs
        // before the anim checks to mirror the reference call order (885 < 887).
        self.check_relation_resolution(body, at);
        // E-INSTANCE / I-INERT (`check_instances`, checker.py 1082): rigged
        // sub-shape instancing — `map` fed a FrameSet (E-INSTANCE, error) and an
        // animated driver that reaches no COUPLED joint DOF (I-INERT, info). Runs
        // after `check_relation_resolution` and before the anim checks, mirroring
        // the reference call order (886 between 885 and 887).
        self.check_instances(body);
        // I-CYCLE / W-PHASE-SEAM: symmetry that is written by hand (`symmetry.rs`).
        for (at, code, msg) in crate::symmetry::lints(body, &|h| self.is_stamp_head(h, true)) {
            self.err_at(at, code, msg);
        }
        self.check_clips(body);
        // W-ANIM-MULTI (`check_anim_composition`, checker.py 2316): two or more
        // animated params that each hand-drive a rigid TRANSFORM (not a joint) —
        // the renderer composes only ONE transform channel per pass, so the extra
        // ones silently don't animate. Runs BEFORE `check_anim_timebase` to mirror
        // the reference's call order (887 then 888).
        self.check_anim_composition(body);
        // I-ANIM-LCM (`check_anim_timebase`, checker.py 2992): declared animate
        // periods whose common seamless loop (lcm of the rational periods) blows
        // up to many times the slowest channel.
        self.check_anim_timebase(body);
        // W-WHERE-REST (`check_where_rest`, checker.py 2643): a `where` constraint
        // that folds to FALSE at the shape's rest values. Runs after 888.
        self.check_where_rest(body);
        // I-TRAVEL-SEG (`check_travel_seg`, checker.py 2544): a rigid part rides a
        // travel joint whose path bends significantly within the part's own
        // along-travel footprint. Runs LAST, mirroring the reference (891).
        self.check_travel_seg(body);
        // W-SEAT-TURN (`check_seat_turn`): the default `up` of a `pivot` turns the part.
        self.check_seat_turn(body);
        // S-NAMING / S-ANNOTATE / S-SQRT / S-NAMEDARGS / S-CONSTS /
        // S-MAGIC (`check_style`, checker.py 1182, call site 892): opt-in style
        // conventions. Runs LAST in the driver, mirroring the reference. Every
        // code is `S-*`, so `err()`'s opt-in gate suppresses it under the default
        // `check` path (`check_text(styles=None)`); observable via `check_styled`.
        self.check_style(body);
        self.pop();
        self.shape_body = prev;
        self.shape_joint_names = prev_jn;
        self.shape_dof_only = prev_do;
    }

    /// `check_style` (checker.py 1182) — the opt-in style-convention pass
    /// (S-NAMING / S-ANNOTATE / S-SQRT / S-NAMEDARGS / S-CONSTS /
    /// S-MAGIC). Faithful port: bindings are checked for name length + missing
    /// annotation, then a single AST walk over every statement's defining
    /// expression (plus a coupled joint's `dof_expr`) fires the per-node style
    /// lints and tallies literal frequencies for the deferred S-MAGIC report.
    ///
    /// S-SQRT deviation (faithful to intent): the reference fires on a
    /// `Call(head="sqrt")` that is NOT `sugar` (the spelled-out `sqrt(x)`), and
    /// the `√x` glyph parses to a sugared Call so it is exempt. This AST has no
    /// `sugar` flag and parses `√x` as `Unary("√")` (never a `Call`), so firing
    /// on EVERY `Call` with head `sqrt` reproduces the reference exactly — the
    /// glyph form is inherently exempt (it is not a `Call`).
    fn check_style(&mut self, body: &[Stmt]) {
        // naming + annotation conventions on bindings (§16.1/§16.6)
        for st in body {
            let named = match &st.kind {
                StmtKind::Param { name, .. }
                | StmtKind::Let { name, .. }
                | StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name),
                _ => None,
            };
            if let Some(name) = named {
                if name.chars().count() <= 2 {
                    // Anchor on the BINDING STATEMENT's own span (`err_at`, not the
                    // bare `err` that stamps the stale `cur_span` left by the last
                    // walk). The reference passes the statement node to `err`
                    // (checker.py 1186), so the squiggle lands on the binding — and
                    // two same-named bindings (`let bb` … `let bb`) get distinct
                    // dedup keys and both survive, matching the reference's count.
                    self.err_at(
                        st.span,
                        "S-NAMING",
                        format!(
                            "'{name}' — params/lets/parts should be self-evident; avoid \
                             single/double-letter names (`feet_radius` not `feet_r`) (§16.6)."
                        ),
                    );
                }
            }
            if let StmtKind::Let { name, ann: None, value } = &st.kind {
                if nonobvious(value) {
                    // Same anchoring as S-NAMING — the binding statement's span
                    // (reference: `err(..., st)`, checker.py 1190).
                    self.err_at(
                        st.span,
                        "S-ANNOTATE",
                        format!(
                            "let '{name}' — its sort isn't obvious from the RHS head; add \
                             `: T` so the line reads in isolation (§16.1)."
                        ),
                    );
                }
            }
        }
        // AST walk (`_style_walk`): sqrt/smooth/named-args/math-constants + collect
        // literal counts. Covers every statement's defining `.expr` plus a coupled
        // joint's `dof_expr`, mirroring the reference's walk scope.
        let mut lit: Vec<(f64, usize, Span)> = Vec::new();
        for st in body {
            if let Some(ex) = stmt_expr(st) {
                self.style_walk(ex, &mut lit);
            }
            if let StmtKind::Joint { dof: Some(Dof::Coupled { expr, .. }), .. } = &st.kind {
                self.style_walk(expr, &mut lit);
            }
        }
        // S-MAGIC: a non-trivial literal repeated 3+ times -> name it.
        for (val, count, first) in lit {
            if count >= 3
                && val != 0.0
                && val != 1.0
                && !NAMED_VALUES.iter().any(|&(v, _)| (val - v).abs() < 5e-3)
            {
                self.err_at(
                    first,
                    "S-MAGIC",
                    format!(
                        "the literal {val} appears {count}× — extract a named `let`/`param` \
                         (readable, and a `param` becomes an interface knob)."
                    ),
                );
            }
        }
    }

    /// `_style_walk` (checker.py 1219) — the recursive per-node half of the style
    /// pass: fires S-SQRT / S-NAMEDARGS / S-CONSTS and tallies literal
    /// frequencies (`lit`) for the deferred S-MAGIC report. Recurses exactly like
    /// the reference's dataclass walk (pos/named values, then every child Expr —
    /// never a `Name` call head, which is a plain string in the reference model).
    ///
    /// The `@apply` representation trap: `a.b(args)` / `a.b args` parses in the
    /// reference to a `Call(head="@apply", pos=[a.b] + args)` (`parser.py` 875 /
    /// `parser_postfreeze.py` 964); it is never `POSITIONAL_OK`. This AST keeps
    /// `a.b` as the (non-`Name`) call HEAD with only the real args in `pos`. The
    /// callee is NOT a nameable argument, so the S-NAMEDARGS count is the real-arg
    /// count (`pos.len()`, matching the reference's `len(pos) - 1`) and the message
    /// names the rendered callee (matching the reference's `_render(pos[0])`), not
    /// the internal `@apply` sentinel. The head expression is still walked.
    fn style_walk(&mut self, n: &Expr, lit: &mut Vec<(f64, usize, Span)>) {
        match &n.kind {
            ExprKind::Call { head, pos, named } => {
                match &head.kind {
                    // a direct `head(args)` — the reference's string head.
                    ExprKind::Name(h) => {
                        if h == "sqrt" {
                            self.err_at(
                                n.span,
                                "S-SQRT",
                                "use the √ shorthand for square root: `√x` or `√(…)` \
                                 (must sit directly against a number or `(`)."
                                    .to_string(),
                            );
                        }
                        if !POSITIONAL_OK.contains(&h.as_str()) && pos.len() >= 3 {
                            self.err_at(
                                n.span,
                                "S-NAMEDARGS",
                                format!(
                                    "'{h}' is called with {} positional args — name them \
                                     (`from:`/`via:`/…); argument-order slips are the #1 \
                                     generation bug (§16.2).",
                                    pos.len()
                                ),
                            );
                        }
                    }
                    // a `Field`/computed head — the reference's `@apply` node.
                    // The callee (this `head` expr) is NOT a nameable argument, so
                    // the effective positional count is just the real args (`pos`),
                    // and the message names the rendered callee (not the reference's
                    // internal `@apply` sentinel).
                    _ => {
                        if pos.len() >= 3 {
                            let name = render_expr(head);
                            self.err_at(
                                n.span,
                                "S-NAMEDARGS",
                                format!(
                                    "'{name}' is called with {} positional args — name them \
                                     (`from:`/`via:`/…); argument-order slips are the #1 \
                                     generation bug (§16.2).",
                                    pos.len()
                                ),
                            );
                        }
                        self.style_walk(head, lit);
                    }
                }
                for p in pos {
                    self.style_walk(p, lit);
                }
                for (_, v) in named {
                    self.style_walk(v, lit);
                }
            }
            ExprKind::Num(s) => {
                if let Some(val) = const_num(s) {
                    for &(v, name) in NAMED_VALUES {
                        if (val - v).abs() < 5e-3 {
                            self.err_at(
                                n.span,
                                "S-CONSTS",
                                format!(
                                    "{val} ≈ {name} — use the named constant `{name}` for \
                                     readability (pi/tau/e/phi available)."
                                ),
                            );
                            break;
                        }
                    }
                    let key = (val * 1e6).round() / 1e6;
                    match lit.iter_mut().find(|(k, ..)| *k == key) {
                        Some(e) => e.1 += 1,
                        None => lit.push((key, 1, n.span)),
                    }
                }
            }
            // every other node: recurse into its child expressions (the reference's
            // dataclass-field walk; `expr_children` already excludes a call head).
            _ => {
                let mut kids = Vec::new();
                expr_children(n, &mut kids);
                for k in kids {
                    self.style_walk(k, lit);
                }
            }
        }
    }

    /// `check_where_rest` (checker.py 2643) — W-WHERE-REST. A `where` constraint
    /// that folds to FALSE at the shape's own rest values (param defaults + `let`
    /// bodies) builds, by default, OUTSIDE its declared design space — almost
    /// certainly an authoring bug. Non-foldable predicates (free / measured
    /// geometry) fold to `None` and are skipped; a numeric (non-comparison)
    /// predicate never fires (`0.0 is False` is False in the reference).
    fn check_where_rest(&mut self, body: &[Stmt]) {
        // The rest environment (`_scalar_folder`): param defaults best-effort
        // const-folded, plus every `let` body for lazy resolution.
        let mut env: HashMap<&str, f64> = HashMap::new();
        for st in body {
            if let StmtKind::Param { name, default: Some(d), .. } = &st.kind {
                if let Some(v) = self.const_fold(d) {
                    env.insert(name.as_str(), v);
                }
            }
        }
        let mut lets: HashMap<&str, &Expr> = HashMap::new();
        for st in body {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                lets.insert(name.as_str(), value);
            }
        }
        // The predicate folds on the VALUE LAYER
        // (`_scalar_folder(sd, exact=True)`), so the lint decides a tie as the
        // evaluator does.
        let mut xenv: HashMap<&str, Num> = HashMap::new();
        let exact = true;
        if exact {
            for st in body {
                if let StmtKind::Param { name, default: Some(d), .. } = &st.kind {
                    if let Some(v) = const_fold_x(d) {
                        xenv.insert(name.as_str(), v);
                    }
                }
            }
        }
        for st in body {
            if let StmtKind::Where(e) = &st.kind {
                let seen: HashSet<&str> = HashSet::new();
                let folded = if exact {
                    match scalar_fold_x(e, &xenv, &lets, &seen) {
                        Some(FoldX::Bool(b)) => Some(FoldVal::Bool(b)),
                        _ => None,
                    }
                } else {
                    scalar_fold(e, &env, &lets, &seen)
                };
                if let Some(FoldVal::Bool(false)) = folded {
                    // at the `where` statement, as the reference (`err(..., st)`)
                    self.err_at(
                        st.span,
                        "W-WHERE-REST",
                        "this `where` constraint is FALSE at the declared rest values (the param \
                         defaults) — the shape you build by default sits OUTSIDE its own design \
                         space. Fix the defaults or the constraint. (`where` is a declared \
                         admissible range for the params. A call or a `--params` that breaks it is \
                         E-CONSTR; the defaults still build.)"
                            .to_string(),
                    );
                }
            }
        }
    }

    /// `check_seat_turn` (checker.py) — W-SEAT-TURN. A joint seats its part on a
    /// `pivot`/`frame` that has no `up:`, and the default turns the part by a quarter turn
    /// (AF-138). A bare joint to a Frame is a mount: the part takes the axes of the frame.
    /// With the normal +Z the author expects no turn, but the default `up` is +X, so the +X
    /// of the part points to -Y. Not fired where no seat is made (`on`, `by:`, `travel`, one
    /// axis of a frame) or for another normal, where a turn is the purpose.
    fn check_seat_turn(&mut self, body: &[Stmt]) {
        let mut env: HashMap<&str, f64> = HashMap::new();
        let mut lets: HashMap<&str, &Expr> = HashMap::new();
        let mut named_by: HashMap<&str, &Expr> = HashMap::new();
        for st in body {
            match &st.kind {
                StmtKind::Param { name, default: Some(d), .. } => {
                    if let Some(v) = self.const_fold(d) {
                        env.insert(name, v);
                    }
                }
                StmtKind::Let { name, value, .. } => {
                    lets.insert(name, value);
                    named_by.insert(name, value);
                }
                StmtKind::Named { tag: NamedTag::Anchor, name, value } => {
                    named_by.insert(name, value);
                }
                _ => {}
            }
        }
        for st in body {
            let StmtKind::Joint { name, kind, on: None, to: Some(to), by: None, .. } = &st.kind else {
                continue;
            };
            if kind == "travel" {
                continue;
            }
            let (mut f, mut seen) = (to, HashSet::new());
            while let ExprKind::Name(id) = &f.kind {
                match named_by.get(id.as_str()) {
                    Some(e) if seen.insert(id.as_str()) => f = e,
                    _ => break,
                }
            }
            let ExprKind::Call { head, named, .. } = &f.kind else { continue };
            let ExprKind::Name(head) = &head.kind else { continue };
            let get = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            if !matches!(head.as_str(), "pivot" | "frame") || get("up").is_some() {
                continue;
            }
            let n = if head == "pivot" { get("about") } else { None }.or_else(|| get("normal"));
            let up_z = match n {
                None => head == "pivot",
                Some(e) => matches!(fold_v3(e, &env, &lets), Some([x, y, z]) if x == 0.0 && y == 0.0 && z > 0.0),
            };
            if up_z {
                self.err_at(st.span, "W-SEAT-TURN", format!(
                    "joint '{name}' seats its part on a `{head}` with no `up:`. The default turns \
                     the part by -90° about +Z: its +X points to -Y. To keep the part as it is \
                     built, write `frame(origin: …, normal: (0, 0, 1), up: (0, 1, 0))`, or turn \
                     about a line, `to: axis(…)`. To keep the turn, write `up: (1, 0, 0)`"
                ));
            }
        }
    }

    /// `check_travel_seg` (checker.py 2544) — I-TRAVEL-SEG. A rigid part rides a
    /// `travel` joint whose PATH bends significantly WITHIN the part's own
    /// along-travel (local Z) footprint. A travel joint gives the whole part ONE
    /// frame (point + tangent), so geometry far from the frame origin along the
    /// path cuts curves as a rigid chord and visibly disconnects from the surface
    /// it rides (found live: the conveyor_bend chevrons). The fix is SEGMENTATION
    /// — short pieces, one travel joint each, staggered `t`.
    ///
    /// Deliberately NOT fired: sharp single-vertex corners (an end roller / belt
    /// kink — a rigid piece legitimately pivots there) and anything not statically
    /// readable (a part or path with non-literal numbers → the folders return
    /// `None` and the joint is skipped).
    fn check_travel_seg(&mut self, body: &[Stmt]) {
        // The REST-environment scalar folder (`_scalar_folder`): param defaults
        // const-folded, plus `let` bodies. Shared with W-WHERE-REST.
        let mut env: HashMap<&str, f64> = HashMap::new();
        for st in body {
            if let StmtKind::Param { name, default: Some(d), .. } = &st.kind {
                if let Some(v) = self.const_fold(d) {
                    env.insert(name.as_str(), v);
                }
            }
        }
        let mut lets: HashMap<&str, &Expr> = HashMap::new();
        for st in body {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                lets.insert(name.as_str(), value);
            }
        }
        // The PATH-anchor resolution map is WIDER than the scalar folder's: it
        // also includes `anchor` bindings (checker.py 2560 — `LetStmt | AnchorStmt`),
        // so a path named by an anchor resolves to its defining call.
        let mut path_lets: HashMap<&str, &Expr> = HashMap::new();
        for st in body {
            match &st.kind {
                StmtKind::Let { name, value, .. }
                | StmtKind::Named { tag: NamedTag::Anchor, name, value } => {
                    path_lets.insert(name.as_str(), value);
                }
                _ => {}
            }
        }
        let mut fired: HashSet<(String, String)> = HashSet::new();
        for (jidx, st) in body.iter().enumerate() {
            let StmtKind::Joint { kind, of, to, .. } = &st.kind else {
                continue;
            };
            if kind != "travel" {
                continue;
            }
            let Some(to0) = to else {
                continue;
            };
            // resolve the path anchor to its defining call (chase Name→path_lets).
            let mut pexpr: &Expr = to0;
            let mut seen: HashSet<&str> = HashSet::new();
            let mut terminal_let: Option<&str> = None;
            while let ExprKind::Name(id) = &pexpr.kind {
                let k = id.as_str();
                match path_lets.get(k) {
                    Some(e) if !seen.contains(k) => {
                        seen.insert(k);
                        terminal_let = Some(k);
                        pexpr = e;
                    }
                    _ => break,
                }
            }
            let ExprKind::Call { head, pos, named } = &pexpr.kind else {
                continue;
            };
            let ExprKind::Name(hname) = &head.kind else {
                continue;
            };
            // sample the path into a point list + whether it's a closed loop.
            let (samples, closed): (Vec<[f64; 3]>, bool);
            if hname == "polyline" || hname == "catmull" {
                let Some(Expr { kind: ExprKind::List(items), .. }) = pos.first() else {
                    continue;
                };
                // a point may be a `let`/`anchor`-bound name (the loop-pin idiom).
                let pt = |p: &Expr| -> Option<[f64; 3]> {
                    let mut cur = p;
                    let mut hop = 0;
                    while hop < 8 {
                        if let ExprKind::Name(id) = &cur.kind {
                            if let Some(e) = path_lets.get(id.as_str()) {
                                cur = e;
                                hop += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    fold_v3(cur, &env, &lets)
                };
                let mut pts: Vec<[f64; 3]> = Vec::with_capacity(items.len());
                let mut bad = false;
                for it in items {
                    match pt(it) {
                        Some(p) => pts.push(p),
                        None => {
                            bad = true;
                            break;
                        }
                    }
                }
                if bad || pts.len() < 3 {
                    continue;
                }
                let last = pts[pts.len() - 1];
                closed = (0..3).all(|k| (pts[0][k] - last[k]).abs() < 1e-9);
                samples = if hname == "catmull" {
                    crate::pathmath::catmull_rom(&pts, 10)
                } else {
                    pts
                };
            } else if hname == "arc" {
                let Some(cnode) = pos.first() else {
                    continue;
                };
                let Some(c) = fold_v3(cnode, &env, &lets) else {
                    continue;
                };
                // `aarg(i, name)`: named override, else positional; folded to a scalar.
                let aarg = |i: usize, name: &str| -> Option<f64> {
                    let node = named
                        .iter()
                        .find(|(n, _)| n == name)
                        .map(|(_, e)| e)
                        .or_else(|| pos.get(i))?;
                    scalar_fold(node, &env, &lets, &HashSet::new()).map(fold_num)
                };
                let (r, a0, a1) = (aarg(1, "radius"), aarg(2, "a0"), aarg(3, "a1"));
                let (Some(r), Some(a0), Some(a1)) = (r, a0, a1) else {
                    continue;
                };
                // ARC_STEPS = the `arc` VALUE's own resolution (eval.rs/compile.rs) —
                // this lint must sample the SAME curve the value builds (bug: this
                // used to pass a bare n=48 while the value used steps=24).
                samples = crate::pathmath::arc_points(c, r, a0, a1, crate::pathmath::ARC_STEPS);
                closed = ((a1 - a0).abs() - 2.0 * std::f64::consts::PI).abs() < 1e-6;
            } else {
                continue;
            }
            // the part's static footprint ALONG travel (local Z).
            let ExprKind::Name(part) = &of.kind else {
                continue;
            };
            let pdef_expr = body.iter().find_map(|s| match &s.kind {
                StmtKind::Named { tag: NamedTag::Part, name, value } if name == part => Some(value),
                _ => None,
            });
            let Some(pdef_expr) = pdef_expr else {
                continue;
            };
            let Some((lo, hi)) = static_aabb(body, pdef_expr, &env, &lets, 0) else {
                continue;
            };
            let w = hi[2] - lo[2];
            let (frac, max_turn, path_len) =
                pm_sustained_turn_fraction(&samples, closed, w, TSEG_ANGLE, TSEG_SHARP, 400);
            if path_len < 1e-9 || frac <= TSEG_FRAC {
                continue;
            }
            // identical stamped parts (`part cN` = same let) riding the same path →
            // one lint. The reference keys on `id(pexpr)`; here the terminal path
            // name (or the joint's own index for an inline path) is the faithful
            // stand-in — two joints naming the same path let dedup, inline paths don't.
            let part_id = match &pdef_expr.kind {
                ExprKind::Name(id) => id.clone(),
                _ => part.clone(),
            };
            let path_id = match terminal_let {
                Some(n) => format!("let:{n}"),
                None => format!("inline:{jidx}"),
            };
            if !fired.insert((part_id, path_id)) {
                continue;
            }
            let ang_deg = TSEG_ANGLE * 180.0 / std::f64::consts::PI;
            let worst_deg = max_turn * 180.0 / std::f64::consts::PI;
            self.err_at(
                st.span,
                "I-TRAVEL-SEG",
                format!(
                    "part '{part}' spans {w:.3} ALONG its travel path, but the path's \
                     tangent turns >{ang_deg:.0}° inside that footprint over {frac_pct:.0}% \
                     of its length (worst window {worst_deg:.0}°) — a travel joint gives \
                     the whole part ONE frame, so it cuts those bends as a rigid chord and \
                     visibly disconnects from the surface it rides. Split it into short \
                     segments (each a few % of the path long), one travel joint per segment \
                     with staggered t offsets: the path then draws the shape and the pieces \
                     articulate (belt-cleat idiom). Sharp corners (end rollers) are wrap \
                     points and don't count — rigid pieces pivot there legitimately.",
                    frac_pct = frac * 100.0,
                ),
            );
        }
    }

    /// `check_endless` — E-CONSTR for a `fn` or a shape that needs its own value each time
    /// (AF-118). A use under a closure or an `of` can run zero times, so it can end, and
    /// this does not read it. [`crate::vocab::MAX_NESTED`] stops those that do not.
    fn check_endless(&mut self, stmts: &[Stmt]) {
        self.endless_fns(stmts);
        let mut shapes = Vec::new();
        for st in stmts {
            let StmtKind::Shape { name, body } = &st.kind else { continue };
            self.endless_fns(body);
            let mut uses = HashSet::new();
            for m in body {
                if let StmtKind::Named { tag: NamedTag::Part, value, .. } = &m.kind {
                    needs(value, &mut uses);
                }
            }
            shapes.push((name.as_str(), st.span, uses));
        }
        self.report_endless("shape", shapes);
    }

    fn endless_fns(&mut self, body: &[Stmt]) {
        let mut fns = Vec::new();
        for st in body {
            let StmtKind::Fn { name, params, body, .. } = &st.kind else { continue };
            let mut uses = HashSet::new();
            needs(body, &mut uses);
            // a parameter or a block local with the name hides the `fn`
            let mut hidden: HashSet<String> = params.iter().map(|(p, _)| p.clone()).collect();
            block_names(body, &mut hidden);
            uses.retain(|n| !hidden.contains(n));
            fns.push((name.as_str(), st.span, uses));
        }
        self.report_endless("fn", fns);
    }

    /// Report the first definition of each ring. Each row is a name, its span and the
    /// names that it needs.
    fn report_endless(&mut self, kind: &str, rows: Vec<(&str, Span, HashSet<String>)>) {
        // a later declaration of a name takes its place, as in a Python dict
        let mut at: HashMap<&str, usize> = HashMap::new();
        let mut order: Vec<&str> = Vec::new();
        for (i, (n, ..)) in rows.iter().enumerate() {
            if at.insert(n, i).is_none() {
                order.push(n);
            }
        }
        let reach = |n: &str| {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut todo = vec![n];
            while let Some(m) = todo.pop() {
                for u in &rows[at[m]].2 {
                    if let Some((&u, _)) = at.get_key_value(u.as_str()) {
                        if seen.insert(u) {
                            todo.push(u);
                        }
                    }
                }
            }
            seen
        };
        let mut told: HashSet<&str> = HashSet::new();
        for &n in &order {
            let mine = reach(n);
            if mine.contains(n) && !told.contains(n) {
                told.extend(mine.iter().filter(|m| reach(m).contains(n)));
                self.err_at(rows[at[n]].1, "E-CONSTR", crate::vocab::endless_msg(kind, n));
            }
        }
    }

    /// `check_binding_cycles` (checker.py 3893) — E-CONSTR. All value-producing
    /// bindings share ONE namespace in the evaluator's defmap (§11/§12): `let` /
    /// `part` / `surface`. A reference resolves to the binding of that name
    /// regardless of kind, so a member that references its own name is a
    /// self-cycle — including a `part X` that SHADOWS a `param X` and reads X (the
    /// reference lands on the part, not the param, → eval "cyclic definition").
    /// Detect cycles across all three kinds, not just let↔let. Only the FIRST
    /// cycle is reported (the reference returns after emitting one).
    ///
    /// The Rust diagnostic carries no node, so only the message text (name + kind)
    /// is reproduced; the terminal binding of the cycle names it, matching the
    /// reference's `next(...)` stmt selection for the message wording.
    fn check_binding_cycles(&mut self, body: &[Stmt]) {
        // binds: name -> expr over every let/part/surface, FIRST-insertion order
        // preserved in `order` (which stmt the reference reports keys off it); a
        // later re-binding of the same name overwrites the expr but keeps position
        // (Python dict semantics).
        let mut order: Vec<&str> = Vec::new();
        let mut binds: HashMap<&str, &Expr> = HashMap::new();
        for st in body {
            let (name, expr) = match &st.kind {
                StmtKind::Let { name, value, .. } => (name.as_str(), value),
                StmtKind::Named {
                    tag: NamedTag::Part | NamedTag::Surface,
                    name,
                    value,
                } => (name.as_str(), value),
                // `param n = 2 * k` reads `k`
                StmtKind::Param { name, default: Some(value), .. }
                    if crate::picks::kind_of(st).is_none() =>
                {
                    (name.as_str(), value)
                }
                _ => continue,
            };
            if !binds.contains_key(name) {
                order.push(name);
            }
            binds.insert(name, expr);
        }
        // A param is a leaf input, never an edge target — UNLESS a value binding
        // shadows it; then that name lives in `binds` and its self-edge is caught.
        let params: HashSet<&str> = body
            .iter()
            .filter_map(|st| match &st.kind {
                StmtKind::Param { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        // graph[n] = (refd_names(e) ∩ keys(binds)) − double_sided_names(e), as a
        // deterministic adjacency ordered by `order`. `double_sided front:X back:Y`
        // INTRODUCES X/Y as side-handle binding sites, not references, so they are
        // excluded as out-edges (the `surface X = part.front` binding legitimately
        // points back at the part). `refd_names` excludes a Call's head (parity
        // with the reference's `_names_in`, whose `A.Call.head` is a string, not an
        // `A.Name`), so a head that happens to match a binding is not an edge.
        let mut graph: HashMap<&str, Vec<&str>> = HashMap::new();
        for &n in &order {
            let e = binds[n];
            let mut refs: HashSet<String> = HashSet::new();
            refd_names(e, &mut refs);
            let mut ds_vec: Vec<String> = Vec::new();
            double_sided_names(e, &mut ds_vec);
            let ds: HashSet<String> = ds_vec.into_iter().collect();
            let adj: Vec<&str> = order
                .iter()
                .copied()
                .filter(|m| refs.contains(*m) && !ds.contains(*m))
                .collect();
            graph.insert(n, adj);
        }
        // 3-color DFS (WHITE=0, GRAY=1, BLACK=2); the first back-edge to a GRAY
        // node yields the cycle `[n, m]` — its terminal name is `m`.
        fn dfs<'a>(
            n: &'a str,
            graph: &HashMap<&'a str, Vec<&'a str>>,
            color: &mut HashMap<&'a str, u8>,
        ) -> Option<Vec<&'a str>> {
            color.insert(n, 1);
            for &m in &graph[n] {
                match color[m] {
                    1 => return Some(vec![n, m]),
                    0 => {
                        if let Some(r) = dfs(m, graph, color) {
                            return Some(r);
                        }
                    }
                    _ => {}
                }
            }
            color.insert(n, 2);
            None
        }
        let mut color: HashMap<&str, u8> = order.iter().map(|&n| (n, 0u8)).collect();
        for &n in &order {
            if color[n] != 0 {
                continue;
            }
            let Some(cyc) = dfs(n, &graph, &mut color) else {
                continue;
            };
            let name = *cyc.last().expect("dfs cycle is non-empty");
            // kind word from the FIRST let/part/surface stmt with that name (the
            // reference's `next(...)`).
            let kind = body
                .iter()
                .find_map(|st| match &st.kind {
                    StmtKind::Let { name: nm, .. } if nm == name => Some(("let", st.span)),
                    StmtKind::Named { tag, name: nm, .. } if nm == name => match tag {
                        NamedTag::Part => Some(("part", st.span)),
                        NamedTag::Surface => Some(("surface", st.span)),
                        NamedTag::Anchor => None,
                    },
                    _ => None,
                });
            let Some((kind, at)) = kind else {
                let msg = format!(
                    "param '{name}': its default depends on itself. Give it a value that does not \
                     read '{name}' (§11)"
                );
                return self.err_at(binds[name].span, "E-CONSTR", msg);
            };
            let shadowed_param = params.contains(name)
                && graph.get(name).is_some_and(|adj| adj.contains(&name));
            if shadowed_param {
                // self-reference onto a shadowed param: the actionable fix is to
                // rename, since the param value is now unreachable.
                self.err_at(
at,
                    "E-CONSTR",
                    format!(
                        "`{kind} {name}` shadows `param {name}` and references `{name}`, so it \
                         refers to itself (a cycle) — rename the {kind} (e.g. `{name}_geo`) to \
                         read the param (§11)"
                    ),
                );
            } else {
                self.err_at(
at,
                    "E-CONSTR",
                    format!(
                        "binding cycle through '{name}' — the let/part/surface graph must be \
                         acyclic (§11)"
                    ),
                );
            }
            return;
        }
    }

    /// `check_relation_resolution` (checker.py 2959) — the OVERRIDE-RESOLUTION
    /// core: fans the same-part attach/joint resolution
    /// ([`relations::analyze_shape_relations`]) into three codes.
    ///
    /// - `blocked_attach_errors` → **E-REL-OVERRIDE**: an attach that would
    ///   replace live joint(s) which other joints ride via `on`.
    /// - a dead ATTACH replaced by a later ATTACH → **E-RESEAT** (hard error —
    ///   placement is single-valued); replaced by a later JOINT → **W-REL-OVERRIDE**.
    /// - dead JOINT(s) replaced by a later attach → **W-REL-OVERRIDE**.
    ///
    /// Each diagnostic points at the DEAD statement, where the reader must act. The deferred cycle/ambig/csg/multi-seat/stamp/opaque branches
    /// are not emitted (their analysis fields are not computed).
    fn check_relation_resolution(&mut self, body: &[Stmt], shape: Span) {
        let rel = relations::analyze_shape_relations(body);
        for cyc in &rel.attach_cycles {
            let chain = cyc.join(" -> ");
            self.err_at(
                shape,
                "E-REL-CYCLE",
                format!(
                    "attach ancestry forms a cycle ({chain}) — static membership \
                     must be acyclic."
                ),
            );
        }
        for (part, at, hosts) in &rel.ambiguous_attach_errors {
            self.cur_span = body[*at].span;
            let names = hosts.join(", ");
            self.err(
                "E-REL-AMBIG",
                format!(
                    "attach on '{part}' targets a rebuilt frame derived from multiple \
                     host parts ({names}) — static membership needs one clear parent."
                ),
            );
        }
        for b in &rel.blocked_attach_errors {
            self.cur_span = body[b.at].span;
            let names = b.blocking.join(", ");
            self.err(
                "E-REL-OVERRIDE",
                format!(
                    "attach on '{}' would replace live joint(s) {names} that other \
                     joints ride via `on` — reparent or remove the dependent chain first.",
                    b.part
                ),
            );
        }
        for (part, at, host) in &rel.opaque_attach_warnings {
            self.cur_span = body[*at].span;
            self.err(
                "W-REL-OPAQUE",
                format!(
                    "attach on '{part}' targets a frame rebuilt through an opaque user \
                     function even though it traces back to host '{host}' — membership \
                     will NOT carry through that wrapper. Attach to the host-derived \
                     frame directly or use builtin frame constructors."
                ),
            );
        }
        for ov in &rel.override_warnings {
            self.cur_span = body[ov.at].span;
            match ov.replaced_kind {
                ReplacedKind::Attach => {
                    if ov.overriding_is_attach {
                        self.err(
                            "E-RESEAT",
                            format!(
                                "'{}' is seated twice — a later attach replaces this one \
                                 (placement is single-valued). Keep ONE attach per part; \
                                 to reposition, edit that seat. For N copies of one body, \
                                 stamp them: `grid`/`linear`/`ring`(…, `by:<port>`) `on \
                                 <host> of {{ <body> }}`.",
                                ov.part
                            ),
                        );
                    } else {
                        let jn = ov.overriding_joint_name.as_deref().unwrap_or("");
                        self.err(
                            "W-REL-OVERRIDE",
                            format!(
                                "this attach on '{}' is dead code — the joint '{jn}' below \
                                 replaces it; remove this attach.",
                                ov.part
                            ),
                        );
                    }
                }
                ReplacedKind::Joint => {
                    let names = ov.replaced_joints.join(", ");
                    self.err(
                        "W-REL-OVERRIDE",
                        format!(
                            "this relation is dead code — a later attach on '{}' replaces \
                             joint(s) {names}; remove this relation.",
                            ov.part
                        ),
                    );
                }
            }
        }
        for (part, at) in &rel.csg_host_attaches {
            self.cur_span = body[*at].span;
            self.err(
                "E-REL-CSG",
                format!(
                    "attach on '{part}' selects on a raw CSG expression — that target \
                     takes no placement edge (it won't ride a later attach of its \
                     operands). Bind the CSG to a part first (`part hull = a + b`) and \
                     select on the named part."
                ),
            );
        }
        for (part, at, names) in &rel.multi_seat_joint_errors {
            self.cur_span = body[*at].span;
            self.err(
                "E-RESEAT",
                format!(
                    "'{part}' is seated by more than one `by:` joint ({}) — a part \
                     carries exactly ONE seat; chain extra DOFs with `on <joint>` instead.",
                    names.join(", ")
                ),
            );
        }
        for (part, at, head) in &rel.stamped_attach_warnings {
            self.cur_span = body[*at].span;
            self.err(
                "W-REL-STAMP",
                format!(
                    "'{part}' has a surviving attach (a seated relation) but is also \
                     stamped by `{head}` — a stamp re-emits '{part}' UNSEATED at its \
                     local origin for every copy while the seated original remains, so \
                     you get duplicate/misplaced parts. An attach seat does NOT carry \
                     through a stamp. Model the seat INSIDE the stamped sub-shape \
                     (attach within the `of {{…}}` body), then stamp."
                ),
            );
        }
    }

    /// `suggest_unused_params` (checker.py 1741) — **I-UNUSED-PARAM** (INFO). A
    /// declared `param` that NOTHING in the shape body references is dead: it can
    /// reach neither the geometry nor the rig, so it is a forgotten wire-up (a
    /// value hardcoded where the param should have been read) or leftover. A
    /// "reference" is any `Name` use ANYWHERE in the body OR an `animate <name>`
    /// channel target (a bare string, not a `Name`). Faithful port: build the
    /// `referenced` set with a blanket walk over every body statement
    /// ([`collect_stmt_refs`]), then fire on every param whose name is absent — in
    /// body order (the reference iterates `params`, an insertion-ordered dict).
    /// `suggest_couplings` (checker.py 1785) — **I-COUPLE** (INFO). If several
    /// joints drive structurally-parallel geometry with separate independent DOF
    /// params, suggest coupling them to one driver (§10). Many parallel mechanisms
    /// legitimately stay independent, so this is only a suggestion — never a
    /// warning — and is suppressible (improvements off).
    ///
    /// Faithful port: only SURVIVING joints (`analyze_shape_relations`) that are
    /// UNCOUPLED (a `Dof::Param` with a domain — the reference's `dof_expr is None
    /// AND dof_domain is not None`) and whose `of` is a bare part Name participate.
    /// They group by `(jkind, dof_kind, domain_sig, part_sig)`; any group with ≥2
    /// members fires once, on the first-seen member (body order).
    fn suggest_couplings(&mut self, body: &[Stmt]) {
        let rel = relations::analyze_shape_relations(body);
        // part_sig: each part's RHS structural fingerprint (numbers/names abstracted).
        let part_sig: HashMap<&str, String> = body
            .iter()
            .filter_map(|st| match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, name, value } => {
                    Some((name.as_str(), shape_sig(value)))
                }
                _ => None,
            })
            .collect();
        // group joints by key, preserving first-seen order (mirrors the reference's
        // insertion-ordered dict) so the emitted member set is deterministic.
        // key, the span of the first joint, (joint, DOF) of each joint
        type Group<'a> = (String, Span, Vec<(&'a str, &'a str)>);
        let stated: HashSet<&String> = body
            .iter()
            .filter_map(|st| match &st.kind {
                StmtKind::Rangeset { axes, .. } => Some(axes.iter().map(|a| &a.name)),
                _ => None,
            })
            .flatten()
            .collect();
        let mut groups: Vec<Group> = Vec::new();
        for st in body {
            let StmtKind::Joint { name, kind, of, dof, .. } = &st.kind else {
                continue;
            };
            if !rel.surviving_joint_names.contains(name) {
                continue;
            }
            // uncoupled param with a domain (already coupled, or no independent
            // param to couple → skip).
            let Some(Dof::Param { name: dof_name, kind: dof_kind, domain: Some(dom), .. }) = dof
            else {
                continue;
            };
            // a `rangeset` says with which joints it moves
            if stated.contains(name) || stated.contains(dof_name) {
                continue;
            }
            let ExprKind::Name(of_name) = &of.kind else {
                continue;
            };
            let Some(psig) = part_sig.get(of_name.as_str()) else {
                continue;
            };
            let dkind = dof_kind.as_deref().unwrap_or("");
            let key = format!("{kind}\u{1}{dkind}\u{1}{}\u{1}{psig}", self.domain_sig(dom));
            match groups.iter_mut().find(|(k, ..)| *k == key) {
                Some((.., members)) => members.push((name.as_str(), dof_name.as_str())),
                None => groups.push((key, st.span, vec![(name.as_str(), dof_name.as_str())])),
            }
        }
        for (_, at, members) in &groups {
            if members.len() >= 2 {
                self.cur_span = *at;
                let names = members.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
                let dof = members[0].1;
                self.err(
                    "I-COUPLE",
                    format!(
                        "joints {names} drive structurally-parallel geometry with separate DOF \
                         params. If they should move together, you can COUPLE them to one driver: \
                         `param drive: …` then each joint `-> {dof} = drive` (§10) — one rig knob, \
                         fewer search DOF. (Independent is fine too; suppress with --no-improve.)"
                    ),
                );
            }
        }
    }

    /// `_domain_sig` (checker.py 1816): a hashable fingerprint of a DOF domain — a
    /// range's constant endpoints, or a choice set's sorted constant members.
    fn domain_sig(&self, dom: &Domain) -> String {
        match dom {
            Domain::Range(e) => match self.range_bounds(e, 0) {
                Some((lo, hi)) => format!("range\u{1}{}\u{1}{}", opt_num(lo), opt_num(hi)),
                None => "?".into(),
            },
            Domain::Choice(items) => {
                let mut v: Vec<String> = items
                    .iter()
                    .map(|i| self.const_fold(i).map_or_else(|| "None".into(), fmt_num))
                    .collect();
                v.sort();
                format!("choice\u{1}{}", v.join("\u{2}"))
            }
        }
    }

    fn suggest_unused_params(&mut self, body: &[Stmt]) {
        let params: Vec<(&str, Span)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Param { name, .. } => Some((name.as_str(), s.span)),
                _ => None,
            })
            .collect();
        if params.is_empty() {
            return;
        }
        let mut referenced: HashSet<String> = HashSet::new();
        for st in body {
            collect_stmt_refs(st, &mut referenced);
        }
        // the uses of a pick are replaced by its option, so the elaboration counts them
        let picks = self.pick_shapes.clone();
        for s in picks.iter().filter(|s| *s.shape == *self.in_shape) {
            referenced.extend(s.picks.iter().filter(|p| p.2).map(|p| p.0.clone()));
        }
        for (name, at) in params {
            if !referenced.contains(name) {
                self.err_at(
                    at,
                    "I-UNUSED-PARAM",
                    format!(
                        "param '{name}' is declared but never referenced — it can't \
                         affect the model. Wire it into the geometry/rig (e.g. compute \
                         a coordinate or size from it: `catmull [({name} * cos t, …)]`) \
                         or drop it; a dangling knob usually means a value was hardcoded \
                         that should have read this param (§11). (--no-improve to silence.)"
                    ),
                );
            }
        }
    }

    /// `suggest_structure` (checker.py 1255) — static structure-improving
    /// suggestions derived from the rewrite catalog: repeated parts → a
    /// combinator (**I-ARRAY** ≥3, **I-MIRROR** a reflected pair), a standalone
    /// one-sided flat → maybe `double_sided` (**I-DOUBLE-SIDED**), a hard-cornered
    /// solid → the opt-in chamfer style (**S-BEVEL**, style-gated), and a
    /// duplicated sub-expression → a `let` (**I-LET**).
    ///
    /// Faithful port. Parts are grouped by `exact_sig(strip_move(expr))` in body
    /// order (first-seen order preserved so emission is deterministic); a
    /// same-signature pair with mirror-symmetric outer moves is I-MIRROR, ≥3 is
    /// I-ARRAY. I-LET dedupes longest-signature-first and skips a signature that
    /// is a substring of an already-reported one.
    fn suggest_structure(&mut self, body: &[Stmt]) {
        let parts: Vec<(&str, &Expr, Span)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Named { tag: NamedTag::Part, name, value } => {
                    Some((name.as_str(), value, s.span))
                }
                _ => None,
            })
            .collect();

        // --- I-ARRAY / I-MIRROR: the SAME element (outer `move` stripped) at
        // different placements. First-seen signature order is preserved. ---
        let mut order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, (_, expr, _)) in parts.iter().enumerate() {
            let sig = exact_sig(strip_move(expr));
            groups.entry(sig.clone()).or_insert_with(|| {
                order.push(sig.clone());
                Vec::new()
            });
            groups.get_mut(&sig).expect("just inserted").push(i);
        }
        for sig in &order {
            let members = &groups[sig];
            let names = members
                .iter()
                .map(|&i| parts[i].0)
                .collect::<Vec<_>>()
                .join(", ");
            if members.len() == 2 {
                let v0 = self.outer_move(parts[members[0]].1);
                let v1 = self.outer_move(parts[members[1]].1);
                if let (Some(v0), Some(v1)) = (v0, v1) {
                    if is_mirror(&v0, &v1) {
                        self.err_at(
                            parts[members[1]].2,
                            "I-MIRROR",
                            format!(
                                "parts {names} are a mirror-symmetric pair — you can write \
                                 one and reflect it: `mirror axis:x of {{ … }}` (§9.3). \
                                 (Independent is fine; --no-improve to silence.)"
                            ),
                        );
                    }
                }
            } else if members.len() >= 3 {
                self.err_at(
                    parts[members[0]].2,
                    "I-ARRAY",
                    format!(
                        "parts {names} are structurally identical modulo a transform — a \
                         combinator is more concise and composable: \
                         `radial`/`linear`/`grid`/`place` (§9.1). (Separate named parts \
                         are fine; --no-improve to silence.)"
                    ),
                );
            }
        }

        // --- I-FN: parts that share a BODY and differ only in CONSTANTS ---
        // I-ARRAY (above) matches parts exactly modulo placement, so it sees only
        // duplication an author could have arrayed. The structural twin it cannot see —
        // five telescope stages differing in a radius and a length — is where drift bugs
        // live: the bodies are hand-copied, so a late fix reaches four of five. Re-group
        // the same stripped bodies by HOLE signature; the gates below are what keep this
        // from firing on every assembly built out of boxes.
        let own_fns: Vec<&str> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Fn { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let mut hole_order: Vec<String> = Vec::new();
        let mut hole_groups: HashMap<String, Vec<(usize, Vec<String>)>> = HashMap::new();
        for (i, (_, expr, _)) in parts.iter().enumerate() {
            let mut cols: Vec<String> = Vec::new();
            let sig = hole_sig(strip_move(expr), &mut cols);
            hole_groups.entry(sig.clone()).or_insert_with(|| {
                hole_order.push(sig.clone());
                Vec::new()
            });
            hole_groups.get_mut(&sig).expect("just inserted").push((i, cols));
        }
        for sig in &hole_order {
            let members = &hole_groups[sig];
            if members.len() < 3 {
                continue;
            }
            // An INDEXED SERIES — `segment_0..4`, `stage_1..5` — is the author saying
            // "these are one thing, numbered". Without it the rule collides with every
            // assembly that happens to be built from boxes (a loader arm's boom, palm
            // and finger are not one law written three times), which is most of them.
            let ns: Vec<&str> = members.iter().map(|(i, _)| parts[*i].0).collect();
            let pre = common_prefix(&ns);
            if pre.is_empty()
                || !ns.iter().all(|n| {
                    let rest = &n[pre.len()..];
                    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
                })
            {
                continue;
            }
            // A single primitive is not a BODY: `fn tier(w,d,h) = cube (w,d,h)` factors
            // nothing. Two calls deep is where a shared law starts to exist. (Calls, not
            // parens — `cube ((#,#,#))` has two parens and one call.)
            let first_body = strip_move(parts[members[0].0].1);
            let mut heads: Vec<String> = Vec::new();
            call_heads_of(first_body, &mut heads);
            if heads.len() < 2 {
                continue;
            }
            // …and a body that already CALLS one of this shape's `fn`s has taken the
            // advice; repeating the call per instance is the intended spelling.
            if heads.iter().any(|h| own_fns.contains(&h.as_str())) {
                continue;
            }
            let sigs: Vec<String> =
                members.iter().map(|(i, _)| exact_sig(strip_move(parts[*i].1))).collect();
            if sigs.iter().any(|s| sigs.iter().filter(|x| *x == s).count() >= 3) {
                continue; // ≥3 authored ALIKE — I-ARRAY's case, not this one
            }
            let cols: Vec<&Vec<String>> = members.iter().map(|(_, c)| c).collect();
            let width = cols[0].len();
            if width == 0 || cols.iter().any(|c| c.len() != width) {
                continue; // same holes ⇒ same arity; be safe
            }
            let varying =
                (0..width).filter(|&k| cols.iter().any(|c| c[k] != cols[0][k])).count();
            if varying == 0 {
                continue;
            }
            let names = ns.join(", ");
            let count = members.len();
            let stem = pre.trim_end_matches('_');
            self.err_at(
                parts[members[0].0].2,
                "I-FN",
                format!(
                    "parts {names} are one body written {count}× — they share a \
                     structure and differ in {varying} of {width} values. Bind the body \
                     once (`fn {stem}(…) = …`) and call it per instance (§3.8): the \
                     shared law is stated in one place, so a later fix can't reach some \
                     copies and miss others. (Separate bodies are fine; --no-improve to \
                     silence.)"
                ),
            );
        }

        // --- I-DOUBLE-SIDED / S-BEVEL: per-part ---
        for (name, expr, at) in &parts {
            self.cur_span = *at;
            // a standalone one-sided flat ships back-face-culled; whether the back
            // is seen is a scene question → a suggestion, not a warning.
            let one_sided = self
                .lookup(name)
                .is_some_and(|(_, ty)| ty.sort == SURFACE && ty.has(ONESIDED) && !ty.has(TWOSIDED));
            if one_sided && !self.closed_lathe(expr, 0, &[]) {
                self.err(
                    "I-DOUBLE-SIDED",
                    format!(
                        "part '{name}' is a standalone one-sided flat — it is invisible \
                         from behind (back-face culled). If both faces may be seen, make \
                         it `double_sided front:.. back:..` (§9.5). (One-sided decals are \
                         fine.)"
                    ),
                );
            }
            // style: chamfer hard-cornered primitives (DESIGN.md), opt-in (S-*).
            if has_head(expr, &["cube", "box", "prism"]) && !has_head(expr, &["bevel"]) {
                self.err(
                    "S-BEVEL",
                    format!(
                        "part '{name}' is a hard-cornered solid with no chamfer — the art \
                         direction favours bevelled edges: `… |> bevel <r>` (DESIGN.md)."
                    ),
                );
            }
        }

        // --- I-LET: a non-trivial sub-expression authored verbatim 2+ times ---
        let mut counts: HashMap<String, Vec<&Expr>> = HashMap::new();
        for st in body {
            if let Some(ex) = stmt_expr(st) {
                collect_dups(ex, &mut counts);
            }
        }
        // Longest signature first (a `sorted(key=-len)`); ties broken by the
        // signature text for determinism — no equal-length distinct signature is
        // a substring of another, so the substring dedupe is order-independent.
        let mut entries: Vec<(&String, &Vec<&Expr>)> = counts.iter().collect();
        let size = |sig: &str| sig.chars().count(); // `◌` is one character and three bytes
        entries.sort_by(|a, b| size(b.0).cmp(&size(a.0)).then_with(|| a.0.cmp(b.0)));
        let mut reported: Vec<&str> = Vec::new();
        for (sig, nodes) in entries {
            if nodes.len() >= 2
                && sig.chars().count() >= 16
                && !reported.iter().any(|r| r.contains(sig.as_str()))
            {
                reported.push(sig.as_str());
                // Point at the SECOND occurrence (`checker.py` passes `nodes[1]`):
                // the message carries only the repeat count, so two distinct
                // duplicated sub-expressions with the same count share (code, msg).
                // Their spans differ, so `err_at` keeps them distinct under the
                // point-key dedup — a bare `err` (stale `cur_span`) would collapse
                // them.
                self.err_at(
                    nodes[1].span,
                    "I-LET",
                    format!(
                        "the same sub-expression is authored {}× — bind it once \
                         (`let x = …`) and reuse it: shared definition, anti-drift, and \
                         one value drives every use (§3.8). (--no-improve to silence.)",
                        nodes.len()
                    ),
                );
            }
        }
    }

    /// `suggest_planar_csg` (checker.py 1319) — **I-PLANAR-CSG**. The thin-solid
    /// ring idiom `cyl o h ∖ cyl i h` (two coaxial bare cylinders of equal height,
    /// subtracted) is a flat annular *profile* modelled as a solid — it can't then
    /// be extruded/lofted to a different section. Fires only on the exact idiom
    /// (both bare cyls, equal height signature, differing radius signature, no
    /// transforms) so it never misfires on a genuine 3-D cut.
    fn suggest_planar_csg(&mut self, body: &[Stmt]) {
        // Gather the message pieces first (a `&self` const-fold pass), then emit —
        // avoids borrowing `self` mutably while the AST nodes are held.
        let mut hits: Vec<(Span, String, String, String)> = Vec::new();
        for st in body {
            let Some(ex) = stmt_expr(st) else { continue };
            let mut nodes: Vec<&Expr> = Vec::new();
            all_nodes(ex, &mut nodes);
            for n in nodes {
                let ExprKind::Bin(op, l, r) = &n.kind else { continue };
                if op != "∖" || !is_bare_cyl(l) || !is_bare_cyl(r) {
                    continue;
                }
                let (
                    Expr { kind: ExprKind::Call { pos: lp, .. }, .. },
                    Expr { kind: ExprKind::Call { pos: rp, .. }, .. },
                ) = (l.as_ref(), r.as_ref())
                else {
                    continue;
                };
                let (lo, lh) = (&lp[0], &lp[1]);
                let (ri, rh) = (&rp[0], &rp[1]);
                if exact_sig(lh) != exact_sig(rh) || exact_sig(lo) == exact_sig(ri) {
                    continue;
                }
                // documented idiom: outer ∖ inner; if both radii are constant and
                // reversed (outer < inner) name them the right way round.
                let (mut o, mut i) = (lo, ri);
                if let (Some(a), Some(b)) = (self.const_fold(lo), self.const_fold(ri)) {
                    if a < b {
                        o = ri;
                        i = lo;
                    }
                }
                hits.push((n.span, render_expr(i), render_expr(o), render_expr(lh)));
            }
        }
        for (at, i, o, lh) in hits {
            self.err_at(
                at,
                "I-PLANAR-CSG",
                format!(
                    "`cyl … ∖ cyl …` models a flat ring as a solid — it can't be \
                     re-profiled (extruded/lofted to another section). Prefer the planar \
                     profile: `extrude (annulus {i} {o}) {lh}` (§9.5). (A genuine 3-D cut \
                     is fine; --no-improve to silence.)"
                ),
            );
        }
    }

    /// `suggest_hollow` (checker.py 1735) — **I-HOLLOW**. `outer ∖ inner` of the
    /// SAME primitive kind, with `inner` a concentric (un-moved) inset, hand-rolls
    /// a hollow — `shell t` gives a true even-thickness wall. Fires only when the
    /// subtrahend derefs to the same primitive head, that head is in
    /// [`HOLLOW_PRIMS`], the subtrahend is NOT placed (a moved/rotated/scaled cut
    /// is a genuine notch), and it is NOT the equal-height coaxial `cyl ∖ cyl`
    /// flat-ring idiom (which I-PLANAR-CSG owns).
    ///
    /// A pipe-chain `move`/`rotate` is one way to place the cut off-centre, but
    /// NOT the only way: `box(min, max)` literals can differ per-operand with no
    /// `|> move` in sight (r48 barn_door — a doorway box carved straight into a
    /// wall box, both spelled as bare corner literals). So beyond the pipe-chain
    /// `placed` check, when both operands' AABBs are statically readable
    /// ([`static_aabb`]), this also requires GEOMETRIC concentricity: the inner
    /// AABB's center must match the outer's on every axis, and the inner AABB
    /// must not extend past the outer on any axis (a through-cut is a genuine
    /// notch, not a hollow — it punches a hole, `shell` cannot reproduce it).
    /// Either check failing silences the lint; when the AABB is not statically
    /// readable, the pipe-chain `placed` check is all there is (unchanged).
    fn suggest_hollow(&mut self, body: &[Stmt]) {
        let dm = defmap(body);
        let mut env: HashMap<&str, f64> = HashMap::new();
        for st in body {
            if let StmtKind::Param { name, default: Some(d), .. } = &st.kind {
                if let Some(v) = self.const_fold(d) {
                    env.insert(name.as_str(), v);
                }
            }
        }
        let mut lets: HashMap<&str, &Expr> = HashMap::new();
        for st in body {
            if let StmtKind::Let { name, value, .. } = &st.kind {
                lets.insert(name.as_str(), value);
            }
        }
        const HOLLOW_EPS: f64 = 1e-6;
        let mut hits: Vec<(Span, String)> = Vec::new();
        for st in body {
            let Some(ex) = stmt_expr(st) else { continue };
            let mut nodes: Vec<&Expr> = Vec::new();
            all_nodes(ex, &mut nodes);
            for n in nodes {
                let ExprKind::Bin(op, l, r) = &n.kind else { continue };
                if op != "∖" {
                    continue;
                }
                let (lc, _) = deref_prim(l, &dm);
                let (rc, placed) = deref_prim(r, &dm);
                let (Some(lc), Some(rc)) = (lc, rc) else { continue };
                let (Some(lh), Some(rh)) = (call_head(lc), call_head(rc)) else {
                    continue;
                };
                if lh != rh || !HOLLOW_PRIMS.contains(&lh) || placed {
                    continue;
                }
                // equal-height coaxial cylinders are the flat washer profile.
                if lh == "cyl" {
                    if let (Expr { kind: ExprKind::Call { pos: lp, .. }, .. }, Expr { kind: ExprKind::Call { pos: rp, .. }, .. }) = (lc, rc) {
                        if lp.len() >= 2
                            && rp.len() >= 2
                            && exact_sig(&lp[1]) == exact_sig(&rp[1])
                        {
                            continue;
                        }
                    }
                }
                if let (Some((o_lo, o_hi)), Some((i_lo, i_hi))) = (
                    static_aabb(body, l, &env, &lets, 0),
                    static_aabb(body, r, &env, &lets, 0),
                ) {
                    // through-cut: the inner AABB reaches past the outer on some axis.
                    let through = (0..3).any(|k| {
                        i_lo[k] < o_lo[k] - HOLLOW_EPS || i_hi[k] > o_hi[k] + HOLLOW_EPS
                    });
                    // off-centre: the AABB centers disagree on some axis.
                    let off_centre = (0..3).any(|k| {
                        ((o_lo[k] + o_hi[k]) / 2.0 - (i_lo[k] + i_hi[k]) / 2.0).abs()
                            > HOLLOW_EPS
                    });
                    if through || off_centre {
                        continue;
                    }
                }
                hits.push((n.span, lh.to_string()));
            }
        }
        for (at, lh) in hits {
            self.err_at(
                at,
                "I-HOLLOW",
                format!(
                    "`outer ∖ inner` of two {lh}s hand-rolls a hollow — prefer `<outer> \
                     |> shell t` for a true even-thickness wall (even on angled faces; a \
                     boolean inset is uneven if it differs per axis). (A placed/off-centre \
                     cut is a genuine notch — this only fires on a concentric same-shape \
                     inset; --no-improve to silence.)"
                ),
            );
        }
    }

    /// `suggest_finish_override` (checker.py 1451) — **N-FINISH-OVERRIDE**
    /// (NOTICE). Two `finish` statements with the IDENTICAL target: the later
    /// silently wins, so the earlier has NO effect. Not a defect (you may have
    /// meant to override) and no fix to prescribe — reconcile against intent.
    ///
    /// Faithful port. FinishStmts are grouped by `exact_sig(target)`, preserving
    /// first-seen group order (the reference's py3.7 dict insertion order), and
    /// every stmt EXCEPT the last of each group (`sts[:-1]`) is reported.
    fn suggest_finish_override(&mut self, body: &[Stmt]) {
        let mut order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<(Span, String)>> = HashMap::new();
        let lets = finish_lets(body);
        for st in body {
            let StmtKind::Finish { subject, .. } = &st.kind else { continue };
            for (t, _) in finish_entries(subject, None, &lets).1 {
                let sig = exact_sig(t);
                if !groups.contains_key(&sig) {
                    order.push(sig.clone());
                }
                groups.entry(sig).or_default().push((st.span, render_expr(t)));
            }
        }
        let mut msgs: Vec<(Span, String)> = Vec::new();
        for sig in &order {
            let renders = &groups[sig];
            for dead in &renders[..renders.len().saturating_sub(1)] {
                msgs.push(dead.clone());
            }
        }
        for (at, r) in msgs {
            self.err_at(
                at,
                "N-FINISH-OVERRIDE",
                format!(
                    "`finish {r}` is overridden by a later finish on the same target — \
                     this one has no effect. Did you mean to target two different regions, \
                     or to drop one?"
                ),
            );
        }
    }

    /// `_count_lit` (checker.py 1469): the literal element count of a replication
    /// `Call` — named `count:` if present, else the first positional — folded to
    /// a constant, or `None`.
    fn count_lit(&self, n: &Expr) -> Option<f64> {
        let ExprKind::Call { pos, named, .. } = &n.kind else {
            return None;
        };
        let cn = named_get(named, "count").or_else(|| pos.first());
        cn.and_then(|e| self.const_fold(e))
    }

    /// `_count_of_expr` (checker.py 1475): the literal element count an
    /// expression replicates (a combinator's count, a `place`'d frameset's
    /// count, `grid` rows×cols), following names and peeling pipes; else `None`.
    fn count_of_expr(&self, expr: Option<&Expr>, dm: &HashMap<&str, &Expr>, depth: u32) -> Option<i64> {
        let expr = expr?;
        if depth > 6 {
            return None;
        }
        let (base, _) = peel_pipe(expr);
        // The reference AST FOLDS an `of`/`on` clause into the one `A.Call`, so
        // `linear(count:2) of { bolt }` reads its head there where this port sees a
        // `Clause` wrapping the call. Peel it, or the count is invisible and every
        // count-reading notice (N-MATERIAL-COUNT) silently stops firing on the
        // canonical `of` spelling — which is what the pre-2026-08-12 fixtures, all
        // written with a positional body, hid.
        let base = clause_base(base);
        if let ExprKind::Name(id) = &base.kind {
            if let Some(d) = dm.get(id.as_str()) {
                return self.count_of_expr(Some(d), dm, depth + 1);
            }
        }
        if let Some(h) = call_head(base) {
            if COUNT_HEADS.contains(&h) {
                return self.count_lit(base).map(|c| c as i64);
            }
            if let ExprKind::Call { pos, named, .. } = &base.kind {
                if h == "place" && !pos.is_empty() {
                    return self.count_of_expr(Some(&pos[0]), dm, depth + 1);
                }
                if h == "grid" {
                    let r = named_get(named, "rows").and_then(|e| self.const_fold(e));
                    let c = named_get(named, "cols").and_then(|e| self.const_fold(e));
                    return match (r, c) {
                        (Some(r), Some(c)) => Some((r as i64) * (c as i64)),
                        _ => None,
                    };
                }
            }
        }
        None
    }

    /// `_finish_count_notice` (checker.py 1494) — **N-MATERIAL-COUNT** (NOTICE).
    /// A `finish X with:[…]` list LONGER than X's array (more materials than
    /// copies): the trailing materials are unused. A shorter list cycles
    /// (intentional); equal names each element exactly. Fires only when the
    /// array's count is a literal we can read, and only for a bare-Name target.
    /// Invoked from the `Stmt::Finish` List branch of [`Self::walk_member`],
    /// mirroring the reference's `check_finish` call site (checker.py 4578).
    fn finish_count_notice(&mut self, target: &Expr, n_materials: usize) {
        let ExprKind::Name(id) = &target.kind else {
            return;
        };
        let Some(body) = self.shape_body.clone() else {
            return;
        };
        let dm = defmap(&body);
        let def = dm.get(id.as_str()).copied();
        let Some(count) = self.count_of_expr(def, &dm, 0) else {
            return;
        };
        let n = n_materials as i64;
        if n > count {
            let unused = n - count;
            self.err(
                "N-MATERIAL-COUNT",
                format!(
                    "`finish {id} with:[…]` lists {n} materials but the array has {count} \
                     element(s) — the last {unused} are unused. Did the array shrink, or \
                     the list grow?"
                ),
            );
        }
    }

    /// `suggest_singleton_array` (checker.py 1510) — **N-SINGLETON-ARRAY**
    /// (NOTICE). A replication combinator with a LITERAL `count:1` makes an
    /// 'array' of one — probably a leftover from a parameter sweep or a
    /// copy-paste. A parametric `count:n` is fine; only a literal 1 fires.
    ///
    /// Faithful port: walks every `.expr`-bearing body statement's node tree
    /// (`_walk_nodes`), firing on each `COUNT_HEADS` call whose `_count_lit` is 1.
    fn suggest_singleton_array(&mut self, body: &[Stmt]) {
        let mut hits: Vec<(Span, String)> = Vec::new();
        for st in body {
            let Some(ex) = stmt_expr(st) else { continue };
            let mut nodes: Vec<&Expr> = Vec::new();
            all_nodes(ex, &mut nodes);
            for n in nodes {
                let Some(h) = call_head(n) else { continue };
                if !COUNT_HEADS.contains(&h) {
                    continue;
                }
                if let Some(c) = self.count_lit(n) {
                    if (c - 1.0).abs() < 1e-9 {
                        hits.push((n.span, h.to_string()));
                    }
                }
            }
        }
        for (at, h) in hits {
            self.err_at(
                at,
                "N-SINGLETON-ARRAY",
                format!(
                    "`{h} count:1` replicates ONE copy — an array of one. Drop the `{h}` \
                     and use the element directly, or make the count a param if it's meant \
                     to vary."
                ),
            );
        }
    }

    /// `_const_vec` (checker.py 1624): the constant vector value of a `VecLit`,
    /// or `None` if any component isn't a compile-time constant.
    fn const_vec(&self, e: &Expr) -> Option<Vec<f64>> {
        let ExprKind::Vec(items) = &e.kind else { return None };
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            out.push(self.const_fold(it)?);
        }
        Some(out)
    }

    /// `_outer_move` (checker.py 1607): the constant translation of the outermost
    /// `|> move (…)` in a pipe chain, or `None` (no move / non-constant vector).
    fn outer_move(&self, e: &Expr) -> Option<Vec<f64>> {
        let ExprKind::Pipe(l, r) = &e.kind else { return None };
        if let ExprKind::Call { head, pos, .. } = &r.kind {
            if matches!(&head.kind, ExprKind::Name(n) if n == "move") && !pos.is_empty() {
                if let Some(v) = self.const_vec(&pos[0]) {
                    return Some(v);
                }
            }
        }
        self.outer_move(l)
    }

    /// `suggest_joint_mounts` (checker.py 2854) — **I-MOUNT** (INFO). Two joints
    /// whose targets share a positional-anchor dependency (authored as a
    /// connected/stacked assembly) yet live in separate `of` subtrees: they were
    /// meant to move together but won't. Purely symbolic (shared coordinate
    /// lineage, no geometry), so it runs in the checker without a render — which
    /// is what catches a build param (or an agent) changing a `move` to a literal
    /// and silently disconnecting parts meant to move together. Naming the shared
    /// dependency also points at the fix.
    ///
    /// Faithful port. Body order is preserved (the reference iterates `sd.body`).
    /// `js` is restricted to SURVIVING `hinge`/`slide` joints whose `of` is a bare
    /// Name — `suggest_carry`'s joint set is WIDER (any kind); the two are kept
    /// distinct. `onp` records each surviving joint's `on <name>` parent, and
    /// `rides` walks it transitively so an explicitly-threaded chain is not
    /// second-guessed. The shared set is `(closure(a.to) ∩ closure(b.to)) − {ta,
    /// tb}`, and `via` is its two lexicographically-first members
    /// (`", ".join(sorted(shared)[:2])`).
    fn suggest_joint_mounts(&mut self, body: &[Stmt]) {
        let rel = relations::analyze_shape_relations(body);
        // Surviving hinge/slide joints with a bare-Name `of`, in body order.
        let js: Vec<&Stmt> = body
            .iter()
            .filter(|s| {
                matches!(&s.kind, StmtKind::Joint { name, kind, of, .. }
                    if rel.surviving_joint_names.contains(name)
                        && (kind == "hinge" || kind == "slide")
                        && matches!(&of.kind, ExprKind::Name(_)))
            })
            .collect();
        if js.len() < 2 {
            return;
        }
        // Explicit `on <joint>` parent chain: joint name → parent joint name.
        let mut onp: HashMap<&str, &str> = HashMap::new();
        for s in body {
            if let StmtKind::Joint { name, on: Some(Expr { kind: ExprKind::Name(pid), .. }), .. } = &s.kind {
                if rel.surviving_joint_names.contains(name) {
                    onp.insert(name.as_str(), pid.as_str());
                }
            }
        }
        // `a` nested under `b` via `on` (transitive); cycle-guarded by `seen`.
        let rides = |a: &str, b: &str| -> bool {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut cur = a;
            while onp.contains_key(cur) && !seen.contains(cur) {
                seen.insert(cur);
                cur = onp[cur];
                if cur == b {
                    return true;
                }
            }
            false
        };
        // Per joint: (name, target, subtree(target), closure(to)). `to`-less
        // joints contribute an empty closure (Python's `… if j.to is not None
        // else set()`).
        struct MInfo {
            name: String,
            tgt: String,
            sub: HashSet<String>,
            clo: HashSet<String>,
            at: Span,
        }
        let info: Vec<MInfo> = js
            .iter()
            .map(|s| {
                let (name, of, to) = match &s.kind {
                    StmtKind::Joint { name, of, to, .. } => (name, of, to),
                    _ => unreachable!("js is filtered to Stmt::Joint"),
                };
                let tgt = match &of.kind {
                    ExprKind::Name(id) => id.clone(),
                    _ => unreachable!("js is filtered to a Name `of`"),
                };
                let clo = to.as_ref().map(|e| ref_closure(body, e)).unwrap_or_default();
                let sub = subtree(body, &tgt);
                MInfo { name: name.clone(), tgt, sub, clo, at: s.span }
            })
            .collect();
        for i in 0..info.len() {
            for k in (i + 1)..info.len() {
                let a = &info[i];
                let b = &info[k];
                if b.sub.contains(&a.tgt) || a.sub.contains(&b.tgt) {
                    continue; // already nested one in the other
                }
                if rides(&a.name, &b.name) || rides(&b.name, &a.name) {
                    continue; // explicitly threaded with `on`
                }
                // shared = (ca ∩ cb) − {ta, tb}
                let mut shared: Vec<&String> = a
                    .clo
                    .iter()
                    .filter(|n| b.clo.contains(*n) && *n != &a.tgt && *n != &b.tgt)
                    .collect();
                if shared.is_empty() {
                    continue;
                }
                shared.sort();
                let via = shared
                    .iter()
                    .take(2)
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.err_at(
                    b.at,
                    "I-MOUNT",
                    format!(
                        "joints '{}' (moves '{}') and '{}' (moves '{}') share a \
                         positional dependency (via {via}) but sit in separate subtrees \
                         — they were authored as a connected assembly yet won't move \
                         together. If one rides on the other, thread the upper onto the \
                         lower with `on <lower joint>` (then I-CARRY and --check-rig confirm \
                         the rig).",
                        a.name, a.tgt, b.name, b.tgt
                    ),
                );
            }
        }
    }

    /// `suggest_carry` (checker.py 2908) — **I-CARRY** (INFO). A part (or an
    /// attached shape) depends on a joint's moving target but sits outside the
    /// resolved membership chain, so the rig will not carry it. The joint set here
    /// is WIDER than I-MOUNT's — ANY surviving joint kind with a bare-Name `of`.
    /// `structurally_carried` walks the `attach_parent` seat graph: an x already
    /// inside the target subtree, or whose seat-ancestry reaches it, IS carried
    /// (and a None/empty subject is vacuously carried).
    ///
    /// The reference's `if not js or not ats: if not js: return` guard reduces to
    /// "return only when there are no joints" — the `not ats` disjunct gates
    /// nothing (its only body is the `not js` return), so an ats-less shape still
    /// runs the parts loop.
    fn suggest_carry(&mut self, body: &[Stmt]) {
        let rel = relations::analyze_shape_relations(body);
        let attach_parent = &rel.attach_parent;
        // Surviving joints (ANY kind) with a bare-Name `of`: (name, target).
        let js: Vec<(&str, &str)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Joint { name, of: Expr { kind: ExprKind::Name(tgt), .. }, .. }
                    if rel.surviving_joint_names.contains(name) =>
                {
                    Some((name.as_str(), tgt.as_str()))
                }
                _ => None,
            })
            .collect();
        if js.is_empty() {
            return;
        }
        // Surviving attach statements (by body index).
        let ats: Vec<&Stmt> = body
            .iter()
            .enumerate()
            .filter(|(i, s)| matches!(&s.kind, StmtKind::Attach { .. }) && rel.surviving_attach.contains(i))
            .map(|(_, s)| s)
            .collect();
        let parts: Vec<(&str, &Expr, Span)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Named { tag: NamedTag::Part, name, value } => {
                    Some((name.as_str(), value, s.span))
                }
                _ => None,
            })
            .collect();
        // Is `xname` carried into `sub` — already in it, or its seat-ancestry
        // reaches it? A None/empty subject is vacuously carried. Mirrors the
        // reference walk: `cur = attach_parent.get(cur)` yielding None (a seat
        // with no single host) exits the loop without a hit.
        let structurally_carried = |xname: Option<&str>, sub: &HashSet<String>| -> bool {
            let x = match xname {
                Some(x) if !x.is_empty() => x,
                _ => return true,
            };
            if sub.contains(x) {
                return true;
            }
            let mut cur = x.to_string();
            let mut seen: HashSet<String> = HashSet::new();
            while attach_parent.contains_key(&cur) && !seen.contains(&cur) {
                seen.insert(cur.clone());
                match attach_parent.get(&cur).and_then(Clone::clone) {
                    Some(parent) => {
                        cur = parent;
                        if sub.contains(&cur) {
                            return true;
                        }
                    }
                    None => break,
                }
            }
            false
        };
        for (jname, tgt) in &js {
            let sub = subtree(body, tgt);
            for at in &ats {
                let (subject, to) = match &at.kind {
                    StmtKind::Attach { subject, to, .. } => (subject, to),
                    _ => unreachable!("ats is filtered to Stmt::Attach"),
                };
                let xname = match &subject.kind {
                    ExprKind::Name(id) => Some(id.as_str()),
                    _ => None,
                };
                if structurally_carried(xname, &sub) {
                    continue;
                }
                let tocl = to.as_ref().map(|e| ref_closure(body, e)).unwrap_or_default();
                if tocl.contains(*tgt) {
                    self.err_at(
                        at.span,
                        "I-CARRY",
                        format!(
                            "'{}' is attached onto '{tgt}', which moves under joint \
                             '{jname}', but sits outside the joint's `of` subtree — it \
                             won't move with it. Nest it inside the joint target so the \
                             rig carries it.",
                            xname.unwrap_or("")
                        ),
                    );
                }
            }
            for (pname, pexpr, at) in &parts {
                if structurally_carried(Some(pname), &sub) {
                    continue;
                }
                if ref_closure(body, pexpr).contains(*tgt) {
                    self.err_at(
                        *at,
                        "I-CARRY",
                        format!(
                            "part '{pname}' depends on moving '{tgt}' under joint \
                             '{jname}', but is outside the resolved attach/joint \
                             membership chain — it won't ride with the rig. Express the \
                             relation with `attach`/`joint` instead of coordinates."
                        ),
                    );
                }
            }
        }
    }

    /// `check_instances` (checker.py 1082) — **E-INSTANCE** (error) + **I-INERT**
    /// (info). Validate rigged sub-shape instancing.
    ///
    /// The value path carries rig on the evaluated value, so a piped/blocked stamp
    /// body replicates fine; E-INSTANCE fires only for a form the evaluator can't
    /// run — `map` fed a FrameSet (a stamp call in `pos[0]`), because `map` takes a
    /// count. I-INERT flags a separate thing: an animated driver reaches the
    /// instanced sub-shape but NO coupled joint DOF, so the copies can't move.
    ///
    /// Faithful port. A part whose peeled value is a `STAMP_HEADS` call with an
    /// `of {…}` block is examined; a body that resolves (through rig-preserving
    /// pipes/blocks and transparent wrapper fns) to a rigged local shape or an
    /// imported rigged interface is a jointed instance — anything else is skipped
    /// (`sub is None and iface is None → continue`).
    fn check_instances(&mut self, body: &[Stmt]) {
        let animated: HashSet<String> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Animate { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        for st in body {
            if let StmtKind::Named { tag: NamedTag::Part, name, value } = &st.kind {
                self.cur_span = st.span;
                self.check_stamp(name, value, &animated, &mut HashSet::new(), 0);
            }
        }
    }

    /// `_check_stamp`: [`Self::check_instances`] for one layout and each layout inside it. A
    /// layout in the body of a layout, or in its list, makes instances too.
    fn check_stamp(
        &mut self,
        pname: &str,
        node: &Expr,
        animated: &HashSet<String>,
        said: &mut HashSet<String>,
        depth: u32,
    ) {
        // the stamping call under any pipe or block
        let mut cur = node;
        loop {
            match &cur.kind {
                ExprKind::Pipe(l, _) => cur = l,
                ExprKind::Closure { params, body } if params.is_empty() => cur = &body.result,
                _ => break,
            }
        }
        let (head_call, pos, _named, clauses) = peel_clauses(cur);
        let Some(Expr { kind: ExprKind::Call { head, .. }, .. }) = head_call else { return };
        let ExprKind::Name(head) = &head.kind else { return };
        if depth > 16 || !self.is_stamp_head(head, true) {
            return;
        }
        // the body of the closure, or each entry of the list
        let bodies: Vec<&Expr> = clauses
            .iter()
            .find(|(w, _)| w == "of")
            .map(|(_, a)| match &a.kind {
                ExprKind::Closure { body, .. } => vec![body.result.as_ref()],
                ExprKind::List(items) => items.iter().collect(),
                _ => Vec::new(),
            })
            .unwrap_or_default();
        for of_body in bodies {
            self.check_stamp(pname, of_body, animated, said, depth + 1);
            let Some(ins) = self.instanced_subshape(of_body) else {
                continue; // not a jointed instance → fine
            };

            // E-INSTANCE: `map (place …) of {…}` — a FrameSet where a count is
            // expected (`call.pos[0]` is itself a stamp call).
            if head == "map" {
                if let Some(Expr { kind: ExprKind::Call { head: p0, .. }, .. }) = pos.first() {
                    if let ExprKind::Name(src) = &p0.kind {
                        if self.is_stamp_head(src.as_str(), false) {
                            self.err(
                                "E-INSTANCE",
                                format!(
                                    "part '{pname}': `map` takes a count, not a FrameSet — to \
                                     place rigged copies on `{src}`, write `place ({src} …) of \
                                     {{ i -> {}(…) }}`.",
                                    ins.sname
                                ),
                            );
                        }
                    }
                }
            }

            // I-INERT: an animated driver is passed in, but the sub-shape has no
            // COUPLED joint DOF (`-> dof = expr`) for any arg to reach. The
            // coupled test differs by branch: LOCAL asks its own surviving joints;
            // IMPORTED reads the interface's handle `coupled` bits.
            let coupled = match &ins.sub {
                Some(subbody) => {
                    let srel = relations::analyze_shape_relations(subbody);
                    subbody.iter().any(|m| {
                        matches!(&m.kind, StmtKind::Joint { name, dof: Some(Dof::Coupled { .. }), .. }
                            if srel.surviving_joint_names.contains(name))
                    })
                }
                None => ins
                    .iface
                    .as_ref()
                    .is_some_and(|i| i.handles.iter().any(|h| h.coupled)),
            };
            if coupled || said.contains(&ins.sname) {
                continue;
            }
            if ins
                .named
                .iter()
                .map(|(_, v)| v)
                .chain(ins.pos.iter())
                .any(|v| refs_any(v, animated))
            {
                said.insert(ins.sname.clone());
                self.err(
                    "I-INERT",
                    format!(
                        "part '{pname}': '{}' is driven by an animated param but none of its \
                         joints couple to one (every DOF is independent, `-> dof: kind …`). The \
                         instances won't move — couple a joint with `-> dof = <expr using the \
                         param>`.",
                        ins.sname
                    ),
                );
            } else if head == "chain" && ins.named.is_empty() && ins.pos.is_empty() {
                // a chain links its copies through the DOF of the segment, so a segment
                // with a free DOF makes a straight stack. (A free DOF in another layout is
                // normal: the keys of a keypad wait for the engine.)
                said.insert(ins.sname.clone());
                self.err(
                    "I-INERT",
                    format!(
                        "part '{pname}': this `chain` stacks '{}', and none of its joints couple \
                         to a param (every DOF is independent, `-> dof: kind …`). The chain can't \
                         bend — couple the root joint with `-> dof = <expr using a param>` and \
                         pass that param per copy.",
                        ins.sname
                    ),
                );
            }
        }
    }

    /// `_instanced_subshape` (checker.py 1023) — the rigged sub-shape a stamp body
    /// instances, local OR imported, via [`Self::resolve_shape_call`]. `None` when
    /// the body resolves to no rigged shape (a plain geometry stamp, or a shape
    /// with no surviving joint / not in the rig manifest).
    fn instanced_subshape(&self, of_body: &Expr) -> Option<InstancedSub> {
        let ((alias, name), named, pos) =
            self.resolve_shape_call(of_body, &FnScope::Root, &mut HashSet::new(), None)?;
        match &alias {
            // local sibling
            None => {
                let sub = self.shape_defs.get(&name)?;
                if relations::analyze_shape_relations(sub)
                    .surviving_joint_names
                    .is_empty()
                {
                    return None;
                }
                Some(InstancedSub {
                    sname: name,
                    sub: Some(sub.clone()),
                    iface: None,
                    named,
                    pos,
                })
            }
            // imported member
            Some(a) => {
                let iface = self.module_rigs.get(a)?.get(&name)?;
                Some(InstancedSub {
                    sname: format!("{a}.{name}"),
                    sub: None,
                    iface: Some(iface.clone()),
                    named,
                    pos,
                })
            }
        }
    }

    /// `_rig_interface` (checker.py 896) — the `Rigged` interface of a shape, or
    /// `None` if it is not rigged. Presence in the manifest means rigged (a
    /// surviving joint, or transitively an instanced/mounted rigged sub-shape);
    /// `handles` are the surviving intrinsic DOFs with their coupled bit.
    fn rig_interface(&self, name: &str, body: &[Stmt]) -> Option<RigIface> {
        if !self.shape_rigged(name, body, &mut HashSet::new()) {
            return None;
        }
        let rel = relations::analyze_shape_relations(body);
        let handles = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Joint { name: jn, kind: jkind, dof, .. }
                    if rel.surviving_joint_names.contains(jn) =>
                {
                    let dof_name = match dof {
                        Some(Dof::Coupled { name, .. }) | Some(Dof::Param { name, .. }) => {
                            Some(name.clone())
                        }
                        None => None,
                    };
                    Some(RigHandle {
                        name: dof_name.unwrap_or_else(|| jn.clone()),
                        kind: jkind.clone(),
                        coupled: matches!(dof, Some(Dof::Coupled { .. })),
                        cyclic: self.handle_cyclic(body, jkind, dof),
                    })
                }
                _ => None,
            })
            .collect();
        // The rigged sub-shapes this shape stamps, in statement order, qualified
        // for an import (`checker._rig_interface`, checker.py 913-919).
        let mut instances: Vec<String> = Vec::new();
        for s in body {
            if let StmtKind::Named { tag: NamedTag::Part, value, .. } = &s.kind {
                for r in self.part_subshape_refs(value) {
                    if self.ref_rigged(&r, &mut HashSet::new()) {
                        instances.push(match &r.0 {
                            Some(alias) => format!("{alias}.{}", r.1),
                            None => r.1.clone(),
                        });
                    }
                }
            }
        }
        Some(RigIface { rigged: (), handles, instances })
    }

    /// `_handle_cyclic` (checker.py 920) — is this DOF a free axle rather than a
    /// bounded sweep? A hinge whose ANGLE domain spans exactly one turn. The
    /// domain is the joint's own for an independent DOF, or the driver param's
    /// when the DOF is coupled to a BARE param name.
    fn handle_cyclic(&self, body: &[Stmt], jkind: &str, dof: &Option<Dof>) -> bool {
        if jkind != "hinge" {
            return false;
        }
        let (kind, domain) = match dof {
            Some(Dof::Param { kind, domain, .. }) => (kind.clone(), domain.clone()),
            Some(Dof::Coupled { expr, .. }) => {
                let ExprKind::Name(driver) = &expr.kind else { return false };
                let found = body.iter().find_map(|m| match &m.kind {
                    StmtKind::Param { name, kind, domain, .. } if name == driver => {
                        Some((kind.clone(), domain.clone()))
                    }
                    _ => None,
                });
                match found {
                    Some(p) => p,
                    None => return false,
                }
            }
            None => (None, None),
        };
        if kind.as_deref() != Some("angle") {
            return false;
        }
        let Some(Domain::Range(e)) = domain else { return false };
        let Some((Some(lo), Some(hi))) = self.range_bounds(&e, 0) else { return false };
        ((hi - lo) - 2.0 * std::f64::consts::PI).abs() < 1e-6
    }

    /// `_shape_rigged` (checker.py 944) — is this shape `Rigged`? It owns a
    /// surviving joint, OR (transitively, cycle-guarded by name) instances/mounts
    /// a rigged sub-shape, local or imported.
    fn shape_rigged(&self, name: &str, body: &[Stmt], seen: &mut HashSet<String>) -> bool {
        if !seen.insert(name.to_string()) {
            return false;
        }
        if !relations::analyze_shape_relations(body)
            .surviving_joint_names
            .is_empty()
        {
            return true;
        }
        body.iter().any(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, value, .. } => self
                .part_subshape_refs(value)
                .iter()
                .any(|r| self.ref_rigged(r, seen)),
            _ => false,
        })
    }

    /// `_ref_rigged` (checker.py 990) — does `(alias, name)` resolve to a rigged
    /// shape? Local via `shape_defs` (recurse), imported via the module's surfaced
    /// rig interface.
    fn ref_rigged(&self, r: &(Option<String>, String), seen: &mut HashSet<String>) -> bool {
        match &r.0 {
            None => self
                .shape_defs
                .get(&r.1)
                .is_some_and(|sub| self.shape_rigged(&r.1, sub, seen)),
            Some(a) => self.module_rigs.get(a).is_some_and(|m| m.contains_key(&r.1)),
        }
    }

    /// `_part_subshape_refs` (checker.py 962) — every `(alias, name)` sub-shape a
    /// part instances or mounts: the single `of {block}` body, OR each entry of an
    /// `of [a, b, …]` cycle, OR a direct mount (peeling rig-preserving
    /// transforms). Non-shape entries contribute nothing.
    fn part_subshape_refs(&self, expr: &Expr) -> Vec<(Option<String>, String)> {
        let mut cur = expr;
        while let ExprKind::Pipe(l, _) = &cur.kind {
            cur = l;
        }
        let (head_call, _pos, _named, clauses) = peel_clauses(cur);
        let head = match head_call {
            Some(Expr { kind: ExprKind::Call { head, .. }, .. }) => match &head.kind {
                ExprKind::Name(h) => Some(h.as_str()),
                _ => None,
            },
            _ => None,
        };
        let mut out = Vec::new();
        if let Some(h) = head {
            if self.is_stamp_head(h, false) {
                return self.stamp_body_refs(&clauses);
            }
        }
        if let Some((r, _, _)) =
            self.resolve_shape_call(cur, &FnScope::Root, &mut HashSet::new(), None)
        {
            out.push(r);
        }
        out
    }

    /// `_stamp_body_refs` — the sub-shape of the `of {closure}` body, or of each entry of
    /// an `of [list]`. An entry that is no shape gives nothing.
    fn stamp_body_refs(&self, clauses: &[(String, Expr)]) -> Vec<(Option<String>, String)> {
        let bodies: Vec<&Expr> = clauses
            .iter()
            .filter(|(w, _)| w == "of")
            .flat_map(|(_, a)| match &a.kind {
                ExprKind::Closure { body, .. } => vec![body.result.as_ref()],
                ExprKind::List(items) => items.iter().collect(),
                _ => Vec::new(),
            })
            .collect();
        bodies
            .into_iter()
            .filter_map(|b| self.resolve_shape_call(b, &FnScope::Root, &mut HashSet::new(), None))
            .map(|(r, _, _)| r)
            .collect()
    }

    /// `_stamp_is_rigged` — does a stamp with these clauses copy a rigged sub-shape?
    fn stamp_is_rigged(&self, clauses: &[(String, Expr)]) -> bool {
        self.stamp_body_refs(clauses).iter().any(|r| self.ref_rigged(r, &mut HashSet::new()))
    }

    /// `instancing.resolve_shape_call` (instancing.py 157) — resolve a direct or
    /// transparently wrapped shape call/reference to `((alias, name), named, pos)`.
    /// Transparent wrappers are user/imported fns whose body reduces to another
    /// shape call/reference after peeling rig-preserving pipes/blocks and
    /// substituting the fn params. `scope` threads the fn-lookup context (root
    /// shape-body-local fns / a module's top-level fns); `scope_alias` qualifies a
    /// bare local ref reached inside an imported fn body.
    fn resolve_shape_call(
        &self,
        node: &Expr,
        scope: &FnScope,
        seen: &mut HashSet<(Option<String>, String)>,
        scope_alias: Option<&str>,
    ) -> Option<ResolvedCall> {
        let inner = peel_transforms(node);
        if let ExprKind::Call { head, .. } = &inner.kind {
            // Resolve the call head to a wrapper fn, if any.
            let (key, fnres) = match &head.kind {
                ExprKind::Field(base, fname) if matches!(&base.kind, ExprKind::Name(_)) => {
                    let bid = match &base.kind {
                        ExprKind::Name(b) => b.clone(),
                        _ => unreachable!(),
                    };
                    let key = (Some(bid.clone()), fname.clone());
                    let fnres = self.lookup_import_fn(scope, &bid, fname);
                    (key, fnres)
                }
                ExprKind::Name(h) => {
                    let key = (None, h.clone());
                    let fnres = self.lookup_local_fn(scope, h);
                    (key, fnres)
                }
                _ => ((None, String::new()), None),
            };
            if let Some((params, fbody, next_scope, next_alias)) = fnres {
                if seen.contains(&key) {
                    return None;
                }
                let (named, pos) = call_args(inner);
                let mut env: HashMap<String, Expr> = HashMap::new();
                for (i, p) in params.iter().enumerate() {
                    if let Some((_, v)) = named.iter().find(|(k, _)| k == p) {
                        env.insert(p.clone(), v.clone());
                    } else if i < pos.len() {
                        env.insert(p.clone(), pos[i].clone());
                    }
                }
                let substituted = subst(&fbody, &env, &HashSet::new());
                let mut seen2 = seen.clone();
                seen2.insert(key);
                return self.resolve_shape_call(
                    &substituted,
                    &next_scope,
                    &mut seen2,
                    next_alias.as_deref(),
                );
            }
        }
        if let Some((alias, name)) = shape_ref(inner) {
            let (named, pos) = call_args(inner);
            let alias = alias.or_else(|| scope_alias.map(str::to_string));
            return Some(((alias, name), named, pos));
        }
        None
    }

    /// `_lookup_local_fn` (checker.py 1046) / `_lookup_module_local_fn` (1065) — a
    /// fn declared local to the current scope (the shape body at root, a module's
    /// top level under a module scope). Returns `(params, body, next_scope,
    /// next_alias=None)`.
    #[allow(clippy::type_complexity)]
    fn lookup_local_fn(
        &self,
        scope: &FnScope,
        name: &str,
    ) -> Option<(Vec<String>, Expr, FnScope, Option<String>)> {
        let find = |stmts: &[Stmt]| -> Option<(Vec<String>, Expr)> {
            stmts.iter().find_map(|s| match &s.kind {
                StmtKind::Fn { name: n, params, body, .. } if n == name => {
                    Some((params.iter().map(|(p, _)| p.clone()).collect(), body.clone()))
                }
                _ => None,
            })
        };
        match scope {
            FnScope::Root => {
                let (params, body) = find(self.shape_body.as_deref()?)?;
                Some((params, body, FnScope::Root, None))
            }
            FnScope::Module(m) => {
                let (params, body) = find(&m.nodes)?;
                Some((params, body, FnScope::Module(m.clone()), None))
            }
        }
    }

    /// `_lookup_import_fn` (checker.py 1053) / `_lookup_module_import_fn` (1072) —
    /// a fn exported by an imported module (`module_defs[alias]` at root, a
    /// module's own `imports[alias]` under a module scope). Returns `(params,
    /// body, Module(scope), next_alias=alias)`.
    #[allow(clippy::type_complexity)]
    fn lookup_import_fn(
        &self,
        scope: &FnScope,
        alias: &str,
        name: &str,
    ) -> Option<(Vec<String>, Expr, FnScope, Option<String>)> {
        let module = match scope {
            FnScope::Root => self.module_defs.get(alias).cloned()?,
            FnScope::Module(m) => m.imports.get(alias).cloned()?,
        };
        let (params, body) = module.nodes.iter().find_map(|s| match &s.kind {
            StmtKind::Fn { name: n, params, body, .. } if n == name => {
                Some((params.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), body.clone()))
            }
            _ => None,
        })?;
        Some((params, body, FnScope::Module(module), Some(alias.to_string())))
    }

    /// `check_anim_composition` (checker.py 2316) — W-ANIM-MULTI. Two or more
    /// animated params that each drive a rigid TRANSFORM (`move`/`rotx`/… — not a
    /// joint DOF) are each a per-frame geometry-rebuild channel, and the Blender
    /// renderer composes only ONE per pass; the extra channels silently don't animate.
    /// The GLB export of this crate carries them as node motion (AF-303).
    /// Joints don't have this limit (the rig drives any number at once), so a
    /// channel that IS a joint's own name / DOF name / coupled-DOF driver is
    /// exempt. Fires only at 2+ qualifying transform channels.
    ///
    /// Faithful to the reference three ways that Python↔Rust representation forces
    /// care over (see [`param_rigid_drives`]/[`expr_children`]): a `Call`'s head is
    /// never counted as a referenced name; a fn body descends interprocedurally
    /// only when it has `let`/`fn` locals (Python's `A.Block`, our locals-bearing
    /// `Expr::Closure`); and child enumeration visits every sub-expression variant.
    fn check_anim_composition(&mut self, body: &[Stmt]) {
        // Native (joint) channels: a joint's own name, its DOF name, and — for a
        // coupled DOF — the whole ref-closure of its driving expression.
        let mut joint_chan: HashSet<String> = HashSet::new();
        let mut coupled: HashSet<String> = HashSet::new();
        for s in body {
            if let StmtKind::Joint { name, dof, .. } = &s.kind {
                joint_chan.insert(name.clone());
                if let Some(d) = dof {
                    let dof_name = match d {
                        Dof::Coupled { name, .. } | Dof::Param { name, .. } => name,
                    };
                    joint_chan.insert(dof_name.clone());
                    if let Dof::Coupled { expr, .. } = d {
                        coupled.extend(ref_closure_thru_fns(body, expr, &fnmap(body)));
                    }
                }
            }
        }
        // The animate channels that hand-drive a rigid transform (and aren't a
        // native joint channel), in source order.
        let mut geom: Vec<(&str, Option<&crate::ast::Clip>, Span)> = Vec::new();
        for s in body {
            let StmtKind::Animate { name, clip, .. } = &s.kind else {
                continue;
            };
            if joint_chan.contains(name) || coupled.contains(name) {
                continue; // a native (joint) channel — fine
            }
            let (mv, rot) = param_rigid_drives(body, name);
            if mv || rot {
                geom.push((name, clip.as_ref(), s.span));
            }
        }
        // two lines of two clips never play together
        let both = |a: Option<&crate::ast::Clip>, b: Option<&crate::ast::Clip>| a.is_none() || b.is_none() || a == b;
        let late = (0..geom.len()).find(|&i| geom[..i].iter().any(|t| both(geom[i].1, t.1)));
        if let Some((_, clip, span)) = late.map(|i| geom[i]) {
            geom.retain(|g| both(clip, g.1));
            let names = geom.iter().map(|g| g.0).collect::<Vec<_>>().join(", ");
            self.err_at(
                span,
                "W-ANIM-MULTI",
                format!(
                    "{} animated params ({names}) each drive a rigid transform, not a \
                     joint — a Blender render animates only ONE of them (it rebuilds the \
                     mesh per frame, and two rebuilds can't compose); a GLB export \
                     carries them as node motion. For multi-axis motion drive JOINTS \
                     (hinge/slide about anchors): the rig animates them all at once, in \
                     each target.",
                    geom.len()
                ),
            );
        }
    }

    /// `check_animate` (checker.py 2235) — the per-`animate`-statement channel
    /// checks, in the reference's exact order. Ported EXCEPT the three timebase /
    /// `over`-domain sub-checks (2250–2252, a separate slice): E-DELIM (bad mode)
    /// then, past the sub-checks, a single early-returning ladder — native joint
    /// channel (no diagnostic) / dead overridden joint (W-ANIM-DEAD) / not a param
    /// (E-NAME) / reaches no output (W-ANIM-DEAD) / feeds geometry (E-ANIM) / and
    /// finally the replicated hand-driven rig nudge (W-DETACH for a `move`, else
    /// I-RIG). Each guard `return`s so at most one of these six fires.
    #[allow(clippy::too_many_arguments)]
    fn check_animate(
        &mut self,
        st_name: &str,
        st_mode: Option<&str>,
        st_domain: Option<&Expr>,
        st_period: Option<&Expr>,
        st_rate: Option<&Expr>,
        st_ease: Option<&Expr>,
        body: &[Stmt],
    ) {
        let params: HashSet<&str> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Param { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        // joint channels split by survival: a joint's own name AND its DOF name go
        // to `joint_chan` when the joint survives, else to `dead_joint_chan`.
        let rel = relations::analyze_shape_relations(body);
        let mut joint_chan: HashSet<&str> = HashSet::new();
        let mut dead_joint_chan: HashSet<&str> = HashSet::new();
        for s in body {
            if let StmtKind::Joint { name, dof, .. } = &s.kind {
                let surviving = rel.surviving_joint_names.contains(name);
                let bucket = if surviving { &mut joint_chan } else { &mut dead_joint_chan };
                bucket.insert(name.as_str());
                if let Some(d) = dof {
                    let dof_name = match d {
                        Dof::Coupled { name, .. } | Dof::Param { name, .. } => name.as_str(),
                    };
                    bucket.insert(dof_name);
                }
            }
        }
        // 1. E-DELIM — a mode outside the vocab.
        if let Some(mode) = st_mode {
            if !ANIM_MODES.contains(&mode) {
                self.err(
                    "E-DELIM",
                    format!("animate '{st_name}': mode must be {}", ANIM_MODES.join("/")),
                );
            }
        }
        // 2. the timebase / over-domain / redundant-over sub-checks (run for EVERY
        //    channel, before the joint/param early returns — checker.py 2250-2252).
        self.check_timebase(st_name, st_period, st_rate, st_ease);
        self.check_over_domain(st_name, st_domain, body);
        self.redundant_over(st_name, st_domain, body);
        if !self.check_animate_name(st_name, body, &params, &rel.surviving_joint_names) {
            return;
        }
        if crate::vocab::is_member(st_name) {
            if let Some(why) = self.member_fault(body, st_name) {
                self.err("E-NAME", why);
                return;
            }
        }
        // two lines for one joint or param: the build keeps one of them (AF-478)
        let channel = |name: &str| animate_channel(body, name, &params, &rel.surviving_joint_names);
        let mine = channel(st_name);
        let at = self.cur_span.start;
        let here = body.iter().find_map(|s| match &s.kind {
            StmtKind::Animate { clip, .. } if s.span.start == at => clip.as_ref().map(|c| c.at),
            _ => None,
        });
        let first = body.iter().take_while(|s| s.span.start < at).find(|s| {
            matches!(&s.kind, StmtKind::Animate { name, clip, .. }
                if clip.as_ref().map(|c| c.at) == here && channel(name) == mine)
        });
        if let Some(first) = first {
            let line = self.root_src.as_deref().map(|src| crate::token::byte_to_linecol(src, first.span.start).0);
            self.err("E-ANIM", crate::signatures::second_animate(st_name, &mine, line));
            return;
        }
        // 3. a native joint DOF is a kinematic channel — animatable by default.
        if joint_chan.contains(st_name) || crate::vocab::is_member(st_name) {
            self.check_period_declared(st_name, st_mode, st_domain, st_period, st_rate, body);
            return;
        }
        // 4. a channel on a DEAD (overridden) joint has no effect.
        if dead_joint_chan.contains(st_name) {
            self.err(
                "W-ANIM-DEAD",
                format!(
                    "animate '{st_name}' drives a dead overridden joint relation — the joint \
                     was replaced later, so this channel has no effect."
                ),
            );
            return;
        }
        // 5. neither a param nor a joint DOF — nothing to drive.
        if !params.contains(st_name) {
            self.err(
                "E-NAME",
                format!(
                    "animate '{st_name}' — no such param or joint DOF to drive (declare \
                     `param {st_name}: …` or a joint with that DOF)"
                ),
            );
            return;
        }
        // 6. a param channel that reaches NO output animates nothing — a silent no-op.
        if !anim_reaches_output(body, st_name) {
            self.err(
                "W-ANIM-DEAD",
                format!(
                    "animate '{st_name}' drives nothing — the param is never referenced by a \
                     part, anchor, joint, or transform, so the animation has no visible effect. \
                     Feed it into a transform (rotz/move/scale on a part) or a joint's coupled \
                     DOF (`-> d = {st_name}`)."
                ),
            );
            return;
        }
        self.check_period_declared(st_name, st_mode, st_domain, st_period, st_rate, body);
        // 7. E-ANIM — a runtime channel must feed ONLY rigid transforms, never geometry.
        let tainted = taint_set(body, st_name);
        if let Some(bad) = first_geom_use(body, &tainted, |h| self.head_shadowed(h)) {
            self.err(
                "E-ANIM",
                format!(
                    "animate '{st_name}' — it feeds geometry (`{bad}`), which makes other \
                     triangles when it moves, and a GLB clip holds one mesh. A clip can carry a \
                     transform of a WHOLE part (after its last boolean, weld or bevel: \
                     `(a ∪ b) |> move(…)`), and a size of a primitive, a flat region, an \
                     `extrude` or a `loft` with no such operation over it. Move one of these, \
                     make the piece that moves a part of its own, or leave it an un-animated \
                     build `param` (set at build only)."
                ),
            );
            return;
        }
        // 7b. W-ANIM-MATERIAL — the channel reaches a `texture(...)` leaf.
        if let Some(what) = anim_reaches_texture(body, &tainted) {
            self.err(
                "W-ANIM-MATERIAL",
                format!(
                    "animate '{st_name}' reaches {what} — no realizer \
                     animates a texture, so every export freezes it at the param's \
                     default. Drive an animatable channel (emission, emission_strength, \
                     flow) or a transform instead, or leave the texture static."
                ),
            );
        }
        if anim_reaches_density(body, &tainted) {
            self.err(
                "W-ANIM-MATERIAL",
                format!(
                    "animate '{st_name}' reaches the `density:` of a material — a weight does \
                     not change in a clip, so each export reads it at the param's default. Give \
                     `density:` a value of its own."
                ),
            );
        }
        // 8. a PARAM hand-driving rigid transforms on a REPLICATED assembly wants the
        //    rig: a `move` slides the mount off the body (W-DETACH); a rotation leaves
        //    the attachment unverifiable (I-RIG).
        let (mv, rot) = param_rigid_drives(body, st_name);
        if (mv || rot) && taints_replication(body, &tainted) {
            if mv {
                self.err(
                    "W-DETACH",
                    format!(
                        "animate '{st_name}' translates a replicated assembly (`move`): the \
                         whole limb — including where it seats onto the body — slides with the \
                         channel, so a mounted part detaches. Pivot it about an `anchor` with a \
                         `joint` (hinge) so it rotates in place and stays attached; a `move` \
                         channel is only right for a part that floats free."
                    ),
                );
            } else {
                self.err(
                    "I-RIG",
                    format!(
                        "animate '{st_name}' hand-drives rigid transforms on a replicated \
                         assembly rather than a joint DOF. It renders, but the attachment is \
                         implicit — nothing verifies the limbs stay seated and the rig can't \
                         carry them. Express the motion as a `joint` (hinge/slide) about an \
                         `anchor`; the channel then drives the rig natively (and this notice \
                         goes away)."
                    ),
                );
            }
        }
    }

    /// `_member_shape`: the shape that `left.shoulder` goes into, and the name there. `Err` is the text of
    /// the error for a part that is not there. `Ok(None)` is a shape that the checker cannot see, as for an
    /// array: the build reads the name then.
    fn member_shape<'n>(&self, body: &[Stmt], path: &'n str) -> Result<Option<(Vec<Stmt>, &'n str)>, String> {
        let Some((parts, name)) = path.rsplit_once('.') else { return Ok(None) };
        let mut inner = body.to_vec();
        for part in parts.split('.') {
            let is_part = |s: &Stmt| matches!(&s.kind, StmtKind::Named { tag: NamedTag::Part, name, .. } if name == part);
            if !inner.iter().any(is_part) {
                return Err(crate::vocab::member_no_part(path, part));
            }
            let Some(next) = self.instance_shape_in(&inner, part) else { return Ok(None) };
            inner = next;
        }
        Ok(Some((inner, name)))
    }

    /// `_member_fault`: why `left.shoulder` names no free joint of the shape in the part `left`.
    fn member_fault(&self, body: &[Stmt], path: &str) -> Option<String> {
        let (body, name) = match self.member_shape(body, path) {
            Ok(found) => found?,
            Err(why) => return Some(why),
        };
        let rel = relations::analyze_shape_relations(&body);
        let joints: Vec<(&String, bool)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Joint { name, dof, .. } if rel.surviving_joint_names.contains(name) => {
                    Some((name, matches!(dof, Some(Dof::Coupled { .. }))))
                }
                _ => None,
            })
            .collect();
        match joints.iter().find(|(j, _)| *j == name) {
            Some((_, false)) => None,
            Some((_, true)) => Some(crate::vocab::member_follows(path)),
            None if body.iter().any(|s| matches!(&s.kind, StmtKind::Param { name: n, .. } if n == name)) => {
                Some(crate::vocab::member_param(path))
            }
            None => Some(crate::vocab::member_unknown(path, &joints.into_iter().map(|j| j.0.clone()).collect::<Vec<_>>())),
        }
    }

    /// `_check_animate_name`: which of a joint, a param and a DOF does `animate NAME`
    /// drive (AF-304)? The joint comes first, then the param, then the DOF. Where the name
    /// of a DOF does not give one free joint, E-NAME, and the result is `false`. Where NAME
    /// also names something that the channel does not drive, I-ANIM-NAME says so.
    fn check_animate_name(
        &mut self,
        st_name: &str,
        body: &[Stmt],
        params: &HashSet<&str>,
        surviving: &HashSet<String>,
    ) -> bool {
        // (joint, its DOF name, the params that a coupled DOF follows)
        let joints: Vec<(&str, &str, Option<Vec<&str>>)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Joint { name, dof: Some(d), .. } if surviving.contains(name) => {
                    Some(match d {
                        Dof::Param { name: dn, .. } => (name.as_str(), dn.as_str(), None),
                        Dof::Coupled { name: dn, expr, .. } => {
                            let used = ref_closure_thru_fns(body, expr, &fnmap(body));
                            let follows = body
                                .iter()
                                .filter_map(|p| match &p.kind {
                                    StmtKind::Param { name, .. } if used.contains(name) => {
                                        Some(name.as_str())
                                    }
                                    _ => None,
                                })
                                .collect();
                            (name.as_str(), dn.as_str(), Some(follows))
                        }
                    })
                }
                _ => None,
            })
            .collect();
        // The lines that move these joints: the joint, or what its DOF follows.
        let lines = |js: &[&(&str, &str, Option<Vec<&str>>)]| {
            let mut out: Vec<&str> = Vec::new();
            for (j, _, follows) in js {
                for n in follows.clone().unwrap_or_else(|| vec![j]) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
            out.iter().map(|n| format!("`animate {n}`")).collect::<Vec<_>>().join(" or ")
        };
        let named: Vec<_> = joints.iter().filter(|(_, d, _)| *d == st_name).collect();
        let is_joint = body.iter().any(|s| {
            matches!(&s.kind, StmtKind::Joint { name, .. }
                if name == st_name && surviving.contains(name))
        });
        if is_joint || params.contains(st_name) {
            let kind = if is_joint { "joint" } else { "param" };
            // the param that a DOF follows moves that joint too: nothing is hidden
            let others: Vec<_> = named
                .into_iter()
                .filter(|(j, _, follows)| {
                    *j != st_name
                        && (is_joint || !follows.as_ref().is_some_and(|f| f.contains(&st_name)))
                })
                .collect();
            let mut what: Vec<String> =
                others.iter().map(|(j, ..)| format!("the DOF of the joint `{j}`")).collect();
            if is_joint && params.contains(st_name) {
                what.insert(0, "the param of the same name".into());
            }
            if !what.is_empty() {
                let fix = match lines(&others) {
                    l if l.is_empty() => String::new(),
                    l => format!(" To move that joint, write {l}."),
                };
                self.err(
                    "I-ANIM-NAME",
                    format!(
                        "animate '{st_name}' drives the {kind} '{st_name}', and not {}.{fix}",
                        what.join(" or ")
                    ),
                );
            }
            return true;
        }
        if named.len() > 1 {
            let fix = match lines(&named) {
                l if l.is_empty() => String::new(),
                l => format!(" Name the one to drive: {l}."),
            };
            let all: Vec<String> = named.iter().map(|(j, ..)| format!("`{j}`")).collect();
            self.err(
                "E-NAME",
                format!(
                    "animate '{st_name}' — {} joints have a DOF with this name ({}).{fix}",
                    named.len(),
                    all.join(", ")
                ),
            );
            return false;
        }
        if let Some((j, _, Some(follows))) = named.first() {
            let fix = if follows.is_empty() {
                "follows an expression with no param. Put a `param` in that expression, and \
                 animate the param."
                    .to_string()
            } else {
                let all: Vec<String> = follows.iter().map(|n| format!("`{n}`")).collect();
                format!("follows {}. Drive that param: {}.", all.join(", "), lines(&named))
            };
            self.err(
                "E-NAME",
                format!("animate '{st_name}' — the DOF of the joint `{j}` is coupled: it {fix}"),
            );
            return false;
        }
        true
    }

    /// `_check_timebase` (checker.py 2121) — `period:`/`rate:` set the playback
    /// timebase; `ease:` shapes progress (§9). period and rate are mutually
    /// exclusive (rate = 1/period); both must be a POSITIVE number; `ease:` must
    /// be an Ease value.
    fn check_timebase(
        &mut self,
        st_name: &str,
        period: Option<&Expr>,
        rate: Option<&Expr>,
        ease: Option<&Expr>,
    ) {
        if period.is_some() && rate.is_some() {
            self.err(
                "E-ANIM",
                format!("animate '{st_name}': give period: OR rate:, not both (rate = 1/period)"),
            );
        }
        for (label, node) in [("period", period), ("rate", rate)] {
            let Some(node) = node else { continue };
            let ty = self.infer(node);
            if ty.sort != ANY && !is_numeric(&ty.sort) {
                let unit = if label == "period" { "seconds" } else { "cycles/sec" };
                self.err_at(
                    node.span,
                    "E-SORT",
                    format!(
                        "animate '{st_name}': {label}: must be a number ({unit}), got {}",
                        ty.sort
                    ),
                );
            }
            // A LITERAL or negated-literal only — NOT a general const-fold (matches
            // the reference's `isinstance(node, A.Num)` / `neg` gate; a `let`-bound
            // constant or `1 - 3` is deliberately not caught here).
            let lit = match &node.kind {
                ExprKind::Num(s) => const_num(s),
                ExprKind::Unary(op, inner) if op == "neg" || op == "-" => match &inner.kind {
                    ExprKind::Num(s) => const_num(s).map(|v| -v),
                    _ => None,
                },
                _ => None,
            };
            if let Some(lit) = lit {
                if lit <= 0.0 {
                    self.err_at(
node.span,
                        "E-CONSTR",
                        format!("animate '{st_name}': {label}: must be positive"),
                    );
                }
            }
        }
        if let Some(ease) = ease {
            // An easing word at an Ease position names its curve, not a binding of
            // the same name (RATIFIED by Alex 2026-10-21). With such a binding in
            // scope, W-EASE-WORD names the binding the word does not read. Port of
            // the `checker.py::check_animate` block.
            let words = crate::easing::ease_position_words(ease);
            for w in &words {
                let ExprKind::Name(id) = &w.kind else { continue };
                if let Some((form, _)) = self.lookup(id) {
                    self.err_at(w.span, "W-EASE-WORD", crate::easing::ease_word_msg(id, form));
                }
            }
            self.ease_words = words.iter().map(|w| (w.span.start, w.span.end)).collect();
            let ety = self.infer(ease);
            self.ease_words.clear();
            if ety.sort != ANY && ety.sort != EASE {
                self.err_at(
                    ease.span,
                    "E-SORT",
                    format!(
                        "animate '{st_name}': ease: must be an Ease curve (e.g. sine.inOut, \
                         bezier(…)), got {}",
                        ety.sort
                    ),
                );
            }
        }
    }

    /// `_check_over_domain` (checker.py 2202) — `animate … over <dom>` needs a
    /// RANGE (§3.6). A non-range operand (a vector, a bare scalar) is a loud
    /// E-SORT — without it a 2-vector slips into the manifest as a bogus sub-range.
    fn check_over_domain(&mut self, st_name: &str, domain: Option<&Expr>, body: &[Stmt]) {
        let Some(dom) = domain else { return };
        if let (ExprKind::Range(lo, hi), Some("angle")) =
            (&dom.kind, self.channel_kind(st_name, body).as_deref())
        {
            for e in [lo, hi] {
                self.lint_plain_angle(&format!("`over` of the angle `{st_name}`"), e);
            }
        }
        let dt = self.infer(dom);
        if dt.sort == RANGE || dt.sort == ANY || dt.sort == crate::types::EMPTY {
            return;
        }
        if self.range_bounds(dom, 0).is_some() {
            return; // a bound range whose let-body is a range
        }
        self.err_at(
dom.span,
            "E-SORT",
            format!(
                "animate '{st_name}': `over` needs a range (`lo..hi` or a bound range), got {} \
                 (§3.6)",
                dt.sort
            ),
        );
    }

    /// `_redundant_over` (checker.py 2217) — `over A..B` that merely repeats the
    /// channel's own declared domain is noise (the driver already defaults to it);
    /// suggest dropping it (I-ANIM-OVER). One uniform rule for params AND joints.
    fn redundant_over(&mut self, st_name: &str, domain: Option<&Expr>, body: &[Stmt]) {
        let Some(dom) = domain else { return };
        let Some((lo, hi)) = self.range_bounds(dom, 0) else {
            return;
        };
        let decl = self.channel_domain(st_name, body);
        if let (Some(lo), Some(hi), Some((Some(dlo), Some(dhi)))) = (lo, hi, decl) {
            if (dlo - lo).abs() < 1e-9 && (dhi - hi).abs() < 1e-9 {
                self.err(
                    "I-ANIM-OVER",
                    format!(
                        "animate '{st_name}': `over {lo}..{hi}` repeats the channel's declared \
                         domain — drop `over …` (it defaults to that range; use `over` only to \
                         animate a SUB-range)."
                    ),
                );
            }
        }
    }

    /// `_channel_domain` (checker.py 2149) — the DECLARED `(lo, hi)` domain of an
    /// animate channel `name`: a param's range, or a SURVIVING joint's DOF range
    /// (by joint name or DOF name). `None` if not a constant range.
    fn channel_domain(
        &self,
        name: &str,
        body: &[Stmt],
    ) -> Option<(Option<f64>, Option<f64>)> {
        if crate::vocab::is_member(name) {
            let (inner, joint) = self.member_shape(body, name).ok()??;
            let range = inner.iter().find_map(|s| match &s.kind {
                StmtKind::Joint { name, dof: Some(Dof::Param { domain: Some(Domain::Range(e)), .. }), .. }
                    if name == joint => Some(e),
                _ => None,
            })?;
            // another name of that shape has no value here
            let mut names = HashSet::new();
            refd_names(range, &mut names);
            let plain = names.iter().all(|n| matches!(n.as_str(), "pi" | "tau" | "π" | "τ"));
            return plain.then(|| self.range_bounds(range, 0)).flatten();
        }
        let rel = relations::analyze_shape_relations(body);
        for s in body {
            match &s.kind {
                StmtKind::Param { name: pn, domain: Some(Domain::Range(e)), .. } if pn == name => {
                    if let Some(rb) = self.range_bounds(e, 0) {
                        return Some(rb);
                    }
                }
                StmtKind::Joint {
                    name: jn,
                    dof: Some(Dof::Param { name: dn, domain: Some(Domain::Range(e)), .. }),
                    ..
                } if rel.surviving_joint_names.contains(jn) && (jn == name || dn == name) => {
                    if let Some(rb) = self.range_bounds(e, 0) {
                        return Some(rb);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// `_channel_kind` (checker.py 2482) — the declared sort of an animate
    /// channel `name`: a param's `kind`, or a SURVIVING joint's `dof` kind, by
    /// joint name or DOF name. `None` if `name` names neither.
    fn channel_kind(&self, name: &str, body: &[Stmt]) -> Option<String> {
        if crate::vocab::is_member(name) {
            let (inner, joint) = self.member_shape(body, name).ok()??;
            return inner.iter().find_map(|s| match &s.kind {
                StmtKind::Joint { name, dof: Some(Dof::Param { kind, .. }), .. } if name == joint => kind.clone(),
                _ => None,
            });
        }
        for s in body {
            if let StmtKind::Param { name: pn, kind, .. } = &s.kind {
                if pn == name {
                    return kind.clone();
                }
            }
        }
        let rel = relations::analyze_shape_relations(body);
        for s in body {
            if let StmtKind::Joint { name: jn, dof: Some(Dof::Param { name: dn, kind, .. }), .. } =
                &s.kind
            {
                if rel.surviving_joint_names.contains(jn) && (jn == name || dn == name) {
                    return kind.clone();
                }
            }
        }
        None
    }

    /// `_effective_anim_mode` (checker.py 2517) — the mode a periodless channel
    /// actually RUNS at, mirroring `rigmath::sweep_value`'s default: an explicit
    /// `mode:` wins; else an `angle`-kind channel loops a full turn; else a
    /// bounded-domain channel ping-pongs; else it plays once.
    fn effective_anim_mode(
        &self,
        st_name: &str,
        st_mode: Option<&str>,
        st_domain: Option<&Expr>,
        body: &[Stmt],
    ) -> String {
        if let Some(m) = st_mode {
            return m.to_string();
        }
        if self.channel_kind(st_name, body).as_deref() == Some("angle") {
            return "loop".to_string();
        }
        let dom = match st_domain {
            Some(e) => self.range_bounds(e, 0),
            None => self.channel_domain(st_name, body),
        };
        match dom {
            Some((Some(_), Some(_))) => "pingpong".to_string(),
            _ => "once".to_string(),
        }
    }

    /// `_check_period_declared` (checker.py 2540) — W-ANIM-PERIOD. A `loop`/
    /// `pingpong` channel with no `period:`/`rate:` gets [`DEFAULT_PERIOD`]
    /// seconds per cycle at export — a duration the source program never
    /// stated. A `once` channel plays its domain exactly once regardless of
    /// period (`channel_cycles` returns 1 with no period, for any mode), so a
    /// missing period changes nothing there and this stays silent for it.
    fn check_period_declared(
        &mut self,
        st_name: &str,
        st_mode: Option<&str>,
        st_domain: Option<&Expr>,
        st_period: Option<&Expr>,
        st_rate: Option<&Expr>,
        body: &[Stmt],
    ) {
        if st_period.is_some() || st_rate.is_some() {
            return;
        }
        let mode = self.effective_anim_mode(st_name, st_mode, st_domain, body);
        if mode != "loop" && mode != "pingpong" {
            return;
        }
        self.err(
            "W-ANIM-PERIOD",
            format!(
                "animate '{st_name}' {mode}s with no declared period — export assumes \
                 {DEFAULT_PERIOD} s/cycle (rigmath.DEFAULT_PERIOD), a duration this program \
                 never states. Declare `period: <seconds>` (or `rate: <cycles/sec>`) to \
                 silence this and control the real speed."
            ),
        );
    }

    /// `_moved_by`: what `animate name` moves, each with its text. It is the joint that it names,
    /// or the param and each joint whose DOF follows the param.
    fn moved_by(body: &[Stmt], name: &str) -> Vec<(String, String)> {
        let rel = relations::analyze_shape_relations(body);
        let joints: Vec<(&String, Option<&Dof>)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Joint { name, dof, .. } if rel.surviving_joint_names.contains(name) => {
                    Some((name, dof.as_ref()))
                }
                _ => None,
            })
            .collect();
        let row = |j: &str| (j.to_string(), format!("the joint `{j}`"));
        if crate::vocab::is_member(name) {
            return vec![row(name)];
        }
        if joints.iter().any(|(j, _)| *j == name) {
            return vec![row(name)];
        }
        if body.iter().any(|s| matches!(&s.kind, StmtKind::Param { name: n, .. } if n == name)) {
            let fns = fnmap(body);
            let follows = |dof: &Option<&Dof>| match dof {
                Some(Dof::Coupled { expr, .. }) => ref_closure_thru_fns(body, expr, &fns).contains(name),
                _ => false,
            };
            let mut out = vec![(format!("param {name}"), format!("the param `{name}`"))];
            out.extend(joints.iter().filter(|(_, d)| follows(d)).map(|(j, _)| row(j)));
            return out;
        }
        let has = |dof: &Option<&Dof>| match dof {
            Some(Dof::Coupled { name: d, .. } | Dof::Param { name: d, .. }) => d == name,
            None => false,
        };
        joints.iter().filter(|(_, d)| has(d)).map(|(j, _)| row(j)).collect()
    }

    /// `_rangeset_axis`: the joint or the param that an entry of a `rangeset` names, or the text of the error.
    /// The joint comes first, then the param, then the DOF of one joint, as in `animate`.
    fn rangeset_axis(body: &[Stmt], name: &str) -> Result<String, String> {
        let rel = relations::analyze_shape_relations(body);
        let joints: Vec<(&str, Option<&Dof>)> = (body.iter())
            .filter_map(|s| match &s.kind {
                StmtKind::Joint { name, dof, .. } if rel.surviving_joint_names.contains(name) => {
                    Some((name.as_str(), dof.as_ref()))
                }
                _ => None,
            })
            .collect();
        let params = param_names(body);
        let mut at: Vec<_> = joints.iter().filter(|j| j.0 == name).collect();
        if at.is_empty() && params.contains(&name) {
            return Ok(name.to_string());
        }
        if at.is_empty() {
            let has = |d: &Dof| matches!(d, Dof::Param { name: n, .. } | Dof::Coupled { name: n, .. } if n == name);
            at = joints.iter().filter(|j| j.1.is_some_and(has)).collect();
        }
        match at[..] {
            [] => Err(crate::vocab::rangeset_unknown(name)),
            [(joint, Some(Dof::Coupled { expr, .. }))] => {
                let used = ref_closure_thru_fns(body, expr, &fnmap(body));
                let follows: Vec<&str> = params.into_iter().filter(|p| used.contains(*p)).collect();
                Err(crate::vocab::rangeset_follows(name, joint, &follows))
            }
            [(joint, _)] => Ok(joint.to_string()),
            _ => Err(crate::vocab::rangeset_many(name, &at.iter().map(|j| j.0).collect::<Vec<_>>())),
        }
    }

    /// The entries of a `rangeset`: each names one free axis one time, with a range inside its own.
    fn check_rangeset(&mut self, set: &str, axes: &[crate::ast::RangesetAxis]) {
        let body = self.shape_body.clone().unwrap_or_default();
        let mut seen = HashSet::new();
        for a in axes {
            let at = Span { start: a.at, end: a.at + a.name.len() as u32 };
            if let Some(e) = &a.over {
                let sort = self.infer(e).sort;
                if ![RANGE, ANY, crate::types::EMPTY].contains(&sort.as_str()) && self.range_bounds(e, 0).is_none() {
                    self.err_at(e.span, "E-SORT", crate::vocab::rangeset_sort(&a.name, crate::vocab::RANGESET_OVER, &sort));
                }
            }
            if let Some(e) = &a.value {
                let sort = self.infer(e).sort;
                if ![ANY, crate::types::EMPTY].contains(&sort.as_str()) && !is_numeric(&sort) {
                    self.err_at(e.span, "E-SORT", crate::vocab::rangeset_sort(&a.name, crate::vocab::RANGESET_VALUE, &sort));
                }
            }
            let member = crate::vocab::is_member(&a.name);
            let named = match member {
                true => self.member_fault(&body, &a.name).map_or(Ok(a.name.clone()), Err),
                false => Self::rangeset_axis(&body, &a.name),
            };
            let axis = match named {
                Ok(axis) => axis,
                Err(why) => {
                    self.err_at(at, "E-NAME", why);
                    continue;
                }
            };
            if !seen.insert(axis.clone()) {
                self.err_at(at, "E-ARG", crate::vocab::rangeset_twice(&axis, &a.name));
                continue;
            }
            if self.channel_kind(&axis, &body).as_deref() == Some("angle") {
                let what = format!("`{}` of the set `{set}`", a.name);
                let ends: Vec<&Expr> = match a.over.as_ref().map(|e| &e.kind) {
                    Some(ExprKind::Range(lo, hi)) => vec![lo, hi],
                    _ => a.value.iter().collect(),
                };
                ends.into_iter().for_each(|e| self.lint_plain_angle(&what, e));
            }
            let Some(own) = self.channel_domain(&axis, &body) else {
                // the build has the range of a joint that the checker cannot see
                if a.exprs().next().is_none() && !member {
                    self.err_at(at, "E-ARG", crate::vocab::rangeset_no_range(&a.name));
                }
                continue;
            };
            let (Some(x), Some(y)) = own else { continue };
            let (lo, hi) = (x.min(y), x.max(y));
            let asked = match (&a.over, &a.value) {
                (Some(e), _) => self.range_bounds(e, 0).map_or(vec![], |(a, b)| vec![a, b]),
                (_, Some(e)) => vec![self.const_fold(e)],
                _ => vec![],
            };
            let out = asked.into_iter().flatten().find(|v| !(lo - 1e-9 <= *v && *v <= hi + 1e-9));
            if let Some(v) = out {
                self.err_at(at, "E-ARG", crate::vocab::rangeset_outside(&a.name, &pyg(v), &pyg(lo), &pyg(hi)));
            }
        }
    }

    /// The entries of a `loadout`: each gives one param of the shape one constant of its sort and its domain.
    fn check_loadout(&mut self, set: &str, entries: &[crate::ast::RangesetAxis]) {
        use crate::vocab;
        let body = self.shape_body.clone().unwrap_or_default();
        let params: Vec<(&str, &Stmt)> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Param { name, .. } => Some((name.as_str(), s)),
                _ => None,
            })
            .collect();
        let names: Vec<&str> = params.iter().map(|p| p.0).collect();
        let joint = |n: &str| {
            body.iter().any(|s| match &s.kind {
                StmtKind::Joint { name, dof, .. } => {
                    name == n || matches!(dof, Some(Dof::Param { name, .. } | Dof::Coupled { name, .. }) if name == n)
                }
                _ => false,
            })
        };
        let mut seen: HashSet<&str> = HashSet::new();
        for a in entries {
            let at = Span { start: a.at, end: a.at + a.name.len() as u32 };
            let name = a.name.as_str();
            let param = params.iter().rev().find(|p| p.0 == name).map(|p| p.1);
            match (param, &a.value) {
                _ if crate::anim::is_member(name) => self.err_at(at, "E-NAME", vocab::loadout_member(name)),
                (None, _) => self.err_at(at, "E-NAME", vocab::loadout_unknown(name, &names, joint(name))),
                _ if seen.contains(name) => self.err_at(at, "E-ARG", vocab::loadout_twice(name)),
                (_, None) => self.err_at(at, "E-ARG", vocab::loadout_value(name)),
                (Some(p), Some(e)) => match crate::picks::meta(p) {
                    Some(meta) => {
                        let options = meta["options"].as_array().into_iter().flatten();
                        let options: Vec<&str> = options.filter_map(|o| o.as_str()).collect();
                        let said = crate::ast::text_of(e);
                        if !said.as_deref().is_some_and(|s| options.contains(&s)) {
                            let said = said.as_deref().unwrap_or("this value");
                            self.err_at(e.span, "E-ARG", vocab::loadout_option(name, said, &options));
                        }
                    }
                    None => self.check_loadout_number(set, p, e, &body, &names),
                },
            }
            seen.insert(name);
        }
    }

    fn check_loadout_number(&mut self, set: &str, param: &Stmt, e: &Expr, body: &[Stmt], names: &[&str]) {
        use crate::vocab;
        let StmtKind::Param { name, kind, domain, .. } = &param.kind else { return };
        let kind = kind.as_deref().unwrap_or("").to_lowercase();
        let sort = self.infer(e).sort;
        let number = [ANY, EMPTY, crate::types::BOOL].contains(&sort.as_str()) || is_numeric(&sort);
        let other = || (!number).then(|| vocab::rangeset_sort(name, vocab::RANGESET_VALUE, &sort));
        if let Some(msg) = arg_sort_error("param", name, name, &kind, &sort).or_else(other) {
            self.err_at(e.span, "E-SORT", msg.replace("this argument", "its value here"));
            return;
        }
        let used = ref_closure_thru_fns(body, e, &fnmap(body));
        let reads: Vec<&str> = names.iter().copied().filter(|n| used.contains(*n)).collect();
        if !reads.is_empty() {
            self.err_at(e.span, "E-ARG", vocab::loadout_constant(name, &reads));
            return;
        }
        if kind == "angle" {
            self.lint_plain_angle(&format!("`{name}` of the loadout `{set}`"), e);
        }
        let Some(v) = self.const_fold(e) else { return };
        if is_count_kind(&kind) && ((v - v.round()).abs() > 1e-9 || v < 0.0) {
            self.err_at(e.span, "E-ARG", vocab::loadout_whole(name, &kind, &pyg(v)));
            return;
        }
        match domain {
            Some(Domain::Choice(items)) => {
                let Some(values) = items.iter().map(|i| self.const_fold(i)).collect::<Option<Vec<f64>>>() else { return };
                if !values.contains(&v) {
                    let text = |e: &Expr, v: f64| crate::ast::text_of(e).unwrap_or_else(|| pyg(v));
                    let all: Vec<String> = items.iter().zip(&values).map(|(i, v)| text(i, *v)).collect();
                    let all: Vec<&str> = all.iter().map(String::as_str).collect();
                    self.err_at(e.span, "E-ARG", vocab::loadout_option(name, &text(e, v), &all));
                }
            }
            Some(Domain::Range(r)) => {
                let Some((Some(x), Some(y))) = self.range_bounds(r, 0) else { return };
                let (lo, hi) = (x.min(y), x.max(y));
                if !(lo - 1e-9..=hi + 1e-9).contains(&v) {
                    self.err_at(e.span, "E-ARG", vocab::loadout_outside(name, &pyg(v), &pyg(lo), &pyg(hi)));
                }
            }
            None => {}
        }
    }

    /// `check_clips`: the names of the clips (E-NAME), and a joint that moves in a clip and
    /// outside each clip too (E-ANIM), because a player runs the lines outside under each clip.
    fn check_clips(&mut self, body: &[Stmt]) {
        let mut sets = HashSet::new();
        for s in body {
            if let StmtKind::Rangeset { name, .. } = &s.kind {
                if !sets.insert(name) {
                    self.err_at(s.span, "E-NAME", crate::vocab::rangeset_again(name));
                }
            }
        }
        let mut names = HashSet::new();
        for s in body {
            let StmtKind::Loadout { name, .. } = &s.kind else { continue };
            if crate::vocab::LOADOUT_NAMES.contains(&name.as_str()) {
                self.err_at(s.span, "E-NAME", crate::vocab::loadout_name(name));
            } else if !names.insert(name) {
                self.err_at(s.span, "E-NAME", crate::vocab::loadout_again(name));
            }
        }
        type Row<'a> = (&'a String, Option<&'a crate::ast::Clip>, Span);
        let lines: Vec<Row<'_>> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Animate { name, clip, .. } => Some((name, clip.as_ref(), s.span)),
                _ => None,
            })
            .collect();
        let mut first: HashMap<&str, u32> = HashMap::new();
        // a step with no name is no clip of the shape (`vocab::step_name`)
        for clip in lines.iter().filter_map(|l| l.1).filter(|c| !c.name.contains(' ')) {
            let at = Span { start: clip.at, end: clip.at + 4 };
            if crate::vocab::CLIP_NAMES.contains(&clip.name.as_str()) {
                self.err_at(at, "E-NAME", crate::vocab::clip_name_error(&clip.name));
            }
            if *first.entry(&clip.name).or_insert(clip.at) != clip.at {
                self.err_at(at, "E-NAME", crate::vocab::clip_again(&clip.name));
            }
        }
        let sequences: Vec<(&str, &[crate::ast::Step], Span)> = (body.iter())
            .filter_map(|s| match &s.kind {
                StmtKind::Sequence { name, steps } => Some((name.as_str(), steps.as_slice(), s.span)),
                _ => None,
            })
            .collect();
        let mut taken: HashSet<&str> = first.keys().copied().collect();
        for (name, _, span) in &sequences {
            if crate::vocab::CLIP_NAMES.contains(name) {
                self.err_at(*span, "E-NAME", crate::vocab::clip_name_error(name));
            }
            if !taken.insert(name) {
                self.err_at(*span, "E-NAME", crate::vocab::sequence_again(name));
            }
        }
        for (name, steps, _) in &sequences {
            self.check_steps(body, name, steps, &sequences.iter().map(|s| s.0).collect::<Vec<_>>());
        }
        if first.is_empty() && sequences.is_empty() {
            return;
        }
        let outside: Vec<_> =
            lines.iter().filter(|l| l.1.is_none()).map(|l| (l.0, Self::moved_by(body, l.0))).collect();
        for (name, clip, span) in &lines {
            let Some(clip) = clip.filter(|_| !outside.is_empty()) else { continue };
            let moved = Self::moved_by(body, name);
            let both = outside.iter().find_map(|(other, its)| {
                let same = moved.iter().find(|m| its.iter().any(|i| i.0 == m.0))?;
                Some((other, &same.1))
            });
            if let Some((other, what)) = both {
                self.err_at(*span, "E-ANIM", crate::vocab::clip_and_outside(name, &clip.name, other, what));
            }
        }
    }

    /// `_check_steps`: each step of a sequence is a clip that ends, and no joint jumps from one step
    /// to the next one that moves it (W-ANIM-JUMP).
    fn check_steps(&mut self, body: &[Stmt], sequence: &str, steps: &[crate::ast::Step], sequences: &[&str]) {
        let params: HashSet<&str> = param_names(body).into_iter().collect();
        let joints = relations::analyze_shape_relations(body).surviving_joint_names;
        let lines: Vec<(&str, &Stmt)> = (body.iter())
            .filter_map(|s| match &s.kind {
                StmtKind::Animate { clip: Some(c), .. } => Some((c.name.as_str(), s)),
                _ => None,
            })
            .collect();
        // the channel: its value now, and the step that gave it
        let mut held: HashMap<String, (Option<f64>, usize)> = HashMap::new();
        for (k, step) in steps.iter().enumerate().map(|(i, s)| (i + 1, s)) {
            let at = Span { start: step.at, end: step.at + step.name.len() as u32 };
            let own: Vec<&Stmt> = lines.iter().filter(|l| l.0 == step.name).map(|l| l.1).collect();
            if own.is_empty() {
                if sequences.contains(&step.name.as_str()) {
                    self.err_at(at, "E-ANIM", crate::vocab::sequence_in_sequence(&step.name));
                    continue;
                }
                let mut clips: Vec<&str> = Vec::new();
                for (c, _) in lines.iter().filter(|l| !l.0.contains(' ')) {
                    if !clips.contains(c) {
                        clips.push(c);
                    }
                }
                self.err_at(at, "E-NAME", crate::vocab::no_clip(&step.name, &clips));
                continue;
            }
            let modes: Vec<String> = own.iter().map(|s| self.mode_of(s, body)).collect();
            let ends = own.iter().zip(&modes).filter(|(_, m)| *m == "once").map(|(s, _)| self.cycle_of(s));
            let ends: Vec<Option<f64>> = ends.collect();
            if ends.is_empty() {
                self.err_at(at, "E-ANIM", crate::vocab::step_without_end(&step.name));
                continue;
            }
            let last = ends.into_iter().collect::<Option<Vec<f64>>>().and_then(|e| e.into_iter().reduce(f64::max));
            for (st, mode) in own.iter().zip(&modes) {
                let StmtKind::Animate { name, .. } = &st.kind else { continue };
                let name = animate_channel(body, name, &params, &joints);
                let (start, end) = self.line_ends(st, mode, last, body);
                if let (Some(&(Some(now), k0)), Some(start)) = (held.get(&name), start) {
                    if (now - start).abs() > 1e-6 {
                        let (now, start) = (pyg(now), pyg(start));
                        self.err_at(at, "W-ANIM-JUMP", crate::vocab::sequence_jump(sequence, &name, (k0, &now), k, &start));
                    }
                }
                held.insert(name, (end, k));
            }
        }
    }

    fn mode_of(&self, st: &Stmt, body: &[Stmt]) -> String {
        let StmtKind::Animate { name, mode, domain, .. } = &st.kind else { return String::new() };
        self.effective_anim_mode(name, mode.as_deref(), domain.as_ref(), body)
    }

    /// `_cycle_of`: the seconds of one cycle of a line in a clip that plays one time, or `None` where
    /// they are not constant.
    fn cycle_of(&self, st: &Stmt) -> Option<f64> {
        match &st.kind {
            StmtKind::Animate { period: Some(p), .. } => self.const_fold(p),
            StmtKind::Animate { rate: Some(r), .. } => self.const_fold(r).filter(|r| *r != 0.0).map(|r| 1.0 / r),
            _ => Some(DEFAULT_PERIOD),
        }
    }

    /// `_line_ends`: the first and the last value of a line in a clip of `last` seconds. A value that is
    /// not constant is `None`, and so are both for an `ease:` that can start or end between the two.
    fn line_ends(&self, st: &Stmt, mode: &str, last: Option<f64>, body: &[Stmt]) -> (Option<f64>, Option<f64>) {
        let StmtKind::Animate { name, domain, ease, .. } = &st.kind else { return (None, None) };
        let plain = match ease.as_ref().map(|e| &e.kind) {
            None => true,
            Some(ExprKind::Field(b, view)) => {
                matches!(b.kind, ExprKind::Name(_)) && EASE_VARIANTS.contains(&view.as_str())
            }
            _ => false,
        };
        if !plain {
            return (None, None);
        }
        let range = match domain {
            Some(e) => self.range_bounds(e, 0),
            None => self.channel_domain(name, body),
        };
        let (lo, hi) = range.unwrap_or((None, None));
        if mode == "once" {
            return (lo, hi);
        }
        let laps = last.zip(self.cycle_of(st)).filter(|(t, c)| *t != 0.0 && *c != 0.0).map(|(t, c)| t / c);
        match laps.filter(|l| (l - l.round()).abs() <= 1e-9) {
            None => (lo, None),
            Some(_) => (lo, if mode == "pingpong" { lo } else { hi }),
        }
    }

    /// `check_anim_timebase` (checker.py 2992) — I-ANIM-LCM. Every animate
    /// channel plays inside one shared seamless loop of T = lcm(periods) seconds
    /// (over rationals). Nearly-equal-but-incommensurate periods make T tens of
    /// times the slowest channel, so a GIF / baked GLB clip must span all of T
    /// and each cycle gets very few frames. Fires only when T exceeds 4× the
    /// longest period. Only LITERAL `Num` period:/rate: values count (period wins
    /// over rate; a `> 0` rate is inverted) — never const-folded, matching the
    /// reference's `isinstance(_, A.Num)` gate. INFO-tier (`I-`), not `W-`: a
    /// deliberate slow precession (a non-repeating idle) has no declaration to
    /// distinguish it from a typo'd period, so a `W-` here would have no
    /// zero-lint path short of a blanket ignore (DECISIONS.md, "Zero-lint is an
    /// achievable goal").
    fn check_anim_timebase(&mut self, body: &[Stmt]) {
        // The lines of one clip share a loop, and so do the lines outside. A clip with a `once`
        // line plays one time and needs no common period.
        let mut sets: Vec<(Option<&crate::ast::Clip>, bool, Vec<&Stmt>)> = Vec::new();
        for st in body {
            let StmtKind::Animate { name, mode, domain, clip, .. } = &st.kind else { continue };
            let clip = clip.as_ref();
            let once = clip.is_some()
                && self.effective_anim_mode(name, mode.as_deref(), domain.as_ref(), body) == "once";
            match sets.iter_mut().find(|s| s.0 == clip) {
                Some(s) => {
                    s.1 |= once;
                    s.2.push(st);
                }
                None => sets.push((clip, once, vec![st])),
            }
        }
        for (_, _, lines) in sets.into_iter().filter(|s| !s.1) {
            self.check_timebase_of(&lines);
        }
    }

    fn check_timebase_of(&mut self, lines: &[&Stmt]) {
        // (name, period_seconds) over the qualifying animate stmts, in order.
        let mut chans: Vec<(String, f64)> = Vec::new();
        let mut last = Span::default();
        for st in lines {
            let StmtKind::Animate { name, period, rate, .. } = &st.kind else {
                continue;
            };
            let p = match period {
                Some(Expr { kind: ExprKind::Num(s), .. }) => const_num(s),
                _ => match rate {
                    Some(Expr { kind: ExprKind::Num(s), .. }) => match const_num(s) {
                        Some(r) if r > 0.0 => Some(1.0 / r),
                        _ => None,
                    },
                    _ => None,
                },
            };
            if let Some(p) = p {
                if p > 0.0 {
                    chans.push((name.clone(), p));
                    last = st.span;
                }
            }
        }
        if chans.len() < 2 {
            return;
        }
        // T = lcm(numerators) / gcd(denominators) over each period's rational
        // (Python's `Fraction(p).limit_denominator(1000)`).
        let fr: Vec<(i128, i128)> =
            chans.iter().map(|(_, p)| limit_denominator_1000(*p)).collect();
        let mut num: i128 = 1;
        let mut den: i128 = 0;
        for &(n, d) in &fr {
            num = lcm_i128(num, n);
            den = gcd_i128(den, d);
        }
        let loop_secs = num as f64 / (if den == 0 { 1 } else { den }) as f64;
        let longest = chans.iter().map(|(_, p)| *p).fold(f64::MIN, f64::max);
        if loop_secs <= 4.0 * longest + 1e-9 {
            return;
        }
        // suggestion: keep the longest period, snap the rest to it over powers of
        // two (divisor chain L, L/2, L/4 … always gives T = L).
        let mut suggested: Vec<(String, f64)> = Vec::new();
        for (nm, p) in &chans {
            if (p - longest).abs() < 1e-9 {
                suggested.push((nm.clone(), longest));
            } else {
                let halvings = (longest / p).log2().round().max(0.0) as i32;
                suggested.push((nm.clone(), longest / 2f64.powi(halvings)));
            }
        }
        let stext = suggested
            .iter()
            .map(|(nm, q)| format!("{nm}: {}", pyg(*q)))
            .collect::<Vec<_>>()
            .join(", ");
        let plist = chans
            .iter()
            .map(|(_, p)| pyg(*p))
            .collect::<Vec<_>>()
            .join(", ");
        self.err_at(
            last,
            "I-ANIM-LCM",
            format!(
                "periods ({plist}) only complete whole cycles together every {} s \
                 (their lcm) — {:.0}× the longest channel. A seamless loop (GIF / \
                 exported GLB clip) must span all of it, so each cycle gets very few \
                 frames. Was this a deliberate slow idle (a non-repeating \
                 precession)? If not, make every period a clean divisor of the \
                 longest, e.g. {stext} (loop = {} s). (--no-improve to silence.)",
                pyg(loop_secs),
                loop_secs / longest,
                pyg(longest),
            ),
        );
    }

    /// `check_dof_units` (checker.py 1134) — the dof-unit-consistency rows.
    /// - `hinge` (E-DOF, SEMANTIC): a rotation DOF whose numeric kind is an
    ///   ABSOLUTE translation (`distance`/`length`) is a proven unit conflict.
    ///   An unprovable kind (unset, unitless, opaque expression) passes — only a
    ///   proven conflict errors.
    /// - `slide`/`travel` (W-DOF-UNITS, WARNING): units-by-sort. A `ratio` DOF is
    ///   a FRACTION of its rail (`decide_units` → fraction), `distance`/`length`
    ///   ABSOLUTE units along it — both decide cleanly. Otherwise the shared
    ///   decider (`aitna.units.decide_units`, so the warning and the evaluator can
    ///   never disagree) returns kind = None (undecidable driver → warn, building
    ///   with the historic default) or a typed-but-railless kind (warn, no rail
    ///   units).
    fn check_dof_units(&mut self, body: &[Stmt]) {
        for st in body {
            let StmtKind::Joint { name, kind: jkind, dof, .. } = &st.kind else {
                continue;
            };
            // Anchor this joint's DOF diagnostics at its own statement — two
            // like-kind joints share the W-DOF-UNITS message, so without a
            // per-joint span the dedup would collapse them (reference points
            // each at its joint node).
            self.cur_span = st.span;
            // the DOF kind: an explicit `param`-form kind, else the coupled
            // expression's resolved kind (`dof_expr_kind`) — mirrors the shared
            // `k = dof_kind or dof_expr_kind(...)` the reference decider reads.
            // dof_kind (explicit `param`-form kind) + dof_expr (coupled RHS) —
            // the RAW pair `units::decide_units`/`units::dof_expr_kind` want,
            // mirroring `checker.py`'s `st.dof_kind` / `st.dof_expr` fields
            // exactly (no pre-resolution here — that's what `crate::units` is
            // single-sourced to do, Python and Rust alike).
            let (dof_kind, dof_expr) = match dof {
                Some(Dof::Param { kind, .. }) => (kind.clone(), None),
                Some(Dof::Coupled { expr, .. }) => (None, Some(expr)),
                None => (None, None),
            };
            if jkind == "hinge" {
                // hinge reads its kind the SAME way Python's `check_dof_units`
                // does (`st.dof_kind or units.dof_expr_kind(...)`) — straight
                // off `crate::units`, not a local re-derivation.
                let k = dof_kind
                    .clone()
                    .or_else(|| {
                        let outside: units::Outside = &|a, n| self.outside_kind(a, n);
                        units::dof_expr_kind(body, dof_expr, units::Names { outside, turns: true }, 0)
                    });
                if let Some(k) = &k {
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
                continue;
            }
            if jkind != "slide" && jkind != "travel" {
                continue;
            }
            if dof_kind.as_deref().is_some_and(|k| param_kind_sort_opt(k).is_none()) {
                continue; // an error of its own (`check_joint`)
            }
            let (units, kind) = units::decide_units(
                jkind,
                dof_kind.as_deref(),
                dof_expr,
                body,
                &|a, n| self.outside_kind(a, n),
            );
            match kind {
                None => {
                    let default = if units == "absolute" {
                        "absolute units"
                    } else {
                        "a fraction of the path"
                    };
                    self.err(
                        "W-DOF-UNITS",
                        format!(
                            "can't tell whether this {jkind}'s DOF is a FRACTION of its rail \
                             or an ABSOLUTE distance — building with the default ({default}). \
                             Type the driver to say what you mean: a `ratio` param/DOF = \
                             fraction of the rail (0→1 = the whole extent), a `distance` one = \
                             units along it (scale a ratio by a typed length for a proportional \
                             stroke: `-> s = extend * stroke_len`)."
                        ),
                    );
                }
                Some(kind)
                    if kind != "ratio" && kind != "distance" && kind != "length" =>
                {
                    // typed but railless (kind not in RATIO_KINDS + ABS_KINDS).
                    self.err(
                        "W-DOF-UNITS",
                        format!(
                            "a {jkind} DOF typed `{kind}` has no rail units — use `ratio` \
                             (fraction of the rail) or `distance` (absolute units along it); \
                             building with the default ({units})."
                        ),
                    );
                }
                Some(_) => {}
            }
        }
    }

    /// Pre-bind the name(s) a shape member introduces (`check_shape`'s first
    /// pass): the member name at a coarse type, plus a joint's DOF name.
    /// Binding-name shadow nudges (`_flag_binding_shadows`, minus the hard
    /// reserved-word check and the `I-LABEL-NAME` info row — other rows). Applied
    /// at every author binding site (`kind` labels it in the message): shape
    /// members, joint DOFs, fn/closure args, block locals. A `fn`/`shape` named
    /// after a built-in operator is refused (`E-SHADOW-HEAD`, an error, so it also
    /// fires in an imported module and reaches the importer as `E-IMPORT`). A name
    /// that shadows a constant (`W-NAME-CONST`) or the block-result keyword
    /// (`W-RESULT-NAME`) wins in scope, so the built-in no longer means what a
    /// reader expects there. Imported modules are skipped for the warnings in the
    /// reference (a library's names aren't the author's to rename); Rust drops
    /// sub-module warnings at the import boundary already, so no flag is needed.
    fn flag_binding_shadows(&mut self, name: &str, kind: &str) {
        if name.is_empty() {
            return;
        }
        // E-SHADOW-HEAD (RATIFIED by Alex, 2026-10-21): a CALLABLE binding may not
        // take the name of a built-in head. The declaration forms are a `fn` (a call
        // runs it) and a `shape` (a call instances it); the value forms are refused
        // where the value is known (`let_fn_shadow`, `fn_arg_shadow`,
        // `closure_arg_shadow`). A part/let/param/anchor is not callable and keeps
        // the name. Port of `checker.py::_shadow_head`.
        if matches!(kind, "fn" | "shape") && OPERATOR_HEADS.contains(&name) {
            self.err("E-SHADOW-HEAD", shadow_head_msg(kind, name));
        }
        if CONSTS.contains(&name) || BOOLS.contains(&name) {
            self.err(
                "W-NAME-CONST",
                format!(
                    "{kind} '{name}' shadows the built-in constant `{name}` — the \
                     declaration wins everywhere in scope, so `{name}` no longer means \
                     the constant here. Rename it (readers and pasted expressions expect \
                     `{name}` to be the builtin)."
                ),
            );
        }
        if name == "result" {
            self.err(
                "W-RESULT-NAME",
                "'result' is the block-result keyword inside `{}` bodies — inside a \
                 fn/closure the keyword shadows a binding of this name, so `result` no \
                 longer means it there; rename it (e.g. `out`, or name what it is)."
                    .into(),
            );
        }
        // I-LABEL-NAME (`flag_label_name`, checker.py 797, call site 832): a binding
        // named a conventional argument label reads as that label next to colon-named
        // calls (`cyl radius:…`). A colon label sits in a different grammar slot, so
        // it never collides in resolution — pure readability, hence info not warning.
        if ARG_LABELS.contains(&name) {
            self.err(
                "I-LABEL-NAME",
                format!(
                    "'{name}' is a conventional argument label (e.g. `…{name}:…`) — using it \
                     as a binding name reads as that label even where it's legal; rename it \
                     (e.g. `{name}_value`, or name what it is)."
                ),
            );
        }
    }

    /// Is `x` a fn VALUE — a name bound to a `fn`, or to a `let` whose value is
    /// one (transitively)? Port of `checker.py::_fn_valued`; the depth bound
    /// plays the part of the reference's `seen` set on a `let` cycle.
    fn fn_valued(&self, x: &Expr, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        let ExprKind::Name(id) = &x.kind else { return false };
        match self.lookup(id) {
            Some(("fn", _)) => true,
            Some(("let", _)) => {
                let ex = self
                    .block_lets
                    .iter()
                    .rev()
                    .find_map(|f| f.get(id).cloned())
                    .or_else(|| self.resolve_let_expr(id));
                ex.is_some_and(|e| self.fn_valued(&e, depth + 1))
            }
            _ => false,
        }
    }

    /// E-SHADOW-HEAD on a `let <head> = <fn>`: the let holds a fn, so it is
    /// callable. Port of `checker.py::_let_fn_shadow`.
    fn let_fn_shadow(&mut self, name: &str, value: &Expr) {
        if OPERATOR_HEADS.contains(&name) && self.fn_valued(value, 0) {
            self.err("E-SHADOW-HEAD", shadow_head_msg("let", name));
        }
    }

    /// The parameter names of the `fn` a call `name(…)` resolves to: a block-local
    /// fn first, then the current shape body, then file scope
    /// (`checker.py::_fn_stmt`).
    fn fn_params(&self, name: &str) -> Option<FnSig> {
        if let Some(ps) = self.block_fns.iter().rev().find_map(|f| f.get(name)) {
            return Some(ps.clone());
        }
        let in_body = self.shape_body.as_ref().and_then(|b| {
            b.iter().find_map(|st| match &st.kind {
                StmtKind::Fn { name: n, params, defaults, .. } if n == name => {
                    Some(FnSig::of(params, defaults))
                }
                _ => None,
            })
        });
        in_body.or_else(|| self.top_fns.get(name).cloned())
    }

    /// The value of `let member = …` at the top of the imported file `alias`.
    fn module_let(&self, alias: &str, member: &str) -> Option<&Expr> {
        self.module_defs.get(alias)?.nodes.iter().find_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. } if name == member => Some(value),
            _ => None,
        })
    }

    /// The `fn` that an import alias exports under `member`.
    fn module_fn(&self, alias: &str, member: &str) -> Option<FnSig> {
        self.module_defs.get(alias)?.nodes.iter().find_map(|s| match &s.kind {
            StmtKind::Fn { name, params, defaults, .. } if name == member => {
                Some(FnSig::of(params, defaults))
            }
            _ => None,
        })
    }

    /// E-SHADOW-HEAD on a fn PARAMETER named after a head that receives a fn
    /// value: inside the body the parameter is then callable. Arguments match
    /// the evaluator's `call_fn` — a named argument first, else the positional
    /// slot. Port of `checker.py::_fn_arg_shadow`.
    fn fn_arg_shadow(&mut self, h: &str, pos: &[Expr], named: &[(String, Expr)], span: Span) {
        let Some(sig) = self.fn_params(h) else { return };
        for (i, (pn, _)) in sig.params.iter().enumerate() {
            if !OPERATOR_HEADS.contains(&pn.as_str()) {
                continue;
            }
            let arg = named.iter().find(|(k, _)| k == pn).map(|(_, e)| e).or_else(|| pos.get(i));
            if arg.is_some_and(|a| self.fn_valued(a, 0)) {
                self.err_at(span, "E-SHADOW-HEAD", shadow_head_msg("fn arg", pn));
            }
        }
    }

    /// E-SHADOW-HEAD on a closure binder named after a head that receives a fn
    /// value: `map([big, small]) of { cube -> cube(1) }` binds each element. A
    /// list literal (or a `let` of one) is the one provider whose elements can
    /// be fn values. Port of `checker.py::_closure_arg_shadow`.
    fn closure_arg_shadow(&mut self, h: &str, pos: &[Expr], clo: &Expr) {
        let ExprKind::Closure { params, .. } = &clo.kind else { return };
        let (Some((pn, _)), Some(dom)) = (params.first(), pos.first()) else { return };
        if h != "map" || !OPERATOR_HEADS.contains(&pn.as_str()) {
            return;
        }
        let dom = match &dom.kind {
            ExprKind::Name(id) if matches!(self.lookup(id), Some((form, _)) if form == "let") => {
                self.resolve_let_expr(id)
            }
            ExprKind::Name(_) => None,
            _ => Some(dom.clone()),
        };
        if let Some(Expr { kind: ExprKind::List(items), .. }) = dom {
            if items.iter().any(|it| self.fn_valued(it, 0)) {
                self.err_at(clo.span, "E-SHADOW-HEAD", shadow_head_msg("closure arg", pn));
            }
        }
    }

    /// The type of a param. A choice of whole numbers is whole too.
    fn param_type(&self, kind: Option<&str>, domain: Option<&Domain>) -> Type {
        let sort = kind.map_or(SCALAR, |k| param_kind_sort_opt(k).unwrap_or(ANY));
        let whole = match domain {
            Some(Domain::Choice(items)) if sort == SCALAR => {
                items.iter().all(|x| self.plain_number(x, 0).is_some_and(|v| v.fract() == 0.0))
            }
            _ => false,
        };
        t(sort, if whole { &[INTEGRAL] } else { &[] })
    }

    fn prebind_member(&mut self, st: &Stmt) {
        // The binding statement is the diagnostic span for the shadow/label
        // nudges below (no children are inferred here, so it stays accurate) —
        // without it these helper-emitted warnings would share the default span
        // and two same-name shadows would collapse under dedup.
        self.cur_span = st.span;
        self.flag_binding_shadows(member_name(st), member_kind(st));
        if let StmtKind::Joint { dof: Some(d), .. } = &st.kind {
            let dof_name = match d {
                Dof::Coupled { name, .. } | Dof::Param { name, .. } => name,
            };
            self.flag_binding_shadows(dof_name, "joint DOF");
        }
        match &st.kind {
            StmtKind::Param { name, kind, domain, .. } => {
                let ty = self.param_type(kind.as_deref(), domain.as_ref());
                self.bind(name, "param", ty)
            }
            StmtKind::Let { name, .. } | StmtKind::Def { name, .. } => {
                self.bind(name, "let", Type::new(ANY))
            }
            StmtKind::Fn { name, ret, .. } => self.bind(name, "fn", ann_type(ret.as_deref())),
            StmtKind::Named { tag, name, .. } => {
                let ty = if matches!(tag, NamedTag::Surface) {
                    t(SURFACE, &[])
                } else {
                    Type::new(ANY)
                };
                self.bind(name, named_form(*tag), ty);
            }
            StmtKind::Joint { name, .. } => {
                // Prebind the joint NAME (order-independent, like the reference's
                // `_joint_names`), but NOT its DOF name: the reference binds a
                // joint's DOF only while WALKING that joint (`check_joint_dof`,
                // after `infer(of)`), so the joint's own `of`/`on` — and any
                // earlier member — must NOT see the DOF name (a `slide (-v0) …
                // -> v0 = …` self-reference is E-NAME in the reference). `walk_dof`
                // binds it during the joint's walk, so LATER members still resolve.
                self.bind(name, "joint", Type::new(ANY));
            }
            _ => {}
        }
    }

    /// Check a function: params bind in a fresh scope, then the body is inferred.
    fn check_fn(
        &mut self,
        name: &str,
        params: &Vec<(String, Option<String>)>,
        body: &Expr,
        defaults: &fn_defaults::Defaults,
        ret: Option<&str>,
    ) {
        if fn_defaults::is_variant(name) {
            return; // the check of its `fn` counts
        }
        self.push();
        for (p, sort) in params {
            // `check_fn` (checker.py 762): every fn param MUST be annotated
            // (§16.1) — an unannotated one is E-BIND — and is bound in the body
            // scope with its ANNOTATED sort (not `Any`), so a param used in a
            // sort-checked position (`cube(1) ∪ v0` with `v0: Ratio`) is flagged.
            if sort.is_none() {
                self.err(
                    "E-BIND",
                    format!("fn '{name}' parameter '{p}' must be annotated (§16.1)"),
                );
            }
            self.check_sort_name(sort.as_deref().unwrap_or(""), format!("`{p}` of fn `{name}`"));
            self.flag_binding_shadows(p, "fn arg");
            self.bind(p, "arg", ann_type(sort.as_deref()));
        }
        let ret = ret.unwrap_or("");
        let at = self.cur_span;
        self.check_sort_name(ret, format!("the result of fn `{name}`"));
        self.check_fn_defaults(name, params, defaults);
        let ty = self.infer(body);
        if let (false, Some(msg)) = (self.fn_valued(body, 0), result_sort_error(name, ret, &ty.sort)) {
            self.err_at(at, "E-SORT", msg);
        } else if is_count_kind(ret) {
            let value = match &body.kind {
                ExprKind::Closure { params, body } if params.is_empty() => &body.result,
                _ => body,
            };
            self.check_whole(&format!("fn `{name}` gives a `{ret}`"), value, Some(&ty));
        }
        self.pop();
    }

    /// `_check_fn_defaults`: a default reads what the body reads. A fault of a default is a fault
    /// of the `fn`, also when no call uses it.
    fn check_fn_defaults(
        &mut self,
        name: &str,
        params: &Vec<(String, Option<String>)>,
        defaults: &fn_defaults::Defaults,
    ) {
        let of = |p: &str| defaults.iter().find(|(q, _)| q == p).map(|(_, e)| e);
        for (p, ann) in params {
            let Some(e) = of(p) else { continue };
            let sort = self.infer(e).sort;
            let ann = ann.as_deref().unwrap_or("");
            if let Some(msg) = arg_sort_error("fn", name, p, ann, sort.as_ref()) {
                self.err_at(e.span, "E-SORT", msg.replace("this argument", "its default"));
            } else if is_count_kind(ann) {
                self.check_whole(&whole_slot(name, p), e, None);
            }
            if ann_type(Some(ann)).sort == crate::types::ANGLE {
                self.lint_plain_angle(&format!("the default of `{p}` of `{name}`"), e);
            }
        }
        let circle = fn_defaults::circle(params, defaults);
        if let Some(e) = circle.first().and_then(|p| of(p)) {
            let way: Vec<String> =
                circle.iter().chain(circle.first()).map(|p| format!("`{p}`")).collect();
            let msg = format!(
                "fn `{name}`: the default of `{}` depends on itself ({}). Give one of them a value \
                 that reads no other param (§16.1)",
                circle[0],
                way.join(" → ")
            );
            self.err_at(e.span, "E-CONSTR", msg);
        }
    }

    /// `_bare_fn`: E-ARG for the name of a `fn` where a value is wanted, when a param has no
    /// default. The name of another `fn` is a call by now ([`crate::fn_defaults`]).
    fn bare_fn(&mut self, name: &str, sig: &FnSig) {
        let need: Vec<&(String, Option<String>)> =
            sig.params.iter().filter(|(p, _)| !sig.optional.contains(p)).collect();
        let Some((first, sort)) = need.first() else { return };
        let list = |f: &dyn Fn(&str) -> String| {
            need.iter().map(|(p, _)| f(p)).collect::<Vec<_>>().join(", ")
        };
        self.err(
            "E-ARG",
            format!(
                "`{name}` is a `fn` and needs {}, {BARE_FN}. Call it: \
                 `{name}({})`, or give each of these params a default, `{first}: {} = …` (§16.1)",
                list(&|p| format!("`{p}`")),
                list(&|p| format!("{p}: …")),
                sort.as_deref().unwrap_or("Scalar"),
            ),
        );
    }

    /// `_charted_binding` (`checker.py`): is `name` bound to a charted-mark
    /// construction ([`mark_host`])? It reads the definition, so the order of the
    /// statements does not matter.
    fn is_charted_binding(&mut self, name: &str) -> bool {
        let Some(body) = self.shape_body.clone() else { return false };
        let dm = defmap(&body);
        let mut lays = |e: &Expr| {
            let (head, pos, _, clauses) = peel_clauses(e);
            let h = head.and_then(peeled_head).unwrap_or("").to_string();
            self.lays_marks(&h, pos, &clauses, true)
        };
        dm.get(name).is_some_and(|e| mark_host(e, &dm, &mut lays).is_some())
    }

    /// `_relief_host_part` (checker.py 4842): the name of the PART a charted-mark
    /// binding ultimately marks — the first part-name reachable through the mark's
    /// `on <face-selector>` host chain (selector `on` hosts + one binding hop at a
    /// time). Mirrors the reference walk: strip an outer `@ coord`, then at most 8
    /// hops through `Clause`/`Call` (the `on` arg, else the base call's first
    /// positional), `At` (base), and `Name` (a bound `part` → return it, else follow
    /// its definition). Any other node, or an unbound name, ends the walk (`None`).
    fn relief_host_part<'a>(
        &self,
        binding: &'a Expr,
        dm: &HashMap<&'a str, &'a Expr>,
    ) -> Option<String> {
        let mut node: &'a Expr = binding;
        if let ExprKind::At(base, _) = &node.kind {
            node = base;
        }
        for _ in 0..8 {
            match &node.kind {
                ExprKind::At(base, _) => node = base,
                ExprKind::Name(id) => {
                    if matches!(self.lookup(id), Some((form, _)) if form == "part") {
                        return Some(id.clone());
                    }
                    node = dm.get(id.as_str()).copied()?;
                }
                ExprKind::Clause { .. } | ExprKind::Call { .. } => {
                    node = relief_next(node)?;
                }
                _ => return None,
            }
        }
        None
    }

    /// `_check_sort_name`: E-SORT for an annotation that names no sort: it was read as "each value".
    fn check_sort_name(&mut self, ann: &str, who: String) {
        if let Some(msg) = sort_name_error(ann) {
            self.err("E-SORT", format!("{who}: {msg}"));
        }
    }

    /// `_check_domain`: E-CONSTR for a constant for which `h` has no value.
    fn check_domain(&mut self, h: &str, arg: &Expr) {
        if let Some(msg) = self.const_fold(arg).and_then(|x| domain_error(h, x)) {
            self.err("E-CONSTR", msg);
        }
    }

    /// `check_let_ann` (checker.py 742): a `let name: Sort = rhs` whose declared
    /// sort contradicts the inferred RHS sort → E-SORT. Only the geometry sorts
    /// (Solid/Surface/Path/Frame/FrameSet/Group) and the numeric kinds are
    /// validated; Material/Texture/Point/etc. annotations are accepted as-is (the
    /// reference's ANN_SORT lists them but no branch fires). `Any`/`Empty` RHS
    /// never conflicts. Group↔Solid gets a §6 weld/bundle-specific hint.
    fn check_let_ann(&mut self, name: &str, ann: &Option<String>, value: &Expr, ty: &Type) {
        let Some(ann) = ann else { return };
        self.check_sort_name(ann, format!("`{name}`"));
        if is_count_kind(ann) {
            self.check_whole(&format!("`{name}` is a `{ann}`"), value, Some(ty));
        }
        let Some(want) = ann_sort(ann) else { return };
        if ty.sort == ANY {
            return;
        }
        let geo = [SOLID, SURFACE, PATH, FRAME, FRAMESET, GROUP];
        if want == SOLID && ty.sort == GROUP {
            self.err(
                "E-SORT",
                format!(
                    "'{name}' annotated Solid but RHS is a Group — use `: Group` for \
                     a bundle or `∪` to weld (§6)"
                ),
            );
        } else if want == GROUP && ty.sort == SOLID {
            self.err(
                "E-SORT",
                format!("'{name}' annotated Group but RHS is a welded Solid (§6)"),
            );
        } else if geo.contains(&want)
            && ty.sort != crate::types::EMPTY
            && ty.sort != want
        {
            self.err(
                "E-SORT",
                format!("'{name}' annotated {ann} but RHS is {}", ty.sort),
            );
        } else if want == "Shape" {
            // `Shape` is the UNION of the geometric sorts (`types::SHAPE_SORTS`),
            // not a sort. The annotation ASSERTS the family; membership is tested
            // here, the one site where the RHS's own sort is known. Before
            // 2026-08-17 the row resolved to `Any` and constrained nothing.
            if !crate::types::is_shape(ty) {
                let got = match (ty.sort.as_str(), &ty.elem) {
                    (GROUP, Some(e)) => format!("a Group of {}", e.sort),
                    _ => ty.sort.clone(),
                };
                self.err(
                    "E-SORT",
                    format!(
                        "'{name}' annotated Shape but RHS is {got} — `Shape` is any \
                         GEOMETRIC value (Solid, Surface, Path, Point, Frame, \
                         FrameSet, a Group of those, ∅). For a number use a numeric \
                         kind (`distance`/`angle`/`ratio`/…); for a \
                         Material/Texture/Ease/String annotate that sort."
                    ),
                );
            }
        } else if is_numeric(want)
            && !is_numeric(&ty.sort)
            && ty.sort != crate::types::EMPTY
        {
            self.err(
                "E-SORT",
                format!("'{name}' annotated {ann} (numeric) but RHS is {}", ty.sort),
            );
        } else if (want == TEXTURE || want == MATERIAL) && !appearance_ann_ok(want, ty) {
            self.err(
                "E-SORT",
                format!("'{name}' annotated {ann} but RHS is {}", ty.sort),
            );
        }
    }

    /// `checker.py::_mint_let_sort` — a `let x: <numeric-kind> = …` annotation
    /// MINTS the declared numeric sort onto the bound name, exactly as `param x:
    /// <kind>` does (`param_kind_sort`), closing the TODO "`let` annotations are
    /// sort-transparent" BINDING gap (2026-07-29) on the Rust side too. Declared
    /// wins, unconditionally — matching every other annotation-driven bind in
    /// this file (`ann_type`, used for a fn's return sort and closure/fn arg
    /// sorts): the mint happens regardless of what the RHS's OWN inferred sort
    /// is, even a DIFFERENT numeric kind (cross-numeric-kind CONFORMANCE is
    /// unchecked today — agent-plans/2026-07-29-numeric-sorts.md, not this fix's scope). The
    /// caller has already run `check_let_ann` against the un-minted `ty` before
    /// calling this — that's the only numeric-adjacent check that exists (a
    /// non-numeric RHS under a numeric annotation), independent of what this
    /// returns. Value-level annotations (Surface/Solid/Path/…) are untouched —
    /// they already bind correctly because their RHS naturally infers to the
    /// matching sort (the `sweep_tube` `let tube: Surface = …` case).
    ///
    /// TWO spellings resolve here, not one (agent-plans/2026-07-29-numeric-sorts.md has the
    /// corpus numbers): `ann_sort`'s CAPITALIZED sort names (`let d: Distance`)
    /// AND `param_kind_sort_opt`'s lowercase KIND keywords (`let d: distance`,
    /// mirroring `param d: distance` — the TODO entry's OWN repro spelling, and
    /// the one ~90% of the corpus's numeric `let` annotations actually use).
    /// `param` has no capitalized spelling to begin with, so "exactly as
    /// `param` does" means recognizing ITS spelling too, not just `ann_sort`'s.
    fn mint_let_sort(ann: &Option<String>, ty: Type) -> Type {
        let Some(ann) = ann.as_deref() else { return ty };
        let srt = ann_sort(ann).or_else(|| param_kind_sort_opt(ann));
        match srt {
            // `Scalar` says nothing about a fraction: a whole value stays whole (AF-447)
            Some(SCALAR) if units::integral(&ty) => t(SCALAR, &[INTEGRAL]),
            Some(s) if is_numeric(s) => Type::new(s),
            _ => ty,
        }
    }

    /// `_check_mount` (checker.py 422) — the statically-decidable HOST-sort gate
    /// for a mounting layout (`grid`/`linear`/`ring`/`radial`/`map`/`scatter`
    /// `… on S`): the host must chart to a Surface (a face/ribbon/shell), else
    /// E-SORT. A `faces … from …` provenance selector is exempt — it is a
    /// Group(Surface), but a mount on it selects the single provenance face
    /// (§3.8/§10). Ports the statically-decidable `_check_mount` branches: the
    /// host-sort E-SORT, and three E-CAP capability checks — closed-shell
    /// (`∂ solid`), holed-flat (annulus/sector), and metric pitch (`gap`/`offset`)
    /// on a normalized-only curved selector (conical/spherical/tubular). The
    /// build-time charted/metric checks that measure the actual geometry stay in
    /// the backend (chart.py), as in the reference.
    fn check_mount_host(&mut self, h: &str, pos: &[Expr], named: &[(String, Expr)], clauses: &[(String, Expr)]) {
        let Some(host) = Self::clause(clauses, "on") else {
            return;
        };
        if self.host_is_faces_prov(host) {
            return;
        }
        let ht = self.infer(host);
        if !matches!(ht.sort.as_str(),
            s if s == SURFACE || s == ANY || s == crate::types::EMPTY)
        {
            self.err(
                "E-SORT",
                format!(
                    "`… on S` mounts on a Surface (a face/ribbon/shell); got {}. \
                     A group of surfaces? map the mount over `faces` (§3.8)",
                    ht.sort
                ),
            );
            return; // E-SORT and the capability checks are mutually exclusive (checker.py 446)
        }
        // checker.py 447: a CLOSED shell (`∂ solid`) has no single chart to mount on.
        if ht.has(CLOSED) {
            self.err(
                "E-CAP",
                "a closed shell (`∂ solid`) has no single chart — select one face \
                 to mount on (§3.8)"
                    .into(),
            );
        }
        // checker.py 460: a HOLED / non-convex flat host (annulus / sector) has its
        // chart centre in the void — no single chart. (`prim_kind` flat-but-not-
        // simply-connected reduces to exactly {annulus, sector}; the aliased flat
        // kinds — circle→disc, rect→quad — are all chartable, so a raw head check
        // is equivalent.)
        if let Some(hd) = self.mount_host_head(host) {
            if matches!(hd.as_str(), "annulus" | "sector") {
                self.err(
                    "E-CAP",
                    format!(
                        "a {hd} is holed / non-convex — its chart centre is in the \
                         void; use a standalone `radial count:N radius:r of {{…}}` \
                         (no `on`), or a hole-free sub-range `S @ (a..b, c..d)` (§3.8)"
                    ),
                );
            }
        }
        // checker.py 465: a metric pitch (`gap`/`offset`) needs a metric-rectangular
        // chart; a conical/spherical/tubular selector face is normalized-only
        // (circumference/curvature varies). Resolve the selector head THROUGH
        // `@`-sub-patch, `.front`/`.back`, and one let-hop — all inherit the parent's
        // curvature. planar/cylindrical are metric and never fire.
        let spacing = crate::signatures::spacing_args(h, pos, named);
        let metric_kw = spacing.iter().map(|(k, _)| *k).find(|k| *k != "spread");
        if let Some(mk) = metric_kw {
            if let Some(cd) = self.mount_curved_head(host) {
                if matches!(cd.as_str(), "conical" | "spherical" | "tubular") {
                    self.err(
                        "E-CAP",
                        format!(
                            "metric `{mk}` needs a metric-rectangular surface — a {cd} \
                             face is normalized-only (circumference/curvature varies); \
                             use `spread` (a sub-patch `S @ (…)` inherits this) (§3.8)"
                        ),
                    );
                }
            }
        }
    }

    /// `_distributed_mark_type`: does the `grid`/`linear`/`ring`/`radial` … `on S of { <shape> }`
    /// put flat shapes on a face? The layout is then a DISTRIBUTED charted mark (§3.9, §4),
    /// typed as a single mark is. The type of the body decides. An opaque body, or a Solid,
    /// is a rigid seat bank.
    fn distributed_mark(&mut self, h: &str, pos: &[Expr], clauses: &[(String, Expr)]) -> bool {
        if !self.lays_marks(h, pos, clauses, false) {
            return false;
        }
        match Self::clause(clauses, "of").map(|e| &e.kind) {
            Some(ExprKind::Closure { params, .. }) => {
                let sorts = params.iter().filter_map(|(_, sort)| sort.as_deref());
                for sort in sorts.filter(|s| !matches!(*s, "index" | "Index")) {
                    self.err(
                        "E-CAP",
                        format!(
                            "a distributed-mark closure binds only `index` in v1 (`of {{ i: \
                             index -> … }}`) — the `{sort}` binder is not yet supported for \
                             marks (§10 Decision 2)"
                        ),
                    );
                }
            }
            Some(ExprKind::List(items)) => {
                for body in items {
                    let t = self.infer_quiet(body);
                    if !is_flat_shape(&t) && t.sort != ANY && t.sort != EMPTY {
                        self.err(
                            "E-CAP",
                            format!(
                                "each entry of a distributed mark is a flat shape, and one \
                                 here is a {} (§3.9)",
                                t.sort
                            ),
                        );
                    }
                }
            }
            _ => {}
        }
        if let Some(host) = Self::clause(clauses, "on") {
            self.check_mark_host(host);
        }
        true
    }

    /// A mark lies in a flat development of its host. The word of a selector shows that a
    /// face has none; the build refuses the other hosts (a loft, a bent sweep)
    /// (`_check_mark_host`, checker.py).
    fn check_mark_host(&mut self, host: &Expr) {
        let head = self.mount_curved_head(host);
        if let Some(cd) = head.filter(|h| matches!(h.as_str(), "conical" | "spherical" | "tubular"))
        {
            self.err(
                "E-CAP",
                format!(
                    "a mark lies on a flat face, a flat cap or the wall of a cylinder, and a \
                     `{cd}` face has no flat development (§3.9)"
                ),
            );
        }
    }

    /// `_lays_marks`: does the layout put flat shapes on a face? The type of its first body
    /// says. `opaque` is the answer when that type is not known (a call of a `fn`).
    fn lays_marks(
        &mut self,
        h: &str,
        pos: &[Expr],
        clauses: &[(String, Expr)],
        opaque: bool,
    ) -> bool {
        if !LAYOUT_HEADS.contains(&h) || Self::clause(clauses, "on").is_none() {
            return false;
        }
        match Self::clause(clauses, "of").map(|e| &e.kind) {
            Some(ExprKind::Closure { .. }) => {}
            Some(ExprKind::List(items)) if !items.is_empty() => {}
            _ => return false,
        }
        let n = self.diags.len();
        let t = self.block_elem(h, pos, clauses);
        self.diags.truncate(n);
        if t.has(crate::types::CHARTED) {
            self.err(
                "E-CAP",
                "a mark inside `<layout> on S of {…}` already has its own `on <face>` — drop \
                 it; the layout hosts it in S's chart (§3.9)"
                    .into(),
            );
            return true;
        }
        if t.sort == ANY || t.sort == EMPTY {
            return opaque;
        }
        is_flat_shape(&t)
    }

    /// `_inf_mark`: `<shape> on <face>` is a CHARTED MARK for each flat shape. The shape is
    /// what the author writes before `on`: a call, a name from `let`, a call of a `fn`, or an
    /// expression in parentheses. `None` when the `on` belongs to the head, or when the head
    /// is a built-in that makes no flat shape: the gate of the signature refuses that.
    fn infer_mark(
        &mut self,
        head: &Expr,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Option<Type> {
        Self::clause(clauses, "on")?;
        let name = match &head.kind {
            ExprKind::Name(h) => Some(h.as_str()),
            _ => None,
        };
        if name.is_some_and(crate::signatures::owns_on) {
            return None;
        }
        let bare = pos.is_empty() && named.is_empty();
        let is_value = match name {
            Some(h) => self.lookup(h).is_some_and(|(form, _)| form != "fn" && form != "shape"),
            None => true,
        };
        let mut shape = if bare && is_value {
            head.clone()
        } else {
            let call = ExprKind::Call {
                head: Box::new(head.clone()),
                pos: pos.to_vec(),
                named: named.to_vec(),
            };
            call.spanned(head.span)
        };
        for (word, arg) in clauses.iter().filter(|(w, _)| w != "on") {
            let (span, head, arg) = (shape.span, Box::new(shape), Box::new(arg.clone()));
            shape = ExprKind::Clause { word: word.clone(), head, arg }.spanned(span);
        }
        let t = self.infer_quiet(&shape);
        if !is_flat_shape(&t) {
            let takes_on = |h| crate::signatures::signature(h).map(|s| s.clauses.contains(&"on"));
            if name.and_then(takes_on) == Some(false) {
                return None;
            }
            if t.sort != ANY && t.sort != EMPTY {
                let made = name.map_or("this expression".into(), |h| format!("`{h}`"));
                let steer = match t.sort.as_str() {
                    s if s == PATH => " Fill the outline first: `fill(…)`.",
                    s if s == SOLID => {
                        " To seat a solid write `attach(p, to: face @ (u, v))`."
                    }
                    _ => "",
                };
                self.err_at(
                    head.span,
                    "E-SORT",
                    format!(
                        "a mark takes a flat shape before `on`, and {made} is a {}.{steer} \
                         (§3.9)",
                        t.sort
                    ),
                );
            }
        }
        self.infer(&shape);
        Some(self.infer_charted_embed(clauses))
    }

    /// The head word of a mount host for the holed-flat check: the host's own head
    /// (`annulus(…)`), resolved through its `let`/`surface` names (`_mount_host`,
    /// checker.py). `None` if it is not a headed call.
    fn mount_host_head(&self, host: &Expr) -> Option<String> {
        let dm = self.shape_body.as_ref().map(|b| defmap(b)).unwrap_or_default();
        let resolved = follow(host, &dm);
        if matches!((&host.kind, &resolved.kind), (ExprKind::Name(_), ExprKind::Name(_))) {
            return None;
        }
        peeled_head(resolved).map(str::to_string)
    }

    /// The surface-SELECTOR head of a mount host for the metric check, seen through
    /// `@`-sub-patch and `.front`/`.back` wrappers and up to 8 let-hops — all of
    /// which INHERIT the parent surface's curvature (`_mount_curved_head`, checker.py
    /// 574). `None` if the chain does not bottom out in a headed selector call.
    fn mount_curved_head(&self, host: &Expr) -> Option<String> {
        let mut cur = host;
        for _ in 0..8 {
            match &cur.kind {
                ExprKind::At(base, _) => cur = base,
                ExprKind::Field(base, name) if name == "front" || name == "back" => cur = base,
                ExprKind::Name(id) => {
                    cur = self
                        .shape_body
                        .as_ref()
                        .and_then(|b| defmap(b).get(id.as_str()).copied())?;
                }
                _ => return base_head(cur).map(str::to_string),
            }
        }
        None
    }

    /// Is the mount host a `faces … from …` provenance selector — directly, or
    /// through the `let`/`surface` names of the current shape body?
    /// (`_mount_host`, checker.py: `head == "faces"` with a `from` clause.) Such a host is a Group(Surface) but charts to its single
    /// provenance face, so it passes the Surface gate.
    fn host_is_faces_prov(&self, host: &Expr) -> bool {
        let dm = self.shape_body.as_ref().map(|b| defmap(b)).unwrap_or_default();
        let resolved = follow(host, &dm);
        let mut has_from = false;
        let mut cur = resolved;
        while let ExprKind::Clause { word, head, .. } = &cur.kind {
            if word == "from" {
                has_from = true;
            }
            cur = head;
        }
        // `cur` is the base head, a bare `Name("faces")` (`faces from X`) or a
        // `Call` with head faces (`faces(…) from X`); `peeled_head` reads both.
        has_from && peeled_head(cur) == Some("faces")
    }

    /// One shape-body / block-local statement: infer its expression(s) for name
    /// resolution and bind any name it introduces (mirrors `check_member`, 2027+
    /// — the sort-specific lints there belong to later rows; here we only build
    /// scope and resolve references).
    fn walk_member(&mut self, st: &Stmt) {
        // The statement being walked is the default diagnostic span for member-level errors.
        self.cur_span = st.span;
        match &st.kind {
            StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                self.let_fn_shadow(name, value);
                if let Some(frame) = self.block_lets.last_mut() {
                    frame.insert(name.clone(), value.clone());
                }
                let ty = self.infer(value);
                let ann = if let StmtKind::Let { ann, .. } = &st.kind {
                    self.check_let_ann(name, ann, value, &ty);
                    ann.clone()
                } else {
                    None
                };
                self.bind(name, "let", Self::mint_let_sort(&ann, ty));
            }
            StmtKind::Named { tag, name, value } => {
                let before = self.errors();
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
                        } else if ty.sort == SURFACE && ty.has(CLOSED) {
                            // W1 (seating §D.1, checker.py AnchorStmt arm): a
                            // port names a BOUNDED patch — a closed shell has
                            // ∂F = ∅, so a seat has no rim to press.
                            self.err(
                                "E-CAP",
                                format!(
                                    "anchor '{name}' names a closed surface — a \
                                     closed shell (`∂ solid`) has no boundary for \
                                     a seat to press; select one face for the \
                                     port (§3.8)"
                                ),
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
                        let is_list = matches!(value.kind, ExprKind::List(_));
                        let msg = crate::signatures::part_error(name, &ty, is_list);
                        // one mistake, one message
                        if let Some(msg) = msg.filter(|_| self.errors() == before) {
                            self.err("E-SORT", msg);
                        }
                        if ty.has(crate::types::CHARTED) {
                            self.err(
                                "E-CAP",
                                format!("part '{name}' is a charted mark — it lives in its host face's chart; name it with `surface {name} = …` and raise it with `emboss {name} depth:…`"),
                            );
                        }
                        // `check_member` (2062): a part whose sort is a FrameSet
                        // (a bare `ring`/`grid`/`radial`/`linear`) makes POSES, not
                        // geometry — it renders nothing. Steer to stamping geometry
                        // onto it via `place (…) of { <part> }`.
                        if ty.sort == FRAMESET {
                            self.err(
                                "W-FRAMESET-PART",
                                format!("part '{name}' is a FrameSet — `ring`/`grid`/`radial`/`linear` make POSES (no geometry), so it renders nothing. Stamp geometry onto it: `place (…) of {{ <part> }}`"),
                            );
                        } else if ty.sort == PATH {
                            // `check_member` (2069): a part whose sort is a Path (an
                            // outline) isn't a renderable surface. Peel any `|>`
                            // pipes down to the base call (mirrors `_peel_pipe`) and
                            // read its head to steer to the filled Surface sibling
                            // (`circle`→`disc`, `rect`→`quad`) when one exists, else
                            // the generic "give it a body" nudge.
                            let mut e = value;
                            while let ExprKind::Pipe(l, _) = &e.kind {
                                e = l;
                            }
                            let head = match &e.kind {
                                ExprKind::Name(h) => Some(h.as_str()),
                                ExprKind::Call { head, .. } => match &head.kind {
                                    ExprKind::Name(h) => Some(h.as_str()),
                                    _ => None,
                                },
                                _ => None,
                            };
                            let sib = match head {
                                Some("circle") => Some("disc"),
                                Some("rect") => Some("quad"),
                                _ => None,
                            };
                            if let Some(sib) = sib {
                                let head = head.unwrap();
                                self.err(
                                    "W-PATH-PART",
                                    format!("part '{name}': `{head}` is an outline Path, not a renderable surface — use `{sib} …` for the filled face you likely mean (then `extrude`/`thicken` for a slab), or `sweep <profile> along` it for a tube"),
                                );
                            } else {
                                self.err(
                                    "W-PATH-PART",
                                    format!("part '{name}' is a Path (an outline) — a bare Path renders to nothing (zero geometry). Give it a body: `sweep <profile> along` it for a tube/ribbon"),
                                );
                            }
                        }
                    }
                }
                self.bind(name, named_form(*tag), ty);
            }
            StmtKind::Param { name, kind, domain, default } => {
                if let Some(k) = crate::picks::pick_kind(kind.as_deref()) {
                    return self.check_pick(name, k, domain.as_ref());
                }
                if let Some(k) = kind.as_deref().filter(|k| param_kind_sort_opt(k).is_none()) {
                    self.err(
                        "E-SORT",
                        format!(
                            "param '{name}': unknown kind '{k}' (count/index/angle/distance/scale/\
                             ratio/length/bool/choice, or Material/Vec3/Solid/Shape for a pick of a \
                             named thing) (§6)"
                        ),
                    );
                }
                if let (Some("choice"), Some(Domain::Choice(items))) =
                    (kind.as_deref().map(str::to_ascii_lowercase).as_deref(), domain)
                {
                    self.choice_of_things(name, items, default.as_ref(), st.span);
                }
                if let Some(d) = domain {
                    self.walk_domain(d);
                }
                if let Some(e) = default {
                    let sort = self.infer(e).sort;
                    let kind = kind.as_deref().unwrap_or("");
                    // an unknown kind and a `choice` of things have a row of their own
                    let number = param_kind_sort_opt(kind).is_some() && !kind.eq_ignore_ascii_case("choice");
                    let msg = arg_sort_error("param", name, name, kind, sort.as_ref());
                    if let Some(msg) = msg.filter(|_| number) {
                        self.err_at(e.span, "E-SORT", msg.replace("this argument", "its default"));
                    } else if is_count_kind(kind) && self.plain_number(e, 0).is_none() {
                        let said = format!("param `{name}` is a `{}`", kind.to_lowercase());
                        self.check_whole(&said, e, None);
                    }
                }
                // W-RANGE: the declared domain's natural-band nudges per kind.
                if let Some(k) = kind {
                    self.check_param_range(name, k, domain.as_ref(), default.as_ref());
                }
                // W-CONST: a pinned single-value domain isn't a search variable
                // (`check_param`, NOT `check_param_domain` — a joint DOF does not
                // get this one, since `check_joint` calls `check_param_domain`
                // directly and never constructs a full `ParamStmt`).
                self.check_param_const(name, domain.as_ref());
                let ty = self.param_type(kind.as_deref(), domain.as_ref());
                self.bind(
                    name,
                    "param",
                    ty,
                );
            }
            StmtKind::Fn { name, params, body, ret, defaults } => {
                // Re-bind to the annotated return sort (not `Any`), matching the
                // prebind pass and the reference: `check_fn` never rebinds the fn
                // name, so a fn referenced as a value keeps its declared sort
                // (`fn mk(): Solid = …` then `let s: Path = mk` → E-SORT).
                self.bind(name, "fn", ann_type(ret.as_deref()));
                if let Some(frame) = self.block_fns.last_mut() {
                    frame.insert(name.clone(), FnSig::of(params, defaults));
                }
                self.check_fn(name, params, body, defaults, ret.as_deref());
            }
            StmtKind::Where(e) => {
                // `check_member` WhereStmt (checker.py 2042): a `where` predicate
                // must infer to Bool. Any other sort is E-CONSTR — except `Any`
                // (error-recovery from an unresolved name, so a `where badname`
                // reports E-NAME once, not also E-CONSTR).
                let ty = self.infer(e);
                if ty.sort != crate::types::BOOL && ty.sort != ANY {
                    self.err(
                        "E-CONSTR",
                        format!(
                            "`where` must be a boolean predicate, got {} (§11)",
                            ty.sort
                        ),
                    );
                }
            }
            StmtKind::Emit(e) => {
                self.infer(e);
            }
            StmtKind::Break { subject, fracture } => self.check_break(subject, fracture),
            StmtKind::Finish { subject, material, inside, uv } => {
                let mut targets = Vec::new();
                // `check_finish` (4538): `finish all` — `all` is a shape-wide region
                // keyword, not a reference. Else the target must be a Solid/Surface/
                // Group region (E-SORT), and `with:` a Material/Texture (or a list).
                // `finish [a, b] with: m` finishes each entry, and a `with:` list cycles
                // over them (`finish_entries`).
                let body = self.shape_body.clone().unwrap_or_default();
                let lets = finish_lets(&body);
                let (many, entries) = finish_entries(subject, material.as_ref(), &lets);
                if many && entries.is_empty() {
                    self.err_at(
subject.span,
                        "E-ARG",
                        "the list of a `finish` names no part — write the parts or the faces: \
                         `finish [lid, base] with: m`"
                            .into(),
                    );
                }
                for (i, (t, _)) in entries.iter().enumerate() {
                    if matches!(&t.kind, ExprKind::Name(n) if n == "all") {
                        continue;
                    }
                    let tt = if self.finish_member(t) { Type::new(ANY) } else { self.infer(t) };
                    let entry = if many { format!("entry {} of the `finish` list", i + 1) } else { "finish target".into() };
                    if many && finish_entries(t, None, &lets).0 {
                        self.err_at(t.span, "E-SORT", format!("{entry} is a list — name each part once, in one list"));
                    } else if let Some(head) = list_host(t, &lets) {
                        self.err_at(
t.span,
                            "E-SORT",
                            format!(
                                "{entry}: `{head}` reads the faces of ONE part, and it has a list. \
                                 Write one selector for each part: `finish [(… on a), (… on b)] with: m`"
                            ),
                        );
                    } else if !matches!(tt.sort.as_str(),
                        s if s == SOLID || s == SURFACE || s == GROUP || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err_at(
t.span,
                            "E-SORT",
                            format!("{entry} must be a part or surface region (Solid/Surface), got {}", tt.sort),
                        );
                    } else if let Some(name) = paints_nothing(t, &body) {
                        self.err_at(
t.span,
                            "E-SORT",
                            format!(
                                "{entry}: `{name}` is a `let` and not a part, so the finish has \
                                 nothing to paint. Finish the part that holds it, or `(faces from \
                                 {name})`"
                            ),
                        );
                    }
                    targets.push(tt);
                }
                // material is None → E-FINISH-NOWITH (other row); only sort-check
                // a present material.
                if let Some(m) = material {
                    match &m.kind {
                        ExprKind::List(items) => {
                            for it in items {
                                let mt = self.infer(it);
                                if !matches!(mt.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY)
                                {
                                    self.err_at(
it.span,
                                        "E-SORT",
                                        format!("each entry of a `finish with:[…]` list must be a Material or Texture, got {}", mt.sort),
                                    );
                                }
                            }
                            // N-MATERIAL-COUNT (`_finish_count_notice`, checker.py
                            // 1494, call site 4578): a `with:[…]` list longer than
                            // the target array's literal count.
                            let (n, k) = (items.len(), entries.len());
                            if !many {
                                self.finish_count_notice(subject, n);
                            } else if k > 0 && n > k {
                                self.err(
                                    "N-MATERIAL-COUNT",
                                    format!(
                                        "`finish […] with:[…]` lists {n} materials for {k} entries \
                                         — the last {} are unused. Did the list of parts shrink, or \
                                         the list of materials grow?",
                                        n - k
                                    ),
                                );
                            }
                        }
                        _ => {
                            let mt = self.infer(m);
                            if !matches!(mt.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY)
                            {
                                self.err_at(
m.span,
                                    "E-SORT",
                                    format!("finish `with:` must be a Material or Texture, got {}", mt.sort),
                                );
                            }
                        }
                    }
                }
                if let Some(m) = inside {
                    let each = if let ExprKind::List(items) = &m.kind { items.as_slice() } else { std::slice::from_ref(m) };
                    for it in each {
                        let t = self.infer(it);
                        self.check_inside_sort(&t, "finish `inside:`", it.span);
                    }
                    let one = |t: &Type| if t.sort == GROUP { t.elem.as_deref().unwrap_or(t).sort == SURFACE } else { t.sort == SURFACE };
                    if targets.iter().any(one) {
                        self.err_at(m.span, "E-ARG", crate::signatures::INSIDE_OF_A_FACE.into());
                    }
                }
                // one message for the list
                let uv_mode = uv.as_deref();
                let _ = entries.iter().any(|(t, m)| self.check_pitch_mapping(t, *m, uv_mode));
                let _ = entries.iter().any(|(t, m)| self.check_frame_mapping(t, *m, uv_mode));
                let _ = entries.iter().any(|(t, m)| self.check_mark_alpha(t, *m));
                // `check_finish` (4738): a `uv:` mode outside the closed delimiter
                // set (box / triplanar / generated / chart) is E-DELIM. `uv` is a
                // parsed keyword, not an expression — no inference needed.
                if let Some(mode) = uv {
                    if !matches!(mode.as_str(), "box" | "triplanar" | "generated" | "chart") {
                        self.err(
                            "E-DELIM",
                            format!(
                                "finish uv: must be one of box, chart, generated, triplanar, got '{mode}'"
                            ),
                        );
                    }
                }
            }
            StmtKind::Relief { kind, subject, depth, material } => {
                // `check_relief` (4611): depth None → E-RELIEF-NODEPTH (other row).
                // A non-NAMED target is E-SORT; a bound-but-not-charted target is
                // E-SORT and returns; else the depth must be numeric and a present
                // `with:` must be a Material/Texture.
                if depth.is_none() {
                    self.infer(subject);
                    return;
                }
                let name = match &subject.kind {
                    ExprKind::Name(id) => id.clone(),
                    _ => {
                        self.err(
                            "E-SORT",
                            format!("{kind} takes a NAMED charted mark — bind it first"),
                        );
                        self.infer(subject);
                        return;
                    }
                };
                // `check_relief` (4655-4662): the target must resolve to a charted
                // mark — a single `surface m = <disc/quad> on <face> @ (u,v)` OR a
                // distributed `<grid/linear/ring/radial> on <face> of {<disc/quad>}`
                // — detected STRUCTURALLY by `is_charted_binding` (the CHARTED type
                // facet alone misses distributed marks). A bound name that is NOT a
                // charted mark (and not Any/Empty) is E-SORT, and — like the
                // reference — we return WITHOUT the depth/material checks (those
                // apply only to a real charted target).
                if !self.is_charted_binding(&name) {
                    let tt = self.infer(subject);
                    if tt.sort != ANY && tt.sort != EMPTY {
                        self.err(
                            "E-SORT",
                            format!(
                                "{kind} '{name}' — the target must be a charted mark \
                                 (`surface {name} = disc(r) on <face> @ (u%,v%)`); got a {} (§3.9)",
                                tt.sort
                            ),
                        );
                    }
                    return;
                }
                // `check_relief` (4665): the ultimate host must be a SOLID part — a
                // relief boolean against an open Surface shell is degenerate → E-CAP.
                // The host is reached from the charted-mark binding through
                // `_relief_host_part` (the `on <face>` host chain, one binding hop at
                // a time). Runs BEFORE the (mut-borrowing) depth checks, matching the
                // reference's order.
                if let Some(body) = self.shape_body.clone() {
                    let dm = defmap(&body);
                    if let Some(binding) = dm.get(name.as_str()).copied() {
                        if let Some(hostp) = self.relief_host_part(binding, &dm) {
                            if matches!(self.lookup(&hostp), Some((_, ty)) if ty.sort == SURFACE) {
                                self.err(
                                    "E-CAP",
                                    format!(
                                        "{kind} needs a SOLID host — '{hostp}' is a Surface shell \
                                         (a relief boolean against an open shell is degenerate); \
                                         `extrude`/`thicken` it first (§3.9)"
                                    ),
                                );
                            }
                        }
                    }
                }
                if let Some(d) = depth {
                    let dt = self.infer(d);
                    if dt.sort != ANY && !is_numeric(&dt.sort) {
                        self.err(
                            "E-SORT",
                            format!("{kind} depth: must be a number (a distance along the host normal), got {}", dt.sort),
                        );
                    } else if dt.sort == COUNT {
                        self.err(
                            "E-SORT",
                            format!(
                                "{kind} depth: needs a distance, and this value is a count: \
                                 {NO_SIZE}`0.2 * n` (§16.1)"
                            ),
                        );
                    }
                    // `check_relief` (4680): a non-positive depth LITERAL is E-CONSTR
                    // (relief raises/recesses BY depth — the other direction is the
                    // sister op). A literal or negated-literal only — NOT a general
                    // const-fold (matches the reference's `A.Num` / `neg` gate).
                    let lit = match &d.kind {
                        ExprKind::Num(s) => const_num(s),
                        ExprKind::Unary(op, inner) if op == "neg" || op == "-" => match &inner.kind {
                            ExprKind::Num(s) => const_num(s).map(|v| -v),
                            _ => None,
                        },
                        _ => None,
                    };
                    if matches!(lit, Some(l) if l <= 0.0) {
                        let (verb, sister) = if kind == "emboss" {
                            ("raises", "`engrave`")
                        } else {
                            ("recesses", "`emboss`")
                        };
                        self.err_at(
d.span,
                            "E-CONSTR",
                            format!(
                                "{kind} depth: must be positive ({kind} {verb} by depth; \
                                 use {sister} for the other direction)"
                            ),
                        );
                    }
                    // `check_relief` (4689): relief is a TOPOLOGY change — its depth
                    // cannot read an ANIMATED param (topology params are build-time
                    // knobs, not animation channels) → E-ANIM.
                    let mut refd: HashSet<String> = HashSet::new();
                    refd_names(d, &mut refd);
                    let mut animated: Vec<&String> =
                        refd.iter().filter(|n| self.param_is_animated(n)).collect();
                    animated.sort();
                    if let Some(first) = animated.first() {
                        self.err(
                            "E-ANIM",
                            format!(
                                "{kind} depth reads '{first}', which is animated — relief is a \
                                 topology change and cannot animate; drive a joint or a material \
                                 channel instead"
                            ),
                        );
                    }
                }
                if let Some(m) = material {
                    let mt = self.infer(m);
                    if !matches!(mt.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY) {
                        self.err_at(
m.span,
                            "E-SORT",
                            format!("{kind} `with:` must be a Material or Texture, got {}", mt.sort),
                        );
                    }
                }
            }
            StmtKind::Attach { subject, to, at, roll, by, .. } => {
                // `check_attach` (3832) resolves the subject, applies the CHARTED
                // (E-CAP) / non-part-or-call (E-REL-SUBJECT) / missing-`to:` (E-DOF)
                // guards, runs the D9 port-spelling law (`_check_port_spellings`),
                // then accounts for the anchor's DOF by its DIMENSION: 3-D solid →
                // E-SORT; 1-D path → E-DOF (needs articulation); 2-D surface → E-DOF
                // unless `at:`/`roll:` pin its 3 DOF. Each guard is a hard `return`
                // in the reference — reproduced here as an if/else chain.
                let sh = self.infer(subject);
                if sh.has(crate::types::CHARTED) {
                    self.err(
                        "E-CAP",
                        "a charted mark is already ON its host face — `emboss`/`engrave` it; attach seats an independent part".into(),
                    );
                } else if !matches!(&subject.kind, ExprKind::Name(_) | ExprKind::Call { .. }) {
                    // E-REL-SUBJECT: a subject that is neither a named part nor an
                    // instance call is not wired to the relation graph — it would
                    // silently seat NOTHING.
                    self.err(
                        "E-REL-SUBJECT",
                        "attach subject must be a named part or an instance call \
                         (`attach beacon(dome_r:0.2) to:… by:foot`); bind other forms first: \
                         `part b = …` … `attach b …`".into(),
                    );
                } else {
                    let subj_label = match &subject.kind {
                        ExprKind::Name(id) => id.clone(),
                        _ => ref_call_head(subject).unwrap_or("the subject").to_string(),
                    };
                    if self.check_seat_subject(
                        subject,
                        &format!("attach '{subj_label}'"),
                        by.is_some(),
                    ) {
                        return;
                    }
                    match to {
                        None => self.err("E-DOF", "attach needs a `to:` target anchor (§10)".into()),
                        Some(toe) => {
                            self.infer(toe);
                            if !self.check_port_spellings(
                                subject,
                                &subj_label,
                                Some(toe),
                                by.as_ref(),
                            ) {
                                self.lint_seat_tangent(toe, by.as_ref(), subject, roll.as_ref(), false);
                                self.check_attach_at(at.as_ref(), roll.as_ref());
                                self.check_attach_dof(Some(toe), at.as_ref(), roll.as_ref());
                            }
                        }
                    }
                }
            }
            StmtKind::Joint { name, kind, of, on, to, by, reversed, dof } => {
                // `check_joint` (3357) resolves `of`, `to`, `on`; `by:` is a port
                // name (like attach), never resolved locally.
                self.infer(of);
                // `on scan` names the JOINT, also when its DOF has the same name.
                self.in_dof_driver = true;
                on.iter().for_each(|e| {
                    self.infer(e);
                });
                self.in_dof_driver = false;
                to.iter().for_each(|e| {
                    self.infer(e);
                });
                // The reference's control-flow prefix (3362-3391): the `by:` /
                // instance-call E-REL-SUBJECT gates, then the D9 port-spelling law —
                // each a hard `return` that SKIPS the DOF-accounting tail
                // (`check_joint_dof`). Gate 1 (a `by:` TRAVEL mount → E-DOF) lives in
                // `check_joint_dof` already, so we route by:travel straight through it
                // (gate 1 returns before the tail). The other gates run here.
                let of_is_call = matches!(&of.kind, ExprKind::Call { .. });
                if matches!(&of.kind, ExprKind::List(_)) {
                    self.err(
                        "E-REL-SUBJECT",
                        format!(
                            "joint '{name}': a joint moves ONE part or instance, not a list. Make \
                             one `shape` of the parts, or write one joint for each and drive them \
                             with one `param`"
                        ),
                    );
                } else if by.is_some() && *kind == *"travel" {
                    // gate 1: `check_joint_dof` emits the E-DOF and returns before
                    // the tail; no port-spelling (the reference returns at gate 1).
                    self.check_joint_dof(name, kind, to.as_ref(), by.as_ref(), dof.as_ref());
                } else if by.is_some() && !matches!(&of.kind, ExprKind::Name(_) | ExprKind::Call { .. }) {
                    // gate 2: a `by:` mount subject that isn't a Name/Call.
                    self.err(
                        "E-REL-SUBJECT",
                        format!(
                            "joint '{name}': a `by:` mount subject must be a named part or an \
                             instance call (`spin turret(…) to:hp by:foot`)"
                        ),
                    );
                } else if by.is_none() && of_is_call {
                    // gate 3: an instance-call `of` subject with NO `by:` mount port.
                    self.err(
                        "E-REL-SUBJECT",
                        format!(
                            "joint '{name}': an instance-call subject needs a `by:` mount port to \
                             seat it (`spin turret(…) to:hp by:foot`); without `by:` a joint only \
                             annotates an already-placed part"
                        ),
                    );
                } else if self.joint_subject_refused(name, kind, of, *reversed, by.is_some()) {
                    // gate 2b: the subject names something that is not a part.
                } else {
                    let subj_label = match &of.kind {
                        ExprKind::Name(id) => id.clone(),
                        ExprKind::Call { .. } => {
                            ref_call_head(of).unwrap_or("the subject").to_string()
                        }
                        _ => "the subject".to_string(),
                    };
                    // gate 5: the D9 port-spelling law. A hit skips the DOF tail.
                    let port_hit = self.check_port_spellings(
                        of,
                        &subj_label,
                        to.as_ref(),
                        by.as_ref(),
                    );
                    if !port_hit {
                        if let Some(toe) = to {
                            self.lint_seat_tangent(toe, by.as_ref(), of, None, true);
                        }
                        // `on <joint>` validation (`check_joint`, checker.py 3406):
                        // the ride-parent must NAME a declared joint (resolved
                        // against every joint in the shape, not just the surviving
                        // ones) and not be the joint itself. Runs after the port-
                        // spelling gate did NOT short-circuit, before the DOF tail.
                        if let Some(on_e) = on {
                            let on_name = match &on_e.kind {
                                ExprKind::Name(id) => Some(id.as_str()),
                                _ => None,
                            };
                            match on_name {
                                None => self.err_at(
                                    on_e.span,
                                    "E-NAME",
                                    format!(
                                        "joint '{name}': `on …` must name a declared joint it rides"
                                    ),
                                ),
                                Some(on_name) if !self.shape_joint_names.contains(on_name) => self
                                    .err_at(
                                        on_e.span,
                                        "E-NAME",
                                        format!(
                                            "joint '{name}': `on {on_name}` must name a declared \
                                             joint it rides"
                                        ),
                                    ),
                                Some(on_name) if on_name == name => self.err(
                                    "E-NAME",
                                    format!("joint '{name}' cannot ride itself"),
                                ),
                                _ => {}
                            }
                        }
                        // the joint-kind ↔ anchor-sort law (E-DOF / E-SORT) + freed-DOF
                        // accounting.
                        self.check_joint_dof(name, kind, to.as_ref(), by.as_ref(), dof.as_ref());
                    }
                }
                // Bind the joint's DOF name so later members resolve it (the
                // joint NAME itself was already prebound). We deliberately do NOT
                // re-bind the joint name here: the reference keeps joint names in a
                // SEPARATE namespace (`_joint_names`) from the value table, so a
                // same-named value binding (`surface cc` over a `joint cc`) must
                // survive — else a boolean on the shadowed surface (`… ∪ cc`)
                // mis-resolves to the joint's `Any` and skips its E-CAP/E-SORT.
                if let Some(d) = dof {
                    self.walk_dof(d);
                }
            }
            StmtKind::Sequence { .. } => {} // `check_clips`
            StmtKind::Rangeset { name, axes } => self.check_rangeset(name, axes),
            StmtKind::Loadout { name, entries } => self.check_loadout(name, entries),
            StmtKind::Animate { name, mode, domain, period, rate, ease, .. } => {
                for e in [domain, period, rate].into_iter().flatten() {
                    self.infer(e);
                }
                // `check_animate` infers the `ease:` value itself, with its Ease
                // positions marked (`ease_words`); a second, unmarked inference
                // here would read an easing word through a binding of its name.
                if self.shape_body.is_none() {
                    if let Some(e) = ease {
                        self.infer(e);
                    }
                }
                // `check_animate` (checker.py 2235): the per-channel diagnostics
                // (E-DELIM / W-ANIM-DEAD / E-NAME / E-ANIM / W-DETACH / I-RIG). It
                // needs the whole shape body (taint / relation resolution), so clone
                // it off the field the surrounding `check_shape` set.
                if let Some(shape) = self.shape_body.clone() {
                    self.check_animate(
                        name,
                        mode.as_deref(),
                        domain.as_ref(),
                        period.as_ref(),
                        rate.as_ref(),
                        ease.as_ref(),
                        &shape,
                    );
                }
            }
            StmtKind::Shape { body, .. } => self.check_shape(body),
            StmtKind::Import { .. } => {}
        }
    }

    fn walk_dof(&mut self, d: &Dof) {
        match d {
            Dof::Coupled { name, expr, .. } => {
                self.in_dof_driver = true;
                self.infer(expr);
                self.in_dof_driver = false;
                self.bind(name, "dof", Type::new(SCALAR));
            }
            Dof::Param { name, kind, domain, rest } => {
                if let Some(dm) = domain {
                    self.walk_domain(dm);
                }
                if let Some(r) = rest {
                    self.infer(r);
                }
                // a joint DOF is a param too — same W-RANGE natural-band lint
                // (`check_joint` synthesizes a `ParamStmt` for `check_param_domain`).
                if let Some(k) = kind {
                    self.check_param_range(name, k, domain.as_ref(), rest.as_ref());
                }
                self.bind(
                    name,
                    "dof",
                    Type::new(kind.as_deref().map_or(SCALAR, param_kind_sort)),
                );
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

    /// `_const` (checker.py 3196): best-effort constant fold of a numeric literal
    /// expression — `Num` / a constant name / unary neg / `+`/`-`/`*`/`/`. `None`
    /// when any leaf isn't compile-time constant.
    fn const_fold(&self, e: &Expr) -> Option<f64> {
        const_expr(e)
    }

    /// A literal `a..b`, or a value of the sort `Range`.
    fn is_band(&mut self, e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Range(..)) || self.infer_quiet(e).sort == RANGE
    }

    /// `_spacing_form`: the form of a spacing argument.
    fn spacing_form(&mut self, node: &Expr) -> crate::signatures::Spacing {
        use crate::signatures::Spacing;
        if let ExprKind::Vec(items) = &node.kind {
            if items.iter().any(|x| self.is_band(x)) {
                return Spacing::Ranges;
            }
            let nested =
                items.iter().any(|x| matches!(x.kind, ExprKind::Vec(_)) || self.infer_quiet(x).sort == VEC);
            return match nested {
                true => Spacing::Nested,
                false if items.len() == 2 => Spacing::Vector,
                false => Spacing::Other,
            };
        }
        if self.is_band(node) {
            return Spacing::Range;
        }
        if self.infer_quiet(node).sort == VEC { Spacing::Vector } else { Spacing::Other }
    }

    /// `_check_along`: the arguments that a row on a path takes, and the rail.
    fn check_along(&mut self, pos: &[Expr], named: &[(String, Expr)], clauses: &[(String, Expr)]) {
        let rail = Self::clause(clauses, "along");
        let on = Self::clause(clauses, "on").is_some();
        if let Some(msg) = crate::signatures::along_error(named, rail.is_some(), on) {
            self.err("E-ARG", msg);
        }
        let Some(rail) = rail else { return };
        let step = named.iter().find(|(k, _)| k == "offset").map(|(_, v)| v).or(pos.get(1));
        if let Some(s) = step.filter(|s| matches!(s.kind, ExprKind::Vec(_) | ExprKind::Range(..))) {
            self.err_at(s.span, "E-ARG", crate::signatures::ALONG_OFFSET.into());
        }
        let rt = self.infer(rail);
        if rt.sort == PATH && !rt.has(FRAMED) {
            self.err("E-CAP", "the path of a row (along …) must be a Framed Path (§9.4)".into());
        } else if rt.sort != PATH && rt.sort != ANY {
            let hint = sibling_hint(rail, "Path");
            self.err("E-SORT", format!("`linear … along` takes a Path, not a {}{hint}.", rt.sort));
        }
    }

    /// The defining expression of a shape-body `let name = …` (honouring shadows:
    /// a param/arg of the same name is NOT that let). Used by [`Sem::range_bounds`]
    /// to reach a bound range's endpoints. (The reference also consults top-level
    /// lets; no corpus param uses one, and the parity oracle would catch it.)
    /// `_check_pitch_mapping` (checker.py): E-TEX-METRIC (texture-sort plan
    /// §2.4). A `pitch:` leaf repeats per metre, so it needs a METRIC mapping;
    /// `uv:chart` on a conical or a spherical surface has none (`chart.rs`:
    /// `metric = false`), so the finish is refused. The walk follows `let`
    /// names, `material(...)`, `mix(...)` and lists.
    fn check_pitch_mapping(&mut self, subject: &Expr, material: Option<&Expr>, uv: Option<&str>) -> bool {
        if uv != Some("chart") {
            return false;
        }
        let Some(m) = material else { return false };
        let Some(head) = self.chart_head(subject, 0) else { return false };
        if head != "conical" && head != "spherical" {
            return false;
        }
        if let Some(start) = self.pitch_leaf(m, 0, "pitch", "") {
            let at = crate::texdecode::position(self.root_src.as_deref(), start);
            self.err(
                "E-TEX-METRIC",
                format!(
                    "the `pitch:` texture at {at} repeats per metre, but `uv:chart` on a \
                     {head} surface has no metric scale (its chart units are angles). Use \
                     `scale:` on that texture, or a metric mapping such as `uv:box`"
                ),
            );
            return true;
        }
        false
    }

    fn chart_head(&self, e: &Expr, depth: u32) -> Option<String> {
        if depth > 16 {
            return None;
        }
        match &e.kind {
            ExprKind::Name(n) => self.resolve_let_expr(n).and_then(|r| self.chart_head(&r, depth + 1)),
            // a selector with no arguments needs no parentheses: `spherical on ball`
            ExprKind::Clause { word, head, .. } if word == "on" => match &head.kind {
                ExprKind::Name(n) => Some(n.clone()),
                _ => ref_call_head(head).map(str::to_string),
            },
            _ => None,
        }
    }

    /// Does a `finish` of `subject` paint a flush decal: a mark that no `emboss` or `engrave`
    /// raises (`_flat_mark`)?
    fn is_flat_mark(&mut self, subject: &Expr) -> bool {
        matches!(&subject.kind, ExprKind::Name(n) if self.is_charted_binding(n)
            && !self.shape_body.iter().flat_map(|b| b.iter()).any(|s| {
                matches!(&s.kind, StmtKind::Relief { subject: raised, .. }
                    if matches!(&raised.kind, ExprKind::Name(t) if *t == *n))
            }))
    }

    /// `_check_mark_alpha`: a Texture for `alpha:` is E-SORT where the target is not a flat mark.
    fn check_mark_alpha(&mut self, subject: &Expr, material: Option<&Expr>) -> bool {
        if self.is_flat_mark(subject) {
            return false;
        }
        let Some(at) = material.and_then(|m| self.alpha_texture(m, 0)) else { return false };
        self.err_at(at, "E-SORT", crate::signatures::ALPHA_OF_A_MARK.into());
        true
    }

    /// The first Texture that is the `alpha:` of a `material` that `e` reaches (`_alpha_texture`).
    fn alpha_texture(&mut self, e: &Expr, depth: u32) -> Option<Span> {
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ExprKind::Name(n) => {
                let r = self.resolve_let_expr(n)?;
                self.alpha_texture(&r, depth + 1)
            }
            ExprKind::List(items) => items.iter().find_map(|it| self.alpha_texture(it, depth + 1)),
            ExprKind::Call { head, named, .. } if matches!(&head.kind, ExprKind::Name(h) if h == "material") => {
                let v = named_get(named, "alpha")?;
                (self.infer_quiet(v).sort == TEXTURE).then_some(v.span)
            }
            _ => None,
        }
    }

    /// `_check_frame_mapping`: a leaf with `frame:` or `stretch:` is a field in space.
    /// `uv:chart` reads a pattern in 2-D, where neither has a meaning. On a flush decal a leaf
    /// with a `frame:` reads the part below, and a leaf with `stretch:` alone reads the mark,
    /// which has no normal to stretch along.
    fn check_frame_mapping(&mut self, subject: &Expr, material: Option<&Expr>, uv: Option<&str>) -> bool {
        let Some(m) = material else { return false };
        if self.is_flat_mark(subject) {
            let Some(start) = self.pitch_leaf(m, 0, "stretch", "frame") else { return false };
            let at = crate::texdecode::position(self.root_src.as_deref(), start);
            self.err(
                "E-ARG",
                format!(
                    "the `stretch:` texture at {at} is a field in space, but a flat decal reads a \
                     pattern along the surface. Give the texture a `frame:`, and it reads the part \
                     below the mark"
                ),
            );
            return true;
        }
        if uv != Some("chart") {
            return false;
        }
        for key in ["frame", "stretch"] {
            if let Some(start) = self.pitch_leaf(m, 0, key, "") {
                let at = crate::texdecode::position(self.root_src.as_deref(), start);
                self.err(
                    "E-ARG",
                    format!(
                        "the `{key}:` texture at {at} is a field in space, but `uv:chart` reads a \
                         pattern along the surface. Remove `{key}:`, or use `uv:box`"
                    ),
                );
                return true;
            }
        }
        false
    }

    /// The byte offset of the first leaf with the argument `key` and without `but` that `e` reaches.
    fn pitch_leaf(&self, e: &Expr, depth: u32, key: &str, but: &str) -> Option<u32> {
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ExprKind::Name(n) => self.resolve_let_expr(n).and_then(|r| self.pitch_leaf(&r, depth + 1, key, but)),
            ExprKind::List(items) => items.iter().find_map(|it| self.pitch_leaf(it, depth + 1, key, but)),
            ExprKind::Call { head, pos, named } => {
                let h = match &head.kind {
                    ExprKind::Name(n) => n.as_str(),
                    _ => return None,
                };
                match h {
                    "texture" | "pattern" => {
                        let has = |w: &str| named.iter().any(|(k, _)| k == w);
                        (has(key) && !has(but)).then_some(e.span.start).or_else(|| {
                            self.pitch_leaf(named_get(named, "phase")?, depth + 1, key, but)
                        })
                    }
                    // the texture of an `inside:` is a field in the part, whatever `uv:` says
                    "material" | "mix" | "smoothstep" | "clamp" | "remap" => pos
                        .iter()
                        .chain(named.iter().filter(|(k, _)| k != "inside").map(|(_, v)| v))
                        .find_map(|a| self.pitch_leaf(a, depth + 1, key, but)),
                    _ => None,
                }
            }
            // the lifted ring operations (plan step 2) hold a texture tree too
            ExprKind::Bin(op, l, r) if matches!(op.as_str(), "+" | "-" | "*") => self
                .pitch_leaf(l, depth + 1, key, but)
                .or_else(|| self.pitch_leaf(r, depth + 1, key, but)),
            _ => None,
        }
    }

    fn resolve_let_expr(&self, name: &str) -> Option<Expr> {
        if matches!(self.lookup(name), Some((form, _)) if form != "let" && form != "import") {
            return None;
        }
        let own = self.shape_body.iter().flatten().find_map(|st| match &st.kind {
            StmtKind::Let { name: n, value, .. } | StmtKind::Def { name: n, value } if n == name => {
                Some(value.clone())
            }
            _ => None,
        });
        own.or_else(|| self.top_lets.get(name).cloned())
    }

    /// `_written`: the expression behind a chain of `let` names (and `anchor` names).
    fn written(&self, e: &Expr, anchors: bool) -> Expr {
        let mut n = e.clone();
        for _ in 0..32 {
            let ExprKind::Name(id) = &n.kind else { break };
            let anchor = || {
                self.shape_body.as_ref()?.iter().find_map(|st| match &st.kind {
                    StmtKind::Named { tag: NamedTag::Anchor, name, value } if name == id => {
                        Some(value.clone())
                    }
                    _ => None,
                })
            };
            let d = (self.block_lets.iter().rev().find_map(|f| f.get(id).cloned()))
                .or_else(|| self.resolve_let_expr(id))
                .or_else(|| match self.lookup(id) {
                    Some(("let", _)) => self.top_lets.get(id).cloned(),
                    _ => None,
                })
                .or_else(|| if anchors { anchor() } else { None });
            let Some(d) = d else { break };
            n = d;
        }
        n
    }

    /// `_unbounded`: does the text show a solid that a `halfspace` does not bound?
    fn unbounded(&self, e: &Expr, depth: usize) -> bool {
        let n = self.written(e, false);
        if depth > 32 {
            return false;
        }
        let any = |xs: &[Expr]| xs.iter().any(|x| self.unbounded(x, depth + 1));
        match &n.kind {
            ExprKind::Pipe(l, _) => self.unbounded(l, depth + 1),
            ExprKind::Bin(op, l, r) => {
                let a = self.unbounded(l, depth + 1);
                match op.as_str() {
                    "∖" | "difference" => a,
                    "∩" | "intersect" => a && self.unbounded(r, depth + 1),
                    _ => a || self.unbounded(r, depth + 1),
                }
            }
            ExprKind::List(items) => any(items),
            ExprKind::Call { pos, .. } => match call_head(&n) {
                Some("halfspace") => true,
                Some("mesh" | "weld") => any(pos),
                _ => false,
            },
            _ => false,
        }
    }

    /// `_check_hull_operand`: infer the operand of a `hull`, and refuse a value that has
    /// no points (§3.6).
    fn check_hull_operand(&mut self, n: &Expr) {
        if let ExprKind::List(items) = &n.kind {
            for it in items {
                self.check_hull_operand(it);
            }
            return;
        }
        let mut t = self.infer(n);
        while t.sort == GROUP {
            match t.elem {
                Some(e) => t = *e,
                None => break,
            }
        }
        let shape = t.sort == SOLID || t.sort == SURFACE;
        if shape && self.unbounded(n, 0)
            || t.has(UNBOUNDED)
        {
            self.err_at(n.span, "E-CAP", "`hull` needs a bounded solid, and a `halfspace` has no \
                end. Cut a solid with it first: `hull(s ∩ halfspace(…))` (§3.6)".into());
        } else if t.sort == SURFACE && (t.has(INCIDENT) || t.has(crate::types::CHARTED)) {
            self.err_at(n.span, "E-CAP", "`hull` needs a shape with points of its own, and this is \
                a place on a solid. Use the solid, or a flat shape at that place (§3.6)".into());
        } else if !shape
            && !matches!(t.sort.as_str(), s if s == PATH || s == POINT || s == VEC
                || s == GROUP || s == ANY || s == crate::types::EMPTY)
            && call_head(&self.written(n, true)) != Some("point")
            // a `fn` under the name `hull` is E-SHADOW-HEAD, and its argument is no operand
            && !self.fn_valued(&ExprKind::Name("hull".into()).bare(), 0)
        {
            self.err_at(n.span, "E-SORT", format!("`hull` takes solids, flat regions, paths and \
                points, in one list — got {} (§3.6)", t.sort));
        }
    }

    /// `_check_region_round`: E-CAP for a `round(r)` of a flat region that has no exact
    /// outline, where the source shows it. `loft::round_region` decides every other case
    /// at build time.
    fn check_region_round(&mut self, pos: &[Expr], round: &[(String, Expr)]) {
        let Some(mut n) = pos.first().cloned() else { return };
        let mut scaled = false;
        for _ in 0..32 {
            let next = match &n.kind {
                ExprKind::Name(id) => match self.resolve_let_expr(id) {
                    Some(d) => d,
                    None => return,
                },
                ExprKind::Pipe(l, r) => match call_head(r) {
                    Some("move" | "rotx" | "roty" | "rotz" | "rotate") => (**l).clone(),
                    Some("scale") => {
                        scaled = true;
                        (**l).clone()
                    }
                    _ => return,
                },
                _ => break,
            };
            n = next;
        }
        if call_head(&n) == Some("hull") {
            self.err("E-CAP", "`round` of a `hull` has no exact outline. Round the shapes \
                inside the hull (§3.4)".into());
            return;
        }
        let boolean = match &n.kind {
            ExprKind::Bin(op, ..) => {
                matches!(op.as_str(), "∪" | "∩" | "union" | "intersect")
            }
            _ => call_head(&n) == Some("weld"),
        };
        if boolean {
            self.err("E-CAP", "`round` of a union or an intersection of regions has no \
                exact outline. Round each region before the boolean (§3.4)".into());
            return;
        }
        let ExprKind::Call { pos: args, named, .. } = &n.kind else { return };
        match call_head(&n) {
            Some("sector") => self.err("E-CAP", "`round` of a `sector` has no exact outline: \
                an arc meets another edge at a corner. Only a corner between two straight \
                edges has an exact fillet (§3.4)".into()),
            Some(h @ ("quad" | "square" | "plane")) if !scaled => {
                if h == "plane" && named.iter().any(|(k, _)| k != "size") {
                    return;
                }
                let radius = round.iter().find(|(k, _)| k == "radius" || k == "fillet");
                let Some(radius) = pos.get(1).or(radius.map(|(_, e)| e)) else { return };
                let args = args.iter().chain(named.iter().map(|(_, e)| e));
                let size: Option<Vec<f64>> = args.map(|p| self.const_fold(p)).collect();
                let (Some(size), Some(r)) = (size, self.const_fold(radius)) else { return };
                let least = size.iter().copied().fold(f64::INFINITY, f64::min);
                if 2.0 * r > least * (1.0 + 1e-9) {
                    self.err("E-CAP", "`round` does not fit this region: two corners need more \
                        than the whole length of the edge between them. Use a smaller radius \
                        (§3.4)".into());
                }
            }
            _ => {}
        }
    }

    /// `_range_bounds` (checker.py 3154): the `(lo, hi)` endpoints of a range
    /// value — a literal `lo..hi`, a bound range name, unary neg, or endpoint-wise
    /// arithmetic (`R±R`, `R*k`, `k*R`, `R/k`). `None` if `e` isn't a range; an
    /// endpoint is `None` when it isn't a compile-time constant. A reversed range
    /// is returned as-is — the lints judge membership by the interval it spans.
    fn range_bounds(&self, e: &Expr, depth: u32) -> Option<(Option<f64>, Option<f64>)> {
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ExprKind::Range(lo, hi) => {
                Some((self.const_fold(lo), self.const_fold(hi)))
            }
            ExprKind::Name(id) => {
                let inner = self.resolve_let_expr(id)?;
                self.range_bounds(&inner, depth + 1)
            }
            ExprKind::Unary(op, x) if op == "neg" || op == "-" => {
                let (lo, hi) = self.range_bounds(x, depth + 1)?;
                Some((lo.map(|v| -v), hi.map(|v| -v)))
            }
            ExprKind::Bin(op, l, r) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
                let lb = self.range_bounds(l, depth + 1);
                let rb = self.range_bounds(r, depth + 1);
                let pair = |a: Option<f64>, b: Option<f64>, f: &dyn Fn(f64, f64) -> Option<f64>| {
                    match (a, b) {
                        (Some(a), Some(b)) => f(a, b),
                        _ => None,
                    }
                };
                match (&lb, &rb) {
                    // R ± R — endpoint-wise
                    (Some(lb), Some(rb)) if op == "+" || op == "-" => {
                        let f: &dyn Fn(f64, f64) -> Option<f64> = if op == "+" {
                            &|a, b| Some(a + b)
                        } else {
                            &|a, b| Some(a - b)
                        };
                        Some((pair(lb.0, rb.0, f), pair(lb.1, rb.1, f)))
                    }
                    // R * k  /  R / k — scale by a scalar on the right
                    (Some(lb), None) if op == "*" || op == "/" => {
                        let k = self.const_fold(r);
                        let f: &dyn Fn(f64, f64) -> Option<f64> = if op == "*" {
                            &|a, b| Some(a * b)
                        } else {
                            &|a, b| if b != 0.0 { Some(a / b) } else { None }
                        };
                        Some((pair(lb.0, k, f), pair(lb.1, k, f)))
                    }
                    // k * R — scale by a scalar on the left
                    (None, Some(rb)) if op == "*" => {
                        let k = self.const_fold(l);
                        let f: &dyn Fn(f64, f64) -> Option<f64> = &|a, b| Some(a * b);
                        Some((pair(rb.0, k, f), pair(rb.1, k, f)))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// `_is_animated` (checker.py 2426): does the current shape body drive `name`
    /// with an `animate` statement, directly OR via the joint whose DOF `name`
    /// belongs to? (An animated `length` DOF is a displacement channel — 0 is
    /// its rest, not a degenerate size — so its zero-lint is skipped.) Animating
    /// a joint by its OWN name is equivalent to animating its `dof_name` — the
    /// same equivalence `check_animate`'s `joint_chan` set applies — so a DOF
    /// synthesized from a joint (`check_param_range` called with `name =
    /// dof_name`) must recognize both spellings, matching the idiomatic
    /// `animate <joint_name> …` corpus usage.
    fn param_is_animated(&self, name: &str) -> bool {
        let Some(body) = self.shape_body.as_ref() else {
            return false;
        };
        let animated = |n: &str| {
            body.iter()
                .any(|st| matches!(&st.kind, StmtKind::Animate { name: an, .. } if an == n))
        };
        if animated(name) {
            return true;
        }
        body.iter().any(|st| match &st.kind {
            StmtKind::Joint { name: jn, dof, .. } => {
                let dof_name = match dof {
                    Some(Dof::Coupled { name, .. }) => Some(name.as_str()),
                    Some(Dof::Param { name, .. }) => Some(name.as_str()),
                    None => None,
                };
                dof_name == Some(name) && animated(jn)
            }
            _ => false,
        })
    }

    /// `check_param_domain` + `_kind_lint` (checker.py 3067/3115): the WARNING band
    /// of a param's declared domain plus the hard default-in-domain `E-CONSTR`.
    /// Each concrete value the param can take (range endpoints, choice items,
    /// default) is judged against its kind's natural range — an angle beyond ±tau,
    /// a ratio outside `[0,1]`, a non-positive scale, a degenerate `0`
    /// count/length — as a `W-RANGE` nudge. Then the DEFAULT is judged against the
    /// author's own `in …` declaration (a range interval or a choice set): a
    /// default that contradicts it is an `E-CONSTR` (§11). Unlike W-CONST (which
    /// lives in `check_param`'s tail, param-statements-only), this whole body IS
    /// `check_param_domain` — `check_joint` synthesizes a `ParamStmt` carrying the
    /// DOF's default and calls it directly, so BOTH a param AND a joint DOF reach
    /// the default-in-domain check. (The `_kind_hard` math E-CONSTR is not ported.)
    fn check_param_range(&mut self, name: &str, kind: &str, domain: Option<&Domain>, default: Option<&Expr>) {
        let mut bounds: Vec<(&'static str, f64)> = Vec::new();
        match domain {
            Some(Domain::Range(e)) => {
                if let Some((lo, hi)) = self.range_bounds(e, 0) {
                    if let Some(lo) = lo {
                        bounds.push(("lower bound", lo));
                    }
                    if let Some(hi) = hi {
                        bounds.push(("upper bound", hi));
                    }
                }
            }
            Some(Domain::Choice(items)) => {
                for it in items {
                    if let Some(v) = self.const_fold(it) {
                        bounds.push(("choice", v));
                    }
                }
            }
            None => {}
        }
        if let Some(d) = default {
            if let Some(v) = self.const_fold(d) {
                bounds.push(("default", v));
            }
        }
        for (label, v) in bounds {
            self.kind_hard(name, &kind.to_ascii_lowercase(), label, v);
            self.kind_lint(name, kind, label, v);
        }

        // default must lie in the declared domain (both literal). A reversed range
        // (lo > hi) is a legal value — judge membership by the interval it spans.
        // (`check_param_domain` tail, checker.py 3086.)
        if let Some(dval) = default.and_then(|d| self.const_fold(d)) {
            match domain {
                Some(Domain::Range(e)) => {
                    if let Some((Some(lo), Some(hi))) = self.range_bounds(e, 0) {
                        if !(lo.min(hi) <= dval && dval <= lo.max(hi)) {
                            self.err(
                                "E-CONSTR",
                                format!(
                                    "param '{name}': default {dval} outside domain {lo}..{hi} (§11)"
                                ),
                            );
                        }
                    }
                }
                Some(Domain::Choice(items)) => {
                    let folded: Vec<f64> =
                        items.iter().filter_map(|it| self.const_fold(it)).collect();
                    // fires only when EVERY item is const-foldable (all-literal set)
                    if folded.len() == items.len() && !folded.contains(&dval) {
                        self.err(
                            "E-CONSTR",
                            format!("param '{name}': default {dval} not in choice set (§11)"),
                        );
                    }
                }
                None => {}
            }
        }
    }

    /// The values that no param of the kind can have — `_kind_hard`.
    fn kind_hard(&mut self, name: &str, kind: &str, label: &str, v: f64) {
        let whole = (v - v.round()).abs() < 1e-9;
        let must = match kind {
            "count" | "index" if !whole || v < 0.0 => "be a non-negative integer",
            "length" if v < 0.0 => "be ≥ 0",
            "bool" if v != 0.0 && v != 1.0 => "be 0/1 (true/false)",
            _ => return,
        };
        self.err("E-CONSTR", format!("param '{name}': {kind} {label} {v} must {must} (§6)"));
    }

    /// One `W-RANGE` band test for a single (kind, value) — `_kind_lint`.
    fn kind_lint(&mut self, name: &str, kind: &str, label: &str, v: f64) {
        match kind {
            "angle" if v.abs() > TAU + 1e-9 => self.err(
                "W-RANGE",
                format!(
                    "param '{name}': angle {label} {v} exceeds ±tau — beyond one full turn is \
                     redundant (rotation is periodic). An angle is in radians{}. If this is a \
                     deliberate multi-turn accumulator (a spiral param), don't declare it \
                     `kind: angle` — carry it as a plain `distance`/unitless value and scale \
                     by `tau` at the use site (§6)",
                    degrees_repair(v)
                ),
            ),
            "ratio" if !(-1e-9..=1.0 + 1e-9).contains(&v) => self.err(
                "W-RANGE",
                format!(
                    "param '{name}': ratio {label} {v} is outside [0, 1] — the natural \
                     normalized range (§6)"
                ),
            ),
            "scale" if v <= 0.0 => self.err(
                "W-RANGE",
                format!(
                    "param '{name}': scale {label} {v} ≤ 0 — 0 collapses, negative reflects. \
                     If a sign-flip mirror (an animated scale channel sweeping through 0) is \
                     intended, this is fine; if this is a stray default, fix it (§6)"
                ),
            ),
            "count" | "length" if v.abs() < 1e-9 => {
                // an ANIMATED length is a displacement channel — 0 is its rest.
                if kind == "length" && self.param_is_animated(name) {
                    return;
                }
                self.err(
                    "W-RANGE",
                    format!(
                        "param '{name}': {kind} {label} 0 is degenerate (empty / zero-size) (§6)"
                    ),
                );
            }
            _ => {}
        }
    }

    /// `check_param` (checker.py 3050-3064): a param pinned to a SINGLE value —
    /// a one-element choice set, or a continuous range domain whose bounds
    /// resolve equal (`|lo-hi| < 1e-12`, both endpoints known) — isn't a search
    /// variable at all; steer to `let`. Param-statement only: `check_joint`
    /// synthesizes a bare `ParamStmt` and calls `check_param_domain` directly
    /// for a DOF's W-RANGE band lint, never `check_param` itself, so a joint
    /// DOF domain does NOT get this nudge.
    fn check_param_const(&mut self, name: &str, domain: Option<&Domain>) {
        match domain {
            Some(Domain::Choice(items)) => {
                if items.len() == 1 {
                    self.err(
                        "W-CONST",
                        format!(
                            "param '{name}' has a one-element choice set — it cannot vary; \
                             use a `let` (§11)"
                        ),
                    );
                }
            }
            Some(Domain::Range(e)) => {
                if let Some((Some(lo), Some(hi))) = self.range_bounds(e, 0) {
                    if (lo - hi).abs() < 1e-12 {
                        self.err(
                            "W-CONST",
                            format!(
                                "param '{name}' has a single-value domain {lo}..{hi} — it \
                                 cannot vary; use a `let` for a derived/constant value (§11)"
                            ),
                        );
                    }
                }
            }
            None => {}
        }
    }

    /// `_polygon_dropped_z` (checker.py 1866-1876): true if a `polygon` call's
    /// first positional arg is a point list where some point is a ≥3-component
    /// vector whose z (3rd component) is NOT a literal `Num` near 0 — z is
    /// forced to 0, so such a point cannot have meant what it says. A
    /// non-literal z (e.g. a name) also counts as flat, per the reference's
    /// `not (isinstance(z, Num) and abs(z.val) < 1e-12)` — this is a
    /// deliberately narrow "is it SAFE" test, not an evaluation of z. An
    /// explicit literal zero (`(x,y,0)`) and a bare 2-tuple are both fine —
    /// only a z the checker cannot prove is zero trips this.
    fn polygon_dropped_z(&self, pos: &[Expr]) -> bool {
        let Some(Expr { kind: ExprKind::List(items), .. }) = pos.first() else {
            return false;
        };
        for pt in items {
            if let ExprKind::Vec(comps) = &pt.kind {
                if comps.len() >= 3 {
                    let z = &comps[2];
                    let flat_zero =
                        matches!(&z.kind, ExprKind::Num(s) if const_num(s).is_some_and(|v| v.abs() < 1e-12));
                    if !flat_zero {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `_lint_polygon_flat` (checker.py 1878-1889): `E-POLYGON-FLAT` — a
    /// `polygon` point carries a non-zero (or non-literal) z, which `polygon`
    /// FORCES to 0 (lays points in the XY plane). HARD error, not a warning: a
    /// point the checker cannot prove is at z=0 cannot have meant what it
    /// says, so the profile is refused outright rather than silently
    /// flattened. A literal `(x,y,0)` and a bare 2-tuple both stay legal.
    /// Fires once per polygon call.
    fn lint_polygon_flat(&mut self, pos: &[Expr]) {
        if self.polygon_dropped_z(pos) {
            self.err(
                "E-POLYGON-FLAT",
                "`polygon` lays its points in the XY plane and FORCES the z \
                 coordinate to 0, but a point here has a non-zero z — the profile \
                 is refused (it cannot have meant what it says). For a profile WITH \
                 height (e.g. a `revolve` cup/vase/bell), use a `polyline`/`catmull` \
                 of (radius, 0, height) points in the XZ plane instead."
                    .to_string(),
            );
        }
    }

    /// `_revolve_flat_base` (checker.py 1936-1985): trace a `revolve` profile
    /// expression down to a FLAT XY-plane primitive reached with NO reorientation.
    /// Returns `(head, prim_pos, off, certain)` — the flat prim's head, its
    /// positional args (for the polygon-z / disc-radius checks), the accumulated
    /// literal in-plane `move` offset, and whether that offset is statically
    /// certain. A rotation into another plane (`rotx`/`roty`/…) makes it a genuine
    /// solid of revolution → `None` (bail). Peels `|>` pipes and plain transform
    /// calls (`move`/`scale`/`round`/`bevel` keep the plane), and resolves a
    /// `let`/`part` name to its defining expression.
    fn revolve_flat_base(
        &self,
        node: &Expr,
        depth: u32,
        off: (f64, f64),
        certain: bool,
    ) -> Option<RevolveFlatBase> {
        if depth > 24 {
            return None;
        }
        match &node.kind {
            // a pipe `subject |> transform` — the transform is `node.right`.
            ExprKind::Pipe(left, right) => {
                let head = match &right.kind {
                    ExprKind::Call { head, .. } => match &head.kind {
                        ExprKind::Name(h) => Some(h.as_str()),
                        _ => None,
                    },
                    ExprKind::Name(h) => Some(h.as_str()),
                    _ => None,
                };
                if head.is_some_and(is_rev_rot) {
                    return None;
                }
                if head.is_none() || head.is_some_and(is_rev_pass) {
                    let (mut off, mut certain) = (off, certain);
                    if head == Some("move") {
                        // the pipe's right is the `move(<offset>)` call — its pos[0]
                        // is the offset vector (the subject is on the pipe's left).
                        let rpos = match &right.kind {
                            ExprKind::Call { pos, .. } => pos.as_slice(),
                            _ => &[],
                        };
                        match move_xy(rpos) {
                            Some(d) => off = (off.0 + d.0, off.1 + d.1),
                            None => certain = false,
                        }
                    } else if head == Some("scale") && (off.0.abs() > 1e-9 || off.1.abs() > 1e-9)
                    {
                        certain = false; // scaling relocates an off-axis profile
                    }
                    return self.revolve_flat_base(left, depth + 1, off, certain);
                }
                None
            }
            // a plain transform/prim call in non-pipe form.
            ExprKind::Call { head, pos, .. } => {
                let h = match &head.kind {
                    ExprKind::Name(h) => h.as_str(),
                    _ => return None,
                };
                if is_rev_rot(h) {
                    return None;
                }
                if is_rev_pass(h) {
                    let (mut off, mut certain) = (off, certain);
                    if h == "move" {
                        // non-pipe `move(subject, offset)`: pos[0] is the SUBJECT, so
                        // `move_xy` reads a non-vector and drops certainty (mirrors
                        // the reference's `_move_xy(node)` on `node.pos[0]`).
                        match move_xy(pos) {
                            Some(d) => off = (off.0 + d.0, off.1 + d.1),
                            None => certain = false,
                        }
                    } else if h == "scale" && (off.0.abs() > 1e-9 || off.1.abs() > 1e-9) {
                        certain = false;
                    }
                    return pos
                        .first()
                        .and_then(|p| self.revolve_flat_base(p, depth + 1, off, certain));
                }
                if is_flat_prim(h) {
                    return Some((h.to_string(), pos.clone(), off, certain, node.span));
                }
                None
            }
            // a bound name → its `let`/`part` defining expression.
            ExprKind::Name(id) => {
                let body = self.shape_body.as_ref()?;
                for s in body {
                    match &s.kind {
                        StmtKind::Let { name, value, .. } if name == id => {
                            return self.revolve_flat_base(value, depth + 1, off, certain);
                        }
                        StmtKind::Named { tag: NamedTag::Part, name, value } if name == id => {
                            return self.revolve_flat_base(value, depth + 1, off, certain);
                        }
                        _ => {}
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// The params and the body of the `fn` `name` of the shape or of the file.
    fn fn_body(&self, name: &str) -> Option<(Vec<String>, Expr)> {
        let of = |s: &Stmt| match &s.kind {
            StmtKind::Fn { name: n, params, body, .. } if n == name => {
                Some((params.iter().map(|(p, _)| p.clone()).collect(), body.clone()))
            }
            _ => None,
        };
        let here = self.shape_body.iter().flatten().find_map(of);
        here.or_else(|| self.top_fn_bodies.get(name).cloned())
    }

    /// `_closed_lathe` (checker.py): does `e` show a `revolve` by a full turn that encloses
    /// a volume, so no view shows its back: the path ends where it starts, or both its ends
    /// are on the axis (AF-388)? It reads a `polyline` or a `catmull` with literal end points,
    /// through `let` names, and the pipes after the `revolve`.
    /// It reads the one expression of a `fn` too. `hidden` holds the params of that `fn`: their
    /// values are not known here.
    fn closed_lathe(&self, e: &Expr, depth: u32, hidden: &[String]) -> bool {
        let mut e = e;
        let mut args: Vec<&Expr> = Vec::new();
        if let ExprKind::Name(n) = &e.kind {
            return depth <= 16
                && !hidden.contains(n)
                && self.resolve_let_expr(n).is_some_and(|r| self.closed_lathe(&r, depth + 1, &[]));
        }
        while let ExprKind::Pipe(left, right) = &e.kind {
            if call_head(right) == Some("revolve") {
                args.push(left);
                e = right;
            } else if matches!(right.kind, ExprKind::Call { .. }) {
                e = left;
            } else {
                break;
            }
        }
        let ExprKind::Call { pos, named, .. } = &e.kind else { return false };
        if let (true, Some((params, body))) = (args.is_empty(), call_head(e).and_then(|h| self.fn_body(h))) {
            return depth <= 16 && self.closed_lathe(&body, depth + 1, &params);
        }
        if call_head(e) != Some("revolve") {
            return false;
        }
        args.extend(pos);
        let turn = args.get(1).copied().or_else(|| named.iter().find(|(k, _)| k == "angle").map(|(_, v)| v));
        let full = turn.is_none_or(|t| {
            matches!(&t.kind, ExprKind::Name(n) if n == "tau")
                || self.const_fold(t).is_some_and(|v| (v - std::f64::consts::TAU).abs() <= 1e-2)
        });
        let Some(mut path) = args.first().map(|p| (*p).clone()) else { return false };
        for _ in 0..16 {
            let ExprKind::Name(n) = &path.kind else { break };
            let next = self.resolve_let_expr(n).filter(|_| !hidden.contains(n));
            let Some(next) = next else { return false };
            path = next;
        }
        if !full || !matches!(call_head(&path), Some("polyline" | "catmull")) {
            return false;
        }
        let ExprKind::Call { pos, .. } = &path.kind else { return false };
        let Some(Expr { kind: ExprKind::List(points), .. }) = pos.first() else { return false };
        let end = |p: Option<&Expr>| match p.map(|p| &p.kind) {
            Some(ExprKind::Vec(c)) if c.len() == 3 => Some([0, 1, 2].map(|k| self.const_fold(&c[k]))),
            _ => None,
        };
        let (Some(a), Some(b)) = (end(points.first()), end(points.last())) else { return false };
        let on_axis = |p: [Option<f64>; 3]| p[0] == Some(0.0) && p[1] == Some(0.0);
        points.len() >= 3 && ((a == b && !a.contains(&None)) || (on_axis(a) && on_axis(b)))
    }

    /// `_lint_revolve_flat` (checker.py 1987-2035): a `revolve` whose profile is
    /// FLAT in the spin plane. `pos[0]` is the profile, `pos[1]` the optional
    /// angle. Three outcomes:
    /// - a `polygon` that already trips `E-POLYGON-FLAT` → that HARD error owns
    ///   it: the program is already refused for that profile, so no
    ///   `W-REVOLVE-FLAT`/`I-REVOLVE-BAND` piles on top (not a double-warn
    ///   dedup, an error already covers the ground a warning would).
    /// - off the axis by a KNOWN offset (`certain && d > 1e-9`) → `I-REVOLVE-BAND`,
    ///   an improvement advisory (the geometry is a real flat ring band; steer to
    ///   `annulus`/`disc`). Advisory rows are allowed by the isolation filter and
    ///   keep `W-REVOLVE-FLAT` from over-firing on the off-axis case.
    /// - else (centred, or unknown offset) → `W-REVOLVE-FLAT`.
    fn lint_revolve_flat(&mut self, pos: &[Expr], angle: Option<&Expr>) {
        let profile = &pos[0];
        let Some((head, prim_pos, off, certain, at)) =
            self.revolve_flat_base(profile, 0, (0.0, 0.0), true)
        else {
            return;
        };
        if head == "polygon" && self.polygon_dropped_z(&prim_pos) {
            return; // E-POLYGON-FLAT owns this one (a HARD error, not a warning)
        }
        let d = hypot2(off.0, off.1);
        if certain && d > 1e-9 {
            // full turn? (no explicit angle, a literal `tau`, or ~6.28).
            let full = match pos.get(1).or(angle) {
                None => true,
                Some(Expr { kind: ExprKind::Name(n), .. }) if n == "tau" => true,
                Some(Expr { kind: ExprKind::Num(s), .. }) => {
                    const_num(s).is_some_and(|v| (v - std::f64::consts::TAU).abs() < 1e-2)
                }
                _ => false,
            };
            let example = if full
                && head == "disc"
                && matches!(prim_pos.first(), Some(Expr { kind: ExprKind::Num(s), .. }) if const_num(s).is_some())
            {
                let r = prim_pos
                    .first()
                    .and_then(|p| match &p.kind {
                        ExprKind::Num(s) => const_num(s),
                        _ => None,
                    })
                    .unwrap_or(0.0);
                if d > r {
                    format!("`annulus {:.2} {:.2}`", (d - r).max(0.0), d + r)
                } else {
                    format!("`disc {:.2}`", d + r)
                }
            } else {
                "`annulus inner outer`".to_string()
            };
            let tail = if full {
                ""
            } else {
                ", or a `sector ∖ disc` wedge for this partial sweep"
            };
            self.err_at(
            at,
                "I-REVOLVE-BAND",
                format!(
                    "`{head}` here is flat in the spin plane and centred OFF the lathe \
                     axis — revolving it sweeps a flat ring band. Same geometry, cleaner \
                     and cheaper: write the band directly ({example}{tail}) — no revolve, \
                     no mesh sweep. If you meant a RAISED ring (a torus / bowl wall), tip \
                     the profile upright first (`|> rotx (pi/2)`) or revolve a path of \
                     (radius, 0, height) points. (--no-improve to silence.)"
                ),
            );
            return;
        }
        self.err_at(
            at,
            "W-REVOLVE-FLAT",
            format!(
                "`revolve` lathes about +Z, but `{head}` is a FLAT profile in the XY \
                 plane — revolving it directly lathes a flat washer (no height). Author \
                 the generatrix as a `polyline`/`catmull` of (radius, 0, height) points \
                 in the XZ plane (a closed loop → a solid wall, an open silhouette → a \
                 shell); or `rotx` the profile into the XZ plane first."
            ),
        );
    }

    /// The member (`f.normal`, `a.pin`) that the name stands for, or `None`
    /// (`checker.py::_named_member`, AF-54): `to:v` has the type of `to:f.normal`.
    fn named_member(&self, expr: &Expr) -> Option<Expr> {
        Some(self.written(expr, false)).filter(|e| matches!(e.kind, ExprKind::Field(..)))
    }

    /// `anchor_type` (checker.py 3287): the best-effort sort of an anchor target.
    /// A bound Name resolves through the symbol table; a `.port` field access
    /// resolves through role-name heuristics (`.rail`→Path, `.axis`→Axis, …); any
    /// other expression is inferred. `None` = unknown (the caller stays silent —
    /// the reference's safety valve against a false E-DOF).
    fn anchor_type(&mut self, expr: &Expr) -> Option<Type> {
        match &expr.kind {
            ExprKind::Name(id) => match self.named_member(expr) {
                Some(member) => self.anchor_type(&member),
                None => self.lookup(id).map(|(_, ty)| ty),
            },
            ExprKind::Field(base, name) => {
                // a DECLARED port read off a local instance resolves to its
                // declaration's sort — naming a Frame port `rail` must not re-sort
                // it. (`gantry.track` → the `track` anchor of the shape `gantry`
                // instances.) Selectors on raw solids fall to the name heuristics.
                if let ExprKind::Name(bid) = &base.kind {
                    if let Some(body) = self.instance_shape_def(bid) {
                        if let Some(srt) = body.iter().find_map(|m| match &m.kind {
                            StmtKind::Named { tag: NamedTag::Anchor, name: an, value }
                                if an == name =>
                            {
                                anchor_decl_sort(value, &defmap(&body))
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
            _ => Some(self.infer(expr)),
        }
    }

    /// `_names_host_face` (checker.py, `_lint_by_face_projection`'s helper): does
    /// an attach/joint `to:` NAME a host face? Two shapes reach here: `attach`
    /// keeps a face `to:` UNPROJECTED (a bare Surface, pinned by `at:`/`roll:`);
    /// `joint` always projects its pivot (a Surface `to:` is hard-refused for a
    /// non-travel joint), so its `to:` is legally `<face> @ (coord)`. Both name a
    /// host face; only the outer shape differs. Strip at most ONE `@` layer (a
    /// joint's pivot projection) and test the Surface sort underneath either way.
    /// Returns the host face's TYPE (so a caller can read its PLANAR facet), or
    /// `None` when `to` does not name a face at all.
    fn names_host_face(&mut self, to: &Expr) -> Option<Type> {
        if let Some(ty) = self.anchor_type(to) {
            if ty.sort == SURFACE {
                return Some(ty);
            }
        }
        if let ExprKind::At(base, _) = &to.kind {
            let bty = self.infer(base);
            if bty.sort == SURFACE {
                return Some(bty);
            }
        }
        None
    }

    /// `_decl_expr_is_face_projection` (checker.py): syntactic only — `expr`
    /// lives in ANOTHER shape's body, so it can't be `infer`d in the current
    /// scope. Does an anchor declaration collapse a Surface selector through an
    /// immediate `@`? `anchor mount = planar(…) on housing @ center` matches; a
    /// bare `frame(…)`/`point(…)` anchor, or a Surface anchor left unprojected,
    /// does not.
    fn decl_expr_is_face_projection(expr: &Expr) -> bool {
        let mut e = expr;
        while let ExprKind::Pipe(l, _) = &e.kind {
            e = l; // ports ride pipes; transforms keep sort
        }
        let ExprKind::At(base, _) = &e.kind else {
            return false;
        };
        // `planar(…) on housing` is a `Clause{word:"on", head: Call(planar,…),
        // arg: housing}` in this AST (the Rust parser wraps a trailing relation
        // clause around its base, unlike the reference's `clause_expr` map on
        // the Call itself) — `base_head` unwraps the Clause chain down to the
        // selector's own head.
        matches!(
            base_head(base),
            Some("planar" | "cylindrical" | "spherical" | "tubular")
        )
    }

    /// `_by_projects_face` (checker.py): does `by:` denote a Frame collapsed
    /// from a face? Two spellings reach here: `<Surface> @ (coord)` written
    /// INLINE at the call site (`by:((planar(…) on cap) @ center)`), or a bare
    /// port NAME (`by:mount`) whose own anchor declaration on the SUBJECT's
    /// shape is already such a projection (`anchor mount = planar(…) on
    /// housing @ center`) — the collapse happened at the port's declaration,
    /// invisible at the call site (r44b: `attach pod to:(wall @ (0,0.3))
    /// by:mount`). Silent on any other `by:` shape, and on an opaque subject
    /// (not a locally-instanced part — eval is the truth there).
    fn by_projects_face(&mut self, by: &Expr, subject: Option<&Expr>) -> bool {
        if let ExprKind::At(base, _) = &by.kind {
            return self.infer(base).sort == SURFACE;
        }
        if let ExprKind::Name(by_id) = &by.kind {
            if let Some(ExprKind::Name(subj_id)) = subject.map(|s| &s.kind) {
                if let Some(body) = self.instance_shape_def(subj_id) {
                    if let Some(a) = body.iter().find_map(|m| match &m.kind {
                        StmtKind::Named { tag: NamedTag::Anchor, name, value }
                            if name == by_id =>
                        {
                            Some(value)
                        }
                        _ => None,
                    }) {
                        return Self::decl_expr_is_face_projection(a);
                    }
                }
            }
        }
        false
    }

    /// `_lint_seat_tangent` (checker.py): I-SEAT-TANGENT for both sides of a seat. A flat `by:`
    /// face on a `to:` that `@` took from a curved face. `attach` has the repair `to: <face> at:`.
    /// A joint takes only a frame, so its inset is always 0, and the repair is a fixed foot.
    /// `lint_by_face_projection` keeps the other `by:` cases of `attach`.
    fn lint_seat_tangent(
        &mut self,
        to: &Expr,
        by: Option<&Expr>,
        subject: &Expr,
        roll: Option<&Expr>,
        joint: bool,
    ) {
        use crate::seat_tangent::{kind, overhangs, side, Kind};
        let (Some(by), Some(own)) = (by, self.shape_body.clone()) else { return };
        let ports = |inst: &str| self.seat_shape_body(inst, subject);
        let host = side(to, &own, None, &ports);
        let foot = side(by, &own, Some(subject), &ports);
        if kind(&host.face, &host.body) == Some(Kind::Curved)
            && kind(&foot.face, &foot.body) == Some(Kind::Flat)
        {
            if overhangs(&host, &foot, roll, &own) {
                return;
            }
            if let Some(at) = &host.place {
                let mut fix = format!("`to: {} at: {at}`{}", host.text, host.decl);
                if foot.place.is_some() {
                    fix.push_str(&format!(", and `by: {}`{}", foot.text, foot.decl));
                }
                let msg = if joint {
                    crate::vocab::seat_tangent_joint(&host.text, at, &host.decl)
                } else {
                    crate::vocab::seat_tangent(&fix)
                };
                self.err("I-SEAT-TANGENT", msg);
                return;
            }
        }
        if !joint {
            self.lint_by_face_projection(Some(to), Some(by), Some(subject));
        }
    }

    /// The body of the shape of a local instance, an imported shape included, or of the shape
    /// that a subject `beacon(…)` calls.
    fn seat_shape_body(&self, name: &str, subject: &Expr) -> Option<Vec<Stmt>> {
        if matches!(subject.kind, ExprKind::Call { .. }) && ref_call_head(subject) == Some(name) {
            return self.shape_defs.get(name).cloned();
        }
        self.instance_shape_def(name).or_else(|| {
            let body = self.shape_body.as_ref()?;
            let lets = letmap(body);
            let mut e = body.iter().find_map(|m| match &m.kind {
                StmtKind::Named { tag: NamedTag::Part, name: n, value } if n == name => Some(value),
                _ => None,
            })?;
            e = follow(e, &lets);
            while let ExprKind::Pipe(l, _) = &e.kind {
                e = follow(l, &lets);
            }
            let ExprKind::Call { head, .. } = &e.kind else { return None };
            let ExprKind::Field(alias, member) = &head.kind else { return None };
            let ExprKind::Name(alias) = &alias.kind else { return None };
            self.module_shape_def(alias, member).map(<[Stmt]>::to_vec)
        })
    }

    /// I-SEAT-TANGENT (r44, widened r44b): `by:` denotes `<face> @
    /// center`/`@ (coord)` — a PROJECTION that collapses the subject's mount
    /// face to a Frame before `attach`/`joint` ever see it (see
    /// `by_projects_face` for the two spellings this covers). The seat inset
    /// reads the FACE's extent (opsem §5 "Seat inset"); a Frame carries no
    /// host/face (Part B, ratified) and so seats with inset 0 — a silent
    /// TANGENT seat, not the depth the author likely wanted. The value-level
    /// behavior is correct; this lint is about intent lost at the syntax the
    /// author chose.
    ///
    /// Gate is on the `by:` PORT's own shape (`by_projects_face`) plus the
    /// `to:` target carrying a face (`names_host_face`), MINUS a
    /// statically-planar host (r44b Refinement 2): on a flat chart the
    /// face-vs-frame `by:` makes zero difference (the inset is 0 either way),
    /// so flagging it there is pure noise — and `to:(planar(…) on cover @
    /// center) by:foot` is the cheatsheet's own joint-mount idiom.
    /// `names_host_face`'s Type carries the PLANAR facet through `planar`/
    /// `cap`/a flat 2-D primitive AND through a named `surface`/anchor handle
    /// (its declaration's inferred type is cached on the binding), so this
    /// needs no separate curvature analysis. It does NOT otherwise look at the
    /// HOST's tier — whether a non-tier-1 host declines to compute an inset at
    /// all is the separate, still-open §F.1 question
    /// (agent-plans/2026-07-31-seating-and-frame-consumers.md); this lint must
    /// not, and does not, answer it.
    ///
    /// Silent on a bare Surface `by:` (the correct spelling), on `by:` absent, and
    /// on a projection whose base is already Frame-sorted (a frame-projected-from-
    /// frame has no face to lose — nothing to flag). `place(fs, by:port)` never
    /// reaches this method: it is called only from the Attach/Joint arms, and a
    /// FrameSet `to:` carries no provenance to project from either (Part B).
    fn lint_by_face_projection(
        &mut self,
        to: Option<&Expr>,
        by: Option<&Expr>,
        subject: Option<&Expr>,
    ) {
        let to = match to {
            Some(e) => e,
            None => return,
        };
        let by = match by {
            Some(e) => e,
            None => return,
        };
        if !self.by_projects_face(by, subject) {
            return;
        }
        let host_ty = match self.names_host_face(to) {
            Some(ty) => ty,
            None => return,
        };
        if host_ty.has(PLANAR) {
            return;
        }
        self.err(
            "I-SEAT-TANGENT",
            "`by:` received a frame projected from a face — the seat inset reads the \
             FACE's extent, and a frame seats tangent (inset 0); to seat by depth pass \
             the face itself: `by:(planar(normal:…) on cover)` (--no-improve to \
             silence.)"
                .into(),
        );
    }

    /// `_instance_shape_def` (3236): the body of the shape that the local part
    /// `part_name` instances (head resolved through pipes), or `None` when the
    /// part is opaque / not an instance.
    fn instance_shape_def(&self, part_name: &str) -> Option<Vec<Stmt>> {
        self.instance_shape_in(self.shape_body.as_ref()?, part_name)
    }

    /// The body of the shape that the part `part_name` of the shape `body` instances.
    fn instance_shape_in(&self, body: &[Stmt], part_name: &str) -> Option<Vec<Stmt>> {
        let value = body.iter().find_map(|m| match &m.kind {
            StmtKind::Named { tag: NamedTag::Part, name, value } if name == part_name => Some(value),
            _ => None,
        })?;
        // unwrap pipes: `X() |> move(…)` — ports ride pipes.
        let lets = letmap(body); // `let v = leg()`, `part a = v`
        let mut e = follow(value, &lets);
        while let ExprKind::Pipe(l, _) = &e.kind {
            e = follow(l, &lets);
        }
        let head = match &e.kind {
            ExprKind::Name(h) => Some(h.as_str()),
            ExprKind::Call { head, .. } => match &head.kind {
                ExprKind::Name(h) => Some(h.as_str()),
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

    /// `_check_attach_at`: each name of `at:` and `roll:` resolves, and `at:` is a pair.
    fn check_attach_at(&mut self, at: Option<&Expr>, roll: Option<&Expr>) {
        if let Some(at) = at {
            let word = matches!(&at.kind, ExprKind::Name(w)
                if matches!(w.as_str(), "center" | "centre") && self.lookup(w).is_none());
            if word || !matches!(self.infer(at).sort.as_ref(), VEC | ANY) {
                self.err_at(at.span, "E-ARG", crate::vocab::ATTACH_AT.into());
            }
        }
        if let Some(roll) = roll {
            self.infer(roll);
        }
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
        // step 6 (§F.5, checker.py check_attach): a FrameSet target checked
        // clean and died at eval. attach seats ONE part; `place` is the poser.
        if self.infer(to).sort == FRAMESET {
            self.err(
                "E-SORT",
                "attach `to:` must evaluate to a Frame or Surface — got a \
                 FrameSet; attach seats ONE part. Pose one copy per frame \
                 with `place(<frames>) of { … }` (§4)"
                    .into(),
            );
            return;
        }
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
                    "attach over a 2-D (Surface) anchor must account for 3 DOF: \
                     `at:(u,v) roll:θ` (or omit `roll:` only in the fully pinned \
                     `at:(u,v)` case; pin each or declare a param, §10). For the \
                     face CENTRE: `at:(0.5, 0.5)` — the chart domain is [0,1]², \
                     so this is the fully pinned case (`roll:` defaults to 0)."
                        .into(),
                );
            }
        }
    }

    /// Gates 4 and 2b of `check_joint`: `reversed` on a `travel` is E-DOF and does not stop the
    /// check, so it comes before the test that the subject names a part, which does.
    fn joint_subject_refused(
        &mut self,
        name: &str,
        kind: &str,
        of: &Expr,
        reversed: bool,
        mounted: bool,
    ) -> bool {
        if reversed && kind == "travel" {
            self.err(
                "E-DOF",
                format!(
                    "joint '{name}': `reversed` flips a rotation/slide sense — travel has none \
                     (its DOF is an arc fraction; swap the path direction instead)"
                ),
            );
        }
        self.check_seat_subject(of, &format!("joint '{name}'"), mounted)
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
        dof: Option<&Dof>,
    ) {
        if by.is_some() && kind == "travel" {
            self.err(
                "E-DOF",
                format!("joint '{name}': `by:` mounts are for rotating/sliding joints — travel follows a Path and has no mount seat"),
            );
            return;
        }
        if to.is_none() {
            self.err(
                "E-DOF",
                format!(
                    "joint '{name}': it needs `to:`, the line or the frame that it moves about or \
                     along: `{kind} <part> to: <anchor>`"
                ),
            );
        }
        let asort = to.and_then(|e| self.anchor_type(e)).map(|ty| ty.sort);
        let asort = asort.as_deref();
        // A region port determines a centre FRAME but no motion axis — a rectangular
        // region has two hinge lines plus a normal, and the plausible default differs
        // per joint kind, so no default is sound (ratified 2026-08-01, DECISIONS.md).
        // Refuse it here, before the per-kind sort ladder, so every joint kind gets
        // the same steer instead of the generic "needs an Axis or a Frame" message.
        if kind != "travel" && asort == Some(SURFACE) {
            self.err(
                "E-SORT",
                format!(
                    "joint '{name}': a region port is a face — a joint needs a pivot \
                     frame; project it: `to:(<port> @ center)` (or `@ (u, v)`) (§10)"
                ),
            );
            return;
        }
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
        // I-TRAVEL (checker.py 3470): a slide is STRAIGHT (one axis) — if its anchor
        // is an inherently curved path it silently won't follow it, so steer to
        // `travel`. Fires after the anchor-sort law, before the freed-DOF accounting,
        // exactly where the reference does. `to` is `st.to` (the raw anchor); a
        // curved anchor named by reference isn't caught (matches the reference —
        // `_curved_path_anchor` only inspects an inline Call).
        if kind == "slide" && to.is_some_and(curved_path_anchor) {
            self.err(
                "I-TRAVEL",
                format!(
                    "joint '{name}': a slide moves along ONE straight axis, but its anchor is a \
                     curve — it won't trace it. Use `travel` to ride the path (its DOF is an \
                     arc-length fraction) (§10)."
                ),
            );
        }
        // freed-DOF accounting (3463): an independent `-> name: kind in domain` or
        // a derived (coupled) `-> name = expr` — one must account for the DOF. A
        // NAMED param with a domain accounts for it (reference: `st.dof_name and
        // st.dof_domain is not None`); an anonymous, name-less DOF (a bare `travel`
        // whose domain was defaulted but which never named its DOF) does NOT.
        let has_param =
            matches!(dof, Some(Dof::Param { name, domain: Some(_), .. }) if !name.is_empty());
        let has_derived = matches!(dof, Some(Dof::Coupled { .. }));
        if !has_param && !has_derived {
            self.err(
                "E-DOF",
                format!("joint '{name}': hinge/slide MUST account for its freed DOF — either an independent `-> name: kind in domain` or a derived `-> name = expr`"),
            );
        } else if has_derived {
            // E-DOF-DRIVER (DECISIONS.md, "The checker refuses an unbound DOF-name
            // driver"): the coupled driver reads another joint's DOF NAME. A joint
            // keeps its DOF in a namespace of its own, so the value environment
            // never binds that name and the joint would freeze at rest. Fires here,
            // in the reference's `elif has_derived` arm — BEFORE `walk_dof` infers
            // the expression, so the diagnostic order matches.
            if let Some(Dof::Coupled { name: dof_name, expr, .. }) = dof {
                let mut refd = HashSet::new();
                refd_names(expr, &mut refd);
                let mut joints: Vec<&String> = refd
                    .iter()
                    .filter(|d| *d != dof_name && !self.shape_dof_only.contains_key(*d))
                    .filter(|d| self.lookup(d).is_some_and(|(form, _)| form == "joint"))
                    .collect();
                joints.sort();
                for d in joints {
                    self.err(
                        "E-DOF-DRIVER",
                        format!(
                            "joint '{name}': the driver `{d}` names a joint, and a joint is no \
                             value. Bind the driver under a `param` (`param {d}_value: …`) and \
                             couple both joints to that param (§10)"
                        ),
                    );
                }
                let mut offenders: Vec<&String> = refd
                    .iter()
                    .filter(|d| *d != dof_name && self.shape_dof_only.contains_key(*d))
                    .collect();
                offenders.sort();
                for d in offenders {
                    let owner = &self.shape_dof_only[d];
                    self.err(
                        "E-DOF-DRIVER",
                        format!(
                            "joint '{name}': the driver `{d}` names the DOF of joint \
                             '{owner}' — a DOF name is not a value binding, so nothing \
                             binds it at build time and this joint would freeze at rest. \
                             Bind the driver under a `param` (`param {d}: …`) and couple \
                             both joints to that param (§10)"
                        ),
                    );
                }
            }
        } else if has_param {
            if let Some(Dof::Param { name: dof_name, kind: Some(k), .. }) = dof {
                if kind != "travel" && param_kind_sort_opt(k).is_none() {
                    self.err(
                        "E-SORT",
                        format!(
                            "joint '{name}': unknown kind '{k}' of the DOF '{dof_name}' \
                             (angle/ratio/distance/length) (§10)"
                        ),
                    );
                }
            }
            if let Some(Dof::Param { domain: Some(Domain::Choice(_)), .. }) = dof {
                self.err(
                    "E-SORT",
                    format!("joint '{name}': DOF domain must be a range (`lo..hi`), got a choice"),
                );
            }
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

    // ===================== D9 port-spelling law =====================
    //
    // A faithful port of `checker.py` 3540-3846 — the relational port-spelling
    // checks shared by `attach` and joint-as-mount (`by:` slot). Six hard errors:
    // E-REL-SUBJECT (wired below in the attach/joint dispatch), E-PORT-DEFAULT (a
    // `<shape>.<port>` read off a FRESH default instance), E-PORT-PLACED (a bare
    // `by:` on a frame-placed family), E-PORT-MISSING (a bare `by:` naming a port
    // the subject lacks), E-PORT-VARIANT (a variant cycle whose port kind differs
    // across variants), and E-PORT-SUBJECT (a part-dotted `by:` naming a DIFFERENT
    // part than the subject).
    //
    // `self._sd` (the current ShapeDef) is threaded as `sd: Option<&[Stmt]>`
    // exactly as the relation/instance ports receive the body — `None` mirrors the
    // reference's `self._sd is None` early return. The clause-vs-block split (the
    // crux): the Python AST folds a stamp's `of {…}` block into `Call.blocks` and a
    // bare `of [list]` into `Call.clause_expr`, whereas the Rust AST keeps both as
    // OUTER `Expr::Clause` wrappers. `_subject_static_ports` / `_subject_frame_placed`
    // want the of-BLOCK (a closure) — recovered here as a clause whose arg is an
    // `Expr::Closure`; `_subject_variant_shapes` wants the of-CLAUSE (a list) —
    // recovered as a clause whose arg is an `Expr::List`.

    /// `_shape_dotted_port` (3540): `<shape>.<port>` — a `Field` whose base names a
    /// SHAPE with no local binding shadowing it (locals shadow shapes). Such a read
    /// mints a FRESH default instance, so the port is stale under the real
    /// instance's args AND pipeline transforms (the D9.3 trap). Returns
    /// `(shape_name, port_name)` or `None`. Also handles the module-ALIAS spelling
    /// `p.pylon.foot` (a port read across the import boundary, U3).
    fn shape_dotted_port(&self, e: &Expr) -> Option<(String, String)> {
        let ExprKind::Field(base, port) = &e.kind else {
            return None;
        };
        // `p.pylon.foot` — port through a module alias (no instance): the same
        // fresh-default trap across the import boundary.
        if let ExprKind::Field(inner_base, member) = &base.kind {
            if let ExprKind::Name(alias) = &inner_base.kind {
                let b = self.lookup(alias);
                if (b.is_none() || matches!(&b, Some((f, _)) if *f == "import"))
                    && self.module_shape_def(alias, member).is_some()
                {
                    return Some((format!("{alias}.{member}"), port.clone()));
                }
            }
            // a FieldAcc base that is not `Name.member` (or not a module shape) is
            // not a shape-dotted read — the reference returns here unconditionally.
            return None;
        }
        let ExprKind::Name(base_id) = &base.kind else {
            return None;
        };
        // innermost binding wins — locals shadow shapes (mirrors `_ev_Name`).
        let b = self.lookup(base_id);
        if !matches!(&b, Some((f, _)) if *f == "shape") || !self.shape_defs.contains_key(base_id) {
            return None;
        }
        Some((base_id.clone(), port.clone()))
    }

    /// `_module_shape_def` (3719): the ShapeDef body an import alias exports under
    /// `member`, or `None`. The reference reads `mod.exports[member]` and gates on
    /// `isinstance(exp, A.ShapeDef)`; the Rust module carries no `exports` map, so
    /// we scan its top-level nodes for `member = shape {…}` (a `Stmt::Shape`) —
    /// exactly the exports the reference's `EXPORTABLE` filter keeps for a shape.
    fn module_shape_def(&self, alias: &str, member: &str) -> Option<&[Stmt]> {
        let m = self.module_defs.get(alias)?;
        m.nodes.iter().find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == member => Some(body.as_slice()),
            _ => None,
        })
    }

    /// `_port_names_of` (3724): the anchor (port) names a shape declares — local
    /// via `shape_defs`, or an `alias.member` split resolved through the module.
    fn port_names_of(&self, shape_name: &str) -> Vec<String> {
        let body: Option<&[Stmt]> = match self.shape_defs.get(shape_name) {
            Some(b) => Some(b.as_slice()),
            None => shape_name
                .split_once('.')
                .and_then(|(alias, member)| self.module_shape_def(alias, member)),
        };
        match body {
            None => Vec::new(),
            Some(b) => b
                .iter()
                .filter_map(|s| match &s.kind {
                    StmtKind::Named { tag: NamedTag::Anchor, name, .. } => Some(name.clone()),
                    _ => None,
                })
                .collect(),
        }
    }

    /// `_anchor_static_kind` (3705): a port's statically-knowable kind
    /// (`frame`/`axis`/`point`), or `None` when the anchor RHS is a derived
    /// expression the checker can't classify.
    fn anchor_static_kind(&self, shape_name: &str, port: &str) -> Option<&'static str> {
        let body = self.shape_defs.get(shape_name)?;
        let a = body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Anchor, name, value } if name == port => Some(value),
            _ => None,
        })?;
        let a = follow(a, &defmap(body));
        let ExprKind::Call { head, .. } = &a.kind else {
            return None;
        };
        let ExprKind::Name(h) = &head.kind else {
            return None;
        };
        match h.as_str() {
            "frame" | "pivot" => Some("frame"),
            "axis" => Some("axis"),
            "point" => Some("point"),
            _ => None,
        }
    }

    /// `_subject_static_ports` (3564): the SUBJECT part's static port interface as
    /// `(port-names, resolvable, has_shape_body)`. Resolvable for a shape instance
    /// (ports ride pipes, D10), a prim (`[]`, never any), a CSG/algebraic composite
    /// (`[]`, never any — a `∪`/`∩`/`∖` result carries no shape-instance provenance
    /// to attach an anchor to), an imported instance (ports from the module's
    /// exported ShapeDef), or a uniform stamp of a shape closure. Opaque defs (fn
    /// calls, variant cycles…) return `(None, false, false)` — eval is the truth
    /// there.
    ///
    /// `has_shape_body` is true only when the port list, empty or not, comes from
    /// an actual ShapeDef the author can add an `anchor` statement to — the
    /// shape-instance and stamp-of-a-shape branches. A prim or a CSG composite
    /// resolves ports (empty, always) but has no shape body at all: a caller
    /// steering a missing-port fix must not suggest declaring an anchor there
    /// (defect (a), r47).
    fn subject_static_ports(&self, subject: &Expr, sd: Option<&[Stmt]>) -> (Option<Vec<String>>, bool, bool) {
        // anonymous instance-call subject — ports come from the shape head.
        if let ExprKind::Call { head, .. } = &subject.kind {
            if let ExprKind::Name(h) = &head.kind {
                if self.shape_defs.contains_key(h) {
                    if matches!(self.lookup(h), Some((f, _)) if f != "shape") {
                        return (None, false, false);
                    }
                    return (Some(self.port_names_of(h)), true, true);
                }
                if self.is_geom_prim_head(h.as_str()) {
                    return (Some(Vec::new()), true, false);
                }
            }
            return (None, false, false);
        }
        let ExprKind::Name(base) = &subject.kind else {
            return (None, false, false);
        };
        let Some(body) = sd else {
            return (None, false, false);
        };
        let pd = body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, value } if name == base => Some(value),
            _ => None,
        });
        let Some(mut e) = pd else {
            // a bare SHAPE NAME with no member binding mints an anonymous instance
            // (same law as an instance call) — its ports are the shape's anchors.
            if matches!(self.lookup(base), Some((f, _)) if f == "shape")
                && self.shape_defs.contains_key(base)
            {
                return (Some(self.port_names_of(base)), true, true);
            }
            return (None, false, false);
        };
        while let ExprKind::Pipe(l, _) = &e.kind {
            e = l;
        }
        // an IMPORTED instance (`part py = p.pylon(h:2)`): ports come from the
        // module's exported ShapeDef (names for the checker; the VALUES ride the
        // instance, D10). The Python `@apply` form carries the member in `pos[0]`;
        // the Rust parser carries it in the call head as `Field(Name(alias), member)`.
        if let ExprKind::Call { head, .. } = &e.kind {
            if let ExprKind::Field(fb, member) = &head.kind {
                if let ExprKind::Name(alias) = &fb.kind {
                    return match self.module_shape_def(alias, member) {
                        Some(sd2) => {
                            let ports = sd2
                                .iter()
                                .filter_map(|s| match &s.kind {
                                    StmtKind::Named { tag: NamedTag::Anchor, name, .. } => {
                                        Some(name.clone())
                                    }
                                    _ => None,
                                })
                                .collect();
                            (Some(ports), true, true)
                        }
                        None => (None, false, false),
                    };
                }
            }
        }
        // a uniform stamp of a shape CLOSURE (`… of { i -> sub(…) }`): each copy
        // carries the sub-shape's ports. Guarded by an of-BLOCK (a closure), never
        // an of-LIST (a variant cycle → opaque here, handled by the variant path).
        let head = peeled_head(e);
        if let Some(h) = head {
            if self.is_stamp_head(h, true) {
                if let Some(closure_body) = of_block_result(e) {
                    let mut b = closure_body;
                    while let ExprKind::Pipe(l, _) = &b.kind {
                        b = l;
                    }
                    if let Some(bh) = peeled_head(b) {
                        if self.shape_defs.contains_key(bh) {
                            if matches!(self.lookup(bh), Some((f, _)) if f != "shape") {
                                return (None, false, false);
                            }
                            return (Some(self.port_names_of(bh)), true, true);
                        }
                    }
                    return (None, false, false);
                }
            }
        }
        // not a Name and not a Call at all — a CSG Bin (`∪`/`∩`/`∖`), a Unary, or
        // another algebraic composite. None of these can carry shape-instance
        // provenance: no anchor is ever attached to a CSG/algebraic result, so the
        // port list is resolvably empty.
        let Some(h) = head else {
            return (Some(Vec::new()), true, false);
        };
        // a direct shape instance / prim (`part b = widget(…)` / `cube(1)`).
        if self.shape_defs.contains_key(h) {
            if matches!(self.lookup(h), Some((f, _)) if f != "shape") {
                (None, false, false)
            } else {
                (Some(self.port_names_of(h)), true, true)
            }
        } else if self.is_geom_prim_head(h) {
            (Some(Vec::new()), true, false)
        } else {
            (None, false, false)
        }
    }

    /// `_subject_frame_placed` (3636): true when the subject part is a stamp whose
    /// closure CONSUMES a Frame-sorted binder — the copies place THEMSELVES, the
    /// stamp maps are identity, and a per-copy port seat would stack every copy on
    /// the single target.
    ///
    /// The `of` closure must CONSUME a `Frame`-sorted binder in its body — the
    /// grammar now carries closure param sorts (`Expr::Closure.params` is
    /// `(name, Option<sort>)`), so this reads `srt == "Frame"` exactly like the
    /// reference `{nm for (nm, srt) in clo.params if srt == "Frame"}` and fires
    /// when any such binder is referenced in the closure body.
    fn subject_frame_placed(&self, subject: &Expr, sd: Option<&[Stmt]>) -> bool {
        let ExprKind::Name(base) = &subject.kind else {
            return false;
        };
        let Some(body) = sd else {
            return false;
        };
        let Some(mut e) = body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, value } if name == base => Some(value),
            _ => None,
        }) else {
            return false;
        };
        while let ExprKind::Pipe(l, _) = &e.kind {
            e = l;
        }
        let is_stamp = matches!(peeled_head(e), Some(h) if self.is_stamp_head(h, true));
        if !is_stamp {
            return false;
        }
        let Some((params, clo_body)) = of_block_closure(e) else {
            return false;
        };
        let fparams: Vec<&str> = params
            .iter()
            .filter(|(_, srt)| srt.as_deref() == Some("Frame"))
            .map(|(nm, _)| nm.as_str())
            .collect();
        if fparams.is_empty() {
            return false;
        }
        // refd_names over the whole closure body (locals + result), as the
        // reference's `refgraph.refd_names(clo.body)` does.
        let mut refs = HashSet::new();
        refd_names(&clo_body.result, &mut refs);
        for st in &clo_body.locals {
            collect_stmt_refs(st, &mut refs);
        }
        fparams.iter().any(|nm| refs.contains(*nm))
    }

    /// `_subject_variant_shapes` (3680): the shape names of a statically-enumerable
    /// variant cycle subject (`part pads = ring … of [pad_a, pad_b]`), or `None`.
    /// Uses the of-CLAUSE (a list), NOT the of-BLOCK (a closure).
    fn subject_variant_shapes(&self, subject: &Expr, sd: Option<&[Stmt]>) -> Option<Vec<String>> {
        let ExprKind::Name(base) = &subject.kind else {
            return None;
        };
        let body = sd?;
        let mut e = body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, value } if name == base => Some(value),
            _ => None,
        })?;
        while let ExprKind::Pipe(l, _) = &e.kind {
            e = l;
        }
        let h = peeled_head(e)?;
        if !self.is_stamp_head(h, true) {
            return None;
        }
        // `e.clause_expr.get("of")` must be a ListLit (a bare `of [list]` clause).
        let (_hc, _pos, _named, clauses) = peel_clauses(e);
        let of_list = clauses.into_iter().find_map(|(w, a)| match a.kind {
            ExprKind::List(items) if w == "of" => Some(items),
            _ => None,
        })?;
        let mut names = Vec::new();
        for it in of_list {
            match &it.kind {
                ExprKind::Name(id) if self.shape_defs.contains_key(id) => names.push(id.clone()),
                _ => return None, // non-shape variants → opaque, eval enforces
            }
        }
        Some(names)
    }

    /// `_instanceish_binding` (3658): does a let/surface binding alias an INSTANCE
    /// (a part, or a shape instantiation)? Reading a port off such an alias in
    /// `by:` is the D9.2 seat-by-an-unrelated-instance trap; reading a field off a
    /// plain value binding (a Frame let, a selector) is an ordinary inline
    /// expression.
    fn instanceish_binding(&self, base_id: &str, sd: Option<&[Stmt]>) -> bool {
        let Some(body) = sd else {
            return false;
        };
        let Some(mut e) = defmap(body).get(base_id).copied() else {
            return false;
        };
        while let ExprKind::Pipe(l, _) = &e.kind {
            e = l;
        }
        let Some(h) = peeled_head(e) else {
            return false;
        };
        let is_part = body.iter().any(|s| matches!(&s.kind, StmtKind::Named { tag: NamedTag::Part, name, .. } if name == h));
        if is_part {
            return true;
        }
        self.shape_defs.contains_key(h)
            && matches!(self.lookup(h), None | Some(("shape", _)))
    }

    /// `_is_pick_unit`: is `subject` a part that a pick makes? `picks.rs` reports a missing
    /// port of it.
    fn is_pick_unit(&self, subject: &Expr) -> bool {
        matches!(&subject.kind, ExprKind::Name(s) if self.pick_shapes.iter()
            .any(|p| *p.shape == *self.in_shape && p.units.contains(s)))
    }

    /// `_check_port_spellings` (3733): the D9 law shared by `attach` and
    /// joint-as-mount. Returns `true` if an error was emitted (the caller returns).
    /// The internal ORDER is load-bearing: the dotted-port trap for BOTH slots
    /// first, then bare-`by:` frame-placed → variant-missing → variant-kind →
    /// plain-missing, then part-dotted-subject.
    fn check_port_spellings(
        &mut self,
        subject: &Expr,
        subj_label: &str,
        to_e: Option<&Expr>,
        by_e: Option<&Expr>,
    ) -> bool {
        let sd = self.shape_body.clone();
        let sd = sd.as_deref();
        // D9.3: a `to:`/`by:` shape-dotted read mints a fresh default → stale.
        for (slot, e) in [("to", to_e), ("by", by_e)] {
            let Some(e) = e else { continue };
            let Some((shape_name, port)) = self.shape_dotted_port(e) else {
                continue;
            };
            let ports = self.port_names_of(&shape_name);
            let plist = if ports.is_empty() {
                "(none declared)".to_string()
            } else {
                ports.join(", ")
            };
            let fix = if slot == "by" {
                format!("`by:{port}` (the subject's own port)")
            } else {
                format!("`part py = {shape_name}(…)` … `to:py.{port}`")
            };
            self.err(
                "E-PORT-DEFAULT",
                format!(
                    "`{slot}:{shape_name}.{port}` reads a port off a FRESH default \
                     '{shape_name}' — stale under the real instance's args and pipeline \
                     transforms. Read it off the named instance instead: {fix}, or select \
                     it inline (`planar on <part> … @ center`). Ports on '{shape_name}': {plist}"
                ),
            );
            return true;
        }
        // D9.1: bare `by:` resolves in the SUBJECT's ports only — never host scope.
        if let Some(Expr { kind: ExprKind::Name(by_id), .. }) = by_e {
            // Frame-placed family: identity stamp maps, per-copy seat cannot
            // separate the copies (mirrors the evaluator's loud error).
            if self.subject_frame_placed(subject, sd) {
                self.err(
                    "E-PORT-PLACED",
                    format!(
                        "`by:{by_id}` on a frame-placed family: the closure places each copy \
                         itself (its `Frame` binder is consumed in the body), so the stamp maps \
                         are identity and a per-copy port seat would stack every copy on the \
                         target. Seat the family rigidly with a plain `attach` (no `by:`), or \
                         fold the seat offset into the closure placement itself."
                    ),
                );
                return true;
            }
            // D9.3b: a statically-enumerable variant cycle needs the port on EVERY
            // variant, with the same kind — diagnostics are per-variant.
            if let Some(variants) = self.subject_variant_shapes(subject, sd) {
                let per: Vec<(String, Vec<String>)> = variants
                    .iter()
                    .map(|v| (v.clone(), self.port_names_of(v)))
                    .collect();
                if per.iter().any(|(_, ps)| !ps.contains(by_id)) {
                    let listing = per
                        .iter()
                        .map(|(v, ps)| {
                            let pl = if ps.is_empty() { "(none)".to_string() } else { ps.join(", ") };
                            format!("'{v}': {pl}")
                        })
                        .collect::<Vec<_>>()
                        .join("; ");
                    self.err(
                        "E-PORT-MISSING",
                        format!(
                            "`by:{by_id}`: every variant of '{subj_label}' must declare the port \
                             — ports per variant: {listing}."
                        ),
                    );
                    return true;
                }
                let kinds: Vec<(String, Option<&'static str>)> = variants
                    .iter()
                    .map(|v| (v.clone(), self.anchor_static_kind(v, by_id)))
                    .collect();
                let known: HashSet<&'static str> =
                    kinds.iter().filter_map(|(_, k)| *k).collect();
                if known.len() > 1 {
                    let listing = kinds
                        .iter()
                        .map(|(v, k)| format!("'{v}': {}", k.unwrap_or("derived")))
                        .collect::<Vec<_>>()
                        .join("; ");
                    self.err(
                        "E-PORT-VARIANT",
                        format!(
                            "`by:{by_id}`: the port must have the SAME kind on every variant \
                             (a frame MATES, an axis/point only aligns) — {listing}."
                        ),
                    );
                    return true;
                }
            }
            let (ports, resolvable, has_shape_body) = self.subject_static_ports(subject, sd);
            // `picks.rs` reports a port of a pick
            let told = self.is_pick_unit(subject);
            if resolvable && !told && !ports.as_ref().is_some_and(|p| p.contains(by_id)) {
                // a SHAPE-level `anchor foo = …` with the same name is a
                // different binding entirely — not a port of the subject at
                // all, however it reads the subject inside its own selector
                // (`anchor foo = (… on subj) …`). Three independent authors
                // spelled `by:foo` expecting the port-of-subj reading; steer
                // them at the actual binding instead of the generic fork.
                let anchor_st = sd.and_then(|b| {
                    b.iter().find_map(|s| match &s.kind {
                        StmtKind::Named { tag: NamedTag::Anchor, name, value }
                            if name == by_id =>
                        {
                            Some(value)
                        }
                        _ => None,
                    })
                });
                if let Some(anchor_expr) = anchor_st {
                    let sel = render_expr(anchor_expr);
                    self.err(
                        "E-PORT-MISSING",
                        format!(
                            "`anchor {by_id}` is a SHAPE-level binding, not a port of \
                             '{subj_label}' — inline its selector: `by:({sel})`."
                        ),
                    );
                    return true;
                }
                let plist = match &ports {
                    Some(p) if !p.is_empty() => p.join(", "),
                    _ => "(none declared)".to_string(),
                };
                let steer = if has_shape_body {
                    format!(
                        "declare `anchor {by_id} = …` in its shape, or use an inline selector \
                         (`by:(planar on <part> … @ center)`)."
                    )
                } else {
                    "the subject is a raw part, not a shape instance — it has no shape body to \
                     declare a port in. Use an inline selector instead \
                     (`by:(planar on <part> … @ center)`).".to_string()
                };
                self.err(
                    "E-PORT-MISSING",
                    format!(
                        "`by:{by_id}`: the subject '{subj_label}' has no port '{by_id}' — its \
                         ports: {plist}. Bare `by:` reads the subject's ports only; {steer}"
                    ),
                );
                return true;
            }
        }
        // D9.2: a part-dotted `by:` head must name the SUBJECT itself — seating A by
        // an unrelated B's frame contradicts "by: is about the subject". An
        // anonymous instance-call subject has no dotted spelling: bare `by:` is its
        // only port form.
        if let Some(Expr { kind: ExprKind::Field(by_base, by_name), .. }) = by_e {
            if let ExprKind::Name(base_id) = &by_base.kind {
                let subject_is_same = matches!(&subject.kind, ExprKind::Name(sid) if sid == base_id);
                if !subject_is_same {
                    let b = self.lookup(base_id);
                    let is_part = matches!(&b, Some(("part", _)));
                    let is_instanceish_let = matches!(&b, Some((f, _)) if *f == "let" || *f == "surface")
                        && self.instanceish_binding(base_id, sd);
                    if is_part || is_instanceish_let {
                        let (ports, resolvable, _) = self.subject_static_ports(subject, sd);
                        let hint = match (resolvable, &ports) {
                            (true, Some(p)) if !p.is_empty() => format!(" (its ports: {})", p.join(", ")),
                            _ => String::new(),
                        };
                        self.err(
                            "E-PORT-SUBJECT",
                            format!(
                                "`by:{base_id}.{by_name}` names a different part than the subject \
                                 '{subj_label}' — `by:` is the subject's own mount{hint}. Use \
                                 `by:<port>`; to position relative to another part, target its \
                                 port in `to:`."
                            ),
                        );
                        return true;
                    }
                }
            }
        }
        false
    }

    // ===================== inference =====================

    /// `infer` for a SPECULATIVE read — the type only, none of the diagnostics the
    /// walk would raise (`checker.py::_infer_quiet`). The caller asks a question
    /// ABOUT a node the real head branch infers later; without the truncation every
    /// such question double-reports that node's own errors.
    fn infer_quiet(&mut self, e: &Expr) -> Type {
        let n = self.diags.len();
        let t = self.infer(e);
        self.diags.truncate(n);
        t
    }

    /// The refusal text for a body in a replicator's positional slot
    /// (`checker.py::_body_rides_of_msg`). A PIPED subject never wrote that slot —
    /// `infer_pipe` put it there — so naming the slot would describe source the
    /// author cannot see. Say what the pipe means instead: a replicator is not a
    /// pipe stage.
    fn body_rides_of_msg(&self, h: &str) -> String {
        let vary = if h == "mirror" {
            "`of [a, b]` to make the two sides different parts"
        } else {
            "`of [a, b, …]` to vary the copies"
        };
        if self.piped_call_depth > 0 {
            return format!(
                "`{h}` is not a pipe stage — it copies a body, so the body goes \
                 under `of`, not through `|>`. Write `{h}(…) of {{ <the piped \
                 value> }}` (or {vary})"
            );
        }
        let slot = if h == "mirror" {
            "names the PLANE (`mirror(x)`, or `axis:`/`normal:`/`at:` by name)"
        } else {
            "is the DOMAIN (a count, a FrameSet, a collection), not the thing being \
             copied"
        };
        format!("`{h}` copies the body under `of` — its positional slot {slot}; write `{h}(…) of {{ … }}` (or {vary})")
    }

    /// Infer the [`Type`] of an expression, resolving every value reference along
    /// the way (the E-NAME sites). Sorts are faithful for the constant-return
    /// heads and coarse (marked) for the arg-dependent builds — E-NAME does not
    /// depend on the latter, and the E-SORT slice will refine them.
    fn infer(&mut self, e: &Expr) -> Type {
        // The node being inferred is the default diagnostic span, and the parent's span is
        // the default again after it.
        let parent = std::mem::replace(&mut self.cur_span, e.span);
        let mut ty = self.infer_node(e);
        let moved = matches!(e.kind, ExprKind::Call { .. } | ExprKind::Clause { .. } | ExprKind::Pipe(..));
        if moved && ty.sort == VEC {
            ty = ty.drop(WHOLE_PARTS); // `(2, 0, 0) |> rotz(1)` moves the components
        }
        self.last_types.insert((e.span.start, e.span.end), ty.clone());
        self.cur_span = parent;
        ty
    }

    fn infer_node(&mut self, e: &Expr) -> Type {
        // group functor-map: force the element type for this node (`_elem_override`,
        // checker.py `infer` 3985).
        if let Some(ov) = self.elem_override.get(&expr_id(e)) {
            return ov.clone();
        }
        match &e.kind {
            // `checker.py::_inf_Num` (`T(RATIO) if e.ratio else T(SCALAR)`) — a
            // `%`-suffixed literal (`50%`) is Ratio EVERYWHERE, not just inside
            // the charted at:/spread: gate (the lexer keeps the `%` suffix as
            // raw text in `Num`'s string, `s.ends_with('%')` reads it back).
            // Was Rust-only-local to `leaf_sort` until this slice (a real
            // Python/Rust divergence — agent-plans/2026-07-29-numeric-sorts.md §3.2 — e.g.
            // `50%..80%`'s Range element tagged Scalar in Rust, Ratio in
            // Python); ratified single-source: general `infer()` mints it, and
            // `leaf_sort` below no longer needs its own special case.
            ExprKind::Num(s) => {
                let whole = const_num(s).is_some_and(|v| v.fract() == 0.0);
                match s.ends_with('%') {
                    true => Type::new(RATIO),
                    false => t(SCALAR, if whole { &[WHOLE] } else { &[] }),
                }
            }
            ExprKind::Str(_) => Type::new(crate::types::STRING),
            ExprKind::Sort(_) => Type::new(ANY),
            ExprKind::Empty(s) => {
                let mut ty = Type::new(crate::types::EMPTY);
                if let Some(sort) = s {
                    ty.elem = Some(Box::new(Type::new(sort)));
                }
                ty
            }
            // an easing word at an Ease position names its curve, before the scope
            // is consulted (`checker.py::_inf_Name`, RATIFIED by Alex 2026-10-21)
            ExprKind::Name(_) if self.ease_words.contains(&(e.span.start, e.span.end)) => Type::new(EASE),
            ExprKind::Name(id) => self.infer_name(id),
            ExprKind::Unary(op, x) => self.infer_unary(op, x),
            ExprKind::Bin(op, l, r) => self.infer_bin(op, l, r),
            ExprKind::Range(lo, hi) => self.infer_range(lo, hi),
            ExprKind::At(base, coord) => self.infer_at(base, coord),
            ExprKind::Pipe(l, r) => self.infer_pipe(l, r),
            ExprKind::Field(base, name) => self.infer_field(base, name),
            ExprKind::Subscript(base, index) => {
                // `polyline [(x,y,z)]` — a single bracketed point right after a path
                // head parses as INDEXING, not a 1-element list arg. Catch it with a
                // real fix instead of the confusing "unresolved name 'polyline'".
                if let ExprKind::Name(bid) = &base.kind {
                    if bid == "polyline" || bid == "catmull" {
                        self.err(
                            "E-ARG",
                            format!("`{bid} [(x,y,z)]` with ONE point reads as an index — a path needs ≥2 points in a comma list: `{bid} [(x,y,z), (x,y,z)]`"),
                        );
                        self.infer(index);
                        return t(PATH, &[FRAMED]);
                    }
                }
                // SUBSCRIPTING IS NOT IN THE LANGUAGE (DECISIONS.md 2026-08-12).
                // It was scoped before the geometric selector vocabulary existed;
                // that vocabulary names the same features by MEANING and survives
                // parameterization, which an ordinal cannot. The grammar still
                // PARSES `x[k]` — reject via the checker, not the grammar
                // (GRAMMAR_SPEC B1) — so the bracket confusion above keeps its own
                // message. Byte-identical refusal to `checker.py::_inf_Subscript`.
                self.infer(base);
                self.infer(index);
                self.err(
                    "E-ARG",
                    "Aitna has no subscripting — an ordinal names whatever happens to \
                     be third, so it stops naming it the moment the geometry changes. \
                     Select a face or edge by MEANING (`(∂ top) ∩ (∂ front)` is the one \
                     edge two faces share, `faces(s, normal:…)`, `faces from <operand>`, \
                     `edges(s, direction:…)`, `edge @ 0.3..0.7`); vary an array copy by \
                     POSITION with `of [a, b, …]`; index arithmetic (`i * pi`) needs no \
                     subscript"
                        .to_string(),
                );
                Type::new(ANY)
            }
            ExprKind::Call { head, pos, named } => self.infer_call(head, pos, named, &[]),
            ExprKind::Clause { .. } => {
                let (head, _pos, _named, clauses) = peel_clauses(e);
                match head {
                    Some(Expr { kind: ExprKind::Call { head: h, pos: p, named: n }, .. }) => {
                        self.infer_call(h, p, n, &clauses)
                    }
                    // a clause on a bare head (`scatter on S`) — treat the head
                    // Name as the call head with no positional args.
                    Some(h) => self.infer_call_expr(h, &[], &[], &clauses),
                    None => Type::new(ANY),
                }
            }
            ExprKind::Vec(xs) => {
                let mut facets = Vec::new();
                for (i, x) in xs.iter().enumerate() {
                    let ty = self.infer(x);
                    if counted(&ty) {
                        facets.push(COUNTED);
                    }
                    if let Some(part) = WHOLE_PARTS.get(i).filter(|_| self.known_whole(&ty, x)) {
                        facets.push(part);
                    }
                }
                t(VEC, &facets)
            }
            ExprKind::List(xs) => {
                let ts: Vec<Type> = xs.iter().map(|x| self.infer(x)).collect();
                let mut elem = ts.first().cloned().unwrap_or_else(|| Type::new(ANY));
                if elem.sort == VEC && ts.iter().any(counted) {
                    elem = elem.add([COUNTED]);
                }
                // the element is whole where each one of them is
                if elem.sort == VEC {
                    elem = elem.drop(WHOLE_PARTS.iter().filter(|p| !ts.iter().all(|t| t.has(p))));
                } else if is_numeric(&elem.sort) && !ts.iter().all(units::integral) {
                    elem = match elem.sort.as_str() {
                        COUNT | crate::types::INDEX => Type::new(SCALAR),
                        _ => elem.drop([WHOLE, INTEGRAL]),
                    };
                }
                group_of(elem, &[])
            }
            ExprKind::Closure { params, body } => self.infer_closure(expr_id(e), params, body),
        }
    }

    /// The end of an E-NAME text (`checker.py::_name_hint`).
    fn name_hint(&self, name: &str, call: bool, pos: &[Expr]) -> String {
        let mut exports = BTreeMap::new();
        for alias in &self.imports {
            let Some(module) = self.module_defs.get(alias) else {
                return String::new(); // the name can be in the import that did not load
            };
            let called = |k: &str| {
                module.nodes.iter().any(|st| match &st.kind {
                    StmtKind::Fn { name, .. } | StmtKind::Shape { name, .. } => name == k,
                    _ => false,
                })
            };
            let members = self.modules.get(alias).into_iter().flat_map(|m| m.keys());
            exports.insert(alias.clone(), members.map(|k| (k.clone(), called(k))).collect());
        }
        let mut scope = crate::signatures::Callable::new();
        for (k, (form, _)) in self.scopes.iter().flatten() {
            if *form != "import" {
                scope.insert(k.clone(), matches!(*form, "fn" | "shape"));
            }
        }
        let mut bodies = self.shape_defs.values().flatten();
        let elsewhere = bodies.any(|st| crate::relations::declared_name(st) == Some(name));
        let operands = match pos {
            [Expr { kind: ExprKind::Name(a), .. }, Expr { kind: ExprKind::Name(b), .. }] => {
                Some([a.as_str(), b.as_str()])
            }
            _ => None,
        };
        let library = match &self.mod_ctx {
            Some(ctx) => ctx.borrow().resolver.library,
            None => modules::Library::default(),
        };
        crate::signatures::name_hint(
            name,
            call,
            &scope,
            &exports,
            elsewhere,
            operands,
            &library.index(),
        )
    }

    /// E-DOF-DRIVER for a DOF name where a value is wanted (`checker.py` `_err_dof_value`).
    fn dof_value(&mut self, id: &str) {
        let whose = match self.shape_dof_only.get(id) {
            Some(owner) => format!(" of joint '{owner}'"),
            None => String::new(),
        };
        self.err(
            "E-DOF-DRIVER",
            format!(
                "`{id}` names the DOF{whose} — a DOF name is not a value \
                 binding, so nothing binds it at build time. Bind the value under \
                 a `param` (`param {id}_value: …`), couple the joint to that \
                 param (`-> {id} = {id}_value`), and read the param here (§10)"
            ),
        );
    }

    /// `_inf_Name` (4004): resolve a value reference. A declared name shadows a
    /// built-in constant; `x`/`y`/`z` are else axis specifiers; the easing families
    /// and `true`/`false` are values; `material`/`texture` argless are reserved
    /// constructors (guided, not "unresolved"); otherwise E-NAME.
    fn infer_name(&mut self, id: &str) -> Type {
        let axis = matches!(id, "x" | "y" | "z");
        if let Some((form, ty)) = self.lookup(id) {
            if form == "fn" {
                if let Some(sig) = self.fn_params(id) {
                    self.bare_fn(id, &sig);
                }
            }
            // E-DOF-DRIVER, the other half (AF-302; `checker.py` `_err_dof_value`):
            // an expression that is not a joint's driver reads a DOF NAME.
            if form == "dof" && !self.in_dof_driver {
                if axis {
                    return Type::new(SCALAR); // `mirror(axis: x)` beside a DOF `x`
                }
                self.dof_value(id);
            }
            return ty; // a DECLARED name shadows built-ins
        }
        if axis {
            return Type::new(SCALAR); // axis specifier, not a variable
        }
        if self.shape_dof_only.contains_key(id) {
            // the joint is below this read, or an error kept its DOF out of the table of values
            if !self.in_dof_driver {
                self.dof_value(id);
            }
            return Type::new(ANY);
        }
        if BOOLS.contains(&id) {
            return Type::new(crate::types::BOOL);
        }
        if CONSTS.contains(&id) {
            // A named constant carries its numeric KIND (see
            // `units::const_kind`): the circle constants are ANGLES, the
            // proportion/growth constants unitless.
            return Type::new(if crate::units::const_kind(id) == Some("angle") {
                crate::types::ANGLE
            } else {
                SCALAR
            });
        }
        if EASING_FAMILIES.contains(&id) {
            return Type::new(EASE);
        }
        if id == "material" {
            // an argless `material` is a reserved constructor, not a value — guide.
            self.err(
                "E-ARG",
                "material needs at least one channel, e.g. `material base_colour:(0.6,0.6,0.65) roughness:0.4`".into(),
            );
            return Type::new(MATERIAL);
        }
        if id == "texture" {
            self.err(
                "E-ARG",
                "texture needs a source, e.g. `texture image:\"path.png\"` or `texture pattern:checker`".into(),
            );
            return Type::new(TEXTURE);
        }
        let hint = self.name_hint(id, false, &[]);
        self.err("E-NAME", format!("unresolved name '{id}'{hint}"));
        Type::new(ANY)
    }

    /// `checker.py::_tex_payload_of`: `(ok, payload)` of one texture operand
    /// of a known type. A Texture gives its payload facet (`None` = unresolved);
    /// a number lifts to a constant Scalar; a tuple lifts to an unresolved
    /// constant (plan §2.5). `Any` is permissive and unresolved.
    fn tex_payload_of(t: &Type) -> (bool, Option<&'static str>) {
        if t.sort == TEXTURE {
            let pay = if t.facets.contains(TEX_SCALAR) {
                Some(TEX_SCALAR)
            } else if t.facets.contains(TEX_COLOUR) {
                Some(TEX_COLOUR)
            } else {
                None
            };
            return (true, pay);
        }
        if is_numeric(&t.sort) {
            return (true, Some(TEX_SCALAR));
        }
        (t.sort == VEC || t.sort == ANY, None)
    }

    /// `checker.py::_tex_sum_payload`: the payload of `a + b`, `a - b` and of
    /// the two ends of `mix`, for two payloads that do not conflict. Equal
    /// payloads keep it; a Colour fixes an unresolved partner; a Scalar does
    /// not, because the grey embedding `g` is linear.
    fn tex_sum_payload(a: Option<&'static str>, b: Option<&'static str>) -> Option<&'static str> {
        if a == b {
            a
        } else if a == Some(TEX_COLOUR) || b == Some(TEX_COLOUR) {
            Some(TEX_COLOUR)
        } else {
            None
        }
    }

    /// A composed texture type with the payload `res` (`None` = unresolved).
    fn tex_tree(res: Option<&'static str>) -> Type {
        let mut facets = vec![TEX_TREE];
        facets.extend(res);
        Type::new(TEXTURE).with_facets(facets)
    }

    /// `checker.py::_appearance_arith` — `+ - * /` with a
    /// Texture or Material operand. Texture (plan §2.3, §2.5, ruling R5; step
    /// 2): `*`, `+` and `-` are the lifted ring operations. `*` needs one
    /// RESOLVED Scalar factor; `+` and `-` need two payloads that agree. `/`
    /// is no texture operation. Material: no operator is
    /// defined. A refusal returns the appearance operand's own sort, so a
    /// channel that reads the result does not cascade.
    fn appearance_arith(&mut self, op: &str, lt: &Type, rt: &Type) -> Option<Type> {
        let appearance = |t: &Type| t.sort == TEXTURE || t.sort == MATERIAL;
        let sort = if appearance(lt) {
            lt.sort.clone()
        } else if appearance(rt) {
            rt.sort.clone()
        } else {
            return None;
        };
        if sort == MATERIAL {
            self.err(
                "E-SORT",
                format!(
                    "'{op}' isn't defined on a Material — a material is a record of \
                     channels, not a number; set each channel in one `material(...)`"
                ),
            );
            return Some(Type::new(&sort));
        }
        if op == "/" {
            self.err(
                "E-SORT",
                "'/' isn't defined on a Texture — multiply by the reciprocal instead: `0.5 * t`"
                    .into(),
            );
            return Some(Type::new(TEXTURE));
        }
        let ((lok, lp), (rok, rp)) = (Self::tex_payload_of(lt), Self::tex_payload_of(rt));
        if !(lok && rok) {
            let other = if !rok { &rt.sort } else { &lt.sort };
            self.err(
                "E-SORT",
                format!(
                    "'{op}' combines a Texture with {other} — a texture operand is a \
                     Texture, a number or a colour (r,g,b)"
                ),
            );
            return Some(Type::new(TEXTURE));
        }
        let open = [lt, rt].iter().any(|t| t.sort == ANY || t.facets.contains(TEX_OPEN));
        let res = if op == "*" {
            if lp == Some(TEX_SCALAR) {
                rp
            } else if rp == Some(TEX_SCALAR) {
                lp
            } else if open {
                None
            } else {
                self.err(
                    "E-SORT",
                    "'*' on textures needs one SCALAR factor — a number, a colourless \
                     pattern, `pattern(…)`, or a scalar texture. A colour times a colour \
                     (a tint) is not defined yet, and an image or a colour tuple has no \
                     scalar reading here: to scale a colour by an image, write \
                     `mix((0, 0, 0), colour, mask: image)`"
                        .into(),
                );
                return Some(Self::tex_tree(None));
            }
        } else {
            if let (Some(a), Some(b)) = (lp, rp) {
                if a != b {
                    self.err(
                        "E-SORT",
                        format!(
                            "'{op}' on textures needs two operands of one payload: one is a \
                             colour and one a scalar; write the scalar as a grey colour (g, g, g)"
                        ),
                    );
                    return Some(Self::tex_tree(None));
                }
            }
            Self::tex_sum_payload(lp, rp)
        };
        Some(Self::tex_tree(res.or(open.then_some(TEX_OPEN))))
    }

    /// `_inf_Unary` (4067): `neg` keeps the operand's numeric type; `∂`
    /// (boundary) lowers dimension by sort — a Solid's boundary is a closed
    /// Surface, a surface's rim a Path, a path's ends a Point. `√`/other → coarse.
    fn infer_unary(&mut self, op: &str, x: &Expr) -> Type {
        let t = self.infer(x);
        if let (true, ExprKind::Vec(items)) = (matches!(op, "∂" | "boundary"), &x.kind) {
            // `boundary(a, b)`
            self.err("E-ARG", signature_error("boundary", items.len(), &[], &[]).unwrap_or_default());
        }
        match op {
            // `-x` is `x * -1` (DECISIONS, "A prefix minus is a multiplication by -1")
            "neg" | "-" => {
                if t.sort == TEXTURE {
                    return self.appearance_arith("*", &t, &Type::new(SCALAR)).unwrap_or(t);
                }
                if !is_numeric(&t.sort)
                    && ![VEC, RANGE, crate::types::BOOL, ANY, crate::types::EMPTY].contains(&t.sort.as_str())
                {
                    self.err("E-SORT", minus_error(&t.sort));
                }
                t
            }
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
            // the sort rule of the function the operator denotes (`deg`, `turns`)
            _ if unit_fn(op).is_some() => {
                if t.sort != ANY && t.sort != crate::types::EMPTY && !is_numeric(&t.sort) {
                    self.err("E-SORT", format!("`{op}` takes scalar args, got {}", t.sort));
                }
                Type::new(SCALAR)
            }
            _ => Type::new(ANY),
        }
    }

    /// `_inf_Range` (checker.py 4038): the range constructor `lo..hi` — a
    /// first-class node (not a `..` binary). Both endpoints must be numeric;
    /// the range's element kind is the join of the two endpoint kinds.
    fn infer_range(&mut self, lo: &Expr, hi: &Expr) -> Type {
        let lt = self.infer(lo);
        let rt = self.infer(hi);
        // Point each bound error at ITS operand (nested ranges re-infer to the
        // innermost operand's span otherwise, collapsing distinct-site bound
        // errors under the dedup — the reference passes each bound node to `err`).
        for (side, ty, span) in [("lower", &lt, lo.span), ("upper", &rt, hi.span)] {
            if !is_numeric(&ty.sort) && ty.sort != ANY && ty.sort != crate::types::EMPTY {
                self.err_at(
                    span,
                    "E-SORT",
                    format!("a range's {side} bound must be numeric — got {}", ty.sort),
                );
            }
        }
        range_of(Some(num_kind_join(&lt, &rt)))
    }

    /// `_inf_Bin` (4224) + `_inf_range_arith` (4329): the set-ops (`∪`/`∩`/`∖`
    /// with their word twins), comparisons, arithmetic (numeric vs geometry
    /// E-SORT), and range arithmetic (`R±R`, `R*k`) where an operand is a Range.
    fn infer_bin(&mut self, op: &str, left: &Expr, right: &Expr) -> Type {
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
            return self.infer_boolean(sym, &lt, &rt, left.span, right.span);
        }
        if matches!(op, "<" | ">" | "<=" | ">=" | "==" | "!=") {
            return Type::new(crate::types::BOOL);
        }
        if op == "/" {
            self.check_domain("/", right);
        }
        if matches!(op, "+" | "-" | "*" | "/") {
            let (lr, rr) = (lt.sort == RANGE, rt.sort == RANGE);
            if lr || rr {
                return self.infer_range_arith(op, &lt, &rt, lr, rr);
            }
            if let Some(appearance) = self.appearance_arith(op, &lt, &rt) {
                return appearance;
            }
            // arithmetic over numerics — KIND ARITHMETIC (opsem §3.8 "DOF units
            // by sort", generalized to every numeric-kind binary op —
            // DECISIONS.md 2026-07-29, single-sourced through
            // `crate::units::kind_join`): unitless Scalar coerces to the other
            // operand's kind; ratio×K=K; K/K=Ratio (same metric kind);
            // same-kind +/- preserves; mixed distinct kinds erase to Scalar
            // SILENTLY (rule 3 — undecidable/opaque never guesses, no
            // diagnostic of its own here).
            // A geometric operand is always a mistake: a CSG op spelled with
            // an arithmetic symbol, or the juxtaposed-call misparse where the
            // infix bound outside the intended call.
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
                return Type::new(SCALAR);
            }
            // Vec arithmetic — exactly four legal forms (DECISIONS.md 2026-08-02
            // "Vector arithmetic: the documented table is the language"): Vec ± Vec
            // component-wise, Scalar × Vec / Vec × Scalar and Vec ÷ Scalar scaling.
            // The evaluator's broadcaster ALSO used to compute Vec × Vec (a Hadamard
            // product), Vec ÷ Vec, Vec ± Scalar and Scalar ÷ Vec — none of those is
            // documented, and a full corpus census found zero uses of any shape, so
            // those five are refused here (and the evaluator narrows to match).
            let lv = lt.sort == VEC;
            let rv = rt.sort == VEC;
            if lv || rv {
                fn permissive(t: &Type) -> bool {
                    t.sort == ANY || t.sort == EMPTY
                }
                if matches!(op, "+" | "-") {
                    if lv && rv {
                        return t(VEC, &units::whole_parts(op, &lt, &rt));
                    }
                    let other = if lv { &rt } else { &lt };
                    if permissive(other) {
                        return Type::new(VEC);
                    }
                    if other.sort == POINT {
                        let msg = format!(
                            "'{op}' has no {} {op} {} form — a point is the same tuple as a vector, so annotate the value `Vec` to compute with it (§3.3)",
                            lt.sort, rt.sort
                        );
                        self.err("E-SORT", msg);
                        return Type::new(VEC);
                    }
                    self.err(
                        "E-SORT",
                        format!(
                            "'{op}' has no Vec {op} Scalar form — add a Vec, e.g. `v {op} (d, d, d)` if a uniform shift is meant (§3.3)"
                        ),
                    );
                    return Type::new(VEC);
                }
                // * or /
                if lv && rv {
                    if op == "*" {
                        self.err(
                            "E-SORT",
                            "'*' has no component-wise product — scale with `Vec × Scalar`, or build the tuple explicitly (§3.3)".to_string(),
                        );
                    } else {
                        self.err(
                            "E-SORT",
                            "'/' has no component-wise Vec ÷ Vec division — scale with `Vec ÷ Scalar`, or build the tuple explicitly (§3.3)".to_string(),
                        );
                    }
                    return Type::new(VEC);
                }
                if op == "/" && rv {
                    self.err(
                        "E-SORT",
                        "'/' can't divide a scalar by a Vec — divide a Vec by a scalar (`v / k`), not a scalar by a Vec (§3.3)".to_string(),
                    );
                    return Type::new(VEC);
                }
                let other = if lv { &rt } else { &lt };
                if is_numeric(&other.sort) || permissive(other) {
                    return t(VEC, &units::whole_parts(op, &lt, &rt));
                }
                self.err(
                    "E-SORT",
                    format!(
                        "'{op}' mixes {} and {} — arithmetic needs numeric operands.",
                        lt.sort, rt.sort
                    ),
                );
                return Type::new(VEC);
            }
            if is_numeric(&lt.sort) && is_numeric(&rt.sort) {
                return units::join(op, &lt, &rt);
            }
            // An unknown operand gives an unknown result: it can be a Vec or a
            // Texture, and `Scalar` was a guess that the next check read as a fact.
            if [&lt, &rt].iter().all(|t| t.sort == ANY || is_numeric(&t.sort)) {
                return Type::new(ANY);
            }
            return Type::new(SCALAR);
        }
        Type::new(ANY)
    }

    /// A boolean `∪`/`∩`/`∖` over two inferred operand types (`_inf_Bin` boolean
    /// arm). Group broadcast, Path ∩, Surface/Solid mix, and the require_solid /
    /// require_planar operand checks — all E-SORT.
    /// `lspan`/`rspan` are the source spans of the two operand nodes, so the
    /// per-operand `require_solid`/`require_planar` checks point at the offending
    /// operand (as the reference does, passing each operand node to `err`).
    /// Without distinct spans, `x ∩ y` with two bad operands would emit the same
    /// "needs Solid operands" message at one span twice and the dedup would
    /// collapse them to a single diagnostic.
    fn infer_boolean(&mut self, op: &str, lt: &Type, rt: &Type, lspan: Span, rspan: Span) -> Type {
        // broadcast over a Group{Uniform} (subject on the LEFT).
        if (lt.sort == GROUP) ^ (rt.sort == GROUP) {
            if lt.sort == GROUP {
                if !lt.has(UNIFORM) || lt.elem.is_none() {
                    self.err_at(
                        lspan,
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
                let inner = self.infer_boolean(op, &elem, rt, lspan, rspan);
                return group_of(inner, &[UNIFORM]);
            }
            // group on the RIGHT — a fold, not a map.
            self.err_at(
                rspan,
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
                self.err_at(
                    lspan,
                    "E-SORT",
                    format!("'{op}' isn't defined on Paths — only ∩ (the shared edge)"),
                );
            } else if !matches!(lt.sort.as_str(), s if s == PATH || s == ANY || s == crate::types::EMPTY)
                || !matches!(rt.sort.as_str(), s if s == PATH || s == ANY || s == crate::types::EMPTY)
            {
                self.err_at(
                    lspan,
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
            self.err_at(
                lspan,
                "E-SORT",
                format!(
                    "'{op}' mixes a Surface and a Solid — a boolean needs both operands \
                     the same sort"
                ),
            );
            return Type::new(SOLID).with_facets([FACES, EDGES]);
        }
        if a_surf || b_surf {
            self.require_planar(lt, op, lspan);
            self.require_planar(rt, op, rspan);
            return Type::new(SURFACE).with_facets([PLANAR, ONESIDED, EDGES]);
        }
        self.require_solid(lt, op, lspan);
        self.require_solid(rt, op, rspan);
        Type::new(SOLID).with_facets([FACES, EDGES])
    }

    /// `require_solid` (4379): a boolean operand must be a Solid.
    fn require_solid(&mut self, ty: &Type, op: &str, span: Span) {
        if !matches!(ty.sort.as_str(), s if s == SOLID || s == ANY || s == crate::types::EMPTY) {
            self.err_at(span, "E-SORT", format!("'{op}' needs Solid operands, got {}", ty.sort));
        }
    }

    /// `require_planar` (4383): a surface-boolean operand must be a Planar
    /// Surface — a non-Surface is E-SORT, a curved (non-Planar) Surface is E-CAP.
    fn require_planar(&mut self, ty: &Type, op: &str, span: Span) {
        if ty.sort == ANY || ty.sort == crate::types::EMPTY {
            return;
        }
        if ty.sort != SURFACE {
            self.err_at(
                span,
                "E-SORT",
                format!("'{op}' on surfaces needs Planar Surface operands, got {}", ty.sort),
            );
        } else if !ty.has(PLANAR) {
            self.err_at(
                span,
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
            let is_combinator = matches!(&coord.kind,
                ExprKind::Call { head, .. } if matches!(&head.kind,
                    ExprKind::Name(h) if matches!(h.as_str(), "grid" | "linear" | "ring" | "radial")));
            let is_range_coord = matches!(&coord.kind, ExprKind::Range(_, _))
                || matches!(&coord.kind, ExprKind::Vec(items)
                    if items.iter().any(|i| matches!(&i.kind, ExprKind::Range(_, _))));
            if is_combinator {
                // the retired profile-first `<profile> on <face> @ (<layout>)` form.
                self.err(
                    "E-CAP",
                    "the profile-first `<profile> on <face> @ (<layout>)` form is retired — write the distribution LAYOUT-first: `<layout> … on <face> of { <profile> }`".into(),
                );
            } else if is_range_coord {
                self.err(
                    "E-ARG",
                    "a charted mark anchors at a POINT — `@ (u%,v%)` (or `@ center`), not a range".into(),
                );
            } else if !matches!(&coord.kind, ExprKind::Name(c) if c == "center" || c == "centre") {
                self.infer(coord);
            }
            return bt;
        }
        if let ExprKind::Name(cid) = &coord.kind {
            if SOLID_AT_COORDS.contains(&cid.as_str())
                && matches!(bt.sort.as_str(), s if s == SOLID || s == GROUP || s == ANY || s == crate::types::EMPTY)
            {
                return Type::new(FRAME);
            }
            if (cid == "center" || cid == "centre") && bt.sort == SURFACE {
                return Type::new(FRAME);
            }
        }
        // (a Solid can have a wall chart: `loft(a, b) @ (0.2, 0.4)`)
        if is_numeric(&bt.sort) || ["Vec", "Point", "Frame", "Material", "Texture"].contains(&bt.sort.as_str()) {
            self.infer(coord);
            let noun = crate::signatures::sort_noun(&bt.sort);
            self.err_at(base.span, "E-SORT", crate::signatures::at_base_error(&noun));
            return Type::new(ANY);
        }
        let ctype = self.infer(coord);
        // a swept surface has its rail too: `tube @ 0.5`
        let on_rail = bt.has(SPINE) && is_numeric(&ctype.sort);
        let fault = crate::signatures::at_coord_error(&bt.sort, &ctype.sort);
        if let Some(msg) = fault.filter(|_| !on_rail) {
            self.err_at(coord.span, "E-SORT", msg);
            return Type::new(ANY);
        }
        // a coord band is a Range (spelled `a..b` or a bound range name); a surface
        // sub-rect `(a..b, c..d)` needs BOTH axes to be bands.
        let is_range = match &coord.kind {
            ExprKind::Vec(items) => {
                let rc: Vec<bool> = items.iter().map(|i| self.is_range_component(i)).collect();
                // a surface sub-rect needs BOTH axes to be bands; a MIX of a band
                // and a point is a loud error (parity with the evaluator).
                if rc.iter().any(|b| *b) && !rc.iter().all(|b| *b) {
                    self.err(
                        "E-ARG",
                        "a surface coord is a POINT `(u,v)` or a sub-rect `(a..b, c..d)` — not a mix of a band and a point".into(),
                    );
                }
                !rc.is_empty() && rc.iter().all(|b| *b)
            }
            _ => matches!(&coord.kind, ExprKind::Range(_, _)) || ctype.sort == RANGE,
        };
        if is_range {
            // A RESTRICTION drops `Closed` and keeps every other facet: a proper
            // sub-rect of a closed shell (or a sub-range of a closed loop) HAS a
            // boundary, and is exactly the patch an author mounts on. Dropped
            // UNCONDITIONALLY — the range may be computed, and claiming `Closed`
            // when it may not hold is the unsound direction (checker.py _inf_At).
            return if bt.sort == PATH || bt.sort == SURFACE {
                bt.drop([CLOSED])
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
        matches!(&it.kind, ExprKind::Range(_, _)) || self.infer(it).sort == RANGE
    }

    /// `_inf_Pipe` (4395): `a |> f(args)` == `f(a, args)` — inject the left as the
    /// call's first positional and re-dispatch, so `f`'s head resolution and arg
    /// sorts see the subject.
    fn infer_pipe(&mut self, left: &Expr, right: &Expr) -> Type {
        // an error of the operator points at the operator, and not at the subject
        self.cur_span = right.span;
        match &right.kind {
            ExprKind::Call { head, pos, named } => {
                let mut p2 = Vec::with_capacity(pos.len() + 1);
                p2.push(left.clone());
                p2.extend(pos.iter().cloned());
                // The subject now sits at `pos[0]`, where the author never wrote it.
                // `body_rides_of_msg` reads this so a refusal describes the PIPE the
                // author typed, not a positional slot they cannot see.
                self.piped_call_depth += 1;
                self.piped_head = true;
                let t = self.infer_call(head, &p2, named, &[]);
                self.piped_call_depth -= 1;
                t
            }
            ExprKind::Clause { .. } => {
                let (head, pos, named, clauses) = peel_clauses(right);
                let mut p2 = vec![left.clone()];
                p2.extend(pos.iter().cloned());
                match head {
                    Some(Expr { kind: ExprKind::Call { head: h, .. }, .. }) => {
                        self.piped_head = true;
                        self.infer_call(h, &p2, named, &clauses)
                    }
                    Some(h) => self.infer_call_expr(h, &p2, &[], &clauses),
                    None => {
                        self.infer(left);
                        Type::new(ANY)
                    }
                }
            }
            ExprKind::Name(_) => {
                // `a |> foo` — foo applied to a; resolve foo as a call head.
                self.piped_head = true;
                self.infer_call_expr(right, std::slice::from_ref(left), &[], &[])
            }
            // `a |> alias.f`: the call of an imported name with one argument
            ExprKind::Field(base, _)
                if matches!(&base.kind, ExprKind::Name(a) if self.modules.contains_key(a)) =>
            {
                self.piped_head = true;
                self.infer_call(right, std::slice::from_ref(left), &[], &[])
            }
            _ => {
                self.infer(left);
                self.infer(right)
            }
        }
    }

    /// `_inf_FieldAcc` (4064): `p.tank` where `p` is an import alias resolves to
    /// the imported file's export of that name — an unknown member is a hard
    /// `E-NAME` (with the export list). When the module wasn't resolved from disk
    /// (static-only [`check`]), the alias degrades to `Any`. Otherwise the base
    /// is inferred and `.name` is a field, never a value reference.
    fn infer_field(&mut self, base: &Expr, name: &str) -> Type {
        if let ExprKind::Name(bid) = &base.kind {
            if let Some(members) = self.modules.get(bid) {
                if let Some(ty) = members.get(name) {
                    let ty = ty.clone();
                    if let Some(sig) = self.module_fn(bid, name) {
                        self.bare_fn(&format!("{bid}.{name}"), &sig);
                    }
                    return ty;
                }
                let mut keys: Vec<String> =
                    members.keys().filter(|k| !fn_defaults::is_variant(k)).cloned().collect();
                keys.sort();
                let avail = if keys.is_empty() {
                    "(none)".to_string()
                } else {
                    keys.join(", ")
                };
                self.err(
                    "E-NAME",
                    format!("module '{bid}' has no member '{name}' (exports: {avail})"),
                );
                return Type::new(ANY);
            }
            if self.imports.contains(bid) {
                return Type::new(ANY); // degraded import (static-only mode)
            }
        }
        let base_ty = self.infer(base);
        // Easing variant view (`checker.py` 4131, §9): a mode member (`in`/`out`/
        // `inOut`) off an `Ease` base (`sine.inOut`, `quad.out`) is itself an
        // `Ease` curve. Without this the member-access easing presets export as
        // `Any` where the reference exports `Ease` (the import_equiv gate caught
        // it on `lib/idles`). The bare family name is already `Ease` via
        // `infer_name`; the call forms (`bezier(…)`, `steps(…)`) already are too.
        if base_ty.sort == EASE && EASE_VARIANTS.contains(&name) {
            return Type::new(EASE);
        }
        match name {
            "origin" | "normal" | "up" | "right" => Type::new(VEC),
            "x" | "y" | "z" => {
                let part = WHOLE_PARTS["xyz".find(name).expect("one of the three")];
                t(SCALAR, if base_ty.sort == VEC && base_ty.has(part) { &[INTEGRAL] } else { &[] })
            }
            "front" | "back" => t(SURFACE, &[ONESIDED]),
            _ if base_ty.sort == SURFACE && SURFACE_EDGE_ROLES.contains(&name) => {
                t(PATH, &[FRAMED])
            }
            _ => Type::new(ANY),
        }
    }

    /// Infer a closure `{ params -> locals; result }`: a fresh scope with the
    /// params bound, block locals walked in-order (stamp bodies can bind parts),
    /// then the result inferred.
    fn infer_closure(
        &mut self,
        id: usize,
        params: &[(String, Option<String>)],
        body: &Block,
    ) -> Type {
        self.push();
        let ordinal = self.closure_ordinal.contains(&id);
        if ordinal {
            // ONE binder receives the ordinal (DECISIONS.md 2026-08-12). A `Frame`
            // binder is the surviving exception — it SELECTS the placement frame and
            // carries §7.1's placement law — so only a second ORDINAL binder is
            // refused. Byte-identical to `checker.py::_inf_Closure`.
            let ord: Vec<&str> = params
                .iter()
                .filter(|(_, a)| a.as_deref() != Some("Frame"))
                .map(|(n, _)| n.as_str())
                .collect();
            if ord.len() > 1 {
                let (first, second) = (ord[0], ord[1]);
                let n = ord.len();
                self.err(
                    "E-ARG",
                    format!(
                        "this closure declares {n} binders, and its provider supplies \
                         ONE ordinal — `{first}` is the copy index; `{second}` names \
                         nothing. Drop it (a `Frame` binder is the one extra a stamper \
                         supplies)"
                    ),
                );
            }
        }
        for (p, sort) in params {
            self.flag_binding_shadows(p, "fn arg");
            if ordinal && sort.as_deref() != Some("Frame") {
                if let Some(a) = sort {
                    if a != "index" && a != "Index" {
                        // An annotation CHECKS the sort the provider supplies; it
                        // never selects one.
                        let got = ann_type(Some(a)).sort;
                        self.err(
                            "E-SORT",
                            format!(
                                "`{p}` is this provider's copy INDEX, not a {got} — a \
                                 closure binder's sort comes from the provider, and an \
                                 annotation only checks it. Write `{p}: index`, or drop \
                                 the annotation"
                            ),
                        );
                    }
                }
                self.bind(p, "param", Type::new(crate::types::INDEX));
            } else {
                self.check_sort_name(sort.as_deref().unwrap_or(""), format!("`{p}`"));
                self.bind(p, "param", Type::new(ANY));
            }
        }
        self.block_fns.push(HashMap::new());
        self.block_lets.push(HashMap::new());
        for st in &body.locals {
            self.cur_span = st.span;
            self.flag_binding_shadows(member_name(st), member_kind(st));
            self.walk_member(st);
        }
        let ty = self.infer(&body.result);
        self.block_lets.pop();
        self.block_fns.pop();
        self.pop();
        ty
    }

    /// The SORT of a numeric leaf for the `at:`/`spread:` coordinate-space gates
    /// below (decision 3/4, DECISIONS.md 2026-07-29). Was a LOCAL special case
    /// for the `%`-literal-is-Ratio distinction until this slice's Rust
    /// `%`-literal mint (agent-plans/2026-07-29-numeric-sorts.md §3.2) moved that into the
    /// general `infer()` dispatch (`ExprKind::Num`, single-sourced with
    /// `checker.py::_inf_Num`) — plain `self.infer(e).sort` already carries it
    /// now, matching a bound name's declared sort too (a `param x: Distance`
    /// reads DISTANCE, a `let r: Ratio = …` reads RATIO).
    fn leaf_sort(&mut self, e: &Expr) -> String {
        self.infer(e).sort
    }

    /// `checker.py::_numeric_leaf_types` — flatten a vector/range literal down to
    /// its scalar LEAF sorts: a `Vec`'s items recurse; a `Range`'s `lo`/`hi`
    /// bounds recurse (a grid `spread:(a..b, c..d)` sees all four bounds);
    /// anything else is a single leaf via `leaf_sort`.
    fn numeric_leaf_sorts(&mut self, e: &Expr) -> Vec<String> {
        let mut out = Vec::new();
        match &e.kind {
            ExprKind::Vec(items) => {
                for it in items {
                    out.extend(self.numeric_leaf_sorts(it));
                }
            }
            ExprKind::Range(lo, hi) => {
                out.extend(self.numeric_leaf_sorts(lo));
                out.extend(self.numeric_leaf_sorts(hi));
            }
            _ => out.push(self.leaf_sort(e)),
        }
        out
    }

    fn infer_call_expr(
        &mut self,
        head: &Expr,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Type {
        if let ExprKind::Call { head: h, pos: p, named: n } = &head.kind {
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

    /// `_check_whole`: E-ARG for an expression that is not known to be whole, where `said` expects a
    /// count. The sorts `count` and `index` are the proof, so each value that gets one is checked
    /// too. `ty` is the type of `e`, if the caller has it.
    fn check_whole(&mut self, said: &str, e: &Expr, ty: Option<&Type>) {
        self.check_whole_or(said, e, ty, None);
    }

    /// `own` is the declaration that repairs `e`, if the caller knows it.
    fn check_whole_or(&mut self, said: &str, e: &Expr, ty: Option<&Type>, own: Option<Loose>) {
        let msg = match self.plain_number(e, 0) {
            Some(v) => not_whole(said, v),
            None => {
                let ty = ty.cloned().unwrap_or_else(|| self.infer_quiet(e));
                if units::integral(&ty) || ty.sort != ANY && !is_numeric(&ty.sort) {
                    return;
                }
                let loose = own.or_else(|| self.loose(e, 0));
                if loose.is_none() && (ty.sort == ANY || self.open_part(e)) {
                    return; // another error, or the element of a list
                }
                Some(maybe_fraction(said, crate::picks::text_of(e), loose))
            }
        };
        if let Some(msg) = msg {
            self.err_at(e.span, "E-ARG", msg);
        }
    }

    /// `_open_part`: does `e` read the x, y or z of a value with no known sort, as the element of
    /// a list in a closure? The build reads it, and refuses a fraction.
    fn open_part(&mut self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Field(base, part) if matches!(part.as_str(), "x" | "y" | "z") => {
                self.infer_quiet(base).sort == ANY
            }
            ExprKind::Unary(op, x) if op == "neg" || op == "-" => self.open_part(x),
            ExprKind::Bin(op, a, b) if matches!(op.as_str(), "+" | "-" | "*") => {
                self.open_part(a) || self.open_part(b)
            }
            _ => false,
        }
    }

    /// `_loose`: the first number in `e` whose sort does not say if it is whole, and that a
    /// declaration as `count` repairs.
    fn loose(&self, e: &Expr, depth: u32) -> Option<Loose> {
        let open = |t: &Type| (t.sort == ANY || t.sort == SCALAR) && !units::integral(t);
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ExprKind::Name(id) => match self.lookup(id)? {
                (_, ty) if !open(&ty) => None,
                ("arg", _) => Some(Loose::Param(id.clone())),
                _ => self.loose(&self.resolve_let_expr(id)?, depth + 1),
            },
            ExprKind::Call { head, pos, .. } => {
                let h = match &head.kind {
                    ExprKind::Name(h) => h,
                    ExprKind::Field(base, member) => {
                        let ExprKind::Name(alias) = &base.kind else { return None };
                        let ty = self.modules.get(alias)?.get(member)?;
                        let named = open(ty) && self.module_fn(alias, member).is_some();
                        return named.then(|| Loose::Fn(format!("{alias}.{member}")));
                    }
                    _ => return None,
                };
                match self.lookup(h) {
                    Some((form, ty)) => (form == "fn" && open(&ty)).then(|| Loose::Fn(h.clone())),
                    None if matches!(h.as_str(), "abs" | "min" | "max" | "mod") => {
                        pos.iter().find_map(|x| self.loose(x, depth + 1))
                    }
                    None => None,
                }
            }
            ExprKind::Unary(op, x) if op == "neg" || op == "-" => self.loose(x, depth + 1),
            ExprKind::Bin(op, a, b) if matches!(op.as_str(), "+" | "-" | "*") => {
                self.loose(a, depth + 1).or_else(|| self.loose(b, depth + 1))
            }
            _ => None,
        }
    }

    /// `_check_distances`: E-SORT for a count in an argument of a built-in head that is a distance.
    fn check_distances(
        &mut self,
        h: &str,
        at: Span,
        pos: &[Expr],
        named: &[(String, Expr)],
        words: &[&str],
    ) {
        // a group is mapped by a second call on the same node
        if pos.first().is_some_and(|p| self.elem_override.contains_key(&expr_id(p))) {
            return;
        }
        for slot in distance_slots(h, words.contains(&"on")) {
            let arg = match slot.parse::<usize>() {
                Ok(i) => pos.get(i),
                Err(_) => named.iter().find(|(k, _)| k == slot).map(|(_, v)| v),
            };
            let Some(arg) = arg else { continue };
            let t = self.infer_quiet(arg);
            let row = |(i, name): (usize, &str)| name == slot || slot.parse() == Ok(i);
            if t.sort == COUNT && vector_args(h, pos.len(), words).any(row) {
                continue; // one number where a vector goes has a text of its own
            }
            if counted(&t) {
                self.err_at(at, "E-SORT", count_slot_error(h, slot, t.sort != COUNT));
                return;
            }
        }
    }

    /// The head dispatch (`_inf_Call`, 4711). A head bound as a user `fn` resolves
    /// FIRST (declared-wins, GRAMMAR_SPEC §3.6 — matching the evaluator's
    /// `_maybe_fn`); otherwise the builtin vocabulary (so no builtin
    /// false-positives E-NAME), then the symbol table (shape instance), then the
    /// statement-keyword and unknown-head E-NAME tails. Every positional /
    /// named-value / clause-arg is recursed for nested name resolution.
    fn infer_call(
        &mut self,
        head: &Expr,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
    ) -> Type {
        let before = self.diags.len();
        // Read before any recursion: a call nested in this one's args is not piped.
        let piped = std::mem::take(&mut self.piped_head);
        let instance = |h: &str| {
            self.shape_defs.contains_key(h)
                && matches!(self.lookup(h), Some((form, _)) if form == "shape")
        };
        if !piped && !matches!(&head.kind, ExprKind::Name(h) if instance(h)) {
            if let Some(mark) = self.infer_mark(head, pos, named, clauses) {
                return mark;
            }
        }
        // A non-Name head (`(expr)(args)`, `p.fn(args)`) — infer the head as a
        // value/member and the args; no head-string dispatch.
        let h = match &head.kind {
            ExprKind::Name(h) => h.as_str(),
            _ => {
                // `alias.f(…)`: an imported name gets each check of a local one.
                if let ExprKind::Field(base, member) = &head.kind {
                    if let ExprKind::Name(alias) = &base.kind {
                        let Some(callee) = self.member_callee(alias, member, pos, named) else {
                            self.infer(head);
                            self.infer_call_args(pos, named, clauses, &[]);
                            return Type::new(ANY);
                        };
                        let name = format!("{alias}.{member}");
                        return self.user_call(&name, callee.after_a_pipe(piped), pos, named, clauses, head.span);
                    }
                }
                self.infer(head);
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

        // DECLARED-WINS (GRAMMAR_SPEC §3.6, "a user binding shadows any unreserved
        // word within its scope"): a user `fn` of the same name IS the call, for
        // ANY head — the evaluator resolves `_maybe_fn` before every primitive /
        // combinator / math head, so resolving the builtin here would make the two
        // front ends disagree about what a program means. A local `shape` of the
        // same name also wins: the call INSTANCES it (the evaluator resolves a shape
        // call before every head) — except through a pipe, which never instances.
        // A `part`/`let` is not callable, so `cap`/`caps` and every other head stay
        // the builtin beside one (the `faces from X(normal: …)` operand is the one
        // place a bound head word is the binding, in the `faces` arm).
        let shape_call = !piped
            && self.shape_defs.contains_key(h)
            && matches!(self.lookup(h), Some((form, _)) if form == "shape");
        let shadowed = shape_call || self.lookup(h).map(|(form, _)| form == "fn").unwrap_or(false);
        // THE GATE: what the signature of a built-in head does not list is E-ARG
        // (`vocab.SIGNATURES`).
        let words: Vec<&str> = clauses.iter().map(|(w, _)| w.as_str()).collect();
        if !shadowed {
            if let Some(msg) = signature_error(h, pos.len(), named, &words)
                .or_else(|| word_error(h, named))
                .or_else(|| needs_error(h, pos.len(), named, &words))
            {
                self.err_at(head.span, "E-ARG", msg);
                // one refusal; a bare word can be an enum (`pattern(noise)`)
                for p in pos.iter().filter(|p| !matches!(p.kind, ExprKind::Name(_))) {
                    self.infer(p);
                }
                return Type::new(ANY);
            }
            self.lint_plain_angles(h, pos, named);
            self.check_prim_arg_sorts(h, pos, named);
            for (i, name) in vector_args(h, pos.len(), &words) {
                let by_name = named_get(named, name);
                let Some(e) = by_name.or_else(|| pos.get(i)) else { continue };
                if is_numeric(&self.infer_quiet(e).sort) {
                    let what = match by_name {
                        Some(_) => format!("the `{name}:` of `{h}`"),
                        None => format!("this argument of `{h}`"),
                    };
                    self.err_at(e.span, "E-SORT", number_for_vector(&what));
                }
            }
            self.check_distances(h, head.span, pos, named, &words);
            for &(name, i) in whole_args(h) {
                let Some(e) = named_get(named, name).or_else(|| pos.get(i?)) else { continue };
                // `floor` of a share is one seed, so the repair of a param is its sort
                let own = match &e.kind {
                    ExprKind::Name(id) if name == "seed" => {
                        self.lookup(id).filter(|(form, _)| matches!(*form, "param" | "arg")).map(|_| Loose::Param(id.clone()))
                    }
                    _ => None,
                };
                self.check_whole_or(&whole_slot(h, name), e, None, own);
            }
        }
        // The stamping family's `by:` seat selector (§C) takes a BARE port name:
        // the port resolves per copy in the STAMPED shape, so an inline selector
        // (evaluated once, in the outer scope) cannot name it. Byte-identical to
        // checker.py's gate; the evaluator (`_stamp_by_port`) carries the same
        // contract at runtime.
        if matches!(h, "place" | "grid" | "linear" | "ring" | "radial" | "scatter" | "map") {
            if let Some((_, v)) = named.iter().find(|(k, _)| k == "by") {
                if !matches!(&v.kind, ExprKind::Name(_)) {
                    self.err_at(
                        head.span,
                        "E-ARG",
                        format!(
                            "`{h}` `by:` takes a bare port name (`by:foot`) — the \
                             port resolves per copy, so an inline selector \
                             (evaluated once, in the outer scope) cannot name it; \
                             declare `anchor <port> = …` in the stamped shape"
                        ),
                    );
                }
            }
        }
        // THE BODY RIDES `of` (DECISIONS.md 2026-08-12). A replicator's positional
        // slot is its DOMAIN — a count, a FrameSet, a collection — and `of` carries
        // the BODY it copies. A positional body used to CHECK CLEAN on all nine
        // heads and then vanish: four dropped the part silently, four raised an
        // unreadable runtime error (AUTHORING_ISSUES AF-18/AF-19 measured them).
        // Byte-identical gate to checker.py's. Keyed on the BODY SORTS only, so
        // `place (ring …)` (a FrameSet) and `map (faces s)` (a collection) stay
        // legal. The retired `with { … }` body is refused earlier, in the parser.
        if h == "mirror" {
            // `mirror`'s positional slot names the PLANE (`mirror(x)`), so the
            // refusal is by BODY SORT here too — plus `Group`, since a bare
            // frame-laying head is never a mirror plane and `mirror` therefore needs
            // none of the domain exemption the stampers do. This also catches the
            // PIPED spelling `cube(1) |> mirror(x)`, where inference injects the
            // piped subject as `pos[0]`: that spelling reaches the realizer as
            // "unsupported transform 'mirror'", so refusing it at check time is the
            // point, not a casualty.
            let word = |p: &Expr| matches!(&p.kind, ExprKind::Name(n) if matches!(n.as_str(), "x" | "y" | "z"));
            let mut body = false;
            for p in pos {
                // The axis word, also when a body has this name.
                if pos.len() == 1 && word(p) {
                    continue;
                }
                let sort = self.infer_quiet(p).sort;
                if matches!(sort.as_str(), "Solid" | "Surface" | "Path" | "Group") {
                    let msg = self.body_rides_of_msg("mirror");
                    self.err_at(p.span, "E-ARG", msg);
                    body = true;
                    break;
                }
            }
            let axis = named_get(named, "axis").or_else(|| pos.first().filter(|_| pos.len() == 1));
            if let Some(a) = axis.filter(|a| !body && !word(a)) {
                self.err_at(a.span, "E-ARG", MIRROR_AXIS.into());
            }
        } else if STAMP_HEADS.contains(&h) {
            for p in pos {
                let sort = self.infer_quiet(p).sort;
                // `Group` is deliberately absent: a BARE frame-laying head types as
                // one (`radial(count:18, radius:2)` infers Group where `ring(…)`
                // infers FrameSet), so `place (radial …) of { … }` — a shipped
                // gallery spelling — passes a Group as its DOMAIN.
                if matches!(sort.as_str(), "Solid" | "Surface" | "Path") {
                    let msg = self.body_rides_of_msg(h);
                    self.err_at(p.span, "E-ARG", msg);
                    break;
                }
            }
        }
        // A constant count over the limit. The evaluator refuses a computed one.
        let counts: Option<Vec<f64>> = crate::vocab::copy_counts(h)
            .iter()
            .map(|&(k, slot, dflt)| {
                let arg = slot
                    .and_then(|i| pos.get(i))
                    .or_else(|| named.iter().find(|(n, _)| n == k).map(|(_, v)| v));
                arg.map_or(Some(dflt), |a| self.const_fold(a))
            })
            .collect();
        if let Some(over) = counts
            .filter(|c| !c.is_empty())
            .and_then(|c| crate::vocab::copies_over(h, &c))
        {
            self.err_at(head.span, "E-ARG", over);
        }
        // `(a, b)` is two steps and `a..b` is a band. A build cannot tell one from the other,
        // because both are a pair of numbers there, so the sort decides here (AF-499).
        let spacing = match Self::clause(clauses, "along") {
            None => crate::signatures::spacing_args(h, pos, named),
            Some(_) => Vec::new(),
        };
        let forms: Vec<_> = spacing.iter().map(|(k, x)| (*k, self.spacing_form(x))).collect();
        if let Some(msg) = crate::signatures::spacing_error(h, Self::clause(clauses, "on").is_some(), &forms) {
            self.err_at(spacing[0].1.span, "E-ARG", msg);
        }
        // A bare `grid` (no `on` host) is a 2-D rows×cols lattice — there is no
        // third axis for gap's z component to price, so a literal 3+-tuple
        // `gap:` is refused loudly rather than silently truncated (`grid_gap`,
        // compile.rs, used to only read lanes 0/1; TODO "bare grid SILENTLY
        // DROPS the z of gap:"; ports checker.py `_inf_Call`). Contract is
        // ARITY, not value: refused even when z is 0 — a bare grid has no z
        // slot to mean anything. A 2-tuple (or scalar, broadcast across
        // rows/cols only, z always 0) stays valid. A non-literal (param-
        // derived) `gap:` can't be sized here — `grid_gap`'s runtime backstop
        // carries the same contract. FORWARD-COMPAT: once `layers:` lands
        // (agent-plans/2026-07-26-path-layout-and-frieze.md C.3) this becomes CONDITIONAL —
        // 2-tuple gap legal WITHOUT layers:, 3-tuple legal WITH layers: — gate
        // on `layers:`, never delete outright.
        if h == "grid" && Self::clause(clauses, "on").is_none() {
            let gnode = pos.get(2).or_else(|| named.iter().find(|(n, _)| n == "gap").map(|(_, v)| v));
            if let Some(Expr { kind: ExprKind::Vec(items), .. }) = gnode {
                if items.len() >= 3 {
                    self.err_at(
                        head.span,
                        "E-ARG",
                        "a bare `grid` is a 2-D lattice — a 3-tuple `gap:` has no third axis to price; give `gap:(gx, gy)`".to_string(),
                    );
                }
            }
        }
        // A bare `grid`/`linear` (no `on` host) has no bounded [0,1] domain to
        // normalize `spread:` against — that domain IS the charted chart
        // (χ:[0,1]²→Frame, §3.8); free space has none. Refuse loudly rather
        // than the historical TOTAL no-op (`grid_stamps`/`linear_stamps`,
        // compile.rs, never read `spread` at all — TODO "Bare grid/linear's
        // at:/spread: are TOTAL no-ops", decision 2, DECISIONS.md 2026-07-29;
        // ports checker.py `_inf_Call`). `gap:`/`offset:` are the bare-mode
        // metric siblings (grid/linear already honour them correctly). Purely
        // syntactic (arg NAME + bare mode, both always visible at check time,
        // unlike the arity gates above) — no compile.rs runtime backstop
        // needed, matching the ring/radial "spaces by radius+count" gate above
        // (also a name-only refusal with no backstop).
        if matches!(h, "grid" | "linear")
            && Self::clause(clauses, "on").is_none()
            && Self::clause(clauses, "along").is_none()
            && named.iter().any(|(n, _)| n == "spread")
        {
            self.err_at(
                head.span,
                "E-ARG",
                format!(
                    "bare `{h}` has no bounded [0,1] domain to normalize `spread:` against — \
                     that's the charted form's ratio-fill (`{h} … on <surface> spread:(…)`); \
                     in free space write `{}`, the step between the copies",
                    if h == "grid" { "gap:" } else { "offset:" }
                ),
            );
        }
        // Bare `at:` (grid/linear/ring/radial, no `on` host) is a WORLDSPACE
        // point — decision 1 (DECISIONS.md 2026-07-29): grid/linear now honour
        // it as a full 3-axis recentre translate of the produced FrameSet
        // (compile.rs `linear_stamps`/`grid_stamps`), matching ring/radial's
        // pre-existing behaviour (`radial_stamps`). The reverse confusion: a
        // RATIO-sorted component (`at:(50%, …)`) reads like a chart fraction
        // but is consumed as a real coordinate. E-SORT — the checker's
        // uniform sort-mismatch severity throughout (no separate warn-only
        // tier exists for a "reversed" confusion anywhere else in this file;
        // ports checker.py `_inf_Call`).
        if matches!(h, "grid" | "linear" | "ring" | "radial") && Self::clause(clauses, "on").is_none() {
            if let Some((_, anode)) = named.iter().find(|(n, _)| n == "at") {
                // STRICT-VECTOR-ARITY decision 3 (DECISIONS.md 2026-07-29): a
                // 2-tuple bare `at:` is now REFUSED — AMENDS the prior
                // bare-at:/spread: slice's choice to honour it as (x,y,0),
                // which was justified ONLY by the general `.v3()` fill law
                // this slice removes. Points at the charted alternative,
                // which legitimately IS a 2-D chart coordinate. Literal-only
                // (`compile.rs::bare_at3` carries the runtime backstop).
                if let ExprKind::Vec(items) = &anode.kind {
                    if items.len() == 2 {
                        self.err_at(
                            anode.span,
                            "E-ARG",
                            "worldspace `at:` is a 3-axis point; chart coordinates take \
                             `on <surface>`"
                                .to_string(),
                        );
                    }
                }
                if self.numeric_leaf_sorts(anode).iter().any(|s| s == RATIO) {
                    self.err_at(
                        head.span,
                        "E-SORT",
                        "bare `at:` is a worldspace point — a ratio (`%`) component reads like \
                         a chart fraction but is consumed as a real coordinate; use a plain \
                         number"
                            .to_string(),
                    );
                }
            }
        }
        // CHARTED combinators (`grid`/`linear`/`ring`/`radial` … on S`) mount into
        // a 2-D chart (χ:[0,1]²→Frame, §3.8) — `at:` anchors that chart at (u,v)
        // and has no third axis, for EVERY charted head. UNCONDITIONAL (not the
        // bare-grid gap's forward-compat z slot — a chart never gains a third
        // axis). Ports checker.py `_inf_Call`'s charted-arg-shape block (TODO
        // decision 2, RESEARCH.md "an arg-arity silent-truncation bug hides in
        // TWO places, not one"); the evaluator (`chart_layout`, compile.rs/eval.rs)
        // carries the matching runtime backstop.
        let charted = matches!(h, "grid" | "linear" | "ring" | "radial")
            && Self::clause(clauses, "on").is_some();
        if charted {
            if let Some((_, anode)) = named.iter().find(|(n, _)| n == "at") {
                if let ExprKind::Vec(items) = &anode.kind {
                    if items.len() >= 3 {
                        self.err_at(
                            head.span,
                            "E-ARG",
                            "a charted `at:` anchors the chart's (u,v) — a 3-tuple has no third axis to price; give `at:(u, v)`".to_string(),
                        );
                    }
                }
            }
            if h == "grid" {
                let gnode2 = spacing.first().map(|(_, v)| *v);
                if let Some(Expr { kind: ExprKind::Vec(items), .. }) = gnode2 {
                    if items.len() >= 3 {
                        self.err_at(
                            head.span,
                            "E-ARG",
                            "a charted `grid`'s `gap:`/`spread:` prices the chart's two axes (u,v) only — a chart is a 2-D domain, no third axis to price; give `gap:(du, dv)`".to_string(),
                        );
                    }
                }
            }
            if h == "linear" {
                if let Some((key, onode)) = spacing.first() {
                    if let ExprKind::Vec(items) = &onode.kind {
                        let bad = items.len() >= 3
                            || items.iter().any(|it| {
                                matches!(it.kind, ExprKind::Vec(_) | ExprKind::Range(_, _))
                            });
                        if bad {
                            self.err_at(
                                head.span,
                                "E-ARG",
                                format!(
                                    "charted `linear` walks one axis (u) — `{key}:` takes a scalar pitch or a range `lo..hi`, not a nested tuple — to anchor the row off-centre on v use `at:(u, v)`"
                                ),
                            );
                        }
                    }
                }
            }
        }
        // Charted `at:`/`spread:` are normalized CHART coordinates (ratio-space,
        // χ:[0,1]²→Frame) — a DISTANCE-sorted value (a declared `param x:
        // distance` / `dof … kind: distance`) plugged into either is the
        // forward confusion: it reads as a metric length but is consumed as a
        // [0,1] fraction. E-SORT. `gap:`/`offset:` are the metric siblings (for
        // grid, only `spread:` is ratio-space — `gap:` stays legitimately
        // metric even charted); a bare (worldspace) `at:` is also a legitimate
        // home for a real distance. Plain SCALAR passes (an untyped
        // literal/expr — banning bare 0.5 would break the corpus); RATIO
        // passes. Deliberately NO range-check against [0,1] here —
        // W-LAYOUT/`layout_overflow` already owns off-chart frames (decision 3,
        // DECISIONS.md 2026-07-29; ports checker.py `_inf_Call`).
        //
        // I-RATIO (decision 5): charted `at:`/`spread:` coords read clearer as
        // ratio literals — the plain-scalar and `%` spellings are numerically
        // identical (`0.5` vs `50%`) but only the ratio spelling documents
        // itself as a chart fraction at the call site, vs. a worldspace
        // distance (the SAME numeric shape's meaning in `gap:`/bare `at:`).
        // Nudge, don't refuse — lints are how an author (or an agent) gets
        // steered to the sort-true spelling, making normalized-vs-worldspace
        // self-documenting (Alex, 2026-07-29). Fires ONLY when every leaf
        // component is a literal number (a Name/expr leaf has nothing static
        // to rewrite) and NONE are already ratio (an all-ratio tuple has
        // nothing left to improve; a MIXED literal set is left alone too —
        // conservative, avoids nagging a half-converted tuple). Bare mode
        // never reaches here (`charted` gates the whole block).
        if charted {
            let keys: &[&str] = if matches!(h, "grid" | "linear") { &["at", "spread"] } else { &["at"] };
            for key in keys {
                let Some((_, vnode)) = named.iter().find(|(n, _)| n == key) else { continue };
                if self.numeric_leaf_sorts(vnode).iter().any(|s| s == DISTANCE) {
                    self.err_at(
                        vnode.span,
                        "E-SORT",
                        format!(
                            "charted `{key}:` is a normalized chart coordinate (ratio) — a \
                             distance belongs in `gap:` / worldspace `at:`"
                        ),
                    );
                }
                if all_scalar_literal_leaves(vnode) == Some(true) {
                    self.err_at(
                        vnode.span,
                        "I-RATIO",
                        format!(
                            "charted `{key}:` coords read clearer as ratio literals — e.g. \
                             `{key}:(50%, 30%)` — self-documenting as a chart fraction, not a \
                             worldspace distance (--no-improve to silence)"
                        ),
                    );
                }
            }
        }
        // C1 (§3.8, ratified DECISIONS.md 2026-07-29): `gap:` is grid's METRIC
        // pitch (δ : LENGTH) — the DUAL of the DISTANCE-in-charted-`spread:`
        // gate above. A RATIO-sorted leaf plugged into `gap:` reads as a
        // normalized fraction but is consumed as a metric length. E-SORT,
        // both bare AND charted grid — bare grid's `gap:` is just as metric
        // as the charted form's. Ranged forms (`gap:(a..b, …)`) are walked
        // endpoint-wise by `numeric_leaf_sorts`, same as the DISTANCE gate.
        // The step of a `linear` on a face has the same rule under both of its names.
        if h == "grid" || charted {
            if let Some((key, gnode)) = spacing.first().filter(|(k, _)| *k != "spread") {
                if self.numeric_leaf_sorts(gnode).iter().any(|s| s == RATIO) {
                    self.err_at(
                        gnode.span,
                        "E-SORT",
                        format!(
                            "`{key}:` is a metric pitch (length) — a normalized fraction belongs in \
                             `spread:`"
                        ),
                    );
                }
            }
        }
        // `inset` frames a 2-D rect (`w, h`) on the mounted face — its `size:`
        // has no third axis either (same family; `inset_size`/`_xf_inset` used
        // to read only sz[0]/sz[1]).
        if h == "inset" {
            if let Some((_, snode)) = named.iter().find(|(n, _)| n == "size") {
                if is_numeric(&self.infer_quiet(snode).sort) {
                    self.err_at(snode.span, "E-SORT", INSET_SIZE.to_string());
                }
                if let ExprKind::Vec(items) = &snode.kind {
                    if items.len() >= 3 {
                        self.err_at(
                            head.span,
                            "E-ARG",
                            "`inset`'s `size:` is a 2-D rect (w, h) on the face — a 3-tuple has no third axis to price; give `size:(w, h)`".to_string(),
                        );
                    }
                }
            }
        }
        // STRICT-VECTOR-ARITY decision 5 (DECISIONS.md 2026-07-29): `scatter`'s
        // `scale:` is documented as a (lo, hi) PAIR — `eval_scatter` used to
        // silently keep only the first two components of ANY-length tuple, the
        // same truncation family as the bare-grid gap bug. Literal-only (the
        // evaluator carries the matching runtime backstop for a computed
        // value), matches `checker.py::_inf_Call`.
        if h == "scatter" {
            if let Some((_, scnode)) = named.iter().find(|(n, _)| n == "scale") {
                if let ExprKind::Vec(items) = &scnode.kind {
                    if items.len() > 2 {
                        self.err_at(
                            scnode.span,
                            "E-ARG",
                            format!(
                                "scatter `scale:` is a (lo, hi) pair — got {} components",
                                items.len()
                            ),
                        );
                    }
                }
            }
        }

        // A builtin head: the faithful per-head dispatch (`_inf_Call`) computes the
        // exact return sort (dimension-by-sort) and emits E-SORT, recursing into
        // args exactly once each. `None` → not a builtin, fall through to the
        // symbol table / E-NAME tails.
        if !shadowed {
            self.check_of(h, clauses, head.span);
            if let Some(ty) = self.infer_builtin_call(h, pos, named, clauses) {
                self.check_slots(h, pos, named, clauses, head.span, before);
                return ty;
            }
        }

        // A bound name: user fn, shape instance, or a non-callable value.
        if let Some((form, ty)) = self.lookup(h) {
            let callee = match form {
                "shape" => {
                    let body = self.shape_defs.get(h).map(Vec::as_slice).unwrap_or_default();
                    let drivable = self.shape_sigs.get(h).cloned().unwrap_or_default();
                    Callee::shape(h, body, drivable, pos, named)
                }
                "fn" => {
                    self.fn_arg_shadow(h, pos, named, head.span);
                    Callee::Fn(self.fn_params(h), ty)
                }
                _ => Callee::Value(form, ty),
            };
            return self.user_call(h, callee.after_a_pipe(piped), pos, named, clauses, head.span);
        }

        // A statement keyword used in expression position → E-NAME (specific).
        if STMT_KEYWORD_HEADS.contains(&h) {
            self.err_at(
                head.span,
                "E-NAME",
                format!("'{h}' is a shape-body statement, not an expression"),
            );
            self.infer_call_args(pos, named, clauses, &[]);
            return Type::new(ANY);
        }

        // Unknown head — a typo or an undefined fn/shape.
        let hint = self.name_hint(h, true, pos);
        self.err_at(head.span, "E-NAME", format!("unknown operator or function '{h}'{hint}"));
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
                // W-EASE: a literal control-point TIME (x1 at index 0, x2 at index
                // 2) outside [0,1] should stay monotonic (checker.py 4783-4788).
                for ix in [0usize, 2usize] {
                    if let Some(Expr { kind: ExprKind::Num(s), span, .. }) = pos.get(ix) {
                        if let Some(v) = const_num(s) {
                            if !(0.0..=1.0).contains(&v) {
                                self.err_at(
                                    *span,
                                    "W-EASE",
                                    format!(
                                        "bezier x{}={v} is outside [0,1] — control-point time \
                                         should be monotonic",
                                        ix / 2 + 1
                                    ),
                                );
                            }
                        }
                    }
                }
                Type::new(EASE)
            }
            "steps" | "stops" => {
                self.infer_lone_list(h, pos);
                Type::new(EASE)
            }
            // each map is one meaning on two sorts (plan §2.7, DECISIONS
            // 2026-10-21): a scalar map lifted over time (an Ease) or over the
            // surface (a texture). The sort of the first argument selects the
            // lift; an unknown (`Any`) first argument selects neither.
            "remap" | "clamp" | "smoothstep" if !pos.is_empty() => {
                let t0 = self.infer(&pos[0]);
                if t0.sort != EASE && t0.sort != ANY {
                    self.infer_tex_fn(h, pos, Some(t0))
                } else if t0.sort == ANY {
                    for p in pos.iter().skip(1) {
                        self.infer(p);
                    }
                    for (_, v) in named {
                        self.infer(v);
                    }
                    Type::new(ANY)
                } else {
                    self.infer_ease_map(h, pos)
                }
            }
            "smoothstep" | "clamp" => self.infer_tex_fn(h, pos, None),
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
            "material" => self.infer_material(named),
            "texture" => self.infer_texture(named),
            "pattern" => self.infer_pattern(pos, named),
            "mix" => self.infer_mix(pos, named),
            // ---- solid primitives ----
            "cube" | "box" | "cyl" | "cone" | "prism" => {
                for p in pos {
                    self.infer(p);
                }
                // named args only (matching the reference's `_infer_named`) — a prim
                // rejects clauses (E-ARG above), so its clause arg is not resolved.
                self.infer_named_and_clauses(named, &[], skip_named);
                t(SOLID, &[FACES, EDGES])
            }
            "sphere" | "superfrustum" => {
                if let Some(msg) = crate::vocab::unbuilt_error(h) {
                    self.err("E-UNBUILT", msg);
                }
                if h == "sphere" {
                    self.infer_named_and_clauses(named, &[], skip_named);
                }
                for p in pos {
                    self.infer(p);
                }
                t(SOLID, &[])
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
                            self.err_at(
                                v.span,
                                "E-SORT",
                                format!("halfspace {k}: expects a vector/point, got {}", kt.sort),
                            );
                        }
                    }
                }
                t(SOLID, &[UNBOUNDED, FACES])
            }
            // ---- surface / path prims ----
            "disc" | "quad" | "square" | "ngon" | "polygon" | "plane" | "annulus" | "sector" => {
                if h == "polygon" {
                    self.lint_polygon_flat(pos);
                }
                if h == "annulus" {
                    let radius = |i: usize, k: &str| {
                        self.const_fold(named_get(named, k).or_else(|| pos.get(i))?)
                    };
                    if radius(0, "inner").zip(radius(1, "outer")).is_some_and(|(a, b)| a >= b) {
                        self.err("E-ARG", crate::signatures::RING_RADII.into());
                    }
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
                // polyline/catmull take ONE list of points (arc/elbow have their own
                // shapes): the wrong shape is E-ARG, then the points are sort-checked.
                if matches!(h, "polyline" | "catmull") {
                    match pos {
                        [Expr { kind: ExprKind::List(items), .. }] => {
                            if items.len() < 2 {
                                self.err(
                                    "E-ARG",
                                    format!("{h} needs at least 2 points, got {} (`{h} [(x,y,z), (x,y,z)]`)", items.len()),
                                );
                            }
                            for it in items {
                                let st = self.infer(it);
                                if !matches!(st.sort.as_str(), s if s == VEC || s == POINT || s == ANY || s == crate::types::EMPTY)
                                {
                                    self.err_at(
                                        it.span,
                                        "E-SORT",
                                        format!("{h} points must be (x,y,z) vectors, got {}", st.sort),
                                    );
                                }
                            }
                        }
                        _ => {
                            self.err(
                                "E-ARG",
                                format!("{h} takes a single LIST of points: `{h} [(x,y,z), (x,y,z), …]` — got {} positional arg(s) (wrap them in `[ … ]`)", pos.len()),
                            );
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
                let ts: Vec<Type> = pos.iter().map(|p| self.infer(p)).collect();
                if let (Some(at), Some(arg)) = (ts.first(), pos.first()) {
                    let let_expr = match &arg.kind {
                        ExprKind::Name(id) => self.resolve_let_expr(id),
                        _ => None,
                    };
                    let bad = if curved_path_anchor(let_expr.as_ref().unwrap_or(arg)) {
                        Some("a curve")
                    } else {
                        let s = at.sort.as_str();
                        (AXIS_ARG_REFUSED.contains(&s) || NUMERIC.contains(&s)).then_some(s)
                    };
                    if let Some(bad) = bad {
                        self.err(
                            "E-SORT",
                            format!(
                                "axis(…) needs a straight line — a `segment(a, b)` or a \
                                 direction `(x, y, z)` — got {bad} (§10)"
                            ),
                        );
                    }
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
            // ---- transforms (positional only — except a rotation's `about:` pivot,
            // ratified DECISIONS.md 2026-08-15: `about: origin` states the world-
            // origin default and silences I-PIVOT; `about: center` pivots on the
            // subject's own centroid at application time; any point expression is
            // legal; the eval desugar is T(p)·R·T(−p)) ----
            "move" | "rotx" | "roty" | "rotz" | "rotate" | "world" | "local" | "align" => {
                let subj = self.parg(pos, 0);
                self.check_transform_subject(h, &subj);
                let is_rot = matches!(h, "rotx" | "roty" | "rotz" | "rotate");
                if is_rot {
                    // `about:` is the ONE named arg a rotation takes (checker.py,
                    // the `_REV_ROT` arm of the transform branch).
                    let bad: BTreeSet<String> = named
                        .iter()
                        .map(|(k, _)| k.clone())
                        .filter(|k| k != "about")
                        .chain(clauses.iter().map(|(w, _)| w.clone()))
                        .collect();
                    if !bad.is_empty() {
                        self.err(
                            "E-SORT",
                            format!(
                                "'{h}' takes no named args (got {}:) — the one named arg a \
                                 rotation takes is the pivot: `about: origin` · `about: center` \
                                 · `about: (x,y,z)`",
                                bad.iter().cloned().collect::<Vec<_>>().join(", ")
                            ),
                        );
                    }
                    for (k, v) in named {
                        if k != "about" {
                            self.infer(v);
                        }
                    }
                    for (_, a) in clauses {
                        self.infer(a);
                    }
                    if let Some((_, ab)) = named.iter().find(|(k, _)| k == "about") {
                        let is_pivot_word = matches!(&ab.kind,
                            ExprKind::Name(id) if matches!(id.as_str(), "origin" | "center" | "centre"));
                        if !is_pivot_word {
                            let abt = self.infer(ab);
                            if !matches!(abt.sort.as_str(), s if s == VEC || s == POINT
                                || s == FRAME || s == ANY || s == crate::types::EMPTY)
                            {
                                self.err_at(
                                    ab.span,
                                    "E-SORT",
                                    format!(
                                        "`about:` takes a POINT — `origin`, `center`, or a point \
                                         expression `(x,y,z)`; got {}. To pivot about a Frame's \
                                         origin along its normal, write `rotate(angle, <frame>)` \
                                         instead (§3.2)",
                                        abt.sort
                                    ),
                                );
                            }
                        }
                    }
                }
                // C2 (§3.8, ratified DECISIONS.md 2026-07-29): rotx/roty/rotz/
                // rotate's FIRST positional arg is the rotation ANGLE — the
                // spec fixes its kind. A Distance/Length/Ratio-sorted leaf has
                // no rotational meaning here (a bare Scalar or an Angle-kind
                // value both pass — nothing coerces silently; a ratio needs an
                // explicit `* tau`). move/world/local/align don't take an
                // angle arg — not gated.
                if matches!(h, "rotx" | "roty" | "rotz" | "rotate") && pos.len() > 1 {
                    let angle_t = self.parg(pos, 1);
                    if !is_numeric(&angle_t.sort) && angle_t.sort != ANY && angle_t.sort != crate::types::EMPTY {
                        self.err_at(
                            pos[1].span,
                            "E-SORT",
                            format!("'{h}' angle must be a number, got {}.", angle_t.sort),
                        );
                    } else if matches!(angle_t.sort.as_str(), s if s == DISTANCE || s == LENGTH || s == RATIO)
                    {
                        self.err_at(
                            pos[1].span,
                            "E-SORT",
                            format!(
                                "'{h}' rotates — its argument is an angle (radians), not a {}; \
                                 a fraction needs an explicit turn: `{h} (frac * tau)`",
                                angle_t.sort
                            ),
                        );
                    }
                }
                let argts: Vec<Type> = pos.iter().skip(1).map(|p| self.infer(p)).collect();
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
                if h == "rotate"
                    && argts.get(1).is_some_and(|a| {
                        !matches!(a.sort.as_str(), s if s == VEC || s == POINT || s == FRAME
                            || s == ANY || s == crate::types::EMPTY)
                    })
                {
                    let word = match &pos[2].kind {
                        ExprKind::Name(w)
                            if matches!(w.as_str(), "x" | "y" | "z")
                                && self.lookup(w).is_none_or(|(form, _)| form == "dof") =>
                        {
                            w
                        }
                        _ => &argts[1].sort,
                    };
                    self.err_at(pos[2].span, "E-SORT", rotate_axis_error(word));
                }
                // `rotate(a, F, about: p)` states two pivots — the Frame already
                // carries one (its origin). Refuse the conflict statically.
                let axis_is_frame = h == "rotate"
                    && argts.len() > 1
                    && argts[1].sort == FRAME;
                let has_about = named.iter().any(|(k, _)| k == "about");
                if axis_is_frame && has_about {
                    self.err(
                        "E-ARG",
                        "`rotate(angle, <frame>)` already pivots about the frame's origin — \
                         drop `about:` (§3.2)"
                            .to_string(),
                    );
                }
                // I-PIVOT (ratified DECISIONS.md 2026-08-15, evidence r46): a
                // rotation with no stated pivot, applied AFTER a `move` in the
                // SAME pipeline, pivots about the world origin and swings the
                // moved part on an arc — the measured revision-path bug class.
                // Purely syntactic: walk the piped subject's own `|>` chain; any
                // `about:` (or a Frame pivot) silences. Mirrors checker.py's
                // transform-branch lint exactly (I_EXPECT counts must match).
                if is_rot && !has_about && !axis_is_frame && !pos.is_empty() {
                    let mut x = &pos[0];
                    while let ExprKind::Pipe(l, r) = &x.kind {
                        let rh: Option<&str> = match &r.kind {
                            ExprKind::Call { head, .. } => match &head.kind {
                                ExprKind::Name(id) => Some(id.as_str()),
                                _ => None,
                            },
                            ExprKind::Name(id) => Some(id.as_str()),
                            _ => None,
                        };
                        if rh == Some("move") {
                            self.err(
                                "I-PIVOT",
                                format!(
                                    "a rotation after a `move` pivots about the WORLD ORIGIN, \
                                     which swings the moved part on an arc — state the pivot: \
                                     `{h}(…, about: origin)` keeps this behavior, `about: center` \
                                     rotates the part in place (§3.2)"
                                ),
                            );
                            break;
                        }
                        x = l;
                    }
                }
                subj
            }
            "scale" => {
                let subj = self.parg(pos, 0);
                self.check_transform_subject(h, &subj);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                subj
            }
            "length" => {
                let at = self.parg(pos, 0);
                let is_list = pos.first().is_some_and(|p| matches!(p.kind, ExprKind::Vec(_) | ExprKind::List(_)));
                if is_list || ![PATH, ANY, crate::types::EMPTY].contains(&at.sort.as_str()) {
                    self.err("E-SORT", crate::signatures::length_error(&at.sort, is_list));
                }
                t(DISTANCE, &[])
            }
            // ---- scalar math ----
            "deg" | "cos" | "sin" | "tan" | "asin" | "acos" | "atan" | "sqrt" | "abs"
            | "turns" | "floor" | "ceil" | "atan2" | "min" | "max" | "mod" | "hash" | "rand" => {
                let argts: Vec<Type> = pos.iter().map(|p| self.infer(p)).collect();
                for pt in &argts {
                    if pt.sort != ANY && pt.sort != crate::types::EMPTY && !is_numeric(&pt.sort) {
                        self.err("E-SORT", format!("`{h}` takes scalar args, got {}", pt.sort));
                        break;
                    }
                }
                if let Some(last) = pos.last() {
                    self.check_domain(h, last);
                }
                units::integer_fn(h, &argts)
            }
            // ---- bevel ----
            "bevel" => {
                let subj = self.parg(pos, 0);
                let sel = if pos.len() > 1 { Some(self.parg(pos, 1)) } else { None };
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                self.check_one_size(h, sel.as_ref(), named);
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
                if subj.sort == SURFACE && subj.has(PLANAR) && !selective {
                    // a bevel cuts the edges of a solid, and a region has none
                    self.err("W-BEVEL-FLAT", "`bevel` of a flat region has no effect: it cuts \
                        the edges of a Solid. For the corners of a flat shape use \
                        `|> round(r)`; for the edges of the solid put `bevel` after \
                        `extrude` (§3.3)".into());
                    return Some(subj);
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
                self.infer_named_and_clauses(named, clauses, &[]);
                if subj.has(crate::types::CHARTED) {
                    self.err("E-CAP", "a charted mark raises into relief with `emboss <mark> depth:…` (or `engrave`), not `extrude`".into());
                    t(SOLID, &[FACES, EDGES])
                } else if subj.sort == PATH {
                    t(SURFACE, &[ONESIDED, EDGES])
                } else {
                    if subj.sort == SURFACE && !subj.has(PLANAR) {
                        self.err("E-CAP", "extrude needs a Planar Surface".into());
                    } else if !matches!(subj.sort.as_str(), s if s == SURFACE || s == ANY || s == crate::types::EMPTY)
                    {
                        self.err("E-SORT", format!("extrude needs a Surface or a Path, got {}", subj.sort));
                    }
                    t(SOLID, &[FACES, EDGES])
                }
            }
            "thicken" => {
                let subj = self.parg(pos, 0);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                if !matches!(subj.sort.as_str(), s if s == SURFACE || s == ANY || s == crate::types::EMPTY)
                {
                    self.err("E-SORT", format!("thicken needs a Surface, got {}", subj.sort));
                }
                t(SOLID, &[FACES, EDGES])
            }
            "shell" => {
                let subj = self.parg(pos, 0);
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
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
                self.check_one_size(h, sel.as_ref(), named);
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
                } else if h == "round" && subj.sort == SURFACE {
                    self.check_region_round(pos, named);
                }
                subj
            }
            "revolve" => {
                let subj = self.parg(pos, 0);
                if !pos.is_empty() {
                    self.lint_revolve_flat(pos, named_get(named, "angle"));
                }
                for p in pos.iter().skip(1) {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                if subj.sort == SURFACE && !subj.has(PLANAR) {
                    self.err("E-CAP", "revolve needs a Path or a flat Surface; this surface is not flat".into());
                } else if ![PATH, SURFACE, ANY, crate::types::EMPTY].contains(&subj.sort.as_str()) {
                    self.err("E-SORT", format!("revolve needs a Path or a flat Surface as its profile, got {}", subj.sort));
                }
                if subj.sort == PATH {
                    if subj.has(CLOSED) {
                        t(SURFACE, &[EDGES])
                    } else {
                        t(SURFACE, &[ONESIDED, EDGES])
                    }
                } else {
                    t(SOLID, &[EDGES])
                }
            }
            "loft" => {
                let list = match pos {
                    [Expr { kind: ExprKind::List(items), .. }] => Some(items.as_slice()),
                    _ => None,
                };
                for msg in loft_arg_errors(pos.len(), list.map(<[Expr]>::len), named) {
                    self.err("E-ARG", msg);
                }
                let secs = list.unwrap_or(pos);
                let ts: Vec<Type> = secs.iter().map(|p| self.infer(p)).collect();
                self.infer_named_and_clauses(named, clauses, &[]);
                let mut bad = secs.len() < 2 || (list.is_none() && secs.len() != 2);
                if !bad {
                    for (i, (x, p)) in ts.iter().zip(secs).enumerate() {
                        // a list types as a Group, but a list is no profile
                        if !matches!(x.sort.as_str(), s if s == PATH || s == SURFACE
                            || s == GROUP || s == ANY || s == crate::types::EMPTY)
                            || matches!(p.kind, ExprKind::List(_))
                        {
                            bad = true;
                            let got = if x.sort == GROUP { "a list" } else { x.sort.as_str() };
                            self.err("E-SORT", format!("loft needs profiles that are each a Path or a flat Surface (got {got} as the {} profile); to join two built solids use bridge", ordinal(i)));
                        }
                    }
                }
                // TOPOLOGY must agree (you bridge like loops): all open chains or
                // all closed loops. An open chain is an open Path; a closed loop is
                // a Surface region OR a closed Path. Mixing them is ill-posed → E-CAP
                // (checker.py `loft`). Unknown (Any/Empty) operands tolerate.
                let mut known = ts
                    .iter()
                    .filter(|x| x.sort != ANY && x.sort != crate::types::EMPTY)
                    .map(|x| x.sort == PATH && !x.has(CLOSED));
                let first = known.next();
                if !bad && known.any(|open| Some(open) != first) {
                    self.err(
                        "E-CAP",
                        "loft profiles must agree topologically: all open Paths or \
                         all closed loops (a Surface or a closed Path) — can't loft a \
                         closed loop to an open curve"
                            .into(),
                    );
                    t(SURFACE, &[ONESIDED, EDGES])
                } else if ts.len() >= 2 && ts.iter().all(|x| x.sort == SURFACE) {
                    t(SOLID, &[EDGES])
                } else if ts.iter().any(|x| x.sort == ANY || x.sort == crate::types::EMPTY)
                    && !ts.iter().any(|x| x.sort == PATH)
                {
                    // a section with no known sort: a Path would give a Surface, and a
                    // filled region a Solid, so the result is unknown too (AF-361)
                    Type::new(ANY)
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
                t(SOLID, &[])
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
                    } else if rt.sort == SURFACE {
                        // N-RAIL-SURFACE (checker.py 5144): the reverse of W-PATH-PART —
                        // a filled Surface where a Path (rail) is wanted. It WORKS (only
                        // the surface's rim/outline is sampled), so a notice steered to
                        // the outline sibling (`disc`→`circle`, …).
                        self.err(
                            "N-RAIL-SURFACE",
                            format!(
                                "sweep rail (along …) is a filled Surface — only its rim \
                                 (outline) is used as the path{}.",
                                sibling_hint(rail, "Path")
                            ),
                        );
                    }
                } else {
                    self.err("E-SORT", "sweep needs `along <path>`".into());
                }
                if ![PATH, SURFACE, ANY, crate::types::EMPTY].contains(&pt.sort.as_str()) {
                    self.err("E-SORT", format!("sweep needs a Path or a Surface as its profile, got {}", pt.sort));
                }
                if pt.sort == PATH {
                    t(SURFACE, &[ONESIDED, EDGES, SPINE])
                } else {
                    t(SOLID, &[SPINE])
                }
            }
            "fill" => {
                let subj = self.parg(pos, 0);
                if subj.sort == PATH {
                    // the text can show an open path, and an edge of a solid is one; the
                    // build refuses the others
                    if pos.first().is_some_and(|p| p.open_path.get())
                        || (subj.has(INCIDENT) && !subj.has(CLOSED))
                    {
                        self.err(
                            "E-CAP",
                            "`fill` needs a closed path, and the last point of this one is not \
                             its first point. Repeat the first point at the end of the list"
                                .into(),
                        );
                    }
                    t(SURFACE, &[PLANAR, ONESIDED, EDGES])
                } else if subj.sort == SURFACE {
                    if !subj.has(CLOSED) {
                        self.err("E-CAP", "fill of a Surface needs it Closed".into());
                    }
                    t(SOLID, &[FACES, EDGES])
                } else {
                    Type::new(ANY)
                }
            }
            // ---- extract down ----
            "faces" => {
                let from = Self::clause(clauses, "from");
                // `made:` names an op. It rides `faces(s, made: …)`, or the operand of
                // `faces from X(made: …)`, as `normal:` does.
                if let Some(ExprKind::Call { named, .. }) = from.map(|s| &s.kind) {
                    if let Some(msg) = word_error(h, named) {
                        self.err("E-ARG", msg);
                    }
                }
                if let Some(src) = from {
                    // provenance keys on the operand's IDENTITY, so `from X` must NAME
                    // the operand (a `let`/part) — a `.member`, or `<name>` optionally
                    // carrying a normal:/axis: filter (`notch axis:(…)` parses head=notch).
                    // An INLINE constructor (`halfspace …`, `cube 1`) is a distinct object
                    // from the one the boolean consumed, so it matches no face and can't be
                    // tracked to its cut → E-BIND (checker.py 5371-5381).
                    let named_ref = match &src.kind {
                        ExprKind::Field(..) => true,
                        ExprKind::Name(id) => self.lookup(id).is_some(),
                        ExprKind::Call { .. } => {
                            matches!(ref_call_head(src), Some(h) if self.lookup(h).is_some())
                        }
                        _ => false,
                    };
                    if !named_ref {
                        self.err(
                            "E-BIND",
                            "`faces from X` needs X to NAME the operand (a `let`/part) — \
                             bind it (`let cutter = halfspace …`, `part w = solid ∩ cutter`) \
                             then `faces from cutter`. An inline expression is a different \
                             object than the one the boolean used, so it selects nothing"
                                .into(),
                        );
                    }
                    // `faces from X(normal: …)` / `(axis: …)`: the filter rides the
                    // operand call, and the operand is the NAME `X` (the evaluator's
                    // `_finish_target` peels the call to the name). So a bound `X` is
                    // that binding even when `X` is also a head (`let cap`, `part
                    // scale`). Port of the same rule in `checker.py`.
                    let st = match &src.kind {
                        ExprKind::Call { head: fh, pos: fp, named: fnm }
                            if matches!(&fh.kind, ExprKind::Name(id) if self.lookup(id).is_some())
                                && fnm.iter().any(|(k, _)| matches!(k.as_str(), "normal" | "axis" | "made")) =>
                        {
                            let st = self.infer(fh);
                            for a in fp {
                                self.infer(a);
                            }
                            for (k, v) in fnm {
                                if k != "made" {
                                    self.infer(v);
                                }
                            }
                            st
                        }
                        _ => self.infer(src),
                    };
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
                if let Some(msg) = crate::vocab::unbuilt_error(h) {
                    self.err("E-UNBUILT", msg);
                }
                self.parg(pos, 0);
                t(SOLID, &[FACES, EDGES])
            }
            "hull" => {
                // the convex hull of a set of points (§3.6)
                for msg in hull_arg_errors(named) {
                    self.err("E-ARG", msg);
                }
                match pos.first() {
                    Some(p) => {
                        for x in pos {
                            self.check_hull_operand(x);
                        }
                        // the text decides ([`crate::level`])
                        if p.in_plane.get() {
                            t(SURFACE, &[PLANAR, ONESIDED, EDGES])
                        } else {
                            t(SOLID, &[FACES, EDGES])
                        }
                    }
                    None => t(SOLID, &[FACES, EDGES]),
                }
            }
            "weld" => {
                self.infer_named_and_clauses(named, clauses, &[]);
                let rounded = named.iter().any(|(k, _)| k == "fillet");
                let ops = self.weld_operand_types(pos);
                let sorts: BTreeSet<String> = ops
                    .iter()
                    .map(|o| o.sort.clone())
                    .filter(|s| *s != ANY && *s != crate::types::EMPTY)
                    .collect();
                if sorts.is_empty() {
                    t(SOLID, &[FACES, EDGES])
                } else if sorts.len() > 1 {
                    self.err(
                        "E-SORT",
                        format!("weld needs a UNIFORM group — got a mix of {}. A `weld` is one solid: make a solid of each surface first (`extrude`, `thicken`)", sorts.iter().cloned().collect::<Vec<_>>().join(", ")),
                    );
                    t(SOLID, &[FACES, EDGES])
                } else {
                    let s = sorts.iter().next().unwrap().clone();
                    if s == SURFACE {
                        if ops.iter().any(|o| o.sort == SURFACE && !o.has(PLANAR)) {
                            self.err("E-CAP", "weld of surfaces folds coplanar PLANAR surfaces — a curved surface has no inside, so it can't ∪-fold. Give it a thickness first: `s |> thicken(0.01)`. To keep surfaces apart in one part, use `group`".into());
                        }
                        t(SURFACE, &[PLANAR, ONESIDED, EDGES])
                    } else if s != SOLID {
                        self.err("E-SORT", format!("weld ∪-folds solids or coplanar planar surfaces, not {s}"));
                        t(SOLID, &[FACES, EDGES])
                    } else if rounded {
                        t(SOLID, &[])
                    } else {
                        t(SOLID, &[FACES, EDGES])
                    }
                }
            }
            "bounds" => {
                self.parg(pos, 0);
                t(SOLID, &[FACES, EDGES])
            }
            "smoothmin" => {
                // each solid has a distance, so no capability is necessary; a flat shape or
                // a path has no inside
                let ab = [self.parg(pos, 0), self.parg(pos, 1)];
                if ab.iter().any(|o| o.sort == SURFACE || o.sort == PATH) {
                    self.err(
                        "E-SORT",
                        "smoothmin blends two solids, and a flat shape or a path has no \
                         inside: write `extrude(h)` or `thicken(t)` first"
                            .into(),
                    );
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                t(SOLID, &[])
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
                    if k == "at" {
                        if let ExprKind::Name(id) = &v.kind {
                            // `at:` picks the end by CONSTRUCTION order — an enum word.
                            if !matches!(id.as_str(), "start" | "end" | "begin" | "finish") {
                                self.err(
                                    "E-ARG",
                                    format!("`{h} … at:{id}` picks the end by construction — use `at:start` / `at:end` (or `at:0` / `at:1`)"),
                                );
                            }
                            continue;
                        }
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
            "skin" | "field" => {
                self.err("E-NAME", crate::vocab::retired(h).into()); // the span of the call
                for p in pos {
                    self.infer(p);
                }
                Type::new(if h == "skin" { SURFACE } else { SOLID })
            }
            "mate" => {
                self.infer_named_and_clauses(named, clauses, &[]);
                t(SURFACE, &[ONESIDED])
            }
            "group" => {
                let mut first: Option<Type> = None;
                if let (1, Some(Expr { kind: ExprKind::List(items), .. })) = (pos.len(), pos.first()) {
                    let inner: Vec<Type> = items.iter().map(|x| self.infer(x)).collect();
                    return Some(group_of(inner.into_iter().next().unwrap_or_else(|| Type::new(ANY)), &[]));
                }
                for p in pos {
                    let ptt = self.infer(p);
                    if first.is_none() {
                        first = Some(ptt);
                    }
                }
                // `let v = [a, b]`: the type of `v` is the group of its items (AF-25)
                if let ([p @ Expr { kind: ExprKind::Name(_), .. }], Some(ty)) = (pos, &first) {
                    if matches!(self.written(p, false).kind, ExprKind::List(_)) {
                        return Some(ty.clone());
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
                let skip: &[&str] = if h == "scatter" { &["by"] } else { &[] };
                self.infer_call_args(pos, named, clauses, skip); // scatter `by:` is a per-copy port name (§C)
                // `scatter … on S` mounts (checker.py 5574); `fracture` does not.
                if h == "scatter" {
                    self.check_mount_host(h, pos, named, clauses);
                }
                group_of(t(SOLID, &[FACES, EDGES]), if h == "fracture" { &[PIECES] } else { &[] })
            }
            "radial" | "grid" | "linear" | "map" | "place" | "chain" | "connect" => {
                if h == "linear" {
                    self.check_along(pos, named, clauses);
                }
                // `chain` is a sequential fold — `of { seg }` (one body), NOT a
                // per-copy `of [ … ]` kind cycle (a fold has no cycle semantics).
                if h == "chain" {
                    if let Some(Expr { kind: ExprKind::List(_), .. }) = Self::clause(clauses, "of") {
                        self.err(
                            "E-ARG",
                            "chain takes `of { seg }` (one segment body), not a list — a fold has no per-copy kind cycle; use `of { i -> … }` for a computed segment, or `place`/`grid`/`linear` … `of [ … ]` to cycle kinds".into(),
                        );
                    }
                }
                // `place` poses its FrameSet argument (`pos[0]`) — the chart that
                // made those frames is already gone (§A, `_chart_frames` discards
                // it), so an `on` clause is accepted by the grammar and read by
                // nothing. Refuse it loudly (checker.py ~6037).
                if h == "place" && Self::clause(clauses, "on").is_some() {
                    self.err(
                        "E-ARG",
                        "`place … on S` is accepted but never read — `place` poses \
                         its FrameSet argument, and the `on` clause does not reach \
                         it. Lay out directly on the surface instead: \
                         `ring`/`grid`/`radial`/`linear` … `on S of { … }` (§3.8)"
                            .into(),
                    );
                }
                // `map` binds a value per index, not a chart coordinate — it has
                // no chart layout to define, so an `on` clause is refused BEFORE
                // `check_mount_host` runs (checker.py ~5990).
                if h == "map" && Self::clause(clauses, "on").is_some() {
                    self.err(
                        "E-ARG",
                        "`map … on S` is refused — `map` binds a value per index, \
                         not a chart coordinate, so it has no chart layout to \
                         define and the `on` clause is never read. Lay out \
                         directly on the surface instead: \
                         `ring`/`grid`/`radial`/`linear` … `on S of { … }` (§3.8)"
                            .into(),
                    );
                }
                // step 6 (§F.5, checker.py's map arm): `map(<FrameSet>)`
                // checked clean and died at eval — the eval steer, at check
                // time. `map` is the value functor; `place` poses.
                if h == "map" {
                    if let Some(p0) = pos.first() {
                        let t0 = self.infer(p0);
                        if t0.facets.contains(PIECES) {
                            self.err("E-ARG", crate::vocab::MAP_OF_PIECES.into());
                        }
                        if t0.sort == FRAMESET {
                            self.err(
                                "E-SORT",
                                "`map` takes a count, not a FrameSet — to place copies \
                                 on a ring use `place (ring …) of {…}`"
                                    .into(),
                            );
                        }
                    }
                }
                // `by:` is a per-copy port name (§C) — resolved in the
                // STAMPED shape's ports, never in this scope (checker.py
                // `_infer_named_policy`; `place` never infers named args).
                let skip: &[&str] = if matches!(h, "radial" | "grid" | "linear" | "map" | "place") {
                    &["by"]
                } else {
                    &[]
                };
                if h == "connect" {
                    for (i, p) in pos.iter().take(2).enumerate() {
                        let ty = self.infer(p);
                        // a layout with no body has the sort Group of an unknown element: its frames
                        let frames = ty.sort == GROUP && ty.elem.as_deref().is_none_or(|e| e.sort == ANY);
                        if !frames && ![FRAMESET, ANY, crate::types::EMPTY].contains(&ty.sort.as_str()) {
                            self.err_at(p.span, "E-SORT", connect_error(i, &ty.sort));
                        }
                    }
                }
                if let (true, Some(w)) = (h == "connect", Self::clause(clauses, "with")) {
                    let w = match &w.kind {
                        ExprKind::Name(id) => self.resolve_let_expr(id).unwrap_or(w.clone()),
                        _ => w.clone(),
                    };
                    let call = matches!(w.kind, ExprKind::Call { .. });
                    if call && call_head(&w) != Some("strut") {
                        self.err("E-ARG", WITH_STRUT.into());
                    }
                }
                let mut elem = self.infer_stamper(h, pos, named, clauses, skip);
                // `radial`/`grid`/`linear … on S` mount on a chartable Surface
                // (checker.py 5583); `place`/`chain`/`connect` do not gate, and
                // `map` no longer does either — its `on` is refused above instead
                // of validated.
                if matches!(h, "radial" | "grid" | "linear") {
                    let mark = self.distributed_mark(h, pos, clauses);
                    self.check_mount_host(h, pos, named, clauses);
                    if mark {
                        return Some(t(SURFACE, &[ONESIDED, crate::types::CHARTED]));
                    }
                }
                // I-UNIFORM (checker.py 5406): `map` is the per-instance (non-uniform)
                // tier — if its `of {…}` closure ignores the index, the copies are
                // identical and a Uniform combinator (`radial`/`place`) is better.
                // The reference reads the of-BLOCK (`e.blocks.get("of")`, a Closure);
                // here that is the `of` clause whose arg is an `Expr::Closure`, and
                // the index is `blk.params[0][0]`.
                if h == "map" {
                    if let Some(Expr { kind: ExprKind::Closure { params, body }, .. }) = Self::clause(clauses, "of") {
                        let idx = params.first().map(|(n, _)| n.as_str());
                        let referenced = idx.is_some_and(|id| {
                            let mut names = HashSet::new();
                            names_in_block(body, &mut names);
                            names.contains(id)
                        });
                        if !referenced {
                            self.err(
                                "I-UNIFORM",
                                "map closure ignores its index — the copies are identical. Use \
                                 `radial`/`place` for a Uniform group (one shared DOF, instanced). \
                                 Use `map`'s index only for per-instance variation like \
                                 `-> dof = f(driver, i)` (§10 joints-in-groups)."
                                    .into(),
                            );
                        }
                    }
                }
                if h == "connect" && elem.sort == ANY {
                    // `connect` bridges two ports with a generated solid, so an
                    // un-inferrable body still yields a Solid (checker.py 6357).
                    elem = t(SOLID, &[FACES, EDGES]);
                }
                let rigged = h != "connect" && self.stamp_is_rigged(clauses);
                group_of(elem, if rigged { &[UNIFORM, RIGGED] } else { &[UNIFORM] })
            }
            "ring" => {
                // `by:` is a per-copy port name (§C)
                let elem = self.infer_stamper(h, pos, named, clauses, &["by"]);
                let mark = self.distributed_mark(h, pos, clauses);
                self.check_mount_host(h, pos, named, clauses); // `ring … on S` mounts (checker.py 5604)
                if mark {
                    return Some(t(SURFACE, &[ONESIDED, crate::types::CHARTED]));
                }
                if Self::clause(clauses, "of").is_some() {
                    let rigged = self.stamp_is_rigged(clauses);
                    group_of(elem, if rigged { &[UNIFORM, RIGGED] } else { &[UNIFORM] })
                } else {
                    Type::new(FRAMESET)
                }
            }
            "mirror" => {
                let elem = self.infer_stamper(h, pos, named, clauses, &[]);
                group_of(elem, if self.stamp_is_rigged(clauses) { &[RIGGED] } else { &[] })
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
                group_of(t(SOLID, &[FACES, EDGES]), &[])
            }
            "strut" => {
                // the first positional is a profile WORD, so it is never resolved
                if let Some(msg) = strut_error(&pos[0]) {
                    self.err("E-ARG", msg);
                }
                for p in &pos[1..] {
                    self.infer(p);
                }
                self.infer_named_and_clauses(named, clauses, &[]);
                t(SOLID, &[FACES, EDGES])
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
                if subj.sort != SURFACE && subj.sort != ANY && subj.sort != crate::types::EMPTY {
                    self.err("E-SORT", two_sides_error(&subj.sort));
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

    /// `_check_transform_subject`: a transform moves geometry, not a point or a number.
    fn check_transform_subject(&mut self, h: &str, t: &Type) {
        let noun = match t.sort.as_str() {
            s if NUMERIC.contains(&s) => "a number".to_string(),
            s if s == VEC || s == POINT => format!("a {s}"),
            _ => return,
        };
        self.err("E-SORT", transform_subject_error(h, &noun));
    }

    /// `_plain_number`: the value of a constant with no unit in it: a number, or arithmetic of
    /// numbers, also behind the name of a `let`. `None` for each other expression (`pi`,
    /// `30°`, a parameter).
    fn plain_number(&self, e: &Expr, depth: u32) -> Option<f64> {
        self.plain_number_in(e, depth, None)
    }

    /// `home` is the import whose file holds `e`, for the value of an imported `let`.
    fn plain_number_in(&self, e: &Expr, depth: u32, home: Option<&str>) -> Option<f64> {
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ExprKind::Num(s) => const_num(s),
            ExprKind::Name(id) => match home {
                None => self.plain_number_in(&self.resolve_let_expr(id)?, depth + 1, None),
                Some(alias) => self.plain_number_in(self.module_let(alias, id)?, depth + 1, home),
            },
            ExprKind::Field(base, member) => match self.member_of(base).filter(|_| home.is_none()) {
                Some(alias) => self.plain_number_in(self.module_let(alias, member)?, depth + 1, Some(alias)),
                None => {
                    let i = ["x", "y", "z"].iter().position(|p| p == member)?;
                    self.plain_part(base, i, depth + 1, home)
                }
            },
            ExprKind::Unary(op, x) if op == "neg" || op == "-" => {
                self.plain_number_in(x, depth + 1, home).map(|v| -v)
            }
            ExprKind::Bin(op, l, r) => {
                let (a, b) = (self.plain_number_in(l, depth + 1, home)?, self.plain_number_in(r, depth + 1, home)?);
                match op.as_str() {
                    "+" => Some(a + b),
                    "-" => Some(a - b),
                    "*" => Some(a * b),
                    "/" if b != 0.0 => Some(a / b),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The import whose name `e` is.
    fn member_of<'e>(&self, e: &'e Expr) -> Option<&'e str> {
        match &e.kind {
            ExprKind::Name(alias) if self.modules.contains_key(alias) => Some(alias),
            _ => None,
        }
    }

    /// `plain_number_in` for the component `i` of the vector `e`.
    fn plain_part(&self, e: &Expr, i: usize, depth: u32, home: Option<&str>) -> Option<f64> {
        if depth >= 32 {
            return None;
        }
        let part = |x: &Expr| self.plain_part(x, i, depth + 1, home);
        match &e.kind {
            ExprKind::Vec(items) => self.plain_number_in(items.get(i)?, depth + 1, home),
            ExprKind::Unary(op, x) if op == "neg" || op == "-" => part(x).map(|v| -v),
            ExprKind::Bin(op, l, r) => match op.as_str() {
                "+" => Some(part(l)? + part(r)?),
                "-" => Some(part(l)? - part(r)?),
                "*" => [(l, r), (r, l)]
                    .into_iter()
                    .find_map(|(v, k)| Some(part(v)? * self.plain_number_in(k, depth + 1, home)?)),
                _ => None,
            },
            ExprKind::Field(base, member) if home.is_none() => {
                let alias = self.member_of(base)?;
                self.plain_part(self.module_let(alias, member)?, i, depth + 1, Some(alias))
            }
            ExprKind::Name(id) => match home {
                None => self.plain_part(&self.resolve_let_expr(id)?, i, depth + 1, None),
                Some(alias) => self.plain_part(self.module_let(alias, id)?, i, depth + 1, home),
            },
            _ => None,
        }
    }

    /// `_known_whole`: is the number `e` of the type `ty` known to have no fraction?
    fn known_whole(&self, ty: &Type, e: &Expr) -> bool {
        units::integral(ty)
            || self.plain_number(e, 0).is_some_and(|v| crate::signatures::built_count("", "", v).is_ok())
    }

    fn lint_plain_angle(&mut self, what: &str, e: &Expr) {
        if let Some(msg) = self.plain_number(e, 0).and_then(|v| angle_in_degrees(what, v)) {
            self.err_at(e.span, "W-RANGE", msg);
        }
    }

    /// `_lint_plain_angles`: W-RANGE for an angle of a built-in head that looks like degrees.
    fn lint_plain_angles(&mut self, h: &str, pos: &[Expr], named: &[(String, Expr)]) {
        for (_, i, name) in ANGLE_ARGS.iter().filter(|a| a.0 == h) {
            if let Some(e) = named_get(named, name).or_else(|| pos.get(*i)) {
                self.lint_plain_angle(&format!("`{h}`"), e);
            }
        }
    }

    /// `_check_prim_arg_sorts` (1879): a primitive arg must carry the sort its slot
    /// expects (a number for a radius/height/size, a point for a box corner).
    fn check_prim_arg_sorts(&mut self, h: &str, pos: &[Expr], named: &[(String, Expr)]) {
        let spec = match prim_arg_spec(h) {
            Some(s) => s,
            None => return,
        };
        let params = operand_names(h);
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
            // STRICT-VECTOR-ARITY decision 4 (DECISIONS.md 2026-07-29): a literal
            // tuple at a slot this table types as a 3-vector must be EXACTLY 3
            // components — `.v3()` no longer pads/truncates a short/long tuple,
            // so a slot-blind literal like `box min:(0,0)` would otherwise only
            // surface at runtime with a generic message. Literal-only (a
            // computed value's arity isn't known until eval; the runtime
            // `.v3()` guard covers that case with its own message).
            if matches!(cat, "vec" | "num|vec") {
                if let ExprKind::Vec(items) = &node.kind {
                    if items.len() != 3 {
                        self.err_at(
node.span,
                            "E-ARG",
                            format!("'{h}' {name} is a 3-vector (x,y,z) — got {} component(s)", items.len()),
                        );
                        return;
                    }
                }
            }
            let st = self.infer(node).sort;
            if st == ANY || st == crate::types::EMPTY {
                continue;
            }
            let num_ok = is_numeric(&st);
            let vec_ok = matches!(st.as_str(), s if s == VEC || s == POINT || s == FRAME || s == FRAMESET);
            match cat {
                "num" if !num_ok => {
                    self.err_at(node.span, "E-SORT", format!("'{h}' {name} must be a number, got {st}."));
                    return;
                }
                "vec" if !vec_ok => {
                    self.err_at(node.span, "E-SORT", format!("'{h}' {name} must be a corner point (x,y,z), got {st}."));
                    return;
                }
                "num|vec" if !(num_ok || vec_ok) => {
                    self.err_at(node.span, "E-SORT", format!("'{h}' {name} must be a number or an (x,y,z) size, got {st}."));
                    return;
                }
                _ => {}
            }
        }
    }

    /// `_is_instance`: is `n` an instance of a shape, also through pipes, `let` names and a
    /// wrapper fn?
    fn is_instance(&mut self, n: &Expr) -> bool {
        let mut n = n.clone();
        for _ in 0..32 {
            let mut got = self.written(&n, false);
            while let ExprKind::Pipe(l, _) = got.kind {
                got = *l;
            }
            if got == n {
                break;
            }
            n = got;
        }
        let Some(((alias, name), ..)) =
            self.resolve_shape_call(&n, &FnScope::Root, &mut HashSet::new(), None)
        else {
            return false;
        };
        match alias {
            None => self.shape_defs.contains_key(&name),
            Some(_) => self.infer_quiet(&n).sort == GROUP,
        }
    }

    /// The operand types of a `weld` (`_weld_operands` 5250, simplified): the
    /// positional operands, unwrapping a single list literal or group element.
    /// `_block_elem` (checker.py 6599) — the ELEMENT type a stamper contributes
    /// to its Group. A `of { … }` block is a Closure, and its type is the body
    /// result; a `of [a, b]` cycle stamps ONE entry per copy, so the element is
    /// the entries' type (each entry is inferred so its arguments still
    /// validate); any other `of` argument is inferred directly.
    ///
    /// The stampers returned `Group(Any)` until this fix. `Any` is filtered out
    /// of `weld`'s operand sorts, so `weld(place(ring(…)) of { <Surface> })`
    /// fell through to the Solid default and the port reported three E-SORTs on
    /// a program the reference accepts. [`Sem::infer_stamper`] is the one caller, so
    /// the checker infers a body once. Twice at each level is 2ⁿ at depth `n`.
    fn block_elem(&mut self, h: &str, pos: &[Expr], clauses: &[(String, Expr)]) -> Type {
        match Self::clause(clauses, "of") {
            Some(Expr { kind: ExprKind::List(items), span, .. }) => {
                let of = *span;
                let items = items.clone();
                let ts: Vec<Type> = items.iter().map(|x| self.infer(x)).collect();
                if ts.iter().any(|t| [SOLID, SURFACE, PATH].contains(&t.sort.as_str()))
                    && items.iter().any(|x| self.is_instance(x))
                {
                    self.err_at(of, "E-SORT", crate::vocab::MIXED_CYCLE.into());
                }
                ts.into_iter().next().unwrap_or_else(|| Type::new(ANY))
            }
            Some(e) => {
                let e = e.clone();
                self.closure_arg_shadow(h, pos, &e);
                // The PROVIDER decides what a binder names (DECISIONS.md
                // 2026-08-12): a count or frame distribution supplies the ORDINAL,
                // a value collection supplies the element. Mark the closure so
                // `infer_closure` types its binder `Index`; `checker.py::_block_elem`
                // does the same at the same chokepoint.
                let ordinal = matches!(e.kind, ExprKind::Closure { .. }) && self.supplies_ordinal(h, pos);
                if ordinal {
                    self.closure_ordinal.insert(expr_id(&e));
                }
                let t = self.infer(&e);
                if ordinal {
                    self.closure_ordinal.remove(&expr_id(&e));
                }
                t
            }
            None => Type::new(ANY),
        }
    }

    /// Does this provider hand its closure an ORDINAL (a count or frame
    /// distribution) rather than an element? Mirrors the evaluator's own dispatch
    /// (`_call_map`: a value COLLECTION binds the value, `map count:n` and every
    /// frame-laying stamper bind the copy index) and `checker.py::_supplies_ordinal`.
    /// `scatter` is excluded — it lays poses from a seeded chart and binds no
    /// ordinal at all.
    fn supplies_ordinal(&mut self, h: &str, pos: &[Expr]) -> bool {
        if matches!(h, "mirror" | "place" | "ring" | "radial" | "grid" | "linear" | "chain") {
            return true;
        }
        if h != "map" {
            return false;
        }
        match pos.first() {
            None => true, // `map(count:n)` — no positional domain
            Some(p) => {
                let sort = self.infer_quiet(p).sort;
                !matches!(sort.as_str(), "Group" | "Empty" | "Any")
            }
        }
    }

    fn weld_operand_types(&mut self, pos: &[Expr]) -> Vec<Type> {
        if let (1, Some(Expr { kind: ExprKind::List(items), .. })) = (pos.len(), pos.first()) {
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

    /// The second operand of `bevel` and `round` is a size or an edge selector.
    fn check_one_size(&mut self, h: &str, second: Option<&Type>, named: &[(String, Expr)]) {
        let by_name = named.iter().any(|(k, _)| k == "radius" || k == "fillet");
        if by_name && second.is_some_and(|t| is_numeric(&t.sort)) {
            self.err("E-ARG", two_sizes(h));
        }
    }

    /// `_inf_material` (4411): material channels are colon-named; a colour channel
    /// takes a Vec (rgb) or Texture, unit channels are numbers. E-SORT on a
    /// wrong-sort channel value (E-ARG on an unknown channel is a different row).
    fn infer_material(&mut self, named: &[(String, Expr)]) -> Type {
        for (k, v) in named {
            if k == "name" {
                if !matches!(self.infer(v).sort.as_str(), s if s == STRING || s == ANY) {
                    self.err("E-SORT", "material 'name' must be a string".into());
                }
                continue;
            }
            let vt = self.infer(v);
            if k == "inside" {
                self.check_inside_sort(&vt, "material 'inside'", v.span);
                continue;
            }
            if k == "emission" && vt.facets.contains(TEX_TREE) {
                self.err_at(
v.span,
                    "E-TEX-CHANNEL",
                    format!("a composed texture on `{k}:` is not realized yet; base_colour, roughness, metallic and normal take one"),
                );
            }
            if MATERIAL_COLOR_CHANS.contains(&k.as_str()) {
                if !matches!(vt.sort.as_str(), s if s == VEC || s == TEXTURE || s == ANY) {
                    self.err_at(v.span, "E-SORT", format!("material '{k}' must be a colour (r,g,b) or a Texture, got {}", vt.sort));
                }
                // W-RANGE: linear-rgb components should sit in [0,1].
                self.warn_color_range(v, k);
            } else if MATERIAL_TEX_CHANS.contains(&k.as_str()) {
                if !matches!(vt.sort.as_str(), s if s == TEXTURE || s == ANY) {
                    self.err_at(v.span, "E-SORT", format!("material '{k}' must be a Texture, got {}", vt.sort));
                }
            } else if (k == "alpha" || MATERIAL_SCALAR_TEX_CHANS.contains(&k.as_str())) && vt.sort == TEXTURE {
                // a grayscale texture; `alpha:` of a mark alone (`check_mark_alpha`)
            } else {
                if vt.sort != ANY && !is_numeric(&vt.sort) {
                    let kind = if k == "alpha" || MATERIAL_SCALAR_TEX_CHANS.contains(&k.as_str()) {
                        "a number or a Texture"
                    } else {
                        "a number"
                    };
                    self.err_at(v.span, "E-SORT", format!("material '{k}' must be {kind}, got {}", vt.sort));
                }
                if k == "density" {
                    if let Some((code, why)) = self.const_fold(v).and_then(crate::signatures::density_fault) {
                        self.err_at(v.span, code, why);
                    }
                }
                // W-RANGE: a unit-ratio channel given a literal outside [0,1].
                if MATERIAL_UNIT_CHANS.contains(&k.as_str()) {
                    if let ExprKind::Num(s) = &v.kind {
                        if let Some(x) = const_num(s) {
                            if !(-1e-9..=1.0 + 1e-9).contains(&x) {
                                self.err_at(
v.span,
                                    "W-RANGE",
                                    format!(
                                        "material '{k}'={x} is outside [0,1] (metallic/roughness/\
                                         transmission/alpha are unit ratios)"
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
        if named_get(named, "inside").is_none() {
            return Type::new(MATERIAL);
        }
        if let Some(density) = named_get(named, "density") {
            self.err_at(density.span, "E-ARG", crate::signatures::INSIDE_AND_DENSITY.into());
        }
        Type::new(MATERIAL).with_facets([HAS_INSIDE])
    }

    /// `check_break`: the parts stay whole in the view, and one set of cracks goes through
    /// all of them.
    fn check_break(&mut self, subject: &Expr, fracture: &Expr) {
        let Some(body) = self.shape_body.clone() else { return };
        let parts = crate::ast::part_names(&body);
        let (Some(names), Some(named)) = (crate::vocab::break_names(subject, &parts), cracks_of_a_break(fracture)) else {
            self.err("E-ARG", crate::vocab::BREAK_FORM.into());
            return;
        };
        let part = |n: &str| Expr { kind: ExprKind::Name(n.to_string()), ..subject.clone() };
        let mut before: Vec<String> = Vec::new();
        for s in &body {
            if let StmtKind::Break { subject: other, .. } = &s.kind {
                if other.span == subject.span {
                    break;
                }
                before.extend(crate::vocab::break_names(other, &parts).unwrap_or_default());
            }
        }
        for n in &names {
            let t = self.infer(&part(n));
            if !matches!(t.sort.as_str(), s if s == SOLID || s == GROUP || s == ANY || s == crate::types::EMPTY) {
                self.err(
                    "E-SORT",
                    format!("a `break` needs solids, and part `{n}` is a {}: `thicken` it, or leave it out", t.sort),
                );
            }
            if before.contains(n) {
                self.err("E-ARG", crate::vocab::break_twice(n));
            }
            before.push(n.clone());
        }
        // the settings are those of `solid |> fracture(…)`
        let ExprKind::Call { head, .. } = &fracture.kind else { return };
        let call = ExprKind::Call { head: head.clone(), pos: Vec::new(), named: named.to_vec() };
        let call = Expr { kind: call, ..fracture.clone() };
        self.infer(&Expr { kind: ExprKind::Pipe(Box::new(part(&names[0])), Box::new(call)), ..fracture.clone() });
    }

    /// The value of an `inside:`, of a material or of a finish: a Material with no
    /// `inside:` of its own, or a Texture.
    fn check_inside_sort(&mut self, t: &Type, what: &str, span: Span) {
        if !matches!(t.sort.as_str(), s if s == MATERIAL || s == TEXTURE || s == ANY) {
            self.err_at(span, "E-SORT", format!("{what} must be a Material or a Texture, got {}", t.sort));
        } else if t.facets.contains(HAS_INSIDE) {
            self.err_at(span, "E-ARG", crate::signatures::INSIDE_TWICE.into());
        }
    }

    /// `_warn_color_range` (checker.py 4465): a literal linear-rgb colour whose
    /// components stray outside `[0,1]` clips — `W-RANGE`.
    fn warn_color_range(&mut self, v: &Expr, chan: &str) {
        if let ExprKind::Vec(items) = &v.kind {
            let nums: Option<Vec<f64>> = items
                .iter()
                .map(|it| match &it.kind {
                    ExprKind::Num(s) => const_num(s),
                    _ => None,
                })
                .collect();
            if let Some(comps) = nums {
                if comps.iter().any(|c| !(-1e-9..=1.0 + 1e-9).contains(c)) {
                    self.err_at(
v.span,
                        "W-RANGE",
                        format!(
                            "material '{chan}' components should be in 0..1 (linear rgb) — \
                             values outside that clip"
                        ),
                    );
                }
            }
        }
    }

    /// `_inf_texture` (4459): `image:"path"` or `pattern:checker …` → Texture.
    /// E-SORT on a non-string image, a non-name pattern, or a non-numeric
    /// scale/pitch (E-ARG on unknown channels / missing source is a different row).
    fn infer_texture(&mut self, named: &[(String, Expr)]) -> Type {
        let get = |key: &str| named.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let img = get("image");
        let pat = get("pattern");
        if img.is_none() && pat.is_none() {
            self.err(
                "E-ARG",
                "texture needs a source: `image:\"path\"` or `pattern:checker`".into(),
            );
        }
        if img.is_some() && pat.is_some() {
            self.err("E-ARG", "texture: give image: OR pattern:, not both".into());
        }
        if let Some(img) = img {
            if !matches!(self.infer(img).sort.as_str(), s if s == STRING || s == ANY) {
                self.err("E-SORT", "texture image: must be a quoted string".into());
            }
        }
        // an INLINE image is a `data:` URI (base64) — validate its shape + payload
        // so a truncated/corrupt paste fails at check time, not silently at render.
        if let Some(Expr { kind: ExprKind::Str(v), .. }) = img {
            if let Some(after) = v.strip_prefix("data:") {
                if !(after.starts_with("image/") && v.contains(";base64,")) {
                    self.err(
                        "E-ARG",
                        "an inline `image:` must be a base64 IMAGE data URI: `data:image/png;base64,<…>` (or `image/jpeg`)".into(),
                    );
                } else {
                    let payload: String = v
                        .split_once(',')
                        .map(|(_, b)| b)
                        .unwrap_or("")
                        .chars()
                        .filter(|c| !c.is_ascii_whitespace())
                        .collect();
                    let raw = b64_decode(&payload);
                    if raw.is_none() {
                        self.err(
                            "E-ARG",
                            "inline `image:` base64 data is malformed (truncated or corrupt) — re-encode the image".into(),
                        );
                    }
                    // the base64 being well-formed does NOT mean the BYTES are the
                    // declared image — check the format magic (magic only; internal
                    // corruption still surfaces at load).
                    let mime = after.split(';').next().unwrap_or("").to_ascii_lowercase();
                    if let (Some(raw), Some(magics)) = (raw, image_magic(&mime)) {
                        if !magics.iter().any(|m| raw.starts_with(m)) {
                            self.err(
                                "E-ARG",
                                format!("inline `image:` bytes are not a valid {mime} (wrong signature — truncated, mislabelled, or not that format)"),
                            );
                        }
                    }
                }
            }
        }
        if let Some(pat) = pat {
            // the pattern name is an ENUM word, not a binding — read it literally.
            match &pat.kind {
                ExprKind::Name(id) => {
                    if !TEXTURE_PATTERNS.contains(&id.as_str()) {
                        self.err_at(
pat.span,
                            "E-ARG",
                            format!("unknown texture pattern '{id}' (one of checker, dots, gradient, grid, noise, rings, voronoi, wave)"),
                        );
                    }
                }
                _ => {
                    self.err_at(pat.span, "E-SORT", "texture pattern: must be a bare name".into());
                }
            }
        }
        self.check_tex_scale_pitch("texture", pat, named);
        self.check_tex_image_keys(named, img.is_some() && pat.is_none());
        if let Some(rv) = get("range") {
            if !matches!(&rv.kind, ExprKind::Vec(items) if items.len() == 2) {
                self.err_at(
rv.span,
                    "E-ARG",
                    "texture range: must be a 2-tuple (lo,hi) remapping the pattern's [0,1] output".into(),
                );
            }
        }
        if img.is_some() {
            return Type::new(TEXTURE);
        }
        Type::new(TEXTURE).with_facets([if get("colours").is_some() {
            TEX_COLOUR
        } else {
            TEX_SCALAR
        }])
    }

    /// `_check_tex_image_keys`: the `decode:` and `filter:` keys of
    /// `texture(image: …)` — enum words read literally, on an image leaf only
    /// (texture-sort plan §2.6, R6 and R15).
    fn check_tex_image_keys(&mut self, named: &[(String, Expr)], image_leaf: bool) {
        for (key, words) in [("decode", ["srgb", "linear"]), ("filter", ["linear", "nearest"])] {
            let Some((_, v)) = named.iter().find(|(k, _)| k == key) else { continue };
            if !image_leaf {
                self.err_at(
                    v.span,
                    "E-ARG",
                    "`decode:`/`filter:` apply to an image leaf — `texture(image: …)`, not a pattern".into(),
                );
            } else if !matches!(&v.kind, ExprKind::Name(id) if words.contains(&id.as_str())) {
                self.err_at(
                    v.span,
                    "E-ARG",
                    format!("texture {key}: must be `{}` or `{}`", words[0], words[1]),
                );
            }
        }
    }

    /// `_check_tex_scale_pitch`: the rules of the numbers, the `frame:` and the `phase:`
    /// of `texture(...)` and `pattern(...)`.
    fn check_tex_scale_pitch(&mut self, head: &str, kind: Option<&Expr>, named: &[(String, Expr)]) {
        let get = |key: &str| named.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let image = get("image").is_some() && get("pattern").is_none();
        if let Some(sv) = get("stretch") {
            if !matches!(self.infer(sv).sort.as_str(), s if is_numeric(s) || s == ANY) {
                self.err_at(
                    sv.span,
                    "E-SORT",
                    format!(
                        "{head} stretch: must be a number, how many times longer the pattern is \
                         along the normal of its frame"
                    ),
                );
            } else if matches!(&sv.kind, ExprKind::Num(s) if s.parse::<f64>().map(|x| x <= 0.0).unwrap_or(false)) {
                self.err_at(
                    sv.span,
                    "E-ARG",
                    format!("{head} stretch: must be more than 0 (25 = 25 times longer along the normal of the frame)"),
                );
            }
            if image {
                self.err_at(sv.span, "E-ARG", "`stretch:` applies to a pattern, not to an image".into());
            }
        }
        if let Some(fv) = get("phase") {
            let (ok, pay) = self.tex_arg_payload(fv);
            if !ok || pay == Some(TEX_COLOUR) || matches!(&fv.kind, ExprKind::Vec(_)) {
                self.err_at(
                    fv.span,
                    "E-SORT",
                    format!("{head} phase: must be a scalar field or a number — it moves the bands, 1 for one whole band"),
                );
            }
            let other = kind.and_then(|k| match &k.kind {
                ExprKind::Name(id) if TEXTURE_PATTERNS.contains(&id.as_str()) && !PHASED.contains(&id.as_str()) => {
                    Some(format!("`{id}`"))
                }
                _ => None,
            });
            if let Some(what) = image.then(|| "an image".to_string()).or(other) {
                self.err_at(
                    fv.span,
                    "E-ARG",
                    format!("`phase:` moves the bands of a `wave` or of `rings`; {what} has none"),
                );
            }
        }
        if let Some(fv) = get("frame") {
            if !matches!(self.infer(fv).sort.as_str(), "Frame" | ANY) {
                self.err_at(
                    fv.span,
                    "E-SORT",
                    format!(
                        "{head} frame: must be a Frame — the pattern changes along its normal, \
                         e.g. `frame(normal: (0, 0, 1))`"
                    ),
                );
            }
            if image {
                self.err_at(
                    fv.span,
                    "E-ARG",
                    "`frame:` applies to a pattern: an image is flat, and `uv:` on the finish \
                     projects it"
                        .into(),
                );
            }
        }
        if let Some(sc) = get("scale") {
            if !matches!(self.infer(sc).sort.as_str(), s if is_numeric(s) || s == ANY) {
                self.err("E-SORT", format!("{head} scale: must be a number"));
            }
        }
        if let Some(pv) = get("pitch") {
            if !matches!(self.infer(pv).sort.as_str(), s if is_numeric(s) || s == ANY) {
                self.err("E-SORT", format!("{head} pitch: must be a length in meters"));
            } else if matches!(&pv.kind, ExprKind::Num(s) if s.parse::<f64>().map(|x| x <= 0.0).unwrap_or(false)) {
                self.err_at(
pv.span,
                    "E-ARG",
                    format!("{head} pitch: must be positive — it is the metric repeat length (e.g. `pitch:0.01` = one repeat per cm)"),
                );
            }
            if get("scale").is_some() {
                self.err(
                    "E-ARG",
                    format!("{head}: give scale: (repeats across the region) OR pitch: (metric repeat in meters), not both"),
                );
            }
        }
    }

    /// `_inf_pattern`: `pattern(wave, scale: 8)` — the RAW `[0,1]` value of a
    /// procedural pattern. One positional kind word; `scale:` OR `pitch:` only.
    fn infer_pattern(&mut self, pos: &[Expr], named: &[(String, Expr)]) -> Type {
        if !pos.is_empty() {
            // the kind is an ENUM word, read literally — never resolved as a binding.
            match &pos[0].kind {
                ExprKind::Name(id) => {
                    if !TEXTURE_PATTERNS.contains(&id.as_str()) {
                        self.err_at(
pos[0].span,
                            "E-ARG",
                            format!("unknown pattern '{id}' (one of checker, dots, gradient, grid, noise, rings, voronoi, wave)"),
                        );
                    }
                }
                _ => {
                    self.err_at(
pos[0].span,
                        "E-SORT",
                        "pattern kind must be a bare name (checker, dots, gradient, grid, noise, rings, voronoi, wave)".into(),
                    );
                }
            }
        }
        self.check_tex_scale_pitch("pattern", pos.first(), named);
        Type::new(TEXTURE).with_facets([TEX_SCALAR])
    }

    /// `_tex_arg_payload`: `(ok, payload)` of one `mix` argument. A Texture gives
    /// its payload facet (`None` = unresolved); a number lifts to a constant
    /// Scalar; a tuple lifts to an unresolved constant.
    fn tex_arg_payload(&mut self, v: &Expr) -> (bool, Option<&'static str>) {
        let t = self.infer(v);
        Self::tex_payload_of(&t)
    }

    /// `_inf_mix`: `mix(a, b, mask: m)` — the lerp of two textures by a scalar
    /// field (texture-sort plan §2.0, §2.5). Two positional arguments and `mask:`.
    fn infer_mix(&mut self, pos: &[Expr], named: &[(String, Expr)]) -> Type {
        if named_get(named, "mask").is_none() {
            self.err(
                "E-ARG",
                "mix takes exactly two positional values and `mask:` — `mix(a, b, mask: m)`".into(),
            );
        }
        let mut ends = Vec::new();
        for v in pos.iter().take(2) {
            let (ok, pay) = self.tex_arg_payload(v);
            if !ok {
                self.err_at(
v.span,
                    "E-SORT",
                    "mix takes textures, numbers or colours (r,g,b)".into(),
                );
            }
            ends.push(pay);
        }
        for v in pos.iter().skip(2) {
            self.infer(v);
        }
        for (k, v) in named {
            if k != "mask" {
                self.infer(v);
            }
        }
        if let Some((_, m)) = named.iter().find(|(k, _)| k == "mask") {
            let (ok, pay) = self.tex_arg_payload(m);
            if !ok {
                self.err_at(
m.span,
                    "E-SORT",
                    "mix takes textures, numbers or colours (r,g,b)".into(),
                );
            } else if pay == Some(TEX_COLOUR) {
                self.err_at(
m.span,
                    "E-SORT",
                    "the mask of mix must be a scalar field — a pattern without colours:, pattern(…), an image, or a number; an operation never converts a coloured texture".into(),
                );
            }
        }
        let mut res = None;
        if ends.len() == 2 {
            res = Self::tex_sum_payload(ends[0], ends[1]);
            if let (Some(a), Some(b)) = (ends[0], ends[1]) {
                if a != b {
                    self.err(
                        "E-SORT",
                        "mix a and b must have the same payload: one is a colour and one a scalar; write the scalar as a grey colour (g, g, g)".into(),
                    );
                    res = Some(a);
                }
            }
        }
        Self::tex_tree(res)
    }

    /// `_inf_ease_map`: `remap | clamp | smoothstep (e, lo, hi)` with an Ease
    /// first — the scalar map lifted over time (opsem §9). The caller already
    /// inferred `e`. `lo` and `hi` are numbers; `smoothstep` with literal
    /// `lo == hi` is E-ARG, as for a texture.
    fn infer_ease_map(&mut self, h: &str, pos: &[Expr]) -> Type {
        for v in pos.iter().skip(1).take(2) {
            let vt = self.infer(v);
            if !is_numeric(&vt.sort) && vt.sort != ANY {
                self.err_at(
                    v.span,
                    "E-SORT",
                    format!("`lo` and `hi` of {h} must be numbers, got {}", vt.sort),
                );
            }
        }
        let lit = |e: &Expr| match &e.kind {
            ExprKind::Num(s) => const_num(s),
            ExprKind::Unary(op, inner) if op == "neg" || op == "-" => match &inner.kind {
                ExprKind::Num(s) => const_num(s).map(|v| -v),
                _ => None,
            },
            _ => None,
        };
        if h == "smoothstep" && pos.len() >= 3 {
            if let (Some(lo), Some(hi)) = (lit(&pos[1]), lit(&pos[2])) {
                if lo == hi {
                    self.err(
                        "E-ARG",
                        "smoothstep needs lo ≠ hi — an edge of zero width has no ramp".into(),
                    );
                }
            }
        }
        Type::new(EASE)
    }

    /// `_inf_tex_fn`: `smoothstep(t, lo, hi)`, `clamp(t, lo, hi)` and
    /// `remap(t, lo, hi)` — the point-by-point functions of plan §2.0 (step 2).
    /// The field comes first; `lo` and `hi` are numbers. `smoothstep` and
    /// `clamp` demand a Scalar field (an unresolved field reads as its
    /// luminance, a Colour field is E-SORT); `remap` keeps the payload of its
    /// field. `t0` is the type of the field when the caller already inferred it.
    fn infer_tex_fn(
        &mut self,
        h: &str,
        pos: &[Expr],
        t0: Option<Type>,
    ) -> Type {
        let first = &pos[0];
        let t0 = match t0 {
            Some(t) => t,
            None => self.infer(first),
        };
        // a number or an (r,g,b) colour is ONE value, not a field: the map of it is
        // a constant (FIELD FIRST, DECISIONS 2026-10-21). Refused after the bounds,
        // so the GLSL order earns only its own message.
        let constant = is_numeric(&t0.sort) || t0.sort == VEC;
        let (ok, pay) = Self::tex_payload_of(&t0);
        if !ok {
            self.err_at(first.span, "E-SORT", format!("the field of {h} must be a texture"));
        } else if pay == Some(TEX_COLOUR) && h != "remap" {
            self.err_at(
                first.span,
                "E-SORT",
                format!(
                    "the field of {h} must be a scalar field — a pattern without colours:, \
                     pattern(…), an image, or a number; an operation never converts a \
                     coloured texture"
                ),
            );
        }
        let mut order = false;
        for v in pos.iter().skip(1).take(2) {
            let vt = self.infer(v);
            if vt.sort == TEXTURE {
                order = true;
                self.err_at(
                    v.span,
                    "E-SORT",
                    format!(
                        "{h} takes the field FIRST and then two numbers — `{h}(t, lo, hi)`; \
                         `lo` and `hi` are numbers, not textures"
                    ),
                );
            } else if !is_numeric(&vt.sort) && vt.sort != ANY {
                self.err_at(
                    v.span,
                    "E-SORT",
                    format!("`lo` and `hi` of {h} must be numbers, got {}", vt.sort),
                );
            }
        }
        if constant && !order {
            let hint = match h {
                "clamp" => "Write `min(max(x, lo), hi)` for a number.",
                "remap" => "Write `lo + (hi - lo) * x` for a number.",
                _ => "A param that varies has its own domain; an animated value takes an Ease (`sine`).",
            };
            self.err_at(
                first.span,
                "E-SORT",
                format!(
                    "the field of {h} must be a texture — a number or a colour (r,g,b) is \
                     one value, so {h} of it is a constant. {hint}"
                ),
            );
        }
        // a literal or a negated literal, not a constant fold
        let lit = |e: &Expr| match &e.kind {
            ExprKind::Num(s) => const_num(s),
            ExprKind::Unary(op, inner) if op == "neg" || op == "-" => match &inner.kind {
                ExprKind::Num(s) => const_num(s).map(|v| -v),
                _ => None,
            },
            _ => None,
        };
        if h == "smoothstep" && pos.len() >= 3 {
            if let (Some(lo), Some(hi)) = (lit(&pos[1]), lit(&pos[2])) {
                if lo == hi {
                    self.err(
                        "E-ARG",
                        "smoothstep needs lo ≠ hi — an edge of zero width has no ramp".into(),
                    );
                }
            }
        }
        if h == "remap" {
            Self::tex_tree(pay)
        } else {
            Self::tex_tree(Some(TEX_SCALAR))
        }
    }

    /// `_inf_charted_embed`: the host of a charted mark. The value carries the `Charted`
    /// facet (§3.9). The `on <face>` HOST must be a single-chart Surface — a whole Solid is
    /// not a face (E-SORT), a non-Surface host is E-SORT, and a closed shell has no single
    /// chart (E-CAP); and only `on <face>` (+ `@ (u%,v%)`) is accepted (E-ARG).
    fn infer_charted_embed(&mut self, clauses: &[(String, Expr)]) -> Type {
        // the `on <face>` host (checker.py 496): SOLID → not a face (E-SORT);
        // non-Surface → E-SORT; a closed shell (`∂ solid`) has no single chart
        // (E-CAP). Infer every clause once, capturing the `on` host's type.
        let mut host_ty: Option<Type> = None;
        for (w, a) in clauses {
            let ty = self.infer(a);
            if w == "on" && host_ty.is_none() {
                host_ty = Some(ty);
            }
        }
        if let Some(ht) = host_ty {
            if ht.sort == SOLID {
                self.err(
                    "E-SORT",
                    "a mark embeds on a FACE, not a whole solid — select one: `<shape> on \
                     (cap(at: end) on <part>)` / `on (planar(normal: (0, 0, 1)) on <part>)` \
                     (§3.9)"
                        .into(),
                );
            } else if !(ht.sort == SURFACE || ht.sort == ANY || ht.sort == crate::types::EMPTY) {
                self.err(
                    "E-SORT",
                    format!("`<shape> on S` embeds in a Surface's chart; got {} (§3.9)", ht.sort),
                );
            } else if ht.has(CLOSED) {
                self.err(
                    "E-CAP",
                    "a closed shell (`∂ solid`) has no single chart — select one face to mark (§3.9)"
                        .into(),
                );
            }
        }
        if let Some(host) = Self::clause(clauses, "on") {
            self.check_mark_host(host);
        }
        // a charted mark takes only `on <face>` (+ `@ (u%,v%)` outside the call);
        // any other clause/block is E-ARG.
        let extra: BTreeSet<&str> =
            clauses.iter().map(|(w, _)| w.as_str()).filter(|w| *w != "on").collect();
        if let Some(&first) = extra.iter().next() {
            self.err(
                "E-ARG",
                format!("a charted mark takes only `on <face>` (+ `@ (u%,v%)` outside the call) — got `{first}`"),
            );
        }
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

    /// The arguments of a call of a user `fn` (`_check_fn_args`). An argument with no
    /// parameter is E-ARG (AF-114), and one that its parameter cannot read is E-SORT.
    fn infer_fn_call(
        &mut self,
        h: &str,
        sig: Option<FnSig>,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        span: Span,
    ) {
        if let Some(sig) = &sig {
            let params: Vec<&str> = sig.params.iter().map(|(p, _)| p.as_str()).collect();
            let optional: Vec<&str> = sig.optional.iter().map(String::as_str).collect();
            let given: Vec<&str> = named.iter().map(|(k, _)| k.as_str()).collect();
            let words: Vec<&str> = clauses.iter().map(|(w, _)| w.as_str()).collect();
            let call = UserCall {
                kind: "fn", name: h, params: &params, npos: pos.len(), named: &given,
                words: &words, by_name: &[], optional: &optional,
            };
            if let Some(msg) = fn_args_error(&call) {
                self.err_at(span, "E-ARG", msg);
            }
        }
        let params = sig.map(|s| s.params).unwrap_or_default();
        self.infer_user_args(("fn", h), &params, pos, named, clauses, span);
    }

    /// What the import `alias` exports under `member`, for a call (`_member_binding`). `None`
    /// for an import that was not read, and for a member that the module does not have.
    fn member_callee(
        &self,
        alias: &str,
        member: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
    ) -> Option<Callee> {
        let ty = self.modules.get(alias)?.get(member)?.clone();
        if let Some(sig) = self.module_fn(alias, member) {
            return Some(Callee::Fn(Some(sig), ty));
        }
        let Some(body) = self.module_shape_def(alias, member) else {
            return Some(Callee::Value("let", ty));
        };
        let sigs = self.module_sigs.get(alias).and_then(|m| m.get(member));
        let label = format!("{alias}.{member}");
        Some(Callee::shape(&label, body, sigs.cloned().unwrap_or_default(), pos, named))
    }

    /// The call of a name that a person declared, in this file or in an imported one
    /// (`_inf_user_call`). Both kinds of name end here, so a check cannot forget one of them.
    fn user_call(
        &mut self,
        h: &str,
        callee: Callee,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        span: Span,
    ) -> Type {
        match callee {
            Callee::Fn(sig, ty) => {
                if let Some(sig) = &sig {
                    for (i, (p, ann)) in sig.params.iter().enumerate() {
                        let arg = named_get(named, p).or_else(|| pos.get(i));
                        if let (Some(e), true) = (arg, ann_type(ann.as_deref()).sort == crate::types::ANGLE) {
                            self.lint_plain_angle(&format!("`{p}` of `{h}`"), e);
                        }
                    }
                }
                self.infer_fn_call(h, sig, pos, named, clauses, span);
                ty
            }
            Callee::PipedShape => {
                self.infer_call_args(pos, named, clauses, &[]);
                self.err_at(span, "E-CALL", crate::signatures::piped_shape_error(h));
                Type::new(ANY)
            }
            Callee::Shape { params, drivable, wrong_value } => {
                let names: Vec<&str> = params.iter().map(|(p, _)| p.as_str()).collect();
                let given: Vec<&str> =
                    named.iter().map(|(k, _)| k.as_str()).filter(|k| names.contains(k)).collect();
                let words: Vec<&str> = clauses.iter().map(|(w, _)| w.as_str()).collect();
                let call = UserCall {
                    kind: "shape", name: h, params: &names, npos: pos.len(), named: &given,
                    words: &words, by_name: &[], optional: &[],
                };
                if let Some(msg) = fn_args_error(&call) {
                    self.err_at(span, "E-ARG", msg);
                } else if let Some(why) = wrong_value {
                    self.err_at(span, "E-CONSTR", why);
                }
                // per-instance DOF/param binding — a bad key is E-NAME.
                for (k, _) in named {
                    if !drivable.contains(k) {
                        let mut all: Vec<&str> = drivable.iter().map(String::as_str).collect();
                        all.sort_unstable();
                        let all = if all.is_empty() { "none".to_string() } else { all.join(", ") };
                        self.err_at(
                            span,
                            "E-NAME",
                            format!("'{k}' is not a param/DOF of shape '{h}' (drivable: {all})"),
                        );
                    }
                }
                self.infer_user_args(("shape", h), &params, pos, named, clauses, span);
                group_of(Type::new(ANY), &[])
            }
            Callee::Value(form, ty) => {
                self.infer_call_args(pos, named, clauses, &[]);
                // a non-callable binding (let / param) applied to
                // arguments: the evaluator has no head for it — a guaranteed silent
                // part drop, so it is E-CALL. The classic trigger is UNSPACED
                // subtraction: after an identifier `-x` reads as a juxtaposed
                // (negative) call argument, so `height-wall` parses as `height
                // (-wall)`. (`faces from notch axis:(0,0,1)` nests the filter arg under the
                // name, and the `faces` arm reads that operand.)
                let neg = pos.len() == 1
                    && matches!(&pos[0].kind, ExprKind::Unary(op, _) if op == "-" || op == "neg");
                let hint = if neg {
                    format!(
                        " Unspaced subtraction parses as a call — `{h}-x` reads as \
                         `{h} (-x)`; space it: `{h} - x`."
                    )
                } else {
                    String::new()
                };
                self.err_at(
                    span,
                    "E-CALL",
                    format!(
                        "'{h}' is a {form}, not a function or shape — it cannot \
                         take arguments.{hint}"
                    ),
                );
                ty
            }
        }
    }

    /// Infer each argument one time (`_infer_args`). An argument that has no meaning for its
    /// param is E-SORT: the build has no value for it.
    fn infer_user_args(
        &mut self,
        (kind, h): (&str, &str),
        params: &FnParams,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        span: Span,
    ) {
        let by_pos = pos.iter().enumerate().map(|(i, a)| (params.get(i), a));
        let by_name = named.iter().map(|(k, a)| (params.iter().find(|(p, _)| p == k), a));
        for (param, arg) in by_pos.chain(by_name) {
            let ty = self.infer(arg);
            let sort = &ty.sort;
            let Some((p, Some(ann))) = param else { continue };
            if self.fn_valued(arg, 0) {
                continue;
            }
            if let Some(msg) = arg_sort_error(kind, h, p, ann, sort.as_ref()) {
                self.err_at(span, "E-SORT", msg);
            } else if is_count_kind(ann) && (kind == "fn" || const_fold_x(arg).is_none()) {
                // a shape refuses a constant by the kind of its param
                self.check_whole(&whole_slot(h, p), arg, Some(&ty));
            }
        }
        for (_, a) in clauses {
            self.infer(a);
        }
    }

    /// `_check_slots`: E-SORT for an argument of a built-in head that `SLOT_SORTS` refuses. It runs
    /// last, so an argument with an error of its own has one message. `before` is the number of
    /// diagnostics at the start of the call.
    fn check_slots(
        &mut self,
        h: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        span: Span,
        before: usize,
    ) {
        if self.diags[before.min(self.diags.len())..].iter().any(|d| d.code.starts_with("E-")) {
            self.spoke.insert(span.start);
        }
        if self.spoke.contains(&span.start) {
            return;
        }
        for (slot, kind) in crate::signatures::slot_sorts(h) {
            let arg = match slot.parse::<usize>() {
                Ok(i) => pos.get(i),
                Err(_) => named_get(named, slot).or_else(|| Self::clause(clauses, slot)),
            };
            let Some(arg) = arg else { continue };
            let nodes = match &arg.kind {
                ExprKind::List(items) if "gl".contains(kind) => items.as_slice(),
                _ => std::slice::from_ref(arg),
            };
            for node in nodes {
                let mut ty = self.last_types.get(&(node.span.start, node.span.end));
                while let Some(t) = ty.filter(|t| t.sort == GROUP && "sglmr".contains(kind)) {
                    ty = t.elem.as_deref();
                }
                let msg = ty.and_then(|t| crate::signatures::slot_sort_error(h, slot, kind, &t.sort));
                if let Some(msg) = msg {
                    self.err_at(node.span, "E-SORT", msg);
                    return;
                }
            }
        }
    }

    /// `_check_of`: E-ARG for an `of` that is no block and no list. The build has no copy to make.
    fn check_of(&mut self, h: &str, clauses: &[(String, Expr)], span: Span) {
        let Some(of) = Self::clause(clauses, "of") else { return };
        let is_list = |e: &Expr| matches!(e.kind, ExprKind::List(_));
        let wrong = match &of.kind {
            ExprKind::Closure { .. } => false,
            ExprKind::List(_) => h == "map",
            ExprKind::Name(_) if h == "scatter" => is_list(&self.written(of, false)),
            _ => OF_HEADS.contains(&h),
        };
        if wrong {
            let said = crate::picks::text_of(of).unwrap_or_else(|| "…".to_string());
            self.err_at(span, "E-ARG", of_error(h, &said, is_list(&self.written(of, false))));
        }
    }

    /// `_finish_member`: is the target of a `finish` a part of an instance (`p.body`)? A name
    /// that no part has is E-NAME: the build has nothing to paint.
    fn finish_member(&mut self, e: &Expr) -> bool {
        let Some(path) = field_path(e).filter(|p| !surface_member(p[p.len() - 1])) else {
            return false;
        };
        for i in 1..path.len() {
            let on = path[..i].join(".");
            let Some(has) = self.finish_parts.get(&on) else { return i > 1 };
            if !has.iter().any(|n| n == path[i]) {
                let msg = crate::picks::member_text(&on, path[i], has);
                self.err_at(e.span, "E-NAME", msg);
                return true;
            }
        }
        true
    }

    /// `_check_port_reads`: E-PORT-MISSING for each `inst.port` that the shape reads and the
    /// instance does not have. `picks.rs` reports the ports of a pick.
    fn check_port_reads(&mut self, body: &[Stmt], program: &[Stmt]) {
        let shapes = self.pick_shapes.clone();
        let picked = |n: &str| {
            shapes.iter().any(|p| *p.shape == *self.in_shape && p.units.contains(n))
        };
        let rows =
            crate::picks::missing_ports(program, &self.module_defs, body, &picked, &surface_member);
        for (msg, span) in rows {
            self.err_at(span, "E-PORT-MISSING", msg);
        }
    }

    /// Infer the operands of `h`; a list beside another operand is E-ARG ([`LONE_LIST`]).
    fn infer_lone_list(&mut self, h: &str, pos: &[Expr]) {
        let lists = pos.iter().filter(|p| self.infer(p).sort == GROUP).count();
        if LONE_LIST.contains(&h) && pos.len() > 1 && lists > 0 {
            self.err("E-ARG", lone_list_error(h));
        }
    }

    /// [`Sem::infer_call_args`] for a head that stamps its `of` body: the `of` clause
    /// goes through [`Sem::block_elem`], which knows what a binder names. Returns the
    /// element type, `Any` with no `of`.
    fn infer_stamper(
        &mut self,
        h: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
        clauses: &[(String, Expr)],
        skip_named: &[&str],
    ) -> Type {
        self.infer_call_args(pos, named, &[], skip_named);
        let mut elem = Type::new(ANY);
        for (word, a) in clauses {
            if word == "of" {
                elem = self.block_elem(h, pos, clauses);
            } else {
                self.infer(a);
            }
        }
        elem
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
            if NAMED_ENUM_KEYS.contains(&k.as_str()) && matches!(&v.kind, ExprKind::Name(w) if is_enum_word(k, w)) {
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
/// The single host node a relief-mark call hands to `_relief_host_part`'s walk:
/// the `on <face>` clause arg if any (the reference's `clause_expr.get("on")`),
/// else the base call's first positional (`node.pos[0]`). `on` clauses are
/// `Clause` wrappers around the base `Call`, so peel the chain, preferring `on`.
fn relief_next(node: &Expr) -> Option<&Expr> {
    let mut cur = node;
    let mut on_arg: Option<&Expr> = None;
    loop {
        match &cur.kind {
            ExprKind::Clause { word, head, arg } => {
                if word == "on" && on_arg.is_none() {
                    on_arg = Some(arg);
                }
                cur = head;
            }
            ExprKind::Call { pos, .. } => return on_arg.or_else(|| pos.first()),
            _ => return on_arg,
        }
    }
}

fn peel_clauses(e: &Expr) -> PeeledCall<'_> {
    let mut clauses: Vec<(String, Expr)> = Vec::new();
    let mut cur = e;
    loop {
        match &cur.kind {
            ExprKind::Clause { word, head, arg } => {
                clauses.push((word.clone(), (**arg).clone()));
                cur = head;
            }
            ExprKind::Call { pos, named, .. } => {
                clauses.reverse();
                return (Some(cur), pos, named, clauses);
            }
            _ => {
                clauses.reverse();
                return (Some(cur), &[], &[], clauses);
            }
        }
    }
}

/// The reference `e.id if Name else (e.head if Call else None)` — the head name
/// of a peeled-Pipe subject expression, unwrapping the `Expr::Clause` wrappers the
/// Rust AST uses for trailing `of`/`with`/… clauses (the Python AST folds those
/// into the base `Call.head`). Used by the D9 port-spelling helpers.
fn peeled_head(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.as_str()),
        _ => ref_call_head(e),
    }
}

/// The base head word of an expression, unwrapping the `Clause` chain the Rust AST
/// uses for trailing relation clauses (`conical on X`, `faces from Y`) down to its
/// base — which may be a bare `Name` (`conical`) or a headed `Call`. Unlike
/// `ref_call_head`/`peeled_head`, this reads a bare-Name clause base, which the
/// selector forms (`conical on …`) always have.
fn base_head(e: &Expr) -> Option<&str> {
    let mut cur = e;
    while let ExprKind::Clause { head, .. } = &cur.kind {
        cur = head;
    }
    match &cur.kind {
        ExprKind::Name(n) => Some(n.as_str()),
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(n) => Some(n.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// The closure BODY result of an `of {…}` BLOCK clause on `e`'s clause chain
/// (Python `Call.blocks["of"].body`) — the of-clause whose arg is an
/// `Expr::Closure`, NOT an `of [list]` clause (a bare `Expr::List`, which stays a
/// `clause_expr` entry). `None` if there is no of-block.
fn of_block_result(e: &Expr) -> Option<&Expr> {
    let mut cur = e;
    while let ExprKind::Clause { word, head, arg } = &cur.kind {
        if word == "of" {
            if let ExprKind::Closure { body, .. } = &arg.kind {
                return Some(body.result.as_ref());
            }
        }
        cur = head;
    }
    None
}

/// The closure of an `of { … }` block — `(params, body)` — mirroring the
/// reference's `call.blocks["of"]`. Needed for E-PORT-PLACED's Frame-binder test.
#[allow(clippy::type_complexity)]
fn of_block_closure(e: &Expr) -> Option<(&[(String, Option<String>)], &Block)> {
    let mut cur = e;
    while let ExprKind::Clause { word, head, arg } = &cur.kind {
        if word == "of" {
            if let ExprKind::Closure { params, body } = &arg.kind {
                return Some((params, body));
            }
        }
        cur = head;
    }
    None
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
/// `dm` holds the bindings of the shape that declares the anchor.
fn anchor_decl_sort(expr: &Expr, dm: &HashMap<&str, &Expr>) -> Option<&'static str> {
    let mut e = follow(expr, dm);
    while let ExprKind::Pipe(l, _) = &e.kind {
        e = follow(l, dm); // ports ride pipes; transforms keep sort
    }
    if let ExprKind::At(..) = &e.kind {
        return Some(FRAME); // sampling a chart/path → a placement
    }
    if let ExprKind::Call { head, .. } = &e.kind {
        if let ExprKind::Name(h) = &head.kind {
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

/// The trace of a flat revolve profile (`Sem::revolve_flat_base`): the flat
/// prim's `(head, positional_args, in-plane_offset, offset_is_certain)`.
type RevolveFlatBase = (String, Vec<Expr>, (f64, f64), bool, Span);

/// `Checker._REV_ROT` (checker.py 1858): a transform that ROTATES the revolve
/// profile into another plane, making a genuine solid of revolution → bail.
fn is_rev_rot(h: &str) -> bool {
    matches!(h, "rotx" | "roty" | "rotz" | "rotate")
}

/// `Checker._REV_PASS` (checker.py 1857): a transform that KEEPS the profile's
/// plane (`move`/`scale` slide it, `round`/`bevel` shape it) — peel and continue.
fn is_rev_pass(h: &str) -> bool {
    matches!(h, "move" | "scale" | "round" | "bevel")
}

/// `Checker._FLAT_PRIMS` (checker.py 1864): the flat XY-plane primitives that
/// carry no z-extent, so revolving one lathes a flat washer.
fn is_flat_prim(h: &str) -> bool {
    matches!(
        h,
        "polygon" | "disc" | "quad" | "square" | "ngon" | "annulus" | "sector"
    )
}

/// `Checker._move_xy` (checker.py 1926): the `(dx, dy)` of a `move` call whose
/// first positional arg is a fully-literal `(x, y, …)` vector, else `None`.
fn move_xy(pos: &[Expr]) -> Option<(f64, f64)> {
    let Some(Expr { kind: ExprKind::Vec(items), .. }) = pos.first() else {
        return None;
    };
    if items.len() < 2 {
        return None;
    }
    let dx = match &items[0].kind {
        ExprKind::Num(s) => const_num(s)?,
        _ => return None,
    };
    let dy = match &items[1].kind {
        ExprKind::Num(s) => const_num(s)?,
        _ => return None,
    };
    Some((dx, dy))
}

/// Normalize a binary-op string to its boolean-set symbol (`∪`/`∩`/`∖`), or
/// `None` if it is not a set op. The word spellings (`union`/`intersect`/
/// `difference`) fold onto the glyph at parse time (`parser.rs::or_op`/
/// `and_op`), so the AST here never carries the word.
fn boolean_op(op: &str) -> Option<&'static str> {
    match op {
        "∪" => Some("∪"),
        "∩" => Some("∩"),
        "∖" => Some("∖"),
        _ => None,
    }
}

/// `_counted`: is the value a count, or a vector (or a list of vectors) with a count in it?
fn counted(t: &Type) -> bool {
    match &t.elem {
        Some(elem) if t.sort == GROUP => elem.sort == VEC && elem.has(COUNTED),
        _ => t.sort == COUNT || t.sort == VEC && t.has(COUNTED),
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
/// What `axis(…)` cannot read a line off, beside every numeric kind
/// (`checker.py::_AXIS_ARG_REFUSED`).
const AXIS_ARG_REFUSED: &[&str] = &[SOLID, SURFACE, GROUP, FRAMESET];
const SOLID_AT_COORDS: &[&str] = &["center", "centre", "centroid", "axis"];

/// Named-arg keys whose bare-`Name` value is an ENUM WORD, not a reference —
/// `POLICY_ENUM_KEYS` (`corner`/`cap`/`ends`/`facing`, via `_infer_named_policy`)
/// plus the per-head enum slots the reference reads literally: `pattern:`
/// (texture), `at:` (cap start/end), `front:`/`back:` (double_sided side names).
/// The value is skipped only when it is a bare `Name` (an expression still
/// resolves). `at:` and `facing:` also take an expression on other heads, so there only
/// the words themselves are skipped ([`is_enum_word`]).
const NAMED_ENUM_KEYS: &[&str] = &[
    "corner", "cap", "ends", "facing", "pattern", "front", "back", "at",
    // distribution / mode enum words: `dist:` (grid|voronoi|poisson, on
    // fracture/panel/inset/scatter) and `yaw:` (free|quarter, on scatter).
    "dist", "yaw",
    // `faces(s, made: bevel)`: the op that made the faces
    "made",
    // an image leaf's `decode:` and `filter:` (texture-sort plan §2.6)
    "decode", "filter",
];

/// `word` can be the enum word of the argument `key`.
fn is_enum_word(key: &str, word: &str) -> bool {
    match key {
        "at" => matches!(word, "start" | "end" | "center"),
        "facing" => matches!(word, "inward" | "outward"),
        _ => true,
    }
}

/// Named numeric constants usable as values (`vocab.CONSTS` keys).
const CONSTS: &[&str] = &[
    "pi", "π", "tau", "τ", "phi", "φ", "euler", "ℯ", "plastic", "supergolden", "varpi", "ϖ",
];
/// Boolean literals also accepted as names (`vocab.BOOLS`).
const BOOLS: &[&str] = &["true", "false"];
/// Conventional argument-label words (`checker._ARG_LABELS`, checker.py 131):
/// primitive/combinator/anchor param names. A binding named exactly one of these
/// reads as the label even where it's legal — ambiguous next to colon-named calls
/// (`cyl radius:…`) — so `I-LABEL-NAME` nudges a rename.
const ARG_LABELS: &[&str] = &[
    "radius", "height", "width", "depth", "size", "count", "sides", "rows", "cols", "gap",
    "offset", "step", "seed", "start", "radius_base", "radius_top", "inner", "outer", "min", "max", "at",
    "normal", "up", "origin", "fillet", "axis", "roll", "face_out", "segments", "cuts",
];
pub(crate) use crate::vocab::EASING_FAMILIES;

/// Easing VARIANT members — a mode member off an `Ease` family
/// (`sine.in`/`quad.out`/`back.inOut`) is itself an `Ease` (`easing.VARIANTS`).
const EASE_VARIANTS: &[&str] = &["in", "out", "inOut"];
/// Per-element unary ops that functor-map over a `Group{Uniform}`
/// (`checker.DISTRIBUTIVE_UNARY`).
const DISTRIBUTIVE_UNARY: &[&str] = &[
    "thicken", "shell", "extrude", "round", "revolve", "double_sided", "offset", "bevel",
];
/// The subset of [`DISTRIBUTIVE_UNARY`] that preserves the rig when mapped
/// (`checker.RIG_PRESERVING_UNARY`).
const RIG_PRESERVING_UNARY: &[&str] = &["double_sided", "offset", "bevel", "round"];

/// The rigid-transform heads (`vocab.RIGID_HEADS`): a hand-driven translation
/// (`move`) or rotation (`rotx`/`roty`/`rotz`/`rotate`/`align`). Used by the
/// interprocedural [`param_rigid_drives`] analysis behind W-ANIM-MULTI (and, as
/// later W-slices land, W-DETACH / I-RIG).
const RIGID_HEADS: &[&str] = &["move", "rotx", "roty", "rotz", "rotate", "align"];

pub(crate) use crate::vocab::OPERATOR_HEADS;

pub(crate) use crate::vocab::ordinal;

/// The E-ARG messages for the named arguments of a `hull` call: one text for both
/// checkers and both evaluators (`vocab.py::hull_arg_errors`).
pub(crate) fn hull_arg_errors(named: &[(String, Expr)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (k, v) in named {
        if k == "flat" && !matches!(&v.kind, ExprKind::Name(id) if BOOLS.contains(&id.as_str())) {
            out.push("`flat:` of a `hull` is the word `true` or `false`".into());
        }
    }
    out
}

/// The E-ARG messages for a `loft` call: one text for both checkers and both
/// evaluators (`vocab.py::loft_arg_errors` is the reference). `npos` counts the
/// positional arguments (a piped subject counts), and `nlist` is the length of the
/// list when the ONE argument is a list. Empty when the call is legal.
pub(crate) fn loft_arg_errors(
    npos: usize,
    nlist: Option<usize>,
    named: &[(String, Expr)],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (k, v) in named {
        if k != "ruled" {
            out.push(format!(
                "`loft` has no argument `{k}:` — its one named argument is `ruled: true`, \
                 which joins the sections with straight walls: \
                 `loft([a, b, c], ruled: true)`"
            ));
        } else if !matches!(&v.kind, ExprKind::Name(id) if BOOLS.contains(&id.as_str())) {
            out.push("`ruled:` of a `loft` is the word `true` or `false`".into());
        }
    }
    match (npos, nlist) {
        (1, None) => out.push(
            "`loft` needs two profiles, `loft(a, b)`, or ONE list of sections that is \
             written out, `loft([a, b, c])`. It does not take a computed list such as \
             `map(…)`"
                .into(),
        ),
        (1, Some(n)) if n < 2 => {
            out.push(format!("`loft([…])` needs at least two sections; got {n}"))
        }
        (1 | 2, _) => {}
        _ => out.push(format!(
            "`loft` takes two profiles, `loft(a, b)`; got {npos}. Write more sections as \
             ONE list: `loft([a, b, c])`"
        )),
    }
    out
}

/// The E-SHADOW-HEAD message: one text for both checkers and both evaluators
/// (`vocab.py::shadow_head_msg` is the reference). `kind` names the binding form.
pub(crate) fn shadow_head_msg(kind: &str, name: &str) -> String {
    format!(
        "{kind} '{name}' takes the name of the built-in `{name}` head. A callable binding \
         may not do that: a call `{name}(…)` always means the built-in. Rename it to what \
         it is (e.g. `body`, `chassis`)."
    )
}


/// Colour channels — take a Vec (rgb) or a Texture.
const MATERIAL_COLOR_CHANS: &[&str] = &["base_colour", "emission"];
/// Texture-only channels.
const MATERIAL_TEX_CHANS: &[&str] = &["normal"];
/// Scalar channels that also accept a grayscale Texture.
const MATERIAL_SCALAR_TEX_CHANS: &[&str] = &["metallic", "roughness"];
/// Unit-ratio numeric channels — a literal value outside `[0,1]` earns a
/// `W-RANGE` nudge (`checker.MATERIAL_UNIT_CHANS`).
const MATERIAL_UNIT_CHANS: &[&str] = &["alpha", "flow", "metallic", "roughness", "transmission"];

/// Numeric values of the built-in constants (`checker.CONSTS`), so the
/// best-effort constant fold [`Sem::const_fold`] can resolve a param-domain
/// endpoint written as `tau`, `pi/2`, `-phi`, … `true`/`false` fold to 1/0.
const CONST_VALS: &[(&str, f64)] = &[
    ("pi", std::f64::consts::PI),
    ("π", std::f64::consts::PI),
    ("tau", std::f64::consts::TAU),
    ("τ", std::f64::consts::TAU),
    ("phi", std::f64::consts::GOLDEN_RATIO),
    ("φ", std::f64::consts::GOLDEN_RATIO),
    ("euler", std::f64::consts::E),
    ("ℯ", std::f64::consts::E),
    ("plastic", 1.324_717_957_244_746),
    ("supergolden", 1.465_571_231_876_768),
    ("varpi", 2.622_057_554_292_119_6),
    ("ϖ", 2.622_057_554_292_119_6),
];

/// `checker.TAU` — one full turn; the angle-domain lint threshold.
const TAU: f64 = std::f64::consts::TAU;

/// `NAMED_VALUES` (checker.py 293): numeric values worth suggesting a named form
/// for (S-CONSTS readability), most-specific first — the FIRST entry within 5e-3
/// wins. `euler` is the name for e; `varpi` for the lemniscate constant ϖ. The
/// magnitudes mirror [`CONST_VALS`] (const float arithmetic, stable in Rust).
const NAMED_VALUES: &[(f64, &str)] = &[
    (std::f64::consts::TAU, "tau"),
    (std::f64::consts::PI, "pi"),
    (std::f64::consts::FRAC_PI_2, "pi/2"),
    (3.0 * std::f64::consts::FRAC_PI_2, "3*pi/2"),
    (std::f64::consts::FRAC_PI_3, "pi/3"),
    (std::f64::consts::FRAC_PI_4, "pi/4"),
    (std::f64::consts::FRAC_PI_6, "pi/6"),
    (std::f64::consts::GOLDEN_RATIO, "phi"),
    (std::f64::consts::E, "euler"),
    (1.324_717_957_244_746, "plastic"),
    (1.465_571_231_876_768, "supergolden"),
    (2.622_057_554_292_119_6, "varpi"),
];

/// `POSITIONAL_OK` (checker.py 300): heads whose positional argument order is
/// canonical/documented, so S-NAMEDARGS skips them even with 3+ positional args.
const POSITIONAL_OK: &[&str] = &[
    "sphere", "cube", "box", "cyl", "cone", "prism", "superfrustum", "halfspace",
    "disc", "quad", "square", "ngon", "plane", "circle", "rect", "annulus", "sector",
    "move", "scale", "rotx", "roty", "rotz", "rotate", "point", "segment", "pivot",
    "deg", "cos", "sin", "tan", "asin", "acos", "atan", "atan2", "sqrt", "abs", "min", "max",
    "floor", "ceil", "turns",
];

// ============ taint / refgraph infrastructure (checker.py + refgraph.py) ============
//
// A faithful port of the symbolic reference-graph + taint machinery the
// reference shares across its rig/animation lints (`aitna/refgraph.py` +
// `checker._taint_set`/`_refs_any`/`_param_rigid_drives`). Built as reusable
// free functions because W-DETACH and I-RIG (later slices) reuse the same core.
//
// THREE Python↔Rust representation traps are handled here (see the slice notes):
//   1. A `Call`'s HEAD is a plain string in the Python model, so it is never a
//      referenced name. In the Rust AST the head is an `Expr` (a `Name`), so
//      [`expr_children`] must NOT yield the head as a child, and the head string
//      is read separately. (`rotz(spin)` taints `spin`, but never the head `rotz`.)
//   2. A fn body is a `Block` ONLY when it has locals — Python's
//      `parse_block_inner` returns a BARE result expr for a no-locals `{ … }`, so
//      `isinstance(fn.body, A.Block)` descends interprocedurally only into
//      locals-bearing fns. In Rust, BOTH `{ box(x) }` and `{ let a=x result … }`
//      parse to `Expr::Closure`, so the faithful gate is a `Closure` whose block
//      has NON-EMPTY locals (verified by parse test). A bare-expr / no-locals fn
//      body is not descended.
//   3. Child enumeration is exhaustive over every `Expr` variant (a missed
//      variant = a missed reference = divergence).

/// The immediate child EXPRESSIONS of an expression node — the Rust twin of
/// `refgraph.child_nodes` restricted to the `Expr` sub-forest. Exhaustive over
/// every variant (trap 3); a `Call`'s `head` is deliberately NOT a child
/// (trap 1); a `Closure`'s children are the sub-expressions of its block —
/// each local `let`/`fn`'s driving expression plus the result (mirroring
/// `child_nodes(Block)` → stmts + result → `child_nodes(LetStmt/FnStmt)`).
pub(crate) fn expr_children<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    match &e.kind {
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_) => {}
        ExprKind::Unary(_, x) => out.push(x),
        ExprKind::Bin(_, l, r) | ExprKind::Range(l, r) => {
            out.push(l);
            out.push(r);
        }
        ExprKind::At(a, b) => {
            out.push(a);
            out.push(b);
        }
        ExprKind::Pipe(l, r) => {
            out.push(l);
            out.push(r);
        }
        ExprKind::Field(s, _) => out.push(s),
        ExprKind::Subscript(s, i) => {
            out.push(s);
            out.push(i);
        }
        // trap 1: iterate `pos` + `named` values, NOT the head.
        ExprKind::Call { pos, named, .. } => {
            for p in pos {
                out.push(p);
            }
            for (_, v) in named {
                out.push(v);
            }
        }
        // A clause's `word` is a string, not a reference; visit head + arg.
        ExprKind::Clause { head, arg, .. } => {
            out.push(head);
            out.push(arg);
        }
        ExprKind::Vec(items) | ExprKind::List(items) => {
            for it in items {
                out.push(it);
            }
        }
        ExprKind::Closure { body, .. } => {
            for local in &body.locals {
                match &local.kind {
                    StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => out.push(value),
                    StmtKind::Fn { body: b, defaults, .. } => {
                        out.extend(defaults.iter().map(|(_, e)| e));
                        out.push(b);
                    }
                    _ => {}
                }
            }
            out.push(&body.result);
        }
    }
}

// ===================== rigged sub-shape instancing =====================
//
// `instancing.py` + `check_instances` (checker.py 1082): the shared STRUCTURAL
// read of a rigged-instance body, ported over the Rust AST (the Python `A.Call`
// folds `blocks`/`clause_expr` into the node; ours keeps them as `Expr::Clause`
// wrappers + `Expr::Closure` args). Pure AST — no evaluation.

/// `vocab.STAMP_HEADS` (vocab.py 94): the stamping combinators that lay down a
/// FrameSet and stamp a body per frame. Distinct from [`REPL_HEADS`] (different
/// membership — this set adds `map`/`linear`/`chain`/`scatter`, drops `mirror`/
/// `radial_array`). `check_instances` keys instance detection on this set.
const STAMP_HEADS: &[&str] =
    &["place", "map", "ring", "radial", "linear", "grid", "chain", "scatter"];

/// `instancing.RIG_PRESERVING_PIPES` (instancing.py 23): pipe heads that pose a
/// value through a matrix and PRESERVE a `Group{rig}` — the rigid isometries
/// (`vocab.RIGID_HEADS`) plus `scale`. Peeling stops at anything else (a fold /
/// build collapses the group, dropping the rig), matching the evaluator.
const RIG_PRESERVING_PIPES: &[&str] =
    &["move", "rotx", "roty", "rotz", "rotate", "align", "scale"];

/// The fn-lookup context threaded through [`Sem::resolve_shape_call`] — the Rust
/// analog of the reference's `_lookup_local_fn`/`_lookup_import_fn` closure pair
/// (`checker.py` 1046-1080). At the root, "local" fns are the current shape
/// body's fns and imports resolve through `module_defs`; inside a module, "local"
/// fns are that module's top level and imports through its own `imports`.
enum FnScope {
    Root,
    Module(Rc<modules::Module>),
}

/// The resolved rigged sub-shape a stamp body instances (`_instanced_subshape`'s
/// non-empty return). Exactly one of `sub` (a local rigged shape's body) /
/// `iface` (an imported rigged interface) is set.
struct InstancedSub {
    /// Display name — `name` (local) or `alias.name` (imported).
    sname: String,
    sub: Option<Vec<Stmt>>,
    iface: Option<RigIface>,
    named: Vec<(String, Expr)>,
    pos: Vec<Expr>,
}

/// `instancing._pipe_head` (instancing.py 26): the head name of a pipe's RHS (a
/// call head or a bare name), or `None`.
fn pipe_head(rhs: &Expr) -> Option<&str> {
    match &rhs.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(h) => Some(h.as_str()),
            _ => None,
        },
        ExprKind::Name(id) => Some(id.as_str()),
        _ => None,
    }
}

/// `instancing.peel_transforms` (instancing.py 31): strip rig-preserving pipes
/// and params-less result-blocks to the inner expression, the way the evaluator
/// does — so `leg(a) |> move(…)` and `{ …; result leg(a) }` both reduce to the
/// `leg(a)` call, but `leg |> weld` stops at the weld. A Rust params-less
/// `Expr::Closure` is the Python `A.Block`; a with-params closure is not peeled.
pub(crate) fn peel_transforms(e: &Expr) -> &Expr {
    let mut node = e;
    loop {
        match &node.kind {
            ExprKind::Pipe(l, r)
                if pipe_head(r).is_some_and(|h| RIG_PRESERVING_PIPES.contains(&h)) =>
            {
                node = l;
            }
            ExprKind::Closure { params, body } if params.is_empty() => {
                node = body.result.as_ref();
            }
            _ => return node,
        }
    }
}

/// `instancing.shape_ref` (instancing.py 45): the shape a node references, as
/// `(alias, name)` — `alias` is `None` for a local sibling (`leg`/`leg(args)`) or
/// the import alias for a member (`radar.scanner`/`radar.scanner(args)`). `None`
/// if the node is not a shape reference. Resolving whether the name is actually a
/// shape is the caller's job.
fn shape_ref(node: &Expr) -> Option<(Option<String>, String)> {
    match &node.kind {
        ExprKind::Name(id) => Some((None, id.clone())),
        ExprKind::Field(base, name) => match &base.kind {
            ExprKind::Name(b) => Some((Some(b.clone()), name.clone())),
            _ => None,
        },
        // `alias.shape(args)` parses (Python) as `@apply` with the member as
        // `pos[0]`; the Rust parser puts the member in the call `head` as a Field.
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Field(base, name) => match &base.kind {
                ExprKind::Name(b) => Some((Some(b.clone()), name.clone())),
                _ => None,
            },
            ExprKind::Name(h) => Some((None, h.clone())),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) use crate::vocab::PARAM_KIND_WORDS;

/// `_channel`: the joint or the param that `animate NAME` moves. The joint comes first, then the
/// param, then the DOF of one joint (`anim::animated_joint`).
fn animate_channel(body: &[Stmt], name: &str, params: &HashSet<&str>, surviving: &HashSet<String>) -> String {
    if surviving.contains(name) || params.contains(name) {
        return name.to_string();
    }
    let mut named = body.iter().filter_map(|s| match &s.kind {
        StmtKind::Joint {
            name: joint,
            dof: Some(Dof::Coupled { name: d, .. } | Dof::Param { name: d, .. }),
            ..
        } if surviving.contains(joint) && d == name => Some(joint),
        _ => None,
    });
    match (named.next(), named.next()) {
        (Some(joint), None) => joint.clone(),
        _ => name.to_string(),
    }
}

fn param_kind_sort(kind: &str) -> &'static str {
    param_kind_sort_opt(kind).unwrap_or(SCALAR)
}

/// `PARAM_KIND_SORT.get(...)` (checker.py 271) — the `Option`-returning form
/// `param_kind_sort` can't be (its callers need SCALAR for an unrecognized
/// word, since a param/DOF's `kind` slot is never truly "no kind"). `let`-sort
/// minting (`mint_let_sort` below) needs the DISTINCTION: an unrecognized
/// annotation must mint NOTHING, not silently coerce to Scalar.
fn param_kind_sort_opt(kind: &str) -> Option<&'static str> {
    use crate::types::*;
    // `kind_name ::= IDENT | SORT` (GRAMMAR_SPEC.md:429) — sort names are
    // CASE-INSENSITIVE here, so `param r: Distance` reads the same kind as
    // `param r: distance`. Until 2026-08-17 this matched the lowercase word only,
    // so the capitalized spelling PARSED and then bound `Scalar` through
    // `param_kind_sort`'s fallback: a kind-aware gate that should fire stayed
    // silent (AUTHORING_ISSUES AF-28). The reference does the same normalization
    // in `Checker._param_kind_key`.
    let lowered = kind.to_ascii_lowercase();
    let kind: &str = if PARAM_KIND_WORDS.contains(&kind) { kind } else { &lowered };
    Some(match kind {
        "angle" => ANGLE,
        "distance" => DISTANCE,
        "length" => LENGTH,
        "count" => COUNT,
        "index" => INDEX,
        "scale" => SCALE,
        "ratio" => RATIO,
        "bool" => crate::types::BOOL,
        "choice" => SCALAR,
        _ => return None,
    })
}

/// `checker.py::_appearance_ann_ok` — the values a `Texture` or `Material`
/// annotation admits (the texture-sort plan, step 0; before it the checker
/// did not test these two rows, so `let w: Texture = cube(1)` checked clean).
/// A Texture row also admits a number and a Vec: the plan lifts a constant to
/// `Texture{Const, P}`, so a refusal here would only be withdrawn at step 2.
/// A Material row admits only a Material.
fn appearance_ann_ok(want: &str, ty: &Type) -> bool {
    if ty.sort == ANY || ty.sort == EMPTY || ty.sort == want {
        return true;
    }
    want == TEXTURE && (is_numeric(&ty.sort) || ty.sort == VEC)
}

/// `ANN_SORT` (checker.py 251): a `let`/`fn` sort-annotation NAME → the internal
/// sort it asserts. Most are identity; the aliases (`Float`/`Int`→Scalar,
/// `Vec3`/`Vec2`→Vec) and the non-geometry entries mirror the reference table.
/// The case of the name has no meaning. `None` for an unknown one (`check_sort_name`).
fn ann_sort(ann: &str) -> Option<&'static str> {
    use crate::types::*;
    Some(match ann.to_ascii_lowercase().as_str() {
        "solid" => SOLID,
        "surface" => SURFACE,
        "path" => PATH,
        "point" => POINT,
        "frame" => FRAME,
        "frameset" => FRAMESET,
        "group" => GROUP,
        "shape" => "Shape",
        "vec3" | "vec2" | "vec" => VEC,
        "scalar" | "float" | "int" => SCALAR,
        "bool" => BOOL,
        "anchor" => ANCHORV,
        "ease" => EASE,
        "material" => MATERIAL,
        "texture" => TEXTURE,
        "string" => STRING,
        "distance" => DISTANCE,
        "angle" => ANGLE,
        "scale" => SCALE,
        "ratio" => RATIO,
        "length" => LENGTH,
        "count" => COUNT,
        "index" => INDEX,
        _ => return None,
    })
}

/// `ann_type` (checker.py 716): the OPTIMISTIC full capability row an annotation
/// erases to. An annotation hides the precise facet row, so a value typed only by
/// its declared sort must not trigger false capability errors downstream — hence
/// the full row for the geometry sorts. `None` / an unresolvable or non-geometry-
/// non-numeric annotation (Material, String, Anchor, Ease, Shape) →
/// `Any`. Used to type a fn's NAME when it is REFERENCED AS A VALUE (not called):
/// `fn mk(): Solid = …` then `let s: Path = mk` is an E-SORT via `check_let_ann`,
/// exactly as the reference reports; a `ret`-less fn stays `Any` (no regression).
///
/// agent-plans/2026-07-29-numeric-sorts.md Phase D (numeric-sort enforcement slice, ratified
/// DECISIONS.md 2026-07-29): tries BOTH kind tables, exactly as
/// `mint_let_sort` does for `let` — `ann_sort`'s capitalized sort names
/// first, then `param_kind_sort_opt`'s lowercase kind keywords (mirroring
/// `param x: distance`). Without this, `fn mk(rr: distance)` bound `rr: Any`
/// (`ann_sort` has no lowercase spelling) — the SAME two-table casing gap the
/// `let`-mint fix closed for `let`. NUMERIC kinds only — a value-sort
/// annotation is already resolved by `ann_sort` above, and
/// `param_kind_sort_opt`'s `"bool"` entry (→ Bool, not numeric) is correctly
/// excluded here.
/// Does the annotation or the kind say that the value is a whole number?
fn is_count_kind(ann: &str) -> bool {
    ["count", "index"].iter().any(|k| ann.eq_ignore_ascii_case(k))
}

fn ann_type(ann: Option<&str>) -> Type {
    use crate::types::*;
    let Some(ann_str) = ann else {
        return Type::new(ANY);
    };
    let srt = ann_sort(ann_str).or_else(|| {
        param_kind_sort_opt(ann_str).filter(|k| is_numeric(k))
    });
    let Some(srt) = srt else {
        return Type::new(ANY);
    };
    if srt == SOLID {
        t(SOLID, &[FACES, EDGES])
    } else if srt == SURFACE {
        t(SURFACE, &[PLANAR, ONESIDED, EDGES, CLOSED])
    } else if srt == PATH {
        t(PATH, &[CLOSED, PLANAR, FRAMED])
    } else if srt == TEXTURE {
        t(TEXTURE, &[TEX_OPEN])
    } else if srt == POINT
        || srt == FRAME
        || srt == FRAMESET
        || srt == GROUP
        || srt == VEC
        || srt == BOOL
        || is_numeric(srt)
    {
        // The remaining annotatable sorts carry no optimistic facet row (the
        // reference returns a bare `T(srt)`). Everything else — Material,
        // String, Anchor, Ease, Shape — erases to `Any`.
        t(srt, &[])
    } else {
        Type::new(ANY)
    }
}

/// `instancing.call_args` (instancing.py 74): the `(named, pos)` arg-expression
/// nodes of a shape/fn call. The Python `@apply` form drops `pos[0]` (the member);
/// the Rust parser already carries the member in the call head, so `pos` is the
/// real argument list.
fn call_args(node: &Expr) -> (Vec<(String, Expr)>, Vec<Expr>) {
    match &node.kind {
        ExprKind::Call { pos, named, .. } => (named.clone(), pos.clone()),
        _ => (Vec::new(), Vec::new()),
    }
}

/// `instancing._subst` (instancing.py 83): substitute fn-param names in `env`
/// through an expression, respecting `shadow` (a bound name is not substituted).
/// Closures/blocks extend `shadow` with their params / accumulating `let`/`fn`
/// locals, matching the reference's scoping.
fn subst(node: &Expr, env: &HashMap<String, Expr>, shadow: &HashSet<String>) -> Expr {
    match &node.kind {
        ExprKind::Name(id) => {
            if !shadow.contains(id) {
                if let Some(v) = env.get(id) {
                    return v.clone();
                }
            }
            node.kind.clone()
        }
        ExprKind::Unary(op, x) => ExprKind::Unary(op.clone(), Box::new(subst(x, env, shadow))),
        ExprKind::Bin(op, l, r) => ExprKind::Bin(
            op.clone(),
            Box::new(subst(l, env, shadow)),
            Box::new(subst(r, env, shadow)),
        ),
        ExprKind::Range(l, r) => ExprKind::Range(
            Box::new(subst(l, env, shadow)),
            Box::new(subst(r, env, shadow)),
        ),
        ExprKind::At(l, r) => ExprKind::At(
            Box::new(subst(l, env, shadow)),
            Box::new(subst(r, env, shadow)),
        ),
        ExprKind::Pipe(l, r) => ExprKind::Pipe(
            Box::new(subst(l, env, shadow)),
            Box::new(subst(r, env, shadow)),
        ),
        ExprKind::Field(base, name) => ExprKind::Field(Box::new(subst(base, env, shadow)), name.clone()),
        ExprKind::Subscript(base, idx) => ExprKind::Subscript(
            Box::new(subst(base, env, shadow)),
            Box::new(subst(idx, env, shadow)),
        ),
        ExprKind::Call { head, pos, named } => ExprKind::Call {
            head: Box::new(subst(head, env, shadow)),
            pos: pos.iter().map(|x| subst(x, env, shadow)).collect(),
            named: named
                .iter()
                .map(|(k, v)| (k.clone(), subst(v, env, shadow)))
                .collect(),
        },
        ExprKind::Clause { word, head, arg } => ExprKind::Clause {
            word: word.clone(),
            head: Box::new(subst(head, env, shadow)),
            arg: Box::new(subst(arg, env, shadow)),
        },
        ExprKind::Vec(items) => ExprKind::Vec(items.iter().map(|x| subst(x, env, shadow)).collect()),
        ExprKind::List(items) => ExprKind::List(items.iter().map(|x| subst(x, env, shadow)).collect()),
        ExprKind::Closure { params, body } => {
            let mut bound = shadow.clone();
            bound.extend(params.iter().map(|(p, _)| p.clone()));
            ExprKind::Closure {
                params: params.clone(),
                body: Box::new(subst_block(body, env, &bound)),
            }
        }
        // atoms carry no sub-expression to rewrite
        ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_) | ExprKind::Empty(_) => node.kind.clone(),
    }
    .bare()
}

/// `instancing._subst` `A.Block` case (instancing.py 129): a block's `let`/`fn`
/// locals accumulate into `shadow` in order (a later local sees the earlier ones
/// bound), and the result is substituted under the full local shadow.
fn subst_block(block: &Block, env: &HashMap<String, Expr>, shadow: &HashSet<String>) -> Block {
    let mut bound = shadow.clone();
    let mut locals = Vec::with_capacity(block.locals.len());
    for st in &block.locals {
        match &st.kind {
            StmtKind::Let { name, ann, value } => {
                locals.push(
                    StmtKind::Let {
                        name: name.clone(),
                        ann: ann.clone(),
                        value: subst(value, env, &bound),
                    }
                    .bare(),
                );
                bound.insert(name.clone());
            }
            StmtKind::Fn { name, params, ret, body, defaults } => {
                let mut inner = bound.clone();
                inner.extend(params.iter().map(|(p, _)| p.clone()));
                locals.push(
                    StmtKind::Fn {
                        name: name.clone(),
                        params: params.clone(),
                        ret: ret.clone(),
                        body: subst(body, env, &inner),
                        defaults: defaults
                            .iter()
                            .map(|(p, e)| (p.clone(), subst(e, env, &inner)))
                            .collect(),
                    }
                    .bare(),
                );
                bound.insert(name.clone());
            }
            _ => locals.push(st.clone()),
        }
    }
    Block {
        locals,
        result: Box::new(subst(&block.result, env, &bound)),
    }
}

/// `checker._needs` — add to `out` each head that the value of `e` calls every time.
fn needs(e: &Expr, out: &mut HashSet<String>) {
    let mut all = |es: &[&Expr]| es.iter().for_each(|x| needs(x, out));
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_) | ExprKind::Empty(_) | ExprKind::Name(_) => {}
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => all(&[x]),
        ExprKind::Bin(_, l, r) | ExprKind::Range(l, r) | ExprKind::At(l, r) | ExprKind::Subscript(l, r) => {
            all(&[l, r])
        }
        ExprKind::Pipe(l, r) => {
            all(&[l, r]);
            if let ExprKind::Name(n) = &r.kind {
                out.insert(n.clone());
            }
        }
        ExprKind::Call { head, pos, named } => {
            all(&pos.iter().chain(named.iter().map(|(_, x)| x)).collect::<Vec<_>>());
            if let ExprKind::Name(n) = &head.kind {
                out.insert(n.clone());
            }
        }
        // the stamped value, and a closure after `with`, can run zero times
        ExprKind::Clause { word, head, arg } => {
            all(&[head]);
            if word != "of" && !matches!(arg.kind, ExprKind::Closure { .. }) {
                all(&[arg]);
            }
        }
        ExprKind::Vec(items) | ExprKind::List(items) => all(&items.iter().collect::<Vec<_>>()),
        // `{ let …; result … }` is a block, and a binder makes it a closure
        ExprKind::Closure { params, body } if params.is_empty() => {
            for st in &body.locals {
                if let StmtKind::Let { value, .. } = &st.kind {
                    needs(value, out);
                }
            }
            needs(&body.result, out);
        }
        ExprKind::Closure { .. } => {}
    }
}

/// `checker._block_names` — each name that a block inside `e` binds.
fn block_names(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Closure { body, .. } = &e.kind {
        for st in &body.locals {
            match &st.kind {
                StmtKind::Let { name, value: x, .. } | StmtKind::Fn { name, body: x, .. } => {
                    out.insert(name.clone());
                    block_names(x, out);
                }
                _ => {}
            }
        }
        block_names(&body.result, out);
        return;
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    kids.iter().for_each(|k| block_names(k, out));
}

/// `checker._refs_any` — does `e` reference any name in `names` (anywhere in its
/// sub-expression tree, following [`expr_children`])?
fn refs_any(e: &Expr, names: &HashSet<String>) -> bool {
    if let ExprKind::Name(id) = &e.kind {
        return names.contains(id);
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    kids.iter().any(|c| refs_any(c, names))
}

/// `refgraph.refd_names` — every name referenced anywhere in `e` (one level, not
/// a closure). Accumulates into `out`.
pub(crate) fn refd_names(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Name(id) = &e.kind {
        out.insert(id.clone());
        return;
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        refd_names(c, out);
    }
}

/// Every name referenced anywhere in one `Domain`'s expression(s) — mirrors the
/// generic dataclass-field recursion of `suggest_unused_params`' `walk` over a
/// `Range`/`Choice` domain. Accumulates into `out`.
fn domain_refs(d: &Domain, out: &mut HashSet<String>) {
    match d {
        Domain::Range(e) => refd_names(e, out),
        Domain::Choice(es) => {
            for e in es {
                refd_names(e, out);
            }
        }
    }
}

/// Every name referenced anywhere in one joint `Dof` clause — the coupled
/// driving expression, or a free DOF's domain + `rest:` expression. Accumulates
/// into `out`.
fn dof_refs(d: &Dof, out: &mut HashSet<String>) {
    match d {
        Dof::Coupled { expr, .. } => refd_names(expr, out),
        Dof::Param { domain, rest, .. } => {
            if let Some(dm) = domain {
                domain_refs(dm, out);
            }
            if let Some(r) = rest {
                refd_names(r, out);
            }
        }
    }
}

/// `suggest_unused_params`' `walk` (checker.py 1755) — the blanket recursive
/// walk over ONE statement that collects every referenced name into `out`. The
/// reference recurses over EVERY dataclass field of every node; here we
/// enumerate each `Stmt` kind's constituent expressions EXHAUSTIVELY and hand
/// each to [`refd_names`] (whose [`expr_children`] recursion reaches every nested
/// sub-expression, matching the reference's per-`A.Name` collection). Two nodes
/// carry a referenceable name that is NOT an `Expr::Name` and so must be added by
/// hand: an `Animate` channel target is a bare STRING (checker.py 1758), added
/// directly when non-empty. A statement's OWN declared name (`param`/`let`/…) is
/// a plain string field, never an `Expr::Name`, so — exactly as in the reference
/// — it is never collected here (that is what keeps an unused param unused).
/// Recurses into a nested `Shape` body, as the generic reference walk would.
fn collect_stmt_refs(st: &Stmt, out: &mut HashSet<String>) {
    match &st.kind {
        StmtKind::Let { value, .. } | StmtKind::Named { value, .. } | StmtKind::Def { value, .. } => {
            refd_names(value, out);
        }
        StmtKind::Fn { body, defaults, .. } => {
            defaults.iter().for_each(|(_, e)| refd_names(e, out));
            refd_names(body, out);
        }
        StmtKind::Param { domain, default, .. } => {
            if let Some(d) = domain {
                domain_refs(d, out);
            }
            if let Some(e) = default {
                refd_names(e, out);
            }
        }
        StmtKind::Where(e) | StmtKind::Emit(e) => refd_names(e, out),
        StmtKind::Break { subject, fracture } => {
            refd_names(subject, out);
            refd_names(fracture, out);
        }
        StmtKind::Finish { subject, material, inside, .. } => {
            refd_names(subject, out);
            for m in [material, inside].into_iter().flatten() {
                refd_names(m, out);
            }
        }
        StmtKind::Relief { subject, depth, material, .. } => {
            refd_names(subject, out);
            for e in [depth, material].into_iter().flatten() {
                refd_names(e, out);
            }
        }
        StmtKind::Attach { subject, to, by, at, roll, .. } => {
            refd_names(subject, out);
            for e in [to, by, at, roll].into_iter().flatten() {
                refd_names(e, out);
            }
        }
        StmtKind::Joint { of, on, to, by, dof, .. } => {
            refd_names(of, out);
            for e in [on, to, by].into_iter().flatten() {
                refd_names(e, out);
            }
            if let Some(d) = dof {
                dof_refs(d, out);
            }
        }
        StmtKind::Sequence { .. } => {}
        StmtKind::Rangeset { axes, .. } => {
            out.extend(axes.iter().filter_map(|a| Some(a.name.split('.').next()?.to_string())));
            axes.iter().flat_map(crate::ast::RangesetAxis::exprs).for_each(|e| refd_names(e, out));
        }
        StmtKind::Loadout { entries, .. } => {
            entries.iter().flat_map(crate::ast::RangesetAxis::exprs).for_each(|e| refd_names(e, out));
        }
        StmtKind::Animate { name, domain, period, rate, ease, .. } => {
            if !name.is_empty() {
                // `animate <name> …` — target is a string, and `left.shoulder` uses the part `left`
                out.extend(name.split('.').next().map(String::from));
            }
            for e in [domain, period, rate, ease].into_iter().flatten() {
                refd_names(e, out);
            }
        }
        StmtKind::Shape { body, .. } => {
            for s in body {
                collect_stmt_refs(s, out);
            }
        }
        StmtKind::Import { .. } => {}
    }
}

/// `_double_sided_names` (checker.py 3949) — the side-handle names any
/// `double_sided front:X back:Y` in `e` INTRODUCES (its `front`/`back` named-arg
/// values that are bare names). Those `A.Name`s are BINDING sites, not
/// references, so `check_binding_cycles` excludes them as out-edges. Accumulates
/// into `out` (duplicates allowed — the caller dedups into a set). Recurses via
/// [`expr_children`], which already omits a Call's head, matching the reference
/// walk (its `A.Call.head` is a string, never descended).
pub(crate) fn double_sided_names(e: &Expr, out: &mut Vec<String>) {
    if let ExprKind::Call { head, named, .. } = &e.kind {
        if matches!(&head.kind, ExprKind::Name(h) if h == "double_sided") {
            for (k, v) in named {
                if let (true, Expr { kind: ExprKind::Name(id), .. }) = (matches!(k.as_str(), "front" | "back"), v) {
                    out.push(id.clone());
                }
            }
        }
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        double_sided_names(c, out);
    }
}

/// `refgraph.called_names` — every call HEAD named anywhere in `e`.
/// [`expr_children`] deliberately omits a `Call`'s head (trap 1 above), so a `fn`
/// call is invisible to [`refd_names`]. A caller that must be transitive over
/// `fn` bodies uses this to find the call sites (AF-24).
pub(crate) fn called_names(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Call { head, .. } = &e.kind {
        if let ExprKind::Name(h) = &head.kind {
            out.insert(h.clone());
        }
        called_names(head, out);
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        called_names(c, out);
    }
}

/// `name → (formals, body)` for the `fn`s in scope for a [`ref_closure_thru_fns`]
/// walk — what [`fnmap`] builds and that walk reads.
pub(crate) type FnMap<'a> = HashMap<&'a str, (&'a [(String, Option<String>)], &'a Expr)>;

/// `refgraph.fnmap` — `name → (formals, body)` for the `fn`s the shape BODY
/// declares.
///
/// A file-scope `fn` is deliberately absent. Its body resolves its free names in
/// FILE scope, so a shape `param` can never be one of them; the only way a
/// file-scope `fn` moves a param is through an argument, and the argument
/// expression sits at the call site, where [`refd_names`] already reads it.
/// Adding file-scope bodies here could therefore only mask a genuinely dead param
/// through a name collision. A `fn` local to a `Closure` is absent for the
/// opposite reason: [`expr_children`] already pushes its body (AF-24).
pub(crate) fn fnmap(body: &[Stmt]) -> FnMap<'_> {
    let mut m = HashMap::new();
    for s in body {
        if let StmtKind::Fn { name, params, body: fb, .. } = &s.kind {
            m.insert(name.as_str(), (params.as_slice(), fb));
        }
    }
    m
}

/// `refgraph.defmap` — `name → defining expression` for the shape-body bindings
/// whose coordinates thread a dependency: `let` / `part` / `anchor` / `surface`
/// (matching the reference's `LetStmt`/`PartStmt`/`AnchorStmt`/`SurfaceStmt`).
pub(crate) fn defmap(body: &[Stmt]) -> HashMap<&str, &Expr> {
    let mut m = HashMap::new();
    for s in body {
        match &s.kind {
            StmtKind::Let { name, value, .. } => {
                m.insert(name.as_str(), value);
            }
            StmtKind::Named { name, value, .. } => {
                m.insert(name.as_str(), value);
            }
            _ => {}
        }
    }
    m
}

/// `refgraph.letmap` — `name → expression` for the `let`s alone. A walk that must
/// stop at a part, an anchor or a surface follows this map and not [`defmap`].
pub(crate) fn letmap(body: &[Stmt]) -> HashMap<&str, &Expr> {
    body.iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. } => Some((name.as_str(), value)),
            _ => None,
        })
        .collect()
}

/// `p.inner.lid` as `["p", "inner", "lid"]`, or `None` for another expression
/// (`refgraph.field_path`).
pub(crate) fn field_path(e: &Expr) -> Option<Vec<&str>> {
    match &e.kind {
        ExprKind::Field(base, name) => {
            let mut path = match &base.kind {
                ExprKind::Name(root) => vec![root.as_str()],
                _ => field_path(base)?,
            };
            path.push(name);
            Some(path)
        }
        _ => None,
    }
}

/// `refgraph.finish_lets`: name → expression of each `let` and `surface` of a shape, the names
/// that can stand for the target of a `finish`.
pub(crate) fn finish_lets(body: &[Stmt]) -> HashMap<&str, &Expr> {
    let mut lets = letmap(body);
    lets.extend(body.iter().filter_map(|s| match &s.kind {
        StmtKind::Named { tag: NamedTag::Surface, name, value } => Some((name.as_str(), value)),
        _ => None,
    }));
    lets
}

/// `_list_host` (checker.py): the head of a selector that reads a LIST of parts, `planar(…) on
/// [a, b]` or `faces([a, b])`: a selector reads one part.
fn list_host<'a>(target: &'a Expr, lets: &HashMap<&'a str, &'a Expr>) -> Option<&'a str> {
    let end = |mut e: &'a Expr| {
        for _ in 0..64 {
            let ExprKind::Name(n) = &e.kind else { break };
            let Some(next) = lets.get(n.as_str()) else { break };
            e = next;
        }
        e
    };
    let (mut e, mut host) = (end(target), None);
    if let ExprKind::Pipe(left, right) = &e.kind {
        (e, host) = (right, Some(&**left));
    }
    if let ExprKind::Clause { word, head, arg } = &e.kind {
        if word == "on" {
            (e, host) = (head, Some(&**arg));
        }
    }
    let head = match &e.kind {
        ExprKind::Name(n) => n.as_str(),
        _ => call_head(e)?,
    };
    if let (None, "faces", ExprKind::Call { pos, .. }) = (host, head, &e.kind) {
        host = pos.first();
    }
    matches!(end(host?).kind, ExprKind::List(_)).then_some(head)
}

/// `refgraph.finish_entries`: `(target, material)`, one pair for each entry of a `finish`.
///
/// `finish [a, b, c] with: m` finishes each entry with `m`, and `with: [p, q]` gives entry `i`
/// the material `i mod 2`. So one material of the list belongs to one entry, also when the
/// entry is an array. A target that is no list is one pair, and its `with:` list stays whole:
/// it cycles over the copies of an array. `lets` maps a name to its expression: the target can
/// be the name of a list. The flag is true for a list.
pub(crate) fn finish_entries<'a>(
    target: &'a Expr,
    material: Option<&'a Expr>,
    lets: &HashMap<&'a str, &'a Expr>,
) -> (bool, Vec<(&'a Expr, Option<&'a Expr>)>) {
    let mut items = target;
    for _ in 0..64 {
        let ExprKind::Name(n) = &items.kind else { break };
        let Some(next) = lets.get(n.as_str()) else { break };
        items = next;
    }
    let ExprKind::List(items) = &items.kind else { return (false, vec![(target, material)]) };
    let mats: &[Expr] = match material.map(|m| &m.kind) {
        Some(ExprKind::List(mats)) => mats,
        _ => &[],
    };
    let of = |i: usize| if mats.is_empty() { material } else { mats.get(i % mats.len()) };
    (true, items.iter().enumerate().map(|(i, t)| (t, of(i))).collect())
}

/// `_paints_nothing` (checker.py): the `let` name of a solid that no part holds: a `finish` on
/// it has no face to paint. A selector, a mark and a name of a part are no such name.
fn paints_nothing<'a>(target: &'a Expr, body: &'a [Stmt]) -> Option<&'a str> {
    let lets = letmap(body);
    let ExprKind::Name(n) = &target.kind else { return None };
    if !lets.contains_key(n.as_str()) {
        return None;
    }
    let name = last_name(n, &lets);
    let whole = *lets.get(name)?;
    let expr = match &whole.kind {
        ExprKind::Pipe(_, right) => right, // `peg |> faces(…)`
        _ => whole,
    };
    let mut head = expr;
    while let ExprKind::Clause { word, head: inner, .. } = &head.kind {
        if word == "on" || word == "from" {
            return None;
        }
        head = inner;
    }
    const FACES: &[&str] =
        &["planar", "cylindrical", "conical", "spherical", "tubular", "faces", "cap", "caps"];
    let selects = call_head(head).is_some_and(|h| FACES.contains(&h));
    if selects || !matches!(head.kind, ExprKind::Call { .. } | ExprKind::Bin(..)) {
        return None;
    }
    let reach = ref_closure_thru_fns(body, whole, &fnmap(body));
    let is_part = |s: &Stmt| {
        matches!(&s.kind, StmtKind::Named { tag: NamedTag::Part, name, .. } if reach.contains(name))
    };
    (!body.iter().any(is_part)).then_some(name)
}

/// `refgraph.last_name` — the last name of the chain `let a = b`, `let b = …` from
/// `name`: two names of one value have the same last name.
pub(crate) fn last_name<'a>(name: &'a str, dm: &HashMap<&'a str, &'a Expr>) -> &'a str {
    let mut name = name;
    for _ in 0..64 {
        let Some(ExprKind::Name(next)) = dm.get(name).map(|e| &e.kind) else { break };
        name = next;
    }
    name
}

/// `refgraph.follow` — the expression that `e` stands for, through each name that
/// `dm` maps. The static twin of [`crate::eval::Env::follow`], for a pass that has
/// no environment.
pub(crate) fn follow<'a>(e: &'a Expr, dm: &HashMap<&'a str, &'a Expr>) -> &'a Expr {
    let mut e = e;
    for _ in 0..64 {
        let ExprKind::Name(id) = &e.kind else { break };
        let Some(next) = dm.get(id.as_str()) else { break };
        e = next;
    }
    e
}

/// `refgraph.mark_call` — the host face (the `on` expression) of the charted mark
/// that `e` stands for, or `None` if it is not a mark: a single `<shape> on <face>
/// [@ …]`, or a distributed `<layout> on <face> of { <shape> }` or `of [shapes]`
/// (§4). It looks through the anchor `@` and through each name in `dm`. A layout makes a
/// mark when its body is a flat shape: `disc` and `quad` show that by themselves, and
/// `lays_marks(layout)` answers for each other body, by its type in the checker and by its
/// value in the evaluator.
pub(crate) fn mark_host<'a>(
    e: &'a Expr,
    dm: &HashMap<&'a str, &'a Expr>,
    lays_marks: &mut dyn FnMut(&'a Expr) -> bool,
) -> Option<&'a Expr> {
    let mut e = follow(e, dm);
    for _ in 0..16 {
        let ExprKind::At(base, _) = &e.kind else { break };
        e = follow(base, dm);
    }
    let layout = e;
    let (mut on, mut of) = (None, None);
    while let ExprKind::Clause { word, head, arg } = &e.kind {
        match word.as_str() {
            "on" => on = Some(arg.as_ref()),
            "of" => of = Some(arg.as_ref()),
            _ => {}
        }
        e = head;
    }
    let is_profile = |e: &Expr| {
        ref_call_head(e).and_then(resolve_flat_prim_kind).is_some_and(|k| k == "disc" || k == "quad")
    };
    let on = on?;
    if !peeled_head(e).is_some_and(|h| LAYOUT_HEADS.contains(&h)) {
        return mark_subject(e).map(|_| on);
    }
    let profile = match &of?.kind {
        // the block's own `let`s come first
        ExprKind::Closure { body, .. } => {
            let mut dm = dm.clone();
            dm.extend(letmap(&body.locals));
            is_profile(follow(&body.result, &dm))
        }
        ExprKind::List(items) => items.first().is_some_and(|i| is_profile(follow(i, dm))),
        _ => false,
    };
    (profile || lays_marks(layout)).then_some(on)
}

/// The layouts that put marks on a face (`vocab.LAYOUT_HEADS`).
const LAYOUT_HEADS: [&str; 4] = ["grid", "linear", "ring", "radial"];

/// `refgraph.mark_subject`: the SHAPE of the charted mark `<shape> on <face>`, when `head` is
/// the expression before `on`. `None` when the `on` belongs to that head: a selector, a
/// layout, a detail.
pub(crate) fn mark_subject(head: &Expr) -> Option<&Expr> {
    let mut base = head;
    while let ExprKind::Clause { head, .. } = &base.kind {
        base = head;
    }
    (!peeled_head(base).is_some_and(crate::signatures::owns_on)).then_some(head)
}

/// `_is_region`: is `t` the type of a flat SHAPE, a planar region or a group of them? A face
/// of a solid is planar too, and it is no shape of its own.
fn is_flat_shape(t: &Type) -> bool {
    match &t.elem {
        Some(e) if t.sort == GROUP => is_flat_shape(e),
        _ => {
            t.sort == SURFACE
                && t.has(PLANAR)
                && !t.has(INCIDENT)
                && !t.has(crate::types::CHARTED)
        }
    }
}

/// `refgraph.ref_closure` — all names transitively referenced by `e`, following
/// `let`/`part`/`anchor`/`surface` definitions (the symbolic dependency closure).
pub(crate) fn ref_closure(body: &[Stmt], e: &Expr) -> HashSet<String> {
    ref_closure_thru_fns(body, e, &FnMap::new())
}

/// `refgraph.ref_closure` with its `fns=` argument — the closure, made ALSO
/// transitive over `fn` calls: a call site `dx()` contributes the free names of
/// `dx`'s body, and a `fn` that calls a `fn` chains. The `fn` graph is acyclic
/// (the language has no recursion), so the `done_fns` guard makes one pass over
/// each body. An empty `fns` reproduces the plain closure exactly.
///
/// A `fn`'s own formals are NOT free names of its body — they are bound at the
/// call site — so the walk subtracts them. A formal that shadows a shape `param`
/// therefore cannot make the outer `param` look referenced (AF-24).
pub(crate) fn ref_closure_thru_fns(
    body: &[Stmt],
    e: &Expr,
    fns: &FnMap<'_>,
) -> HashSet<String> {
    ref_closure_in(&defmap(body), e, fns)
}

/// [`ref_closure_thru_fns`] over a given `name → expression` map.
pub(crate) fn ref_closure_in(
    dm: &HashMap<&str, &Expr>,
    e: &Expr,
    fns: &FnMap<'_>,
) -> HashSet<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut frontier: Vec<String> = {
        let mut s = HashSet::new();
        refd_names(e, &mut s);
        s.into_iter().collect()
    };
    let mut pending: Vec<String> = Vec::new();
    let mut done_fns: HashSet<String> = HashSet::new();
    if !fns.is_empty() {
        let mut s = HashSet::new();
        called_names(e, &mut s);
        pending.extend(s);
    }
    loop {
        while let Some(f) = pending.pop() {
            let Some((formals, fb)) = fns.get(f.as_str()) else { continue };
            if !done_fns.insert(f) {
                continue;
            }
            let mut names = HashSet::new();
            refd_names(fb, &mut names);
            for (p, _) in formals.iter() {
                names.remove(p);
            }
            frontier.extend(names);
            let mut calls = HashSet::new();
            called_names(fb, &mut calls);
            pending.extend(calls);
        }
        let Some(n) = frontier.pop() else { break };
        if !seen.insert(n.clone()) {
            continue;
        }
        if let Some(def) = dm.get(n.as_str()) {
            let mut s = HashSet::new();
            refd_names(def, &mut s);
            frontier.extend(s);
            if !fns.is_empty() {
                let mut c = HashSet::new();
                called_names(def, &mut c);
                pending.extend(c);
            }
        }
    }
    seen
}

/// `refgraph.subtree` — the reference closure of `root`'s own defining
/// expression, PLUS `root` itself; just `{root}` when `root` has no binding in
/// the defmap (a param/anchor-less bare name). Used by I-MOUNT / I-CARRY to ask
/// "is target `x` inside joint target `root`'s dependency subtree?".
fn subtree(body: &[Stmt], root: &str) -> HashSet<String> {
    let dm = defmap(body);
    let mut s = match dm.get(root) {
        Some(def) => ref_closure(body, def),
        None => HashSet::new(),
    };
    s.insert(root.to_string());
    s
}

/// `checker._stmts_taint` — close `seed` over the `let` locals of one block/body
/// (the fn-body-scoped twin of [`taint_set`]).
fn stmts_taint(locals: &[Stmt], seed: HashSet<String>) -> HashSet<String> {
    let mut t = seed;
    let mut changed = true;
    while changed {
        changed = false;
        for s in locals {
            if let StmtKind::Let { name, value, .. } = &s.kind {
                if !t.contains(name) && refs_any(value, &t) {
                    t.insert(name.clone());
                    changed = true;
                }
            }
        }
    }
    t
}

/// `checker._taint_set` — the closure of `{seed}` over the shape body's top-level
/// `let`s: a `let` whose value references a tainted name becomes tainted too.
fn taint_set(body: &[Stmt], seed: &str) -> HashSet<String> {
    let mut tainted: HashSet<String> = HashSet::new();
    tainted.insert(seed.to_string());
    let mut changed = true;
    while changed {
        changed = false;
        for s in body {
            if let StmtKind::Let { name, value, .. } = &s.kind {
                if !tainted.contains(name) && refs_any(value, &tainted) {
                    tainted.insert(name.clone());
                    changed = true;
                }
            }
        }
    }
    tainted
}

/// `checker._param_rigid_drives` — INTERPROCEDURALLY, does the animated param
/// name → (declared params, body-expr) for the top-level fns visible to the taint
/// walk. A binder is `(name, optional sort)`.
type FnTable<'a> = HashMap<&'a str, (&'a [(String, Option<String>)], &'a Expr)>;

/// `seed` reach a `move` (→ `.0`) or any other rigid rotation head (→ `.1`)?
/// The gait flows `phase → leg(phase) → rotx/move` across a fn boundary, so a
/// top-level taint isn't enough: a tainted positional arg passed into a fn taints
/// the matching parameter, and we follow it into the body — but only when that
/// body is a locals-bearing block (trap 2). Returns `(reaches_move, reaches_rot)`.
fn param_rigid_drives(body: &[Stmt], seed: &str) -> (bool, bool) {
    // name → (params, body-expr) for every top-level fn.
    let mut fns: FnTable = HashMap::new();
    for s in body {
        if let StmtKind::Fn { name, params, body: b, .. } = &s.kind {
            fns.insert(name.as_str(), (params.as_slice(), b));
        }
    }
    let mut found = (false, false);
    let top = taint_set(body, seed);
    let empty_stack: HashSet<&str> = HashSet::new();
    for s in body {
        match &s.kind {
            StmtKind::Let { value, .. }
            | StmtKind::Named { tag: NamedTag::Part, value, .. } => {
                rigid_scan(value, &top, &empty_stack, &fns, &mut found);
            }
            _ => {}
        }
    }
    found
}

/// The recursive worker of [`param_rigid_drives`] — the reference's inner `scan`.
/// `stack` holds the fn heads currently being descended (recursion guard).
fn rigid_scan(
    node: &Expr,
    tainted: &HashSet<String>,
    stack: &HashSet<&str>,
    fns: &FnTable,
    found: &mut (bool, bool),
) {
    if let ExprKind::Call { head, pos, named } = &node.kind {
        if let ExprKind::Name(h) = &head.kind {
            let head_s = h.as_str();
            if RIGID_HEADS.contains(&head_s) {
                let hit = pos
                    .iter()
                    .chain(named.iter().map(|(_, e)| e))
                    .any(|a| refs_any(a, tainted));
                if hit {
                    if head_s == "move" {
                        found.0 = true;
                    } else {
                        found.1 = true;
                    }
                }
            }
            // interprocedural descent: a locals-bearing fn body only (trap 2).
            if let Some((params, fbody)) = fns.get(head_s) {
                if !stack.contains(&head_s) {
                    if let ExprKind::Closure { body: blk, .. } = &fbody.kind {
                        if !blk.locals.is_empty() {
                            // taint the matching params from tainted positional args.
                            let n = params.len().min(pos.len());
                            let mut seed2: HashSet<String> = HashSet::new();
                            for i in 0..n {
                                if refs_any(&pos[i], tainted) {
                                    seed2.insert(params[i].0.clone());
                                }
                            }
                            if !seed2.is_empty() {
                                let inner = stmts_taint(&blk.locals, seed2);
                                let mut st2 = stack.clone();
                                st2.insert(head_s);
                                for local in &blk.locals {
                                    match &local.kind {
                                        StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => {
                                            rigid_scan(value, &inner, &st2, fns, found);
                                        }
                                        _ => {}
                                    }
                                }
                                rigid_scan(&blk.result, &inner, &st2, fns, found);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut kids = Vec::new();
    expr_children(node, &mut kids);
    for c in kids {
        rigid_scan(c, tainted, stack, fns, found);
    }
}

// ============ animate-channel analysis (checker.py `check_animate` + helpers) ============
//
// A faithful port of the `check_animate` support helpers (`_walk_calls`,
// `_first_geom_use`, `_taints_replication`, `_anim_reaches_output`) that reuse the
// taint/refgraph infra above. All keep the same three Python↔Rust traps in view:
// a `Call`'s head string is read separately (never a referenced child); child
// enumeration is exhaustive; and node identity is the statement's BODY INDEX.

/// The valid `animate` playback modes (`vocab.ANIM_MODES`), pre-sorted so the
/// E-DELIM message (`'/'.join(sorted(ANIM_MODES))`) and the membership test share
/// this one slice. (Both parsers only ever emit `loop`/`pingpong`/`once` in the
/// mode slot, so the `check_animate` E-DELIM branch is reachable only from a
/// directly-constructed AST — kept faithful anyway; unit-tested via a built stmt.)
const ANIM_MODES: &[&str] = &["loop", "once", "pingpong"];

/// Heads that generate geometry (`checker._GEOM_PRIM_HEADS`): each positional arg goes
/// into the mesh, also the shape that it is made from. `signatures::builds_mesh_named`
/// and `builds_mesh_operand` have the rule for every other argument.
const GEOM_PRIM_HEADS: &[&str] = &[
    "sphere", "cube", "cyl", "cone", "box", "prism", "superfrustum", "halfspace", "disc", "quad",
    "square", "ngon", "polygon", "plane", "sector", "circle", "rect", "polyline", "catmull", "arc",
    "elbow", "extrude", "revolve", "thicken", "shell", "sweep", "loft", "bridge", "fill", "hull",
    "skin", "panel", "inset", "section", "fracture",
];

/// Replication combinators (`checker._REPL_HEADS`): a limb stamped around a hub, so
/// an animated transform reached THROUGH one is almost certainly an attached
/// assembly (the W-DETACH / I-RIG proxy).
const REPL_HEADS: &[&str] = &["place", "ring", "radial", "radial_array", "mirror", "grid"];

/// `checker._walk_calls` — every `Expr::Call` node in the tree (the node itself,
/// then recursively its children via [`expr_children`]). A `Call`'s head is never a
/// child, so nested calls are found only through `pos`/`named` (faithful).
fn walk_calls<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    if matches!(&e.kind, ExprKind::Call { .. }) {
        out.push(e);
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        walk_calls(c, out);
    }
}

// ===================== structure-suggestion helpers =====================
//
// The AST fingerprints + peelers shared by `suggest_structure` /
// `suggest_planar_csg` / `suggest_hollow` (and reused by later advisory ports).
// Ported over the Rust AST, where the Python `A.Call`'s `clause_expr`/`blocks`
// live as separate `Expr::Clause` wrappers — a bare `Expr::Call` therefore
// carries no clause, so `_is_bare_cyl`'s `not clause_expr and not blocks` reduces
// to "a plain 2-arg unnamed `cyl` call".

/// `_HOLLOW_PRIMS` (checker.py 1352): primitive heads for which a same-kind
/// concentric boolean inset reads as a hand-rolled hollow.
const HOLLOW_PRIMS: &[&str] = &["cube", "box", "cyl", "prism", "sphere", "cone"];

/// `_PLACE_OPS` (checker.py 1353): pipe ops that POSITION a value — a placed
/// subtrahend is a notch, not a concentric hollow.
const PLACE_OPS: &[&str] = &["move", "rotate", "rotx", "roty", "rotz", "scale", "place"];

/// `_COUNT_HEADS` (checker.py 1467): replication combinators whose literal
/// element count is readable — the array-count vocabulary shared by
/// N-SINGLETON-ARRAY, N-MATERIAL-COUNT, and `_count_of_expr`.
const COUNT_HEADS: &[&str] = &["ring", "radial", "linear", "map"];

/// The value of a call's named argument `key`, or `None` (`A.Call.named.get`).
fn named_get<'a>(named: &'a [(String, Expr)], key: &str) -> Option<&'a Expr> {
    named.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// The head NAME of a call (`A.Call.head`, a string in the reference), or `None`
/// when the node isn't a call / its head isn't a bare name.
fn call_head(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(s) => Some(s.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// The defining expression of the shape-body statements the reference walks with
/// `getattr(st, "expr", None)` — a `let`/`part`/`anchor`/`surface`/`def` value,
/// a `where` predicate, or an `emit` body. Joints (`dof_expr`/`to`/`by`),
/// params, animates, and imports have no `.expr` and contribute nothing.
fn stmt_expr(st: &Stmt) -> Option<&Expr> {
    match &st.kind {
        StmtKind::Let { value, .. } | StmtKind::Named { value, .. } | StmtKind::Def { value, .. } => {
            Some(value)
        }
        StmtKind::Where(e) | StmtKind::Emit(e) => Some(e),
        _ => None,
    }
}

/// `_walk_nodes` (checker.py 1568): the pre-order list of `e` and every nested
/// expression node (via [`expr_children`], which — like the reference's
/// dataclass walk — descends `pos`/`named`/clause/list/vec but not a call head).
fn all_nodes<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
    out.push(e);
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        all_nodes(c, out);
    }
}

/// `_is_bare_cyl` (checker.py 1564): a plain `cyl(r, h)` — head `cyl`, exactly
/// two positional args, no named args (and, in this AST, no wrapping clause).
fn is_bare_cyl(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { head, pos, named }
        if matches!(&head.kind, ExprKind::Name(n) if n == "cyl")
            && pos.len() == 2
            && named.is_empty())
}

/// `_has_head` (checker.py 1631): does any nested call (or pipe RHS call) have a
/// head in `heads`? The pipe-RHS case is subsumed by the general call scan (the
/// RHS call is itself a visited node), kept explicit to mirror the reference.
fn has_head(e: &Expr, heads: &[&str]) -> bool {
    let mut nodes = Vec::new();
    all_nodes(e, &mut nodes);
    nodes.iter().any(|n| match &n.kind {
        ExprKind::Call { head, .. } => matches!(&head.kind, ExprKind::Name(s) if heads.contains(&s.as_str())),
        ExprKind::Pipe(_, r) => call_head(r).is_some_and(|h| heads.contains(&h)),
        _ => false,
    })
}

/// `_nonobvious` (checker.py 1209): does an expression's SORT fail to read off
/// its RHS head, so a bare `let x = …` deserves a `: T` annotation (S-ANNOTATE)?
/// True for a frame placement (`@`), a `∂` boundary unary, a call to one of the
/// sort-shifting builders (hull/faces/edges/section/mesh/field/boundary), or a
/// pipe whose right side is itself non-obvious (recurse).
fn nonobvious(n: &Expr) -> bool {
    match &n.kind {
        ExprKind::At(..) => true,
        ExprKind::Unary(op, _) if op == "∂" => true,
        ExprKind::Call { .. } => matches!(
            call_head(n),
            Some("hull" | "faces" | "edges" | "section" | "mesh" | "boundary")
        ),
        ExprKind::Pipe(_, r) => nonobvious(r),
        _ => false,
    }
}

/// `_strip_move` (checker.py 1617): drop the outermost `|> move (…)` so two
/// parts that are the same element at different positions share a signature.
fn strip_move(e: &Expr) -> &Expr {
    if let ExprKind::Pipe(l, r) = &e.kind {
        if matches!(call_head(r), Some("move")) {
            return l;
        }
    }
    e
}

/// `_is_mirror` (checker.py 1600): two constant vectors that agree on every
/// component except EXACTLY one, which is negated (a single-axis reflection).
fn is_mirror(a: &[f64], b: &[f64]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let flips: Vec<usize> = (0..a.len())
        .filter(|&i| (a[i] + b[i]).abs() < 1e-9 && a[i].abs() > 1e-9)
        .collect();
    let same = (0..a.len())
        .filter(|i| !flips.contains(i))
        .all(|i| (a[i] - b[i]).abs() < 1e-9);
    flips.len() == 1 && same
}

/// `_peel_pipe` (checker.py 1355): strip the outer `|> op` chain to the base
/// expression, returning the base and the peeled op-head names (a non-name RHS
/// head reads as `""`). Stops at a pipe whose RHS is not a call.
fn peel_pipe(mut n: &Expr) -> (&Expr, Vec<&str>) {
    let mut ops = Vec::new();
    while let ExprKind::Pipe(l, r) = &n.kind {
        if let ExprKind::Call { head, .. } = &r.kind {
            ops.push(match &head.kind {
                ExprKind::Name(s) => s.as_str(),
                _ => "",
            });
            n = l;
        } else {
            break;
        }
    }
    (n, ops)
}

/// `_deref_prim` (checker.py 1363): follow `Name → definition` and peel
/// `|> op` layers to the underlying primitive `Call`. Returns `(prim_call?,
/// placed)` — `placed` is true if a positioning op ([`PLACE_OPS`]) sits in the
/// chain (a placed subtrahend is a notch, not a concentric hollow).
fn deref_prim<'a>(mut n: &'a Expr, dm: &HashMap<&'a str, &'a Expr>) -> (Option<&'a Expr>, bool) {
    let mut placed = false;
    for _ in 0..8 {
        if let ExprKind::Name(id) = &n.kind {
            if let Some(d) = dm.get(id.as_str()) {
                n = *d;
                continue;
            }
        }
        let (base, ops) = peel_pipe(n);
        if ops.iter().any(|o| PLACE_OPS.contains(o)) {
            placed = true;
        }
        if let ExprKind::Name(id) = &base.kind {
            if dm.contains_key(id.as_str()) {
                n = base;
                continue;
            }
        }
        return (matches!(&base.kind, ExprKind::Call { .. }).then_some(base), placed);
    }
    (None, placed)
}

/// `_leaf_profile` (checker.py 1689): `(num-literal count, distinct-name count)`
/// among the leaves under `n` — how much CONCRETE content it carries vs. mere
/// references. A call head is a string in the reference (not a leaf name here
/// either — [`expr_children`] omits it), so it is not counted.
fn leaf_profile(n: &Expr) -> (u32, usize) {
    fn walk(x: &Expr, nums: &mut u32, names: &mut HashSet<String>) {
        match &x.kind {
            ExprKind::Num(_) => *nums += 1,
            ExprKind::Name(id) => {
                names.insert(id.clone());
            }
            _ => {}
        }
        let mut kids = Vec::new();
        expr_children(x, &mut kids);
        // the reference holds the callee `lib.unit` as an argument
        if let ExprKind::Call { head, .. } = &x.kind {
            if matches!(head.kind, ExprKind::Field(..)) {
                kids.push(head);
            }
        }
        for c in kids {
            walk(c, nums, names);
        }
    }
    let (mut nums, mut names) = (0u32, HashSet::new());
    walk(n, &mut nums, &mut names);
    (nums, names.len())
}

/// Peel `Expr::Clause` wrappers to the node they decorate. A clause chain
/// (`x on A from B`) wraps its head in successive `Clause` nodes; the reference
/// AST instead FOLDS those clauses into the one `A.Call`, so for the structural
/// helpers a clause-wrapped call must be treated as that single fused call.
fn clause_base(mut n: &Expr) -> &Expr {
    while let ExprKind::Clause { head, .. } = &n.kind {
        n = head;
    }
    n
}

/// `_sibling_hint` (checker.py 1386) + `_SIBLINGS` (1382): if `expr` is built by
/// a constructor producing the WRONG sort but with a sibling for the wanted sort
/// (circle↔disc, rect↔quad), return an actionable hint, else `""`. `want_name` is
/// the target string (`"Surface"` / `"Path"`). The head is read off the pipe base
/// (a clause-wrapped call is peeled, mirroring the reference AST fold).
fn sibling_hint(expr: &Expr, want_name: &str) -> String {
    let (base, _) = peel_pipe(expr);
    let head = call_head(clause_base(base));
    let sib = match (head, want_name) {
        (Some("circle"), "Surface") => "disc",
        (Some("rect"), "Surface") => "quad",
        (Some("disc"), "Path") => "circle",
        (Some("ngon"), "Path") => "circle",
        (Some("quad"), "Path") => "rect",
        _ => return String::new(),
    };
    let head = head.unwrap_or_default();
    match want_name {
        "Surface" => format!(
            " — `{head}` is an outline Path; use `{sib} …` for a filled Surface \
             (or annotate `: Path`)"
        ),
        "Path" => format!(
            " — `{head}` is a filled Surface; use `{sib} …` for an outline Path \
             (or annotate `: Surface`)"
        ),
        _ => String::new(),
    }
}

/// `_names_in` (checker.py 3974): collect every `Name` id reachable under `e`.
/// [`expr_children`] descends the same fields the reference's dataclass walk does
/// (pos/named/clause/list/vec + closure bodies), so the two agree.
fn names_in(e: &Expr, out: &mut HashSet<String>) {
    if let ExprKind::Name(id) = &e.kind {
        out.insert(id.clone());
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        names_in(c, out);
    }
}

/// `_names_in` over a closure/block body (`A.Block`, whose dataclass fields are
/// `stmts` + `result`). Mirrors [`expr_children`]'s `Closure` arm: local
/// `let`/`def` values, `fn` bodies, then the result expression.
fn names_in_block(b: &Block, out: &mut HashSet<String>) {
    for local in &b.locals {
        match &local.kind {
            StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => names_in(value, out),
            StmtKind::Fn { body, defaults, .. } => {
                defaults.iter().for_each(|(_, e)| names_in(e, out));
                names_in(body, out);
            }
            _ => {}
        }
    }
    names_in(&b.result, out);
}

/// `_curved_path_anchor` (checker.py 3343): is this joint anchor an INHERENTLY
/// curved path? — `arc`/`catmull`/`elbow` (curved by construction) or a
/// `polyline` of >2 points. Conservative on purpose (a `.rail` may be straight);
/// used only to STEER a slide toward `travel` (I-TRAVEL), never to hard-error.
/// A clause-wrapped anchor is peeled to its base call to mirror the reference AST
/// folding a call's clauses into the one `A.Call`.
fn curved_path_anchor(e: &Expr) -> bool {
    match &clause_base(e).kind {
        ExprKind::Call { head, pos, .. } => match &head.kind {
            ExprKind::Name(h) if h == "arc" || h == "catmull" || h == "elbow" => true,
            ExprKind::Name(h) if h == "polyline" => {
                matches!(pos.first(), Some(Expr { kind: ExprKind::List(items), .. }) if items.len() > 2)
            }
            _ => false,
        },
        _ => false,
    }
}

/// `_collect_dups` (checker.py 1718): index every "substantial" sub-expression
/// (a pipe, or a call with positional args) that carries real content (a literal
/// or 2+ referenced names) by its `exact_sig`, so a signature authored 2+ times
/// is a `let` candidate. A trivial wrap of a single bound name factors nothing.
///
/// AST-bridge: the reference fuses a call's `on`/`from`/`of` clauses INTO the
/// `A.Call` node, so `quad a b on X` is ONE indexed call whose signature and
/// leaf-profile fold in `X` — there is no bare `quad a b` node. Here those
/// clauses are `Expr::Clause` wrappers, so a clause chain bottoming out in a
/// call-with-args is indexed as that single fused unit (its `exact_sig` /
/// `leaf_profile` already descend into the clause args), and the wrapped bare
/// call is NOT indexed on its own — otherwise `quad a b` looks duplicated across
/// two surfaces that actually differ only in their `on <face>` clause (a false
/// I-LET), and a `quad a b on face` repeated verbatim looks like a trivial
/// one-name wrap (a missed I-LET). We still descend into the call's args and the
/// clause values so nested duplicates are found (the reference recurses those
/// fields too).
fn collect_dups<'a>(n: &'a Expr, counts: &mut HashMap<String, Vec<&'a Expr>>) {
    if matches!(&n.kind, ExprKind::Clause { .. })
        && matches!(&clause_base(n).kind, ExprKind::Call { pos, .. } if !pos.is_empty())
    {
        let (nums, names) = leaf_profile(n);
        if nums > 0 || names > 1 {
            counts.entry(exact_sig(n)).or_default().push(n);
        }
        descend_fused_clause(n, counts);
        return;
    }
    // The reference writes `lib.unit(…)` as an application whose first argument is
    // the callee, so a call of a member always has an argument.
    let substantial = match &n.kind {
        ExprKind::Pipe(..) => true,
        ExprKind::Call { head, pos, .. } => {
            !pos.is_empty() || matches!(head.kind, ExprKind::Field(..))
        }
        _ => false,
    };
    if substantial {
        let (nums, names) = leaf_profile(n);
        if nums > 0 || names > 1 {
            counts.entry(exact_sig(n)).or_default().push(n);
        }
    }
    let mut kids = Vec::new();
    expr_children(n, &mut kids);
    for c in kids {
        collect_dups(c, counts);
    }
}

/// Recurse into a fused clause-call's constituents (the clause values and the
/// base call's positional/named args) WITHOUT indexing the intermediate clause
/// nodes or the base call as standalone units — the reference has no such nodes,
/// they are folded into the one fused `A.Call` already indexed by the caller.
fn descend_fused_clause<'a>(n: &'a Expr, counts: &mut HashMap<String, Vec<&'a Expr>>) {
    match &n.kind {
        ExprKind::Clause { head, arg, .. } => {
            collect_dups(arg, counts);
            descend_fused_clause(head, counts);
        }
        ExprKind::Call { pos, named, .. } => {
            for p in pos {
                collect_dups(p, counts);
            }
            for (_, v) in named {
                collect_dups(v, counts);
            }
        }
        _ => collect_dups(n, counts),
    }
}

/// `_render` (checker.py 1583): a compact human-readable rendering of a numeric /
/// name / arithmetic / call expression for a diagnostic message (`…` for
/// anything richer). Message-only — not compared by any gate.
pub(crate) fn render_expr(e: &Expr) -> String {
    match &e.kind {
        // Mirror the reference `_render` (checker.py 1584): an integral value
        // collapses to its `int` form (`0`, not `0.0`), else the `repr(float)`
        // form. (`fmt_num` alone always keeps the trailing `.0`.)
        ExprKind::Num(s) => const_num(s).map_or_else(
            || s.clone(),
            |v| {
                if (v - v.round()).abs() < 1e-9 {
                    format!("{}", v.trunc())
                } else {
                    fmt_num(v)
                }
            },
        ),
        ExprKind::Name(id) => id.clone(),
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => format!("-{}", render_expr(x)),
        ExprKind::Unary(op, x) if unit_fn(op).is_some() => match &x.kind {
            ExprKind::Num(_) => format!("{}{op}", render_expr(x)),
            _ => format!("({}){op}", render_expr(x)),
        },
        ExprKind::Bin(op, l, r) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            format!("{} {op} {}", render_expr(l), render_expr(r))
        }
        ExprKind::Field(b, name) => format!("{}.{name}", render_expr(b)),
        ExprKind::Subscript(b, i) => format!("{}[{}]", render_expr(b), render_expr(i)),
        ExprKind::Vec(items) => {
            format!("({})", items.iter().map(render_expr).collect::<Vec<_>>().join(", "))
        }
        ExprKind::At(base, coord) => format!("{} @ {}", render_expr(base), render_expr(coord)),
        ExprKind::Clause { word, head, arg } if word == "on" => {
            format!("({} on {})", render_expr(head), render_expr(arg))
        }
        ExprKind::Call { head, pos, named } => {
            let h = match &head.kind {
                ExprKind::Name(s) => s.clone(),
                _ => render_expr(head),
            };
            // canonical CALL syntax — a rendered suggestion must parse as
            // written (r48: the space-form `cap at:end` steered a fixer into
            // the cheatsheet to repair the spelling).
            let mut args: Vec<String> = pos.iter().map(render_expr).collect();
            args.extend(named.iter().map(|(k, v)| format!("{k}:{}", render_expr(v))));
            let s = if args.is_empty() { h } else { format!("{h}({})", args.join(", ")) };
            if s.is_empty() { "…".into() } else { s }
        }
        _ => "…".into(),
    }
}

/// An expression for a message: its source form, or what kind of thing it is.
pub(crate) fn phrase(e: &Expr) -> String {
    let kind = match &e.kind {
        ExprKind::List(_) => "a list `[…]`",
        ExprKind::Closure { .. } => "a block `{ … }`",
        ExprKind::Range(..) => "a range `a..b`",
        ExprKind::Str(_) => "a text",
        ExprKind::Sort(s) => return format!("the sort `{s}`"),
        ExprKind::Pipe(..) => "a pipe `… |> …`",
        _ => {
            let source = render_expr(e);
            return if source == "…" { "this expression".into() } else { format!("`{source}`") };
        }
    };
    kind.into()
}

/// Format a folded numeric like the reference's `repr(float)` — an integral
/// value keeps a trailing `.0` (Rust `{:?}` matches Python `repr` here).
fn fmt_num(v: f64) -> String {
    format!("{v:?}")
}

/// A range endpoint (`Option<f64>`) rendered like Python `str(...)` — `"None"`
/// for a non-constant endpoint, else the `repr(float)` form. Used by the I-COUPLE
/// domain fingerprint.
fn opt_num(v: Option<f64>) -> String {
    v.map_or_else(|| "None".into(), fmt_num)
}

/// `_shape_sig` (checker.py 1824): a structural fingerprint of a part's RHS that
/// KEEPS operator/primitive heads but ABSTRACTS numbers/vectors/names — so
/// `box … |> move (−a)` and `box … |> move (a)` (a mirrored pair) share a
/// signature. Unlike [`exact_sig`] (which keeps numbers/names). The reference
/// signs a Call by `head` + positional args only (named/clause args ignored); a
/// clause-wrapped call — the reference's folded `A.Call` — is peeled to its base.
fn shape_sig(n: &Expr) -> String {
    match &n.kind {
        ExprKind::Num(_) => "#".into(),
        ExprKind::Name(_) => "v".into(),
        ExprKind::Vec(_) => "vec".into(),
        ExprKind::List(items) => {
            format!("[{}]", items.iter().map(shape_sig).collect::<Vec<_>>().join(","))
        }
        ExprKind::Call { head, pos, .. } => {
            let h = match &head.kind {
                ExprKind::Name(s) => s.clone(),
                _ => shape_sig(head),
            };
            format!("{h}({})", pos.iter().map(shape_sig).collect::<Vec<_>>().join(","))
        }
        ExprKind::Pipe(l, r) => format!("{}|>{}", shape_sig(l), shape_sig(r)),
        ExprKind::Bin(op, l, r) => format!("({}{op}{})", shape_sig(l), shape_sig(r)),
        ExprKind::Unary(op, x) => format!("{op}{}", shape_sig(x)),
        ExprKind::At(b, _) => format!("{}@", shape_sig(b)),
        ExprKind::Subscript(b, _) => format!("{}[]", shape_sig(b)),
        ExprKind::Field(b, _) => format!("{}.f", shape_sig(b)),
        // The reference folds a call's clauses into the one `A.Call` (which
        // `_shape_sig` signs by head+pos, ignoring clause_expr) — peel to the base.
        ExprKind::Clause { head, .. } => shape_sig(head),
        // remaining variants: the reference's `type(n).__name__` default — a stable
        // per-variant tag (structurally identical nodes still agree).
        ExprKind::Range(..) => "Range".into(),
        ExprKind::Str(_) => "Str".into(),
        ExprKind::Sort(_) => "Sort".into(),
        ExprKind::Empty(_) => "Empty".into(),
        ExprKind::Closure { .. } => "Closure".into(),
    }
}

/// `_exact_sig` (checker.py 1655): a structural fingerprint that KEEPS numbers
/// and names (unlike `_shape_sig`, which abstracts them). Two subtrees sign
/// identically iff they are structurally identical. Nodes the reference leaves
/// unhandled fall through to a stable variant tag (matching its
/// `type(n).__name__` default); `Expr::Clause` — the reference's inlined
/// `clause_expr` — is signed structurally so a clause still distinguishes.
fn exact_sig(n: &Expr) -> String {
    match &n.kind {
        ExprKind::Num(s) => const_num(s).map_or_else(|| s.clone(), fmt_num),
        ExprKind::Name(id) => id.clone(),
        ExprKind::Vec(items) => {
            format!("({})", items.iter().map(exact_sig).collect::<Vec<_>>().join(","))
        }
        ExprKind::List(items) => {
            format!("[{}]", items.iter().map(exact_sig).collect::<Vec<_>>().join(","))
        }
        ExprKind::Call { head, pos, named } => {
            let h = match &head.kind {
                ExprKind::Name(s) => s.clone(),
                // `_sig` of an application: the length of the text gates I-LET
                _ => format!("@apply({}", exact_sig(head)),
            };
            let mut nv: Vec<String> =
                named.iter().map(|(k, v)| format!("{k}:{}", exact_sig(v))).collect();
            nv.sort();
            format!(
                "{h}({}|{})",
                pos.iter().map(exact_sig).collect::<Vec<_>>().join(","),
                nv.join(",")
            )
        }
        ExprKind::Clause { word, head, arg } => {
            format!("{}⟨{word}={}⟩", exact_sig(head), exact_sig(arg))
        }
        ExprKind::Pipe(l, r) => format!("{}|>{}", exact_sig(l), exact_sig(r)),
        ExprKind::Bin(op, l, r) => format!("({}{op}{})", exact_sig(l), exact_sig(r)),
        ExprKind::Unary(op, x) => format!("{op}{}", exact_sig(x)),
        ExprKind::Field(b, name) => format!("{}.{name}", exact_sig(b)),
        ExprKind::Subscript(b, i) => format!("{}[{}]", exact_sig(b), exact_sig(i)),
        ExprKind::At(b, c) => format!("{}@{}", exact_sig(b), exact_sig(c)),
        ExprKind::Range(..) => "Range".into(),
        ExprKind::Str(_) => "Str".into(),
        ExprKind::Sort(_) => "Sort".into(),
        ExprKind::Empty(_) => "Empty".into(),
        ExprKind::Closure { .. } => "Closure".into(),
    }
}

/// `checker._sig(n, lits)` — the HOLE signature. Every numeric literal AND every
/// leaf name renders as `#`, with its value pushed to `lits` in render order, so two
/// bodies that differ only in their constants share a signature and `lits` says WHICH
/// ones differ (see I-FN). Both erasures are load-bearing: a stage's constants may be
/// written inline OR bound to a per-stage `let`, and only holing names catches the
/// latter. `on`/`from` clause ARGS stay exact — `planar on base` and `planar on rotor`
/// are different mounts, not one body with a hole in it.
fn hole_sig(n: &Expr, lits: &mut Vec<String>) -> String {
    match &n.kind {
        ExprKind::Num(s) => {
            lits.push(format!("num:{}", const_num(s).map_or_else(|| s.clone(), fmt_num)));
            "#".into()
        }
        ExprKind::Name(id) => {
            lits.push(format!("ref:{id}"));
            "#".into()
        }
        ExprKind::Vec(items) => format!(
            "({})",
            items.iter().map(|x| hole_sig(x, lits)).collect::<Vec<_>>().join(",")
        ),
        ExprKind::List(items) => format!(
            "[{}]",
            items.iter().map(|x| hole_sig(x, lits)).collect::<Vec<_>>().join(",")
        ),
        ExprKind::Call { head, pos, named } => {
            let h = match &head.kind {
                ExprKind::Name(s) => s.clone(),
                _ => hole_sig(head, lits),
            };
            // named args sort by KEY, and the holes must be collected in that same
            // order on every member or the columns would not line up across parts.
            let mut keys: Vec<&(String, Expr)> = named.iter().collect();
            keys.sort_by(|a, b| a.0.cmp(&b.0));
            let ps = pos.iter().map(|p| hole_sig(p, lits)).collect::<Vec<_>>().join(",");
            let nv = keys
                .iter()
                .map(|(k, v)| format!("{k}:{}", hole_sig(v, lits)))
                .collect::<Vec<_>>()
                .join(",");
            format!("{h}({ps}|{nv})")
        }
        ExprKind::Clause { word, head, arg } => {
            format!("{}⟨{word}={}⟩", hole_sig(head, lits), exact_sig(arg))
        }
        ExprKind::Pipe(l, r) => format!("{}|>{}", hole_sig(l, lits), hole_sig(r, lits)),
        ExprKind::Bin(op, l, r) => {
            format!("({}{op}{})", hole_sig(l, lits), hole_sig(r, lits))
        }
        ExprKind::Unary(op, x) => format!("{op}{}", hole_sig(x, lits)),
        ExprKind::Field(b, name) => format!("{}.{name}", hole_sig(b, lits)),
        ExprKind::Subscript(b, i) => {
            format!("{}[{}]", hole_sig(b, lits), hole_sig(i, lits))
        }
        ExprKind::At(b, c) => format!("{}@{}", hole_sig(b, lits), hole_sig(c, lits)),
        ExprKind::Range(..) => "Range".into(),
        ExprKind::Str(_) => "Str".into(),
        ExprKind::Sort(_) => "Sort".into(),
        ExprKind::Empty(_) => "Empty".into(),
        ExprKind::Closure { .. } => "Closure".into(),
    }
}

/// Every call head under `n`, in no particular order (`checker._call_walk`). The
/// COUNT is a proxy for "is there a body here at all" — one call is a primitive with
/// arguments — and the SET says whether the body already calls a user `fn`.
fn call_heads_of(n: &Expr, out: &mut Vec<String>) {
    if let ExprKind::Call { head, pos, named } = &n.kind {
        if let ExprKind::Name(h) = &head.kind {
            out.push(h.clone());
        }
        call_heads_of(head, out);
        for p in pos {
            call_heads_of(p, out);
        }
        for (_, v) in named {
            call_heads_of(v, out);
        }
        return;
    }
    match &n.kind {
        ExprKind::Vec(items) | ExprKind::List(items) => {
            for x in items {
                call_heads_of(x, out);
            }
        }
        ExprKind::Clause { head, arg, .. } => {
            call_heads_of(head, out);
            call_heads_of(arg, out);
        }
        ExprKind::Pipe(l, r) | ExprKind::Bin(_, l, r) => {
            call_heads_of(l, out);
            call_heads_of(r, out);
        }
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => call_heads_of(x, out),
        ExprKind::Subscript(a, b) | ExprKind::At(a, b) => {
            call_heads_of(a, out);
            call_heads_of(b, out);
        }
        _ => {}
    }
}

/// The character-wise common prefix of `names` (`os.path.commonprefix`, which despite
/// the module is not path-aware).
fn common_prefix(names: &[&str]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut end = first.len();
    for n in &names[1..] {
        end = end.min(
            first
                .char_indices()
                .zip(n.char_indices())
                .take_while(|((_, a), (_, b))| a == b)
                .last()
                .map_or(0, |((i, c), _)| i + c.len_utf8()),
        );
    }
    first[..end].to_string()
}

/// The calls on the right of a pipe (`checker._piped_calls`): their subject is not in `pos`.
fn piped_calls(e: &Expr, out: &mut Vec<*const Expr>) {
    if let ExprKind::Pipe(_, right) = &e.kind {
        let mut call: &Expr = right;
        while let ExprKind::Clause { head, .. } = &call.kind {
            call = head;
        }
        out.push(call);
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for c in kids {
        piped_calls(c, out);
    }
}

/// `checker._first_geom_use` — the first call head through which a tainted value
/// reaches a GEOMETRY argument (a `_GEOM_PRIM_HEADS` positional, or what
/// `vocab.builds_mesh` says), scanning the value expressions of
/// every `let`/`part`/`anchor`/`surface` plus every coupled joint DOF. `None` if
/// the channel only ever feeds transforms. The returned head borrows from `body`.
/// Does `body` rebind `name` as a `fn`? The AST half of DECLARED-WINS
/// (`Checker::head_shadowed`), split out as a free fn so the static scans that take a
/// body without a `&self` share the ONE definition rather than re-deriving it.
fn head_shadowed_in(body: &[Stmt], name: &str) -> bool {
    body.iter()
        .any(|s| matches!(&s.kind, StmtKind::Fn { name: n, .. } if n == name))
}

/// The settings of the `fracture(…)` of a `break`, which has no solid in it.
pub(crate) fn cracks_of_a_break(e: &Expr) -> Option<&[(String, Expr)]> {
    match &e.kind {
        ExprKind::Call { head, pos, named }
            if pos.is_empty() && matches!(&head.kind, ExprKind::Name(h) if h == "fracture") => Some(named),
        ExprKind::Name(h) if h == "fracture" => Some(&[]),
        _ => None,
    }
}

/// The expressions of a shape body that can hold a material: its `let`s and its finishes.
fn material_roots(body: &[Stmt]) -> Vec<&Expr> {
    body.iter()
        .flat_map(|s| match &s.kind {
            StmtKind::Let { value, .. } => [Some(value), None],
            StmtKind::Finish { material, inside, .. } => [material.as_ref(), inside.as_ref()],
            StmtKind::Relief { material, .. } => [material.as_ref(), None],
            _ => [None, None],
        })
        .flatten()
        .collect()
}

/// Does an animated value reach the `density:` of a `material(…)`? No export animates a weight.
fn anim_reaches_density(body: &[Stmt], tainted: &HashSet<String>) -> bool {
    let mut calls = Vec::new();
    for root in material_roots(body) {
        walk_calls(root, &mut calls);
    }
    calls.iter().any(|c| match &c.kind {
        ExprKind::Call { head, named, .. } => {
            matches!(&head.kind, ExprKind::Name(h) if h == "material")
                && named.iter().any(|(k, v)| k == "density" && refs_any(v, tainted))
        }
        _ => false,
    })
}

/// `checker.py::_check_anim_texture` — true if a tainted name reaches an
/// argument of a `texture(...)` leaf in a `let`, a `finish … with:` or a relief
/// `with:`. No realizer animates a texture leaf (Blender does not keyframe one;
/// the GLB writer animates only emission, emission strength and the flow
/// offset), so before this lint the channel checked clean and every export
/// froze the leaf (the texture-sort plan, step 0 and §7).
fn anim_reaches_texture(body: &[Stmt], tainted: &HashSet<String>) -> Option<String> {
    const HEADS: &[&str] = &["texture", "pattern", "mix", "smoothstep", "clamp", "remap"];
    let roots = material_roots(body);
    let head_of = |call: &Expr| match &call.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(h) if HEADS.contains(&h.as_str()) => Some(h.clone()),
            _ => None,
        },
        _ => None,
    };
    for root in &roots {
        let mut calls = Vec::new();
        walk_calls(root, &mut calls);
        for call in calls {
            let ExprKind::Call { pos, named, .. } = &call.kind else {
                continue;
            };
            if let Some(h) = head_of(call) {
                if pos
                    .iter()
                    .chain(named.iter().map(|(_, v)| v))
                    .any(|a| refs_any(a, tainted))
                {
                    let noun = if h == "texture" { "leaf" } else { "texture" };
                    return Some(format!("a `{h}(...)` {noun}"));
                }
            }
        }
    }
    // The lifted `*`, `+`, `-` (plan step 2): `k * t` with an animated `k` and a
    // texture `t`. A side is a texture when it holds a texture head, or names a
    // `let` of this body that does (the closure over the `let`s).
    let has_head = |e: &Expr| {
        let mut calls = Vec::new();
        walk_calls(e, &mut calls);
        calls.iter().any(|c| head_of(c).is_some())
    };
    let lets: Vec<(&String, &Expr)> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. } => Some((name, value)),
            _ => None,
        })
        .collect();
    let mut texnames: HashSet<String> = HashSet::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (name, ex) in &lets {
            if !texnames.contains(*name) && (has_head(ex) || refs_any(ex, &texnames)) {
                texnames.insert((*name).clone());
                changed = true;
            }
        }
    }
    let texish = |e: &Expr| has_head(e) || refs_any(e, &texnames);
    fn bins<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        if matches!(&e.kind, ExprKind::Bin(..)) {
            out.push(e);
        }
        let mut kids = Vec::new();
        expr_children(e, &mut kids);
        for c in kids {
            bins(c, out);
        }
    }
    for root in &roots {
        let mut found = Vec::new();
        bins(root, &mut found);
        for b in found {
            if let ExprKind::Bin(op, l, r) = &b.kind {
                if matches!(op.as_str(), "+" | "-" | "*")
                    && (texish(l) || texish(r))
                    && refs_any(b, tainted)
                {
                    return Some(format!("a texture `{op}`"));
                }
            }
        }
    }
    None
}

fn first_geom_use<'a>(
    body: &'a [Stmt],
    tainted: &HashSet<String>,
    shadowed: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    let mut roots: Vec<&Expr> = Vec::new();
    for s in body {
        match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Named { value, .. } => roots.push(value),
            StmtKind::Joint { dof: Some(Dof::Coupled { expr, .. }), .. } => roots.push(expr),
            _ => {}
        }
    }
    for &root in &roots {
        let mut calls = Vec::new();
        walk_calls(root, &mut calls);
        let mut piped = Vec::new();
        piped_calls(root, &mut piped);
        let mut flat = Vec::new();
        flat_reshapes(body, root, &shadowed, &mut flat);
        for call in calls {
            if flat.contains(&std::ptr::from_ref(call)) {
                continue;
            }
            let ExprKind::Call { head, pos, named } = &call.kind else {
                continue;
            };
            // a non-`Name` head reads as "" (matches no built-in head), but the
            // count labels still apply — faithful to the Python `call.head` string
            // field being falsy, not absent.
            let head_s: &str = match &head.kind {
                ExprKind::Name(s) => s.as_str(),
                _ => "",
            };
            let mut geom: Vec<&Expr> = Vec::new();
            // a head of the file: only its counts are known
            let own = shadowed(head_s);
            for (label, v) in named {
                let moves = !own && resizes_named(head_s, label);
                if builds_mesh_named(if own { "" } else { head_s }, label) && !moves {
                    geom.push(v);
                }
            }
            let shift = usize::from(piped.contains(&std::ptr::from_ref(call)));
            if own {
                // its operands are its own
            } else if GEOM_PRIM_HEADS.contains(&head_s) {
                let sizes = |i: &usize| resizes_operand(head_s, i + shift);
                geom.extend((0..pos.len()).filter(|i| !sizes(i)).map(|i| &pos[i]));
            } else {
                geom.extend(
                    (pos.iter().enumerate())
                        .filter(|(i, _)| {
                            builds_mesh_operand(head_s, i + shift)
                                && !resizes_operand(head_s, i + shift)
                        })
                        .map(|(_, p)| p),
                );
            }
            if geom.iter().any(|g| refs_any(g, tainted)) {
                return Some(head_s);
            }
        }
    }
    first_rebuild(body, &roots, tainted, &shadowed)
}

/// The name of the head of the call `e`.
fn plain_head(e: &Expr) -> Option<&str> {
    let ExprKind::Call { head, .. } = &e.kind else { return None };
    let ExprKind::Name(h) = &head.kind else { return None };
    Some(h)
}

/// `checker._is_flat`: is `e` a flat region, as its source shows it?
fn is_flat(body: &[Stmt], e: &Expr, shadowed: &dyn Fn(&str) -> bool, seen: &[&str]) -> bool {
    match &e.kind {
        ExprKind::Pipe(left, right) => {
            plain_head(right).is_some_and(|h| {
                (PLACE_HEADS.contains(&h) || RESHAPES_FLAT.contains(&h)) && !shadowed(h)
            }) && is_flat(body, left, shadowed, seen)
        }
        ExprKind::Call { pos, .. } => plain_head(e).is_some_and(|h| {
            !shadowed(h)
                && (RESIZES_FLAT.contains(&h)
                    || RESHAPES_FLAT.contains(&h)
                        && pos.first().is_some_and(|p| is_flat(body, p, shadowed, seen)))
        }),
        ExprKind::Name(id) if !seen.contains(&id.as_str()) => body.iter().any(|s| match &s.kind {
            StmtKind::Let { name, value, .. }
            | StmtKind::Named { tag: NamedTag::Surface, name, value, .. } => {
                name == id && is_flat(body, value, shadowed, &[seen, &[id.as_str()]].concat())
            }
            _ => false,
        }),
        _ => false,
    }
}

/// `checker._flat_reshapes`: the `round`, `bevel` and `offset` calls over a flat region.
fn flat_reshapes(
    body: &[Stmt],
    e: &Expr,
    shadowed: &dyn Fn(&str) -> bool,
    out: &mut Vec<*const Expr>,
) {
    let ours = |c: &Expr| plain_head(c).is_some_and(|h| RESHAPES_FLAT.contains(&h));
    let call = match &e.kind {
        ExprKind::Pipe(_, right) => &**right,
        _ => e,
    };
    if ours(call) && is_flat(body, e, shadowed, &[]) {
        out.push(call);
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    for k in kids {
        flat_reshapes(body, k, shadowed, out);
    }
}

/// `checker._first_rebuild`: the first operation that makes other triangles when a shape under
/// it moves or changes its size. `resized` holds the names of such shapes.
fn first_rebuild<'a>(
    body: &'a [Stmt],
    roots: &[&'a Expr],
    tainted: &HashSet<String>,
    shadowed: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    let moves = |e: &Expr, resized: &HashSet<String>| {
        let mut calls = Vec::new();
        walk_calls(e, &mut calls);
        refs_any(e, resized)
            || calls.iter().any(|c| {
                let ExprKind::Call { head, pos, named } = &c.kind else { return false };
                let ExprKind::Name(h) = &head.kind else { return false };
                [RESIZES, RESHAPES_FLAT, PLACE_HEADS].iter().any(|t| t.contains(&h.as_str()))
                    && !shadowed(h)
                    && pos.iter().chain(named.iter().map(|(_, v)| v)).any(|a| refs_any(a, tainted))
            })
    };
    let mut resized: HashSet<String> = HashSet::new();
    loop {
        let more: Vec<String> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Let { name, value, .. } => Some((name, value)),
                StmtKind::Named { tag: NamedTag::Part | NamedTag::Surface, name, value, .. } => {
                    Some((name, value))
                }
                _ => None,
            })
            .filter(|(name, value)| !resized.contains(*name) && moves(value, &resized))
            .map(|(name, _)| name.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        resized.extend(more);
    }
    let mut flat = Vec::new();
    for r in roots {
        flat_reshapes(body, r, &shadowed, &mut flat);
    }
    let rebuilds = |h: &str, call: &Expr| {
        crate::signatures::rebuilds(h) && !shadowed(h) && !flat.contains(&std::ptr::from_ref(call))
    };
    fn first<'a>(
        e: &'a Expr,
        moves: &dyn Fn(&Expr) -> bool,
        rebuilds: &dyn Fn(&str, &Expr) -> bool,
    ) -> Option<&'a str> {
        let found = match &e.kind {
            ExprKind::Bin(op, ..) => Some(op.as_str()),
            ExprKind::Pipe(_, right) => {
                let mut call: &Expr = right;
                while let ExprKind::Clause { head, .. } = &call.kind {
                    call = head;
                }
                let head = match &call.kind {
                    ExprKind::Call { head, .. } => head,
                    _ => call,
                };
                if let ExprKind::Name(h) = &head.kind { Some(h.as_str()) } else { None }
                    .filter(|h| rebuilds(h, call))
            }
            _ => ref_call_head(e).filter(|h| rebuilds(h, e)),
        };
        if let Some(h) = found.filter(|_| moves(e)) {
            return Some(h);
        }
        let mut kids = Vec::new();
        expr_children(e, &mut kids);
        kids.into_iter().find_map(|k| first(k, moves, rebuilds))
    }
    roots.iter().find_map(|r| first(r, &|e| moves(e, &resized), &rebuilds))
}

/// The reference `Call.head` string of a node, unwrapping the `Expr::Clause`
/// wrappers the Rust AST uses for trailing `of`/`with`/`on`/`along`/… relation
/// clauses. In the Python reference these clauses fold INTO the `Call` node
/// (`Call.blocks` / `Call.clause_expr`), so a `place(fan) of { leaf }` is ONE
/// `place` call whose subtree includes `leaf`; the Rust parser keeps it as a
/// `Clause { head: place-call, arg: { leaf } }`, so the head lives one wrapper
/// down. Peeling the wrappers here recovers the same head — and running
/// [`refs_any`] over the OUTER node then covers the same child set the reference's
/// folded call would (the clause payload included). `None` for a non-call node.
fn ref_call_head(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(h) => Some(h.as_str()),
            _ => None,
        },
        ExprKind::Clause { head, .. } => ref_call_head(head),
        _ => None,
    }
}

/// Is `kind`, a primitive kind of the IR, a flat region?
pub(crate) fn is_flat_kind(kind: &str) -> bool {
    resolve_flat_prim_kind(kind).is_some()
}

/// `vocab.prim_kind` (`vocab.py:207`), restricted to what
/// `check_distributed_mark_diagnostics` needs: the flat `SURFACE_PRIM_KINDS`
/// (`disc`/`quad`/`ngon`/`polygon`/`annulus`/`sector`, `vocab.py:218`) plus their
/// head aliases (`PRIM_HEAD_ALIASES`, `vocab.py:186`: `circle`→`disc`,
/// `rect`/`square`/`plane`→`quad`). `None` for any other head, matching
/// `prim_kind`'s `None` for a head outside `PRIM_TRAITS`.
fn resolve_flat_prim_kind(head: &str) -> Option<&'static str> {
    match head {
        "circle" => Some("disc"),
        "rect" | "square" | "plane" => Some("quad"),
        "disc" => Some("disc"),
        "quad" => Some("quad"),
        "ngon" => Some("ngon"),
        "polygon" => Some("polygon"),
        "annulus" => Some("annulus"),
        "sector" => Some("sector"),
        _ => None,
    }
}

/// `checker._taints_replication` — does a tainted value flow through a replication
/// combinator (`_REPL_HEADS`) in any `let`/`part` value? Faithful to the reference
/// `_walk_calls` + `_refs_any(call, …)`, which tests each REPL-headed call's WHOLE
/// subtree — and in the Python model that subtree absorbs the call's trailing
/// `of`/`with` block (`place(fan) of { leaf }` is one `place` call containing
/// `leaf`). The Rust AST wraps that block in an `Expr::Clause`, so we key off the
/// unwrapped [`ref_call_head`] and run [`refs_any`] over the OUTER (clause) node,
/// recovering the reference's clause-inclusive child set.
fn taints_replication(body: &[Stmt], tainted: &HashSet<String>) -> bool {
    for s in body {
        let value = match &s.kind {
            StmtKind::Let { value, .. } | StmtKind::Named { tag: NamedTag::Part, value, .. } => value,
            _ => continue,
        };
        if node_taints_repl(value, tainted) {
            return true;
        }
    }
    false
}

/// The recursive worker of [`taints_replication`]: a node whose (unwrapped) call
/// head is a `_REPL_HEADS` combinator and whose subtree references a tainted name
/// taints replication; otherwise descend every child.
fn node_taints_repl(e: &Expr, tainted: &HashSet<String>) -> bool {
    if let Some(h) = ref_call_head(e) {
        if REPL_HEADS.contains(&h) && refs_any(e, tainted) {
            return true;
        }
    }
    let mut kids = Vec::new();
    expr_children(e, &mut kids);
    kids.iter().any(|c| node_taints_repl(c, tainted))
}

/// `checker._anim_reaches_output` — does an animated param actually flow into the
/// emitted asset? True if referenced (transitively, via [`ref_closure`]) by any
/// part/anchor/surface expr, a SURVIVING joint's coupled-DOF expr / `of` / `to` /
/// `on`, a non-dead `attach`'s subject / `to` / `by` / `at` / `roll`, or a
/// `finish` material. Dead relations (overridden joints, dead attaches) don't
/// count — the channel that only feeds them animates nothing (W-ANIM-DEAD).
fn anim_reaches_output(body: &[Stmt], name: &str) -> bool {
    let rel = relations::analyze_shape_relations(body);
    // the walk is transitive over `fn` calls: a param that reaches its transform
    // only THROUGH a `fn` body — the factoring the cheatsheet asks for — is live,
    // and reporting it dead punished that factoring (AF-24).
    let fns = fnmap(body);
    let cl = |e: &Expr| ref_closure_thru_fns(body, e, &fns);
    let mut used: HashSet<String> = HashSet::new();
    for (idx, s) in body.iter().enumerate() {
        match &s.kind {
            StmtKind::Named { value, .. } => {
                used.extend(cl(value));
            }
            StmtKind::Joint { name: jn, of, on, to, dof, .. }
                if rel.surviving_joint_names.contains(jn) =>
            {
                if let Some(Dof::Coupled { expr, .. }) = dof {
                    used.extend(cl(expr));
                }
                used.extend(cl(of));
                for e in [to, on].into_iter().flatten() {
                    used.extend(cl(e));
                }
            }
            StmtKind::Attach { subject, to, by, at, roll, .. }
                if !rel.dead_attach.contains(&idx) =>
            {
                used.extend(cl(subject));
                for e in [to, by, at, roll].into_iter().flatten() {
                    used.extend(cl(e));
                }
            }
            StmtKind::Break { fracture, .. } => used.extend(cl(fracture)),
            StmtKind::Finish { material, inside, .. } => {
                for m in [material, inside].into_iter().flatten() {
                    used.extend(cl(m));
                }
            }
            _ => {}
        }
    }
    used.contains(name)
}

/// Euclid gcd over `i128` (matches `math.gcd`: `gcd(0, x) == x`, non-negative).
fn gcd_i128(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// `lcm(a, b) = a / gcd(a, b) * b` over `i128` (matches `math.lcm`; `0` absorbs).
fn lcm_i128(a: i128, b: i128) -> i128 {
    if a == 0 || b == 0 {
        return 0;
    }
    (a.abs() / gcd_i128(a, b)) * b.abs()
}

/// The EXACT rational value of an `f64`, as `(numerator, denominator)` in lowest
/// terms with a positive denominator — the integer pair `Fraction(float)` builds
/// (the denominator is a power of two, before reduction). Non-finite / NaN map to
/// `(0, 1)`; callers here only pass finite positive periods.
fn exact_float_fraction(x: f64) -> (i128, i128) {
    if !x.is_finite() || x == 0.0 {
        return (0, 1);
    }
    let bits = x.to_bits();
    let sign = if bits >> 63 == 1 { -1i128 } else { 1i128 };
    let exponent_field = ((bits >> 52) & 0x7ff) as i64;
    let mantissa_field = (bits & 0xf_ffff_ffff_ffff) as i128;
    // (mantissa, exponent) such that value = mantissa * 2^exponent.
    let (mantissa, exp) = if exponent_field == 0 {
        // subnormal: no implicit leading bit.
        (mantissa_field, -1074i64)
    } else {
        (mantissa_field | (1i128 << 52), exponent_field - 1075)
    };
    let mut num = sign * mantissa;
    let mut den: i128 = 1;
    if exp >= 0 {
        num <<= exp as u32;
    } else {
        den <<= (-exp) as u32;
    }
    let g = gcd_i128(num, den);
    (num / g, den / g)
}

/// CPython's `Fraction(float).limit_denominator(1000)` — the closest rational to
/// `x` with denominator ≤ 1000, returned as reduced `(numerator, denominator)`.
/// Ported faithfully (exact-float fraction → continued-fraction convergents →
/// CPython's tie-break) so it can never diverge from the reference on adversarial
/// inputs (unlike an approximate denominator scan).
fn limit_denominator_1000(x: f64) -> (i128, i128) {
    const MAX_DEN: i128 = 1000;
    let (num, den) = exact_float_fraction(x);
    if den <= MAX_DEN {
        return (num, den);
    }
    let den_original = den; // the exact-float denominator (self._denominator)
    let (mut p0, mut q0, mut p1, mut q1) = (0i128, 1i128, 1i128, 0i128);
    let (mut n, mut d) = (num, den);
    loop {
        // floor division; periods are positive so n, d stay positive here.
        let a = n.div_euclid(d);
        let q2 = q0 + a * q1;
        if q2 > MAX_DEN {
            break;
        }
        let new_p1 = p0 + a * p1;
        (p0, q0, p1, q1) = (p1, q1, new_p1, q2);
        let new_d = n - a * d;
        (n, d) = (d, new_d);
    }
    let k = (MAX_DEN - q0) / q1;
    // CPython's exact tie-break, comparing the two candidate denominators.
    if 2 * d * (q0 + k * q1) <= den_original {
        (p1, q1)
    } else {
        (p0 + k * p1, q0 + k * q1)
    }
}

/// Mimic Python's `%g` / `{x:g}` for a finite value: ≤6 significant digits,
/// trailing zeros and a trailing `.` stripped, exponential form outside the
/// `-4 <= exp < 6` window. (The diagnostic text is not gate-checked; this is a
/// faithfulness nicety.)
pub(crate) fn pyg(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    if !x.is_finite() {
        return format!("{x}");
    }
    const P: i32 = 6;
    let neg = x < 0.0;
    let a = x.abs();
    // exponent AFTER rounding to P significant digits (matches printf).
    let es = format!("{:.*e}", (P - 1) as usize, a);
    let exp: i32 = es.rsplit('e').next().unwrap().parse().unwrap();
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    let body = if !(-4..P).contains(&exp) {
        let (mant, e) = es.split_once('e').unwrap();
        let ei: i32 = e.parse().unwrap();
        format!("{}e{}{:02}", strip(mant), if ei < 0 { "-" } else { "+" }, ei.abs())
    } else {
        let prec = (P - 1 - exp).max(0) as usize;
        strip(&format!("{a:.prec$}"))
    };
    if neg {
        format!("-{body}")
    } else {
        body
    }
}

/// Parse a `Num` token to a value (`A.Num.val`): a trailing `%` is a percent
/// (÷100), else a plain float. `None` when it isn't a finite literal.
pub(crate) fn const_num(s: &str) -> Option<f64> {
    if let Some(p) = s.strip_suffix('%') {
        return p.parse::<f64>().ok().map(|x| x / 100.0);
    }
    s.parse::<f64>().ok()
}

/// The body of `Sem::const_fold`, which needs no checker.
pub(crate) fn const_expr(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Num(s) => const_num(s),
        ExprKind::Name(id) => const_name_val(id),
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => const_expr(x).map(|v| -v),
        ExprKind::Unary(op, x) if op == "°" => const_expr(x).map(|v| v * (std::f64::consts::PI / 180.0)),
        ExprKind::Unary(op, x) if op == "◌" => const_expr(x).map(|v| v * (2.0 * std::f64::consts::PI)),
        ExprKind::Bin(op, l, r) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            let (a, b) = (const_expr(l)?, const_expr(r)?);
            match op.as_str() {
                "+" => Some(a + b),
                "-" => Some(a - b),
                "*" => Some(a * b),
                "/" if b != 0.0 => Some(a / b),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The constant value of a bare name (`CONSTS` + `BOOLS`), else `None`.
fn const_name_val(id: &str) -> Option<f64> {
    match id {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => CONST_VALS.iter().find(|(n, _)| *n == id).map(|(_, v)| *v),
    }
}
/// In the text of [`Sem::bare_fn`].
const BARE_FN: &str = "so its name alone is no value";

/// The params of a `fn`, and the names of those with a default.
#[derive(Clone)]
struct FnSig {
    params: Vec<(String, Option<String>)>,
    optional: Vec<String>,
}

impl FnSig {
    fn of(params: &[(String, Option<String>)], defaults: &fn_defaults::Defaults) -> FnSig {
        let optional = defaults.iter().map(|(p, _)| p.clone()).collect();
        FnSig { params: params.to_vec(), optional }
    }
}

/// The params of a `fn` or a shape: `(name, annotation)`.
type FnParams = Vec<(String, Option<String>)>;

/// The edges that a surface names (`checker.SURFACE_EDGE_ROLES`).
const SURFACE_EDGE_ROLES: &[&str] = &[
    "left_rail", "right_rail", "start_cap", "end_cap", "rail_a", "rail_b", "side_start",
    "side_end", "seam_start", "seam_end", "rim_0", "rim_1",
];

/// A side or an edge that a surface names.
fn surface_member(name: &str) -> bool {
    name == "front" || name == "back" || SURFACE_EDGE_ROLES.contains(&name)
}

/// `(name, kind)` of the params of a shape.
fn shape_params(body: &[Stmt]) -> FnParams {
    body.iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Param { name, kind, .. } => Some((name.clone(), kind.clone())),
            _ => None,
        })
        .collect()
}

/// The params of a shape body, in order: the positional arguments of its instances.
pub(crate) fn param_names(body: &[Stmt]) -> Vec<&str> {
    body.iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Param { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// The per-param sort category of a primitive (`_PRIM_ARG_SORT`): "num", "vec",
/// or "num|vec". `None` for a primitive with no arg-sort spec.
fn prim_arg_spec(h: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match h {
        "sphere" => Some(&[("radius", "num")]),
        "cube" => Some(&[("size", "num|vec")]),
        "box" => Some(&[("min", "vec"), ("max", "vec")]),
        "cyl" => Some(&[("radius", "num"), ("height", "num")]),
        "cone" => Some(&[("radius_base", "num"), ("height", "num"), ("radius_top", "num")]),
        "prism" => Some(&[("sides", "num"), ("radius", "num"), ("height", "num")]),
        "disc" | "circle" => Some(&[("radius", "num")]),
        "square" => Some(&[("size", "num")]),
        "quad" | "rect" => Some(&[("width", "num"), ("height", "num")]),
        "ngon" => Some(&[("sides", "num"), ("radius", "num")]),
        "annulus" => Some(&[("inner", "num"), ("outer", "num")]),
        "sector" | "arc" => Some(&[("radius", "num"), ("a0", "num"), ("a1", "num")]),
        "extrude" => Some(&[("height", "num")]),
        "revolve" => Some(&[("angle", "num")]),
        "thicken" | "shell" => Some(&[("thickness", "num")]),
        _ => None,
    }
}

/// A literal-spelling classification of a numeric leaf — for I-RATIO (decision
/// 5, DECISIONS.md 2026-07-29): does this leaf have a static SPELLING that
/// could be rewritten to a `%` ratio literal? `Scalar`/`RatioLit` are literal
/// `ExprKind::Num`s (the lexer keeps the `%` suffix as raw text, see
/// `lexer.rs`); `NonLiteral` is anything else (a Name/expr — nothing static to
/// rewrite).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeafLit {
    Scalar,
    RatioLit,
    NonLiteral,
}

fn literal_leaf_kind(e: &Expr) -> LeafLit {
    match &e.kind {
        ExprKind::Num(s) if s.ends_with('%') => LeafLit::RatioLit,
        ExprKind::Num(_) => LeafLit::Scalar,
        _ => LeafLit::NonLiteral,
    }
}

/// `checker.py::_all_literal_scalar_leaves` — flatten a vector/range literal
/// (`ExprKind::Vec` items, a `Range`'s two bounds, recursively — so a grid
/// `spread:(a..b, c..d)` sees all four bounds) down to its scalar LEAVES and
/// classify the whole set: `None` if any leaf isn't a literal number (nothing
/// static to rewrite); else `Some(true)` iff EVERY leaf is a plain scalar (no
/// `%` anywhere) — an all-ratio or MIXED literal set is `Some(false)` (nothing
/// left to improve, or left alone to avoid nagging a half-converted tuple).
fn all_scalar_literal_leaves(e: &Expr) -> Option<bool> {
    fn collect(e: &Expr, leaves: &mut Vec<LeafLit>) {
        match &e.kind {
            ExprKind::Vec(items) => {
                for it in items {
                    collect(it, leaves);
                }
            }
            ExprKind::Range(lo, hi) => {
                collect(lo, leaves);
                collect(hi, leaves);
            }
            _ => leaves.push(literal_leaf_kind(e)),
        }
    }
    let mut leaves = Vec::new();
    collect(e, &mut leaves);
    if leaves.is_empty() || leaves.contains(&LeafLit::NonLiteral) {
        return None;
    }
    Some(leaves.iter().all(|l| *l == LeafLit::Scalar))
}

/// The E-SORT text for a transform of a value that is not geometry (AF-221,
/// `vocab.transform_subject_error`). The checker and the evaluator both raise it.
pub(crate) fn transform_subject_error(h: &str, noun: &str) -> String {
    format!(
        "`{h}` moves a shape, a path, a surface or a frame, not {noun}; move a point with \
         arithmetic: `v + d`"
    )
}


/// The image-format magic-byte signatures for an inline `data:` image URI's MIME
/// (`_inf_texture`, checker.py 4499) — a well-formed base64 payload whose bytes
/// don't start with one of these is a mislabelled / truncated paste (E-ARG).
fn image_magic(mime: &str) -> Option<&'static [&'static [u8]]> {
    match mime {
        "image/png" => Some(&[b"\x89PNG\r\n\x1a\n"]),
        "image/jpeg" => Some(&[b"\xff\xd8\xff"]),
        "image/gif" => Some(&[b"GIF87a", b"GIF89a"]),
        "image/bmp" => Some(&[b"BM"]),
        "image/webp" => Some(&[b"RIFF"]),
        "image/tiff" => Some(&[b"II*\x00", b"MM\x00*"]),
        _ => None,
    }
}

/// Decode standard RFC-4648 base64 (whitespace already stripped) to bytes, or
/// `None` on an invalid length / character / padding — matching Python
/// `base64.b64decode(..., validate=True)` (checker.py 4490). Used only to verify
/// an inline `image:` data URI's payload is well-formed.
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    fn sextet(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            let v = if c == b'=' {
                if i < 4 - pad {
                    return None; // '=' only in the trailing pad
                }
                0
            } else {
                sextet(c)?
            };
            acc = (acc << 6) | v;
        }
        out.push((acc >> 16) as u8);
        if pad < 2 {
            out.push((acc >> 8) as u8);
        }
        if pad < 1 {
            out.push(acc as u8);
        }
    }
    Some(out)
}

/// `vocab.MATH1` — the one-scalar-arg math heads.
const MATH1: &[&str] =
    &["abs", "acos", "asin", "atan", "ceil", "cos", "deg", "floor", "sin", "sqrt", "tan",
      "turns"];
/// `vocab.MATH2` — the two-plus-scalar-arg math heads.
const MATH2: &[&str] = &["atan2", "max", "min", "mod"];

/// A value the rest-environment folder ([`scalar_fold`]) can read off the
/// source. Mirrors the Python folder's `float | bool` union: `Bool` is produced
/// ONLY by a comparison operator — `vocab.BOOLS` (`true`/`false`) fold to the
/// FLOATS 1.0/0.0 (via [`const_name_val`]), never to a `bool`, so a bare `where
/// x` (a number) can never trip W-WHERE-REST (only a `False` comparison can).
#[derive(Clone, Copy)]
pub(crate) enum FoldVal {
    Num(f64),
    Bool(bool),
}

/// A [`FoldVal`] coerced to a number (Python folds `True`/`False` to 1/0 under
/// arithmetic / comparison — `bool` is an `int` there).
fn fold_num(v: FoldVal) -> f64 {
    match v {
        FoldVal::Num(n) => n,
        FoldVal::Bool(b) => {
            if b {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// A [`MATH1`] head applied to one folded scalar; `None` on a domain error
/// (`sqrt`/`asin`/`acos` out of range — a Python `ValueError` → `None`; here the
/// native op yields `NaN`, which we map to `None`).
///
/// TODO(TODO.md): when the args are statically CONSTANT, a domain error is a
/// provable authoring bug and could be a loud diagnostic rather than a silent
/// fold-to-`None`. The silent `None` here stays correct for non-constant args.
fn math1_eval(h: &str, x: f64) -> Option<FoldVal> {
    let r = match h {
        "abs" => x.abs(),
        "acos" => libm::acos(x),
        // `floor`/`ceil` are EXACT on a double, so they take the native op rather
        // than `libm` — nothing to reproduce bit-for-bit (`vocab.MATH1` keeps them
        // on `math` for the same reason). `trunc` is deliberately absent: see the
        // vocab note.
        "ceil" => x.ceil(),
        "asin" => libm::asin(x),
        "atan" => libm::atan(x),
        "cos" => libm::cos(x),
        // `vocab.MATH1['deg']` is math.radians (degrees→radians), NOT the reverse.
        "deg" => x * std::f64::consts::PI / 180.0,
        "floor" => x.floor(),
        "sin" => libm::sin(x),
        "sqrt" => x.sqrt(),
        "tan" => libm::tan(x),
        "turns" => x * std::f64::consts::TAU,
        _ => return None,
    };
    if r.is_nan() {
        None
    } else {
        Some(FoldVal::Num(r))
    }
}

/// `n` arguments of a [`MATH2`] head fold: `min` and `max` read two or more, the others two.
fn folds_two(h: &str, n: usize) -> bool {
    MATH2.contains(&h) && (n == 2 || n > 2 && matches!(h, "min" | "max"))
}

/// A [`MATH2`] head applied to two folded scalars; `None` on `mod` by zero
/// (Python `ZeroDivisionError` → `None`).
fn math2_eval(h: &str, a: f64, b: f64) -> Option<FoldVal> {
    let r = match h {
        "atan2" => libm::atan2(a, b),
        "max" => a.max(b),
        "min" => a.min(b),
        // `vocab.MATH2['mod']` is Python `%` (FLOORED — sign follows the divisor),
        // not `fmod`/`rem_euclid`: a - b*floor(a/b).
        "mod" => {
            if b == 0.0 {
                return None;
            }
            a - b * (a / b).floor()
        }
        _ => return None,
    };
    if r.is_nan() {
        None
    } else {
        Some(FoldVal::Num(r))
    }
}

/// `_scalar_folder`'s inner `fold` (checker.py 2352) — best-effort literal fold
/// at a shape's REST environment (`env` = param defaults, `lets` = `let` bodies,
/// plus constants/BOOLS via [`const_name_val`]) over arithmetic / comparisons /
/// the scalar math fns. `None` where anything isn't statically readable.
/// `seen` guards `let` cycles; recursion clones it (Python `seen | {id}`) so
/// sibling branches stay independent.
pub(crate) fn scalar_fold(
    n: &Expr,
    env: &HashMap<&str, f64>,
    lets: &HashMap<&str, &Expr>,
    seen: &HashSet<&str>,
) -> Option<FoldVal> {
    match &n.kind {
        ExprKind::Num(s) => const_num(s).map(FoldVal::Num),
        ExprKind::Name(id) => {
            let k = id.as_str();
            if let Some(v) = env.get(k) {
                return Some(FoldVal::Num(*v));
            }
            // const_name_val = CONSTS ∪ BOOLS (true→1.0/false→0.0) — Python checks
            // CONSTS then BOOLS, disjoint sets so the merged lookup is equivalent.
            if let Some(v) = const_name_val(k) {
                return Some(FoldVal::Num(v));
            }
            if let Some(e) = lets.get(k) {
                if !seen.contains(k) {
                    let mut s2 = seen.clone();
                    s2.insert(k);
                    return scalar_fold(e, env, lets, &s2);
                }
            }
            None
        }
        // Python's folder handles only `neg` (Rust's parser spells it `-`).
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => {
            Some(FoldVal::Num(-fold_num(scalar_fold(x, env, lets, seen)?)))
        }
        ExprKind::Unary(op, x) if unit_fn(op).is_some() => {
            math1_eval(unit_fn(op)?, fold_num(scalar_fold(x, env, lets, seen)?))
        }
        ExprKind::Bin(op, l, r) => {
            let a = scalar_fold(l, env, lets, seen)?;
            let b = scalar_fold(r, env, lets, seen)?;
            // reject mixing a comparison result with a number (Python's
            // `isinstance(a, bool) != isinstance(b, bool)` guard).
            if matches!(a, FoldVal::Bool(_)) != matches!(b, FoldVal::Bool(_)) {
                return None;
            }
            let (an, bn) = (fold_num(a), fold_num(b));
            match op.as_str() {
                "+" => Some(FoldVal::Num(an + bn)),
                "-" => Some(FoldVal::Num(an - bn)),
                "*" => Some(FoldVal::Num(an * bn)),
                "/" => {
                    if bn == 0.0 {
                        None
                    } else {
                        Some(FoldVal::Num(an / bn))
                    }
                }
                "<" => Some(FoldVal::Bool(an < bn)),
                ">" => Some(FoldVal::Bool(an > bn)),
                "<=" => Some(FoldVal::Bool(an <= bn)),
                ">=" => Some(FoldVal::Bool(an >= bn)),
                "==" => Some(FoldVal::Bool(an == bn)),
                "!=" => Some(FoldVal::Bool(an != bn)),
                // any other op (`..`, `∪`, `and`, …) is not foldable → None.
                _ => None,
            }
        }
        // a bare scalar-math call: `not n.named and not n.blocks` (a Rust `of {…}`
        // block lives in an outer `Expr::Clause`, so a bare `Expr::Call` has none).
        ExprKind::Call { head, pos, named } if named.is_empty() => {
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
            let mut args = Vec::with_capacity(pos.len());
            for a in pos {
                args.push(fold_num(scalar_fold(a, env, lets, seen)?));
            }
            if MATH1.contains(&h.as_str()) && args.len() == 1 {
                math1_eval(h, args[0])
            } else if folds_two(h, args.len()) {
                let mut out = args[0];
                for &b in &args[1..] {
                    out = fold_num(math2_eval(h, out, b)?);
                }
                Some(FoldVal::Num(out))
            } else {
                None
            }
        }
        _ => None,
    }
}
// ---- the EXACT `where` fold (`_scalar_folder(sd, exact=True)`) -------------

use crate::exactnum::{Exact, Num};

/// A value the EXACT folder reads off the source: a value-layer number or a
/// comparison result (the twin of [`FoldVal`]).
#[derive(Clone)]
enum FoldX {
    Num(Num),
    Bool(bool),
}

fn foldx_num(v: FoldX) -> Num {
    match v {
        FoldX::Num(n) => n,
        FoldX::Bool(b) => Num::int(b as i64),
    }
}

/// A numeric literal on the value layer (`exactnum.lit`).
fn lit_x(s: &str) -> Option<Num> {
    Exact::literal(s).ok().map(Num::exact)
}

/// A built-in constant on the value layer (`exactnum.const`, else its f64).
fn const_name_x(id: &str) -> Option<Num> {
    let e = match id {
        "pi" | "π" => Some(Exact::pi()),
        "tau" | "τ" => Some(Exact::tau()),
        "phi" | "φ" => crate::exactnum::sqrt_exact(&Exact::int(5))
            .and_then(|r| r.add(&Exact::one()).ok())
            .and_then(|r| r.div(&Exact::int(2)).ok()),
        // `true` / `false` are `vocab.BOOLS`, the floats 1.0 / 0.0, here too
        _ => None,
    };
    match e {
        Some(e) => Some(Num::exact(e)),
        None => const_name_val(id).map(Num::from),
    }
}

/// `Sem::const_fold` on the value layer (`_const_x`).
fn const_fold_x(e: &Expr) -> Option<Num> {
    match &e.kind {
        ExprKind::Num(s) => lit_x(s),
        ExprKind::Name(id) => const_name_x(id),
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => const_fold_x(x).map(|v| v.neg()),
        ExprKind::Bin(op, l, r) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            let (a, b) = (const_fold_x(l)?, const_fold_x(r)?);
            match op.as_str() {
                "+" => Some(a.add(&b)),
                "-" => Some(a.sub(&b)),
                "*" => Some(a.mul(&b)),
                "/" if !b.is_zero() => Some(a.div(&b)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A finite value-layer result, else `None` (a Python `ValueError` → `None`).
fn finite_x(n: Num) -> Option<FoldX> {
    (!n.f().is_nan()).then_some(FoldX::Num(n))
}

/// A [`MATH1`] head on the value layer (`exactnum.MATH1`).
fn math1_x(h: &str, x: Num) -> Option<FoldX> {
    let ex = x.ex();
    let exact = |e: Option<Exact>| e.map(|e| FoldX::Num(Num::exact(e)));
    let lowered = |x: &Num| match math1_eval(h, x.f()) {
        Some(FoldVal::Num(v)) => Some(FoldX::Num(Num::from(v))),
        _ => None,
    };
    match h {
        "sin" | "cos" | "tan" => {
            let e = ex.and_then(|e| match h {
                "sin" => crate::exactnum::sin_exact(e),
                "cos" => crate::exactnum::cos_exact(e),
                _ => crate::exactnum::tan_exact(e),
            });
            exact(e).or_else(|| lowered(&x))
        }
        "sqrt" => exact(ex.and_then(crate::exactnum::sqrt_exact)).or_else(|| lowered(&x)),
        "deg" => finite_x(crate::exactnum::deg_num(&x)),
        "turns" => finite_x(crate::exactnum::turns_num(&x)),
        "floor" if x.f().is_finite() => finite_x(x.floor()),
        "ceil" if x.f().is_finite() => finite_x(x.ceil()),
        "floor" | "ceil" => None,
        "abs" => finite_x(x.abs()),
        _ => lowered(&x),
    }
}

/// A [`MATH2`] head on the value layer (`exactnum.MATH2`).
fn math2_x(h: &str, a: Num, b: Num) -> Option<FoldX> {
    match h {
        // Python `min` / `max`: the FIRST argument on a tie
        "min" => Some(FoldX::Num(if b.lt(&a) { b } else { a })),
        "max" => Some(FoldX::Num(if b.gt(&a) { b } else { a })),
        "mod" => {
            if b.is_zero() {
                return None;
            }
            if let (Some(x), Some(y)) = (a.ex(), b.ex()) {
                if let Ok(r) = x.rem(y) {
                    return Some(FoldX::Num(Num::exact(r)));
                }
            }
            match math2_eval(h, a.f(), b.f()) {
                Some(FoldVal::Num(v)) => Some(FoldX::Num(Num::from(v))),
                _ => None,
            }
        }
        _ => match math2_eval(h, a.f(), b.f()) {
            Some(FoldVal::Num(v)) => Some(FoldX::Num(Num::from(v))),
            _ => None,
        },
    }
}

/// Why a call of `shape` cannot hold: a constant argument outside the kind or the domain of
/// its param, or a `where` that is false at the arguments (`_check_shape_values`, AF-31).
/// The build asks the same of a computed argument (`compile::param_refusal`).
fn shape_values_fault(
    shape: &str,
    body: &[Stmt],
    pos: &[Expr],
    named: &[(String, Expr)],
) -> Option<String> {
    use crate::param_domain::{fault, param_text, where_reads, where_text, Bounds};
    let mut env: HashMap<&str, Num> = HashMap::new();
    let mut given: Vec<(&str, Option<&str>, Option<&Domain>, Num)> = Vec::new();
    let mut lets: HashMap<&str, &Expr> = HashMap::new();
    let mut i = 0;
    for st in body {
        match &st.kind {
            StmtKind::Param { name, kind, domain, default } => {
                let asked = named.iter().find(|(n, _)| n == name).map(|(_, e)| e).or_else(|| pos.get(i));
                i += 1;
                let Some(v) = asked.or(default.as_ref()).and_then(const_fold_x) else { continue };
                if asked.is_some() {
                    given.push((name, kind.as_deref(), domain.as_ref(), v.clone()));
                }
                env.insert(name, v);
            }
            StmtKind::Let { name, value, .. } => {
                lets.insert(name, value);
            }
            _ => {}
        }
    }
    if given.is_empty() {
        return None;
    }
    let fold = |e: &Expr| scalar_fold_x(e, &env, &lets, &HashSet::new());
    let number = |e: &Expr| match fold(e) {
        Some(FoldX::Num(n)) => Some(n.f()),
        _ => None,
    };
    for (name, kind, domain, v) in &given {
        let bounds = match domain {
            Some(Domain::Range(e)) => {
                let written = match &e.kind {
                    ExprKind::Name(n) => lets.get(n.as_str()).copied().unwrap_or(e),
                    _ => e,
                };
                match &written.kind {
                    ExprKind::Range(lo, hi) => match (number(lo), number(hi)) {
                        (Some(lo), Some(hi)) => Bounds::Range(lo, hi),
                        _ => Bounds::Free,
                    },
                    _ => Bounds::Free,
                }
            }
            Some(Domain::Choice(items)) => {
                let all: Option<Vec<f64>> = items.iter().map(number).collect();
                all.map_or(Bounds::Free, Bounds::Choice)
            }
            None => Bounds::Free,
        };
        if let Some(why) = fault(*kind, &bounds, v.f()) {
            return Some(param_text(shape, name, v.f(), &why));
        }
    }
    body.iter().find_map(|st| {
        let StmtKind::Where(e) = &st.kind else { return None };
        if !matches!(fold(e), Some(FoldX::Bool(false))) {
            return None;
        }
        let names = where_reads(body, e).into_iter();
        let at: Vec<(&str, f64)> = names.filter_map(|n| Some((n, env.get(n)?.f()))).collect();
        Some(where_text(shape, &at))
    })
}

/// [`scalar_fold`] on the value layer: the twin of the Python folder with
/// `exact=True`. Literals, constants, arithmetic, comparisons and the math
/// fns are the evaluator's, so W-WHERE-REST decides a tie as the evaluator
/// does (`W-ZFIGHT` Part 2).
fn scalar_fold_x(
    n: &Expr,
    env: &HashMap<&str, Num>,
    lets: &HashMap<&str, &Expr>,
    seen: &HashSet<&str>,
) -> Option<FoldX> {
    match &n.kind {
        ExprKind::Num(s) => lit_x(s).map(FoldX::Num),
        ExprKind::Name(id) => {
            let k = id.as_str();
            if let Some(v) = env.get(k) {
                return Some(FoldX::Num(v.clone()));
            }
            if let Some(v) = const_name_x(k) {
                return Some(FoldX::Num(v));
            }
            if let Some(e) = lets.get(k) {
                if !seen.contains(k) {
                    let mut s2 = seen.clone();
                    s2.insert(k);
                    return scalar_fold_x(e, env, lets, &s2);
                }
            }
            None
        }
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => {
            Some(FoldX::Num(foldx_num(scalar_fold_x(x, env, lets, seen)?).neg()))
        }
        ExprKind::Unary(op, x) if unit_fn(op).is_some() => {
            math1_x(unit_fn(op)?, foldx_num(scalar_fold_x(x, env, lets, seen)?))
        }
        ExprKind::Bin(op, l, r) => {
            let a = scalar_fold_x(l, env, lets, seen)?;
            let b = scalar_fold_x(r, env, lets, seen)?;
            if matches!(a, FoldX::Bool(_)) != matches!(b, FoldX::Bool(_)) {
                return None;
            }
            let (an, bn) = (foldx_num(a), foldx_num(b));
            let ord = || an.cmp_num(&bn);
            use std::cmp::Ordering::{Equal, Greater, Less};
            match op.as_str() {
                "+" => Some(FoldX::Num(an.add(&bn))),
                "-" => Some(FoldX::Num(an.sub(&bn))),
                "*" => Some(FoldX::Num(an.mul(&bn))),
                "/" => (!bn.is_zero()).then(|| FoldX::Num(an.div(&bn))),
                "<" => Some(FoldX::Bool(ord() == Some(Less))),
                ">" => Some(FoldX::Bool(ord() == Some(Greater))),
                "<=" => Some(FoldX::Bool(matches!(ord(), Some(Less | Equal)))),
                ">=" => Some(FoldX::Bool(matches!(ord(), Some(Greater | Equal)))),
                "==" => Some(FoldX::Bool(ord() == Some(Equal))),
                "!=" => Some(FoldX::Bool(ord() != Some(Equal))),
                _ => None,
            }
        }
        ExprKind::Call { head, pos, named } if named.is_empty() => {
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
            let mut args = Vec::with_capacity(pos.len());
            for a in pos {
                args.push(foldx_num(scalar_fold_x(a, env, lets, seen)?));
            }
            if MATH1.contains(&h.as_str()) && args.len() == 1 {
                math1_x(h, args.pop()?)
            } else if folds_two(h, args.len()) {
                let mut args = args.into_iter();
                let mut out = args.next()?;
                for b in args {
                    out = foldx_num(math2_x(h, out, b)?);
                }
                Some(FoldX::Num(out))
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---- I-TRAVEL-SEG static geometry (checker.py 2414-2641, pathmath.py) ----

/// `_fold_v3` (checker.py 2414) — a literal 3-vector `(x, y, z)` folded to floats,
/// else `None`. Every component must fold to a genuine NUMBER (a comparison-`Bool`
/// is rejected, mirroring the reference's `not isinstance(x, bool)` guard).
pub(crate) fn fold_v3(n: &Expr, env: &HashMap<&str, f64>, lets: &HashMap<&str, &Expr>) -> Option<[f64; 3]> {
    let ExprKind::Vec(items) = &n.kind else {
        return None;
    };
    if items.len() != 3 {
        return None;
    }
    let mut out = [0.0f64; 3];
    for (k, it) in items.iter().enumerate() {
        match scalar_fold(it, env, lets, &HashSet::new()) {
            Some(FoldVal::Num(x)) => out[k] = x,
            _ => return None,
        }
    }
    Some(out)
}

/// `_AABB_ROT` (checker.py 2424): the pipe heads whose effect on an AABB the
/// static folder can apply, mapped to their rotation axis (0=x, 1=y, 2=z).
fn aabb_rot_axis(h: &str) -> Option<usize> {
    match h {
        "rotx" => Some(0),
        "roty" => Some(1),
        "rotz" => Some(2),
        _ => None,
    }
}

/// `_static_aabb` (checker.py 2426) — the literal axis-aligned bounding box of a
/// part expression, or `None` where anything is not statically readable
/// (conservative-silent: a lint built on this must NEVER guess). Handles the
/// literal prims, `∪`, and pipe chains of `move` / `rotx|roty|rotz` / `bevel`;
/// resolves `let`/`part` names against the shape body. Returns `(min, max)`.
pub(crate) fn static_aabb(
    body: &[Stmt],
    node: &Expr,
    env: &HashMap<&str, f64>,
    lets: &HashMap<&str, &Expr>,
    depth: u32,
) -> Option<([f64; 3], [f64; 3])> {
    if depth > 24 {
        return None;
    }
    match &node.kind {
        ExprKind::Pipe(left, right) => {
            let (lo, hi) = static_aabb(body, left, env, lets, depth + 1)?;
            // the pipe head: a `Call { head: Name }` or a bare `Name`.
            let (head, rpos): (&str, &[Expr]) = match &right.kind {
                ExprKind::Call { head, pos, .. } => match &head.kind {
                    ExprKind::Name(h) => (h.as_str(), pos.as_slice()),
                    _ => return None,
                },
                ExprKind::Name(h) => (h.as_str(), &[]),
                _ => return None,
            };
            if head == "bevel" {
                // bevel never grows the box.
                return Some((lo, hi));
            }
            if head == "move" && !rpos.is_empty() {
                let d = fold_v3(&rpos[0], env, lets)?;
                return Some((
                    [lo[0] + d[0], lo[1] + d[1], lo[2] + d[2]],
                    [hi[0] + d[0], hi[1] + d[1], hi[2] + d[2]],
                ));
            }
            if let (Some(ax), false) = (aabb_rot_axis(head), rpos.is_empty()) {
                // the rotation angle must fold to a genuine number (not a Bool).
                let a = match scalar_fold(&rpos[0], env, lets, &HashSet::new()) {
                    Some(FoldVal::Num(a)) => a,
                    _ => return None,
                };
                let (ca, sa) = (libm::cos(a), libm::sin(a));
                let corners = [
                    [lo[0], lo[1], lo[2]], [lo[0], lo[1], hi[2]],
                    [lo[0], hi[1], lo[2]], [lo[0], hi[1], hi[2]],
                    [hi[0], lo[1], lo[2]], [hi[0], lo[1], hi[2]],
                    [hi[0], hi[1], lo[2]], [hi[0], hi[1], hi[2]],
                ];
                let mut rmin = [f64::INFINITY; 3];
                let mut rmax = [f64::NEG_INFINITY; 3];
                for c in corners {
                    let (x, y, z) = (c[0], c[1], c[2]);
                    let p = match ax {
                        0 => [x, y * ca - z * sa, y * sa + z * ca],
                        1 => [x * ca + z * sa, y, -x * sa + z * ca],
                        _ => [x * ca - y * sa, x * sa + y * ca, z],
                    };
                    for k in 0..3 {
                        rmin[k] = rmin[k].min(p[k]);
                        rmax[k] = rmax[k].max(p[k]);
                    }
                }
                return Some((rmin, rmax));
            }
            None
        }
        ExprKind::Bin(op, left, right) if op == "∪" => {
            let a = static_aabb(body, left, env, lets, depth + 1)?;
            let b = static_aabb(body, right, env, lets, depth + 1)?;
            Some((
                [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
                [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
            ))
        }
        ExprKind::Call { head, pos, named } => {
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
            let h = h.as_str();
            // `parg(i, name)`: a named override, else the i-th positional, folded to
            // a scalar (a Bool coerces to 1.0/0.0, as in the reference arithmetic).
            let parg = |i: usize, name: &str| -> Option<f64> {
                let node = named
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, e)| e)
                    .or_else(|| pos.get(i))?;
                scalar_fold(node, env, lets, &HashSet::new()).map(fold_num)
            };
            match h {
                "box" if pos.len() >= 2 => {
                    let lo = fold_v3(&pos[0], env, lets)?;
                    let hi = fold_v3(&pos[1], env, lets)?;
                    Some((
                        [lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2])],
                        [lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2])],
                    ))
                }
                "cube" => {
                    let size = named.iter().find(|(n, _)| n == "size").map(|(_, e)| e).or(pos.first())?;
                    let v = match fold_v3(size, env, lets) {
                        Some(v) => v,
                        None => [parg(0, "size")?; 3],
                    };
                    Some((v.map(|x| -x / 2.0), v.map(|x| x / 2.0)))
                }
                "cyl" | "prism" => {
                    let i = if h == "prism" { 1 } else { 0 };
                    let r = parg(i, "radius")?;
                    let ht = parg(i + 1, "height")?;
                    Some(([-r, -r, -ht / 2.0], [r, r, ht / 2.0]))
                }
                "cone" => {
                    let r0 = parg(0, "radius_base")?;
                    let ht = parg(1, "height")?;
                    let r1 = parg(2, "radius_top");
                    let r = r0.max(r1.unwrap_or(0.0));
                    Some(([-r, -r, -ht / 2.0], [r, r, ht / 2.0]))
                }
                "sphere" => {
                    let r = parg(0, "radius")?;
                    Some(([-r, -r, -r], [r, r, r]))
                }
                "disc" | "circle" => {
                    let r = parg(0, "radius")?;
                    Some(([-r, -r, 0.0], [r, r, 0.0]))
                }
                "annulus" => {
                    let r = parg(1, "outer")?;
                    Some(([-r, -r, 0.0], [r, r, 0.0]))
                }
                "quad" | "rect" => {
                    let w = parg(0, "width")?;
                    let ht = parg(1, "height").unwrap_or(w);
                    Some(([-w / 2.0, -ht / 2.0, 0.0], [w / 2.0, ht / 2.0, 0.0]))
                }
                _ => None,
            }
        }
        // resolve `let`/`part` names (checker.py 2530: `LetStmt | PartStmt` only —
        // an `anchor`/`surface` binding is NOT a part-geometry source here).
        ExprKind::Name(id) => body.iter().find_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. }
            | StmtKind::Named { tag: NamedTag::Part, name, value }
                if name == id =>
            {
                static_aabb(body, value, env, lets, depth + 1)
            }
            _ => None,
        }),
        _ => None,
    }
}

/// I-TRAVEL-SEG thresholds (checker.py 2540-2542), tuned on the shipped conveyor
/// corpus. `_TSEG_ANGLE` = the tangent turn a rigid piece can hide (10°); a vertex
/// turn ≥ `_TSEG_SHARP` (45°) is a wrap point excluded from the window sums;
/// `_TSEG_FRAC` = the misaligned fraction of the path worth a lint.
const TSEG_ANGLE: f64 = std::f64::consts::PI / 18.0; // radians(10)
const TSEG_SHARP: f64 = std::f64::consts::PI / 4.0; // radians(45)
const TSEG_FRAC: f64 = 1.0 / 3.0;

fn pm_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn pm_norm(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// `pathmath._turn` — the unsigned angle between two segment directions (0 when
/// either is degenerate).
fn pm_turn(u: [f64; 3], v: [f64; 3]) -> f64 {
    let (nu, nv) = (pm_norm(u), pm_norm(v));
    if nu < 1e-12 || nv < 1e-12 {
        return 0.0;
    }
    let d = (u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (nu * nv);
    libm::acos(d.clamp(-1.0, 1.0))
}

/// `pathmath.sustained_turn_fraction` (pathmath.py 90) — the fraction of arc length
/// where the path's tangent turns by more than `angle_thresh` WITHIN a rigid
/// follower of along-extent `window`. Vertex turns ≥ `sharp_thresh` are excluded
/// (wrap points). Returns `(fraction, max_window_turn, path_length)`.
fn pm_sustained_turn_fraction(
    samples: &[[f64; 3]],
    closed: bool,
    window: f64,
    angle_thresh: f64,
    sharp_thresh: f64,
    probes: usize,
) -> (f64, f64, f64) {
    let mut pts: Vec<[f64; 3]> = samples.to_vec();
    if pts.len() < 3 {
        return (0.0, 0.0, 0.0);
    }
    if closed && pm_norm(pm_sub(pts[0], pts[pts.len() - 1])) < 1e-9 {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return (0.0, 0.0, 0.0);
    }
    let mut pos = vec![0.0f64; n];
    let mut path_len = 0.0;
    let seg_end = if closed { n } else { n - 1 };
    for i in 0..seg_end {
        pos[i] = path_len;
        path_len += pm_norm(pm_sub(pts[(i + 1) % n], pts[i]));
    }
    if !closed {
        pos[n - 1] = path_len;
    }
    if path_len < 1e-9 {
        return (0.0, 0.0, 0.0);
    }
    // (arc_pos, smooth turn) per vertex, sharp corners excluded.
    let mut vturns: Vec<(f64, f64)> = Vec::new();
    let (vstart, vend) = if closed { (0, n) } else { (1, n - 1) };
    for i in vstart..vend {
        let u = pm_sub(pts[i], pts[(i + n - 1) % n]);
        let v = pm_sub(pts[(i + 1) % n], pts[i]);
        let t = pm_turn(u, v);
        if t < sharp_thresh {
            vturns.push((pos[i], t));
        }
    }
    let w = window.min(path_len);
    let mut over = 0usize;
    let mut max_turn = 0.0f64;
    for j in 0..probes {
        let c = path_len * j as f64 / probes as f64;
        let mut s = 0.0;
        for &(p, t) in &vturns {
            let mut d = (p - c).abs();
            if closed {
                d = d.min(path_len - d);
            }
            if d <= w / 2.0 {
                s += t;
            }
        }
        if s > max_turn {
            max_turn = s;
        }
        if s > angle_thresh {
            over += 1;
        }
    }
    (over as f64 / probes as f64, max_turn, path_len)
}

/// `TEXTURE_PATTERNS` (checker.py 279): the procedural pattern enum words.
/// Payload facets of the `Texture` sort (texture-sort plan §2.0, §2.5). A facet
/// is internal: no message prints it. No payload facet = UNRESOLVED. `TexTree`
/// marks a value composed by an operation (`mix`). The Python twin is
/// `checker.TEX_SCALAR` / `TEX_COLOUR` / `TEX_TREE`.
const TEX_SCALAR: &str = "TexScalar";
const TEX_COLOUR: &str = "TexColour";
const TEX_TREE: &str = "TexTree";
/// `checker.HAS_INSIDE`: a Material that names the material under it.
const PIECES: &str = "Pieces";
const HAS_INSIDE: &str = "HasInside";
/// `checker.TEX_OPEN`: a Texture that only its annotation gives (AF-292).
const TEX_OPEN: &str = "TexOpen";
const TEXTURE_PATTERNS: &[&str] = &["checker", "grid", "noise", "gradient", "dots", "voronoi", "wave", "rings"];
/// The patterns with bands that `phase:` can move.
const PHASED: &[&str] = &["wave", "rings"];

// ===================== small helpers =====================

/// The binding form recorded for a `part`/`anchor`/`surface` member.
fn named_form(tag: NamedTag) -> Form {
    match tag {
        NamedTag::Part => "part",
        NamedTag::Anchor => "anchor",
        NamedTag::Surface => "surface",
    }
}

/// The declared name a shape-body statement introduces (`""` for a statement
/// that binds nothing, e.g. `attach`/`emit`) — the subject of a binding-name lint.
fn member_name(st: &Stmt) -> &str {
    match &st.kind {
        StmtKind::Param { name, .. }
        | StmtKind::Let { name, .. }
        | StmtKind::Def { name, .. }
        | StmtKind::Fn { name, .. }
        | StmtKind::Named { name, .. }
        | StmtKind::Joint { name, .. } => name,
        _ => "",
    }
}

/// The word for a shape-body statement's declaration in a lint message
/// (`_STMT_KIND`): `part` / `let` / `param` / `fn` / `anchor` / `surface` / `joint`.
fn member_kind(st: &Stmt) -> &'static str {
    match &st.kind {
        StmtKind::Param { .. } => "param",
        StmtKind::Let { .. } | StmtKind::Def { .. } => "let",
        StmtKind::Fn { .. } => "fn",
        StmtKind::Named { tag, .. } => named_form(*tag),
        StmtKind::Joint { .. } => "joint",
        _ => "let",
    }
}

/// A shape's drivable signature: its param names plus jointed DOF names. Used for
/// the per-instance E-NAME on a bad `leg(hip:…)` key. (Approximates the
/// reference's `relation_resolution` filter — it includes all jointed DOF names;
/// over-inclusion only *misses* an E-NAME, never invents one.)
pub(crate) fn shape_drivable(body: &[Stmt]) -> HashSet<String> {
    // Faithful to the reference's drivable set (`checker.py` `run` 641-649 /
    // `shape_sigs`): a shape's params PLUS the INDEPENDENT joint DOFs of its
    // SURVIVING joints — i.e. `m.name in surviving_joint_names and m.dof_name
    // and m.dof_domain is not None`. A COUPLED DOF (`-> a = expr`, a
    // `Dof::Coupled`, whose `dof_domain is None`) is driven by an expression, not
    // an authoring knob, so it is NOT drivable; nor is a DOF of a joint that
    // relation resolution killed. (An earlier port added every joint DOF
    // unconditionally, so `cardan(a:…)` — driving a coupled DOF — was wrongly
    // accepted where the reference reports E-NAME; the import_equiv gate caught
    // it.)
    let rel = relations::analyze_shape_relations(body);
    let mut set: BTreeSet<String> = BTreeSet::new();
    for m in body {
        match &m.kind {
            StmtKind::Param { name, .. } => {
                set.insert(name.clone());
            }
            StmtKind::Joint {
                name,
                dof: Some(Dof::Param { name: dof_name, domain: Some(_), .. }),
                ..
            } if rel.surviving_joint_names.contains(name) => {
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

    /// `(code, msg)` pairs, for a byte-identical cross-front-end message check.
    fn diags(src: &str) -> Vec<(&'static str, String)> {
        let prog = parse(src).expect("fixture parses");
        check(&prog).into_iter().map(|d| (d.code, d.msg)).collect()
    }

    /// The checker infers a stamped body once. Twice at each level is 2ⁿ, and at
    /// depth 40 this test would not end (AF-144). The findings of the innermost body
    /// still arrive, and arrive once.
    #[test]
    fn a_nested_stamp_body_is_inferred_once() {
        for head in [
            "linear(count: 2, offset: (1, 0, 0)) of { i: index -> %s }",
            "mirror(axis: x) of { %s }",
            "ring(count: 2, radius: 1) of { %s }",
            "place(ring(count: 2, radius: 1)) of { %s }",
            "linear(count: 2, offset: (1, 0, 0)) of [%s]",
        ] {
            let mut e = "cube(wibble)".to_string();
            for _ in 0..40 {
                e = head.replace("%s", &e);
            }
            let got = codes(&format!("x = shape {{\n  part p = {e}\n}}\n"));
            assert_eq!(got.iter().filter(|c| **c == "E-NAME").count(), 1, "{head}: {got:?}");
        }
    }

    #[test]
    fn unresolved_name_flagged() {
        assert_eq!(codes("d = wibble"), vec!["E-NAME"]);
    }

    // Vec arithmetic (DECISIONS.md 2026-08-02 "Vector arithmetic: the
    // documented table is the language"; `infer_bin`'s Vec arm, ~6270, Rust
    // twin of checker.py `_inf_Bin`'s Vec arm). Exactly four forms type
    // `Vec`: `Vec ± Vec`, `Scalar × Vec` / `Vec × Scalar`, `Vec ÷ Scalar`.
    // Byte-identical E-SORT messages to `run_tests.py`'s NEG fixtures of the
    // same name, confirmed against the Python reference out of band.

    #[test]
    fn vec_plus_vec_flows_into_move_clean() {
        let cs = codes(concat!(
            "rig = shape {\n",
            "  part post = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.1, 0.0, 0.0)\n",
            "  let b = (0.0, 0.2, 0.0)\n",
            "  part tip = sphere(0.03) |> move(a + b)\n",
            "}\n"
        ));
        assert!(cs.is_empty(), "expected clean, got {cs:?}");
    }

    #[test]
    fn vec_sum_types_as_vec_via_explicit_annotation() {
        // The exact under-typing TODO.md named: before the Vec arm, `a + b`
        // inferred Scalar and this `let s: Vec = …` annotation would have
        // been a spurious type mismatch.
        let cs = codes(concat!(
            "rig = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.1, 0.0, 0.0)\n",
            "  let b = (0.0, 0.2, 0.0)\n",
            "  let s: Vec = a + b\n",
            "  part tip = sphere(0.03) |> move(s)\n",
            "}\n"
        ));
        assert!(cs.is_empty(), "expected clean, got {cs:?}");
    }

    #[test]
    fn vec_scalar_scaling_both_orders_clean() {
        let cs = codes(concat!(
            "rig = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let dir = (0.1, 0.0, 0.0)\n",
            "  part cap_a = sphere(0.02) |> move(dir * 2.0)\n",
            "  part cap_b = cyl(radius:0.02, height:0.05) |> move(2.0 * dir)\n",
            "}\n"
        ));
        assert!(cs.is_empty(), "expected clean, got {cs:?}");
    }

    #[test]
    fn vec_div_scalar_scales_clean() {
        let cs = codes(concat!(
            "rig = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let span = (0.4, 0.0, 0.0)\n",
            "  part tip = sphere(0.02) |> move(span / 4.0)\n",
            "}\n"
        ));
        assert!(cs.is_empty(), "expected clean, got {cs:?}");
    }

    #[test]
    fn vec_times_vec_has_no_component_wise_product() {
        let ds = diags(concat!(
            "bad = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.1, 0.0, 0.0)\n",
            "  let b = (0.0, 0.2, 0.0)\n",
            "  part tip = sphere(0.03) |> move(a * b)\n",
            "}\n"
        ));
        assert!(
            ds.iter().any(|(c, m)| *c == "E-SORT"
                && m == "'*' has no component-wise product — scale with \
                          `Vec × Scalar`, or build the tuple explicitly (§3.3)"),
            "expected the Vec × Vec E-SORT, got {ds:?}"
        );
    }

    #[test]
    fn vec_div_vec_has_no_component_wise_division() {
        let ds = diags(concat!(
            "bad = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.4, 0.2, 0.1)\n",
            "  let b = (2.0, 2.0, 2.0)\n",
            "  part tip = sphere(0.03) |> move(a / b)\n",
            "}\n"
        ));
        assert!(
            ds.iter().any(|(c, m)| *c == "E-SORT"
                && m == "'/' has no component-wise Vec ÷ Vec division — scale \
                          with `Vec ÷ Scalar`, or build the tuple explicitly (§3.3)"),
            "expected the Vec ÷ Vec E-SORT, got {ds:?}"
        );
    }

    #[test]
    fn vec_plus_scalar_has_no_uniform_shift_form() {
        let ds = diags(concat!(
            "bad = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.1, 0.0, 0.0)\n",
            "  part tip = sphere(0.03) |> move(a + 0.05)\n",
            "}\n"
        ));
        assert!(
            ds.iter().any(|(c, m)| *c == "E-SORT"
                && m == "'+' has no Vec + Scalar form — add a Vec, e.g. \
                          `v + (d, d, d)` if a uniform shift is meant (§3.3)"),
            "expected the Vec + Scalar E-SORT, got {ds:?}"
        );
    }

    /// AF-69: a `Point` operand is not a scalar, and the message says so.
    #[test]
    fn point_plus_vec_names_the_point() {
        for (e, form) in [("a + (0, 0, 1)", "Point + Vec"), ("(0, 0, 1) - a", "Vec - Point")] {
            let ds = diags(&format!("fn up(a: Point): Solid = cube(0.1) |> move({e})\n"));
            assert!(
                ds.iter().any(|(c, m)| *c == "E-SORT"
                    && m.contains(&format!("has no {form} form — a point is the same tuple"))),
                "{e}: {ds:?}"
            );
        }
    }

    #[test]
    fn scalar_plus_vec_has_no_uniform_shift_form() {
        let ds = diags(concat!(
            "bad = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.1, 0.0, 0.0)\n",
            "  part tip = sphere(0.03) |> move(0.05 + a)\n",
            "}\n"
        ));
        assert!(
            ds.iter().any(|(c, m)| *c == "E-SORT"
                && m == "'+' has no Vec + Scalar form — add a Vec, e.g. \
                          `v + (d, d, d)` if a uniform shift is meant (§3.3)"),
            "expected the Scalar + Vec E-SORT, got {ds:?}"
        );
    }

    #[test]
    fn scalar_div_vec_cant_divide_a_scalar_by_a_vec() {
        let ds = diags(concat!(
            "bad = shape {\n",
            "  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))\n",
            "  let a = (0.1, 0.2, 0.4)\n",
            "  part tip = sphere(0.03) |> move(1.0 / a)\n",
            "}\n"
        ));
        assert!(
            ds.iter().any(|(c, m)| *c == "E-SORT"
                && m == "'/' can't divide a scalar by a Vec — divide a Vec by \
                          a scalar (`v / k`), not a scalar by a Vec (§3.3)"),
            "expected the Scalar ÷ Vec E-SORT, got {ds:?}"
        );
    }

    const STAMP_BY_PLATE: &str = concat!(
        "stud = shape {\n",
        "  part body = cyl(0.02, 0.05)\n",
        "  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center\n",
        "}\n",
        "plate = shape {\n",
        "  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))\n",
        "  surface top = planar(normal: (0, 0, 1)) on slab\n",
        "  let seats = ring(count:4, radius:0.1) on top\n",
        "  part studs = place(seats, by: foot) of { stud() }\n",
        "  part bank = grid(rows:2, cols:2, gap:0.1, by: foot) on top of { stud() }\n",
        "}\n"
    );

    #[test]
    fn stamp_by_port_checks_clean() {
        // §C site override (seating plan step 3+4): `by:` names the stamped
        // thing's port — a bare name, never resolved in the outer scope.
        let cs = codes(STAMP_BY_PLATE);
        assert!(cs.is_empty(), "expected clean, got {cs:?}");
    }

    #[test]
    fn stamp_by_expression_is_refused() {
        let src = STAMP_BY_PLATE.replace("by: foot) of { stud() }", "by: (0,0,1)) of { stud() }");
        let cs = codes(&src);
        assert!(cs.contains(&"E-ARG"), "expected E-ARG, got {cs:?}");
    }

    #[test]
    fn anchor_port_on_a_closed_shell_is_refused() {
        // W1 (seating §D.1): a closed shell has ∂F = ∅ — no rim to press.
        let cs = codes(concat!(
            "w = shape {\n",
            "  part ball = sphere(0.5)\n",
            "  anchor whole = ∂ ball\n",
            "}\n"
        ));
        assert!(cs.contains(&"E-CAP"), "expected E-CAP, got {cs:?}");
    }

    #[test]
    fn restriction_drops_closed_so_a_sub_rect_of_a_shell_mounts() {
        // Seating plan step 0 (run_tests POS mount_on_a_sub_rect_of_a_closed_shell):
        // a RESTRICTION drops `Closed` — a proper sub-rect of a closed shell HAS a
        // boundary and is exactly the patch an author mounts on.
        let cs = codes(concat!(
            "riveted = shape {\n",
            "  part ball = sphere(0.5)\n",
            "  surface casing = ∂ ball\n",
            "  surface patch = casing @ (0.2..0.8, 0.2..0.8)\n",
            "  surface pips = ring(count:4, radius:0.05) on patch of { disc(0.01) }\n",
            "  emboss pips depth:0.01\n",
            "}\n"
        ));
        assert!(cs.is_empty(), "expected clean, got {cs:?}");
    }

    #[test]
    fn place_on_s_is_refused() {
        // Seating plan §G step 1: `place` poses its FrameSet argument — the chart
        // that made those frames is already gone, so an `on` clause is accepted
        // by the grammar and read by nothing. Refuse it (E-ARG).
        let cs = codes(concat!(
            "asset = shape {\n",
            "  part slab = box((-1,-1,-0.12), (1,1,0.12))\n",
            "  surface top = planar(normal:(0,0,1)) on slab\n",
            "  part frames = ring(count:4, radius:0.05)\n",
            "  part studs = place(frames) on top of { cyl(0.01, 0.02) }\n",
            "}\n"
        ));
        assert!(cs.contains(&"E-ARG"), "expected E-ARG, got {cs:?}");
    }

    #[test]
    fn along_is_read_by_sweep_and_linear_alone() {
        for call in [
            "grid(rows: 2, cols: 2) of { cube(0.02) } along p",
            "mirror(axis: x) along p of { cube(0.02) }",
            "extrude(disc(0.1), 0.2) along p",
        ] {
            let cs = codes(&format!(
                "asset = shape {{\n  let p: Path = segment((0, 0, 0), (1, 0, 0))\n  part a = {call}\n}}\n"
            ));
            assert_eq!(cs.iter().filter(|c| **c == "E-ARG").count(), 1, "{call}: {cs:?}");
        }
        for call in ["sweep(disc(0.1)) along", "linear(count: 5) of { cube(0.02) } along"] {
            let cs = codes(&format!(
                "asset = shape {{\n  part a = {call} segment((0, 0, 0), (1, 0, 0))\n}}\n"
            ));
            assert!(!cs.contains(&"E-ARG"), "{call}: {cs:?}");
        }
    }

    #[test]
    fn map_on_s_is_refused() {
        // Seating plan §G step 2: `map` binds a value per index, not a chart
        // coordinate — it has no chart layout to define. `E-ARG`, gated BEFORE
        // `check_mount_host` (RATIFIED 2026-08-01, replacing the first draft that
        // would have typed this as a distributed mark the evaluator can't honor).
        let cs = codes(concat!(
            "asset = shape {\n",
            "  part slab = box((-1,-1,-0.12), (1,1,0.12))\n",
            "  surface top = planar(normal:(0,0,1)) on slab\n",
            "  part cyls = map(4) on top of { cyl(0.01, 0.02) }\n",
            "}\n"
        ));
        assert!(cs.contains(&"E-ARG"), "expected E-ARG, got {cs:?}");
    }

    #[test]
    fn a_layout_of_any_flat_shape_is_a_mark() {
        let cs = codes(concat!(
            "asset = shape {\n",
            "  part slab = box((-1,-1,-0.1), (1,1,0.1))\n",
            "  surface top = planar(normal:(0,0,1)) on slab\n",
            "  surface studs = grid(rows:2, cols:3, gap:0.3) on top of { ngon(6, 0.1) }\n",
            "  emboss studs depth: 0.1\n",
            "}\n"
        ));
        assert!(!cs.iter().any(|c| c.starts_with("E-")), "expected no error, got {cs:?}");
    }

    #[test]
    fn distributed_mark_nested_on_is_capped() {
        // Rust-parity port of `_distributed_mark_type`'s second E-CAP
        // (checker.py 521) — a mark inside a `<layout> on S of {…}` distribution
        // must not carry its own `on <face>`; the layout already hosts it.
        let cs = codes(concat!(
            "asset = shape {\n",
            "  part slab = box((-1,-1,-0.1), (1,1,0.1))\n",
            "  surface top  = planar(normal:(0,0,1)) on slab\n",
            "  surface side = planar(normal:(0,1,0)) on slab\n",
            "  surface studs = grid(rows:2, cols:3, gap:0.3) on top of { disc(0.1) on side }\n",
            "}\n"
        ));
        assert!(cs.contains(&"E-CAP"), "expected E-CAP, got {cs:?}");
    }

    // ---- I-PIVOT + `about:` (ratified DECISIONS.md 2026-08-15, evidence r46):
    // a rotation with no stated pivot AFTER a `move` in the same pipeline draws
    // the advisory; `about:` (any value) or a Frame pivot silences; `about:`
    // itself is sort-gated to a point.
    #[test]
    fn i_pivot_fires_on_move_then_rotate() {
        let cs = codes("t = shape { part p = cube(0.2) |> move((0.4,0,0)) |> rotz(0.3) }");
        assert_eq!(cs, vec!["I-PIVOT"], "{cs:?}");
    }

    #[test]
    fn i_pivot_silent_with_about_and_without_a_preceding_move() {
        for src in [
            "t = shape { part p = cube(0.2) |> move((0.4,0,0)) |> rotz(0.3, about: origin) }",
            "t = shape { part p = cube(0.2) |> move((0.4,0,0)) |> rotz(0.3, about: center) }",
            "t = shape { part p = cube(0.2) |> move((0.4,0,0)) |> rotz(0.3, about: (0.4,0,0)) }",
            "t = shape { part p = cube(0.2) |> rotz(0.3) |> move((0.4,0,0)) }",
            "t = shape { part p = cube(0.2) |> move((0.4,0,0)) \
             |> rotate(0.3, frame(origin:(0.4,0,0), normal:(0,0,1))) }",
        ] {
            let cs = codes(src);
            assert!(!cs.contains(&"I-PIVOT"), "{src}: {cs:?}");
        }
    }

    #[test]
    fn about_takes_a_point_and_conflicts_with_a_frame_pivot() {
        let cs = codes("t = shape { part p = cube(0.2) |> rotz(0.3, about: \"x\") }");
        assert!(cs.contains(&"E-SORT"), "{cs:?}");
        let cs = codes(
            "t = shape { part p = cube(0.2) \
             |> rotate(0.3, frame(origin:(0.4,0,0), normal:(0,0,1)), about: center) }",
        );
        assert!(cs.contains(&"E-ARG"), "{cs:?}");
        // other named args on a rotation stay refused
        let cs = codes("t = shape { part p = cube(0.2) |> rotz(0.3, pivot: (1,0,0)) }");
        assert!(cs.contains(&"E-ARG"), "{cs:?}");
    }

    #[test]
    fn declared_fn_wins_over_a_builtin_head() {
        // GRAMMAR_SPEC §3.6 declared-wins: a user `fn` shadowing ANY builtin head IS
        // the call, matching the evaluator's `_maybe_fn` (which resolves user fns
        // before every primitive / combinator / math head). Pins the RESOLUTION
        // ORDER, not the nudge: the builtin `segment` returns a Path, which an
        // anchor accepts — only if the author's fn wins is the anchor a Solid.
        let cs = codes(concat!(
            "asset = shape {\n",
            "  fn segment(r: distance, h: distance): Solid = cyl(r, h)\n",
            "  part base = cyl(0.5, 0.2)\n",
            "  anchor rail = segment(0.3, 0.8)\n",
            "}\n"
        ));
        assert!(cs.contains(&"E-SORT"), "expected E-SORT, got {cs:?}");
        assert!(cs.contains(&"E-SHADOW-HEAD"), "expected the refusal too, got {cs:?}");
    }

    // --- I-FN (`checker.suggest_structure`) ------------------------------------
    // I-ARRAY matches parts EXACTLY modulo placement; I-FN is the structural twin —
    // one body written N times with different constants. The three negatives below are
    // the gates that keep it off every assembly built out of boxes; each corresponds to
    // a real corpus shape that the ungated rule fired on (stepped_pylon,
    // nautilus_ornament, loader_arm).
    const IFN_SERIES: &str = concat!(
        "mast = shape {\n",
        "  let r0: distance = 0.42\n",
        "  let r1: distance = 0.34\n",
        "  let r2: distance = 0.27\n",
        "  part segment_0 = extrude(annulus(r0 - 0.05, r0), 1.0) |> move((0,0,0.3))\n",
        "  part segment_1 = extrude(annulus(r1 - 0.04, r1), 0.8) |> move((0,0,0.5))\n",
        "  part segment_2 = extrude(annulus(r2 - 0.03, r2), 0.6) |> move((0,0,0.7))\n",
        "}\n"
    );

    #[test]
    fn ifn_fires_on_an_indexed_series_of_one_body() {
        assert!(codes(IFN_SERIES).contains(&"I-FN"), "{:?}", codes(IFN_SERIES));
    }

    #[test]
    fn ifn_message_matches_reference() {
        // byte-for-byte with the Python reference (`suggest_structure`): the fn-name
        // suggestion is the shared prefix with its trailing `_` trimmed.
        let prog = parse(IFN_SERIES).expect("fixture parses");
        let msg = check(&prog).into_iter().find(|d| d.code == "I-FN").expect("fires").msg;
        assert_eq!(
            msg,
            "parts segment_0, segment_1, segment_2 are one body written 3× — they \
             share a structure and differ in 4 of 4 values. Bind the body once (`fn \
             segment(…) = …`) and call it per instance (§3.8): the shared law is \
             stated in one place, so a later fix can't reach some copies and miss \
             others. (Separate bodies are fine; --no-improve to silence.)"
        );
    }

    #[test]
    fn ifn_skips_a_series_of_bare_primitives() {
        // `fn tier(w,d,h) = cube(w,d,h)` factors nothing — one call is not a body.
        let cs = codes(concat!(
            "pylon = shape {\n",
            "  part tier0 = cube((0.9, 0.9, 0.2)) |> move((0,0,0.1))\n",
            "  part tier1 = cube((0.7, 0.7, 0.2)) |> move((0,0,0.3))\n",
            "  part tier2 = cube((0.5, 0.5, 0.2)) |> move((0,0,0.5))\n",
            "}\n"
        ));
        assert!(!cs.contains(&"I-FN"), "{cs:?}");
    }

    #[test]
    fn ifn_skips_a_body_that_already_calls_a_fn() {
        // the author has taken the advice; repeating the call per instance IS the
        // intended spelling.
        let cs = codes(concat!(
            "spiral = shape {\n",
            "  fn wedge(r: distance, h: distance): Solid = cyl(r, h) |> bevel(0.002)\n",
            "  part chamber0 = wedge(0.09, 0.05) |> move((0,0,0.1))\n",
            "  part chamber1 = wedge(0.11, 0.06) |> move((0,0,0.2))\n",
            "  part chamber2 = wedge(0.13, 0.07) |> move((0,0,0.3))\n",
            "}\n"
        ));
        assert!(!cs.contains(&"I-FN"), "{cs:?}");
    }

    #[test]
    fn ifn_skips_unrelated_parts_sharing_a_primitive() {
        // a loader arm's boom, forearm and palm are not one law written three times —
        // the indexed-series gate is what tells them apart from telescope stages.
        let cs = codes(concat!(
            "arm = shape {\n",
            "  part boom = box((-0.1,-0.1,0), (0.1,0.1,1.0)) |> bevel(0.01)\n",
            "  part forearm = box((-0.08,-0.08,0), (0.08,0.08,0.7)) |> bevel(0.01)\n",
            "  part palm = box((-0.06,-0.06,0), (0.06,0.06,0.2)) |> bevel(0.01)\n",
            "}\n"
        ));
        assert!(!cs.contains(&"I-FN"), "{cs:?}");
    }

    #[test]
    fn ifn_leaves_identical_bodies_to_i_array() {
        // ≥3 authored ALIKE is I-ARRAY's case; I-FN must not double-report it.
        let cs = codes(concat!(
            "rack = shape {\n",
            "  part rung_0 = cyl(0.03, 0.6) |> bevel(0.004) |> move((0,0,0.2))\n",
            "  part rung_1 = cyl(0.03, 0.6) |> bevel(0.004) |> move((0,0,0.4))\n",
            "  part rung_2 = cyl(0.03, 0.6) |> bevel(0.004) |> move((0,0,0.6))\n",
            "}\n"
        ));
        assert!(cs.contains(&"I-ARRAY"), "{cs:?}");
        assert!(!cs.contains(&"I-FN"), "{cs:?}");
    }

    #[test]
    fn declared_wins_reaches_the_geometry_taint_scan() {
        // DECLARED-WINS is not only the type dispatch: every head-keyed rule consults
        // it. `lift` reaches only a `move` inside the author's `fn cube`, so the
        // channel is legal — treating `cube` as the builtin made this a HARD E-ANIM
        // on a valid program.
        let cs = codes(concat!(
            "t = shape {\n",
            "  param lift: distance in 0.1..0.5 = 0.2\n",
            "  fn cube(a: distance): Solid = cyl(0.1, 0.1) |> move((0, 0, a))\n",
            "  part riser = cube(lift)\n",
            "  animate lift loop\n",
            "}\n"
        ));
        assert!(!cs.contains(&"E-ANIM"), "E-ANIM must not fire, got {cs:?}");
        assert!(cs.contains(&"E-SHADOW-HEAD"), "expected the refusal, got {cs:?}");
    }

    #[test]
    fn ref_closure_follows_let_part_anchor_chain() {
        // `refgraph.ref_closure`: the transitive name closure follows
        // let/part/anchor defs. `pin`'s expr is the bare name `arm`; the closure
        // reaches arm → lifted → {base, d} (geo carries no names of its own).
        let prog = parse(concat!(
            "s = shape {\n",
            "  let base = cube((1, 1, 1))\n",
            "  let d = 2\n",
            "  let lifted = base |> move((0, 0, d))\n",
            "  part arm = lifted\n",
            "  anchor pin = arm\n",
            "}\n",
        ))
        .unwrap();
        let body = match &prog
            .iter()
            .find(|s| matches!(s.kind, StmtKind::Shape { .. }))
            .unwrap()
            .kind
        {
            StmtKind::Shape { body, .. } => body,
            _ => unreachable!(),
        };
        let pin_expr = body
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Named { name, value, .. } if name == "pin" => Some(value),
                _ => None,
            })
            .unwrap();
        let clo = ref_closure(body, pin_expr);
        let mut got: Vec<&str> = clo.iter().map(String::as_str).collect();
        got.sort_unstable();
        assert_eq!(got, vec!["arm", "base", "d", "lifted"]);
    }

    #[test]
    fn severity_tiers_match_reference() {
        // Faithful to `checker.py` `Diagnostic.severity`: HARD → error, then by
        // prefix S-/I-/N-, everything else (incl. W-) → lint.
        assert_eq!(severity("E-ARG"), "error");
        assert_eq!(severity("E-REL-SUBJECT"), "error");
        assert_eq!(severity("E-PORT-DEFAULT"), "error");
        // E-RANGE-CHAIN is HARD in the reference but omitted from the module-
        // aggregation `HARD` const — severity must still classify it as error.
        assert_eq!(severity("E-RANGE-CHAIN"), "error");
        // E-POLYGON-FLAT — promoted from W-POLYGON-FLAT (2026-07-31): a `polygon`
        // point with a non-zero/non-literal z cannot have meant what it says, so
        // it is refused, not just warned.
        assert_eq!(severity("E-POLYGON-FLAT"), "error");
        assert_eq!(severity("S-NAMING"), "style");
        assert_eq!(severity("I-ARRAY"), "improve");
        assert_eq!(severity("N-FINISH-OVERRIDE"), "notice");
        assert_eq!(severity("W-RANGE"), "lint");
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
        assert!(codes("a = b\nb = cyl(1, 2)").is_empty());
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
        let src = "s = shape {\n  part b = cyl(1, 2)\n  anchor a = b @ center\n}";
        assert!(codes(src).is_empty());
    }

    #[test]
    fn axis_specifier_x_not_unresolved() {
        // `x` names the mirror PLANE — an axis specifier, never a reference to
        // resolve. Spelled `of { … }` since 2026-08-12: the body rides `of`
        // (DECISIONS.md), and the old piped spelling `cube(1) |> mirror(x)` is now
        // refused — it reached the realizer as "unsupported transform 'mirror'".
        assert!(codes("d = shape { part p = mirror(x) of { cube(1) } }").is_empty());
    }

    #[test]
    fn fn_param_in_scope() {
        assert!(codes("fn f(r: distance): Solid = cyl(r, r)").is_empty());
    }

    // ---- E-CALL (a non-callable binding applied to positional arguments) ----

    #[test]
    fn dof_driver_naming_a_sibling_dof_is_edof_driver() {
        // E-DOF-DRIVER: a follower's coupled driver reads another joint's DOF
        // NAME. The value environment never binds that name, so the joint used
        // to freeze at rest (DECISIONS.md, "The checker refuses an unbound
        // DOF-name driver").
        let src = "s = shape {\n  part hub = cyl(1, 2)\n  part vane = box((0,0,0), (1, 0.1, 0.1))\n                     anchor ax = axis(segment((0,0,0), (0,0,1)))\n                     joint turn = hinge hub to:ax -> drive: angle in 0..tau\n                     joint follow = hinge vane on turn to:ax -> a = drive\n}";
        assert!(codes(src).contains(&"E-DOF-DRIVER"));
    }

    #[test]
    fn dof_driver_naming_a_real_param_is_clean() {
        // The repair the diagnostic steers to: ONE param, both joints coupled to
        // it. No E-DOF-DRIVER — the driver is a value binding.
        let src = "s = shape {\n  param drive: angle in 0..tau = 0\n  part hub = cyl(1, 2)\n                     part vane = box((0,0,0), (1, 0.1, 0.1))\n                     anchor ax = axis(segment((0,0,0), (0,0,1)))\n                     joint turn = hinge hub to:ax -> hub_angle = drive\n                     joint follow = hinge vane on turn to:ax -> a = drive\n}";
        assert!(!codes(src).contains(&"E-DOF-DRIVER"));
    }

    #[test]
    fn noncallable_let_applied_is_ecall() {
        // `a` is a let-bound Solid, not a function or shape — applying it to a
        // positional argument is a silent part drop.
        assert_eq!(codes("a = cube(1)\nd = a(2)"), vec!["E-CALL"]);
    }

    #[test]
    fn noncallable_param_applied_is_ecall() {
        // `h` appears ONLY as a call head — which the AST stores as a string, not
        // a `Name` — so it is genuinely unreferenced and the reference also emits
        // I-UNUSED-PARAM alongside the E-CALL (matched here for faithfulness).
        let src = "t = shape {\n  param h: distance in 0.2..0.6 = 0.3\n  part p = h(2)\n}";
        assert_eq!(codes(src), vec!["E-CALL", "I-UNUSED-PARAM"]);
    }

    #[test]
    fn fn_applied_is_not_ecall() {
        // a genuine fn call takes arguments — no E-CALL.
        assert!(codes("fn f(r: distance): Solid = cyl(r, r)\nd = f(1)").is_empty());
    }

    #[test]
    fn a_noncallable_value_takes_no_argument_at_all() {
        // by name as by position: a dropped `k: 1` was silent until 2026-12-28 (AF-98)
        assert!(codes("a = cube(1)\nd = a(k: 1)").contains(&"E-CALL"));
    }

    #[test]
    fn ecall_unspaced_minus_carries_the_hint() {
        // when the sole positional argument is a unary negation, the message
        // steers the author to the `head - x` spacing fix.
        let prog = parse("a = cube(1)\nd = a(-2)").expect("parses");
        let hit = check(&prog)
            .into_iter()
            .find(|d| d.code == "E-CALL")
            .expect("E-CALL emitted");
        assert!(
            hit.msg.contains("Unspaced subtraction"),
            "expected the spacing hint, got: {}",
            hit.msg
        );
    }

    // ---- E-SHADOW-HEAD / W-NAME-CONST / W-RESULT-NAME (binding-name rules) ----

    // E-SHADOW-HEAD refuses a CALLABLE binding named after a head (RATIFIED by
    // Alex, 2026-10-21): a `fn`, a `shape`, a `let` that holds a fn, a parameter
    // that receives one. A part, let, arg or joint DOF is not callable, so the
    // name stays legal — a call `hull(…)` beside `part hull` is still the builtin.
    #[test]
    fn member_named_operator_head_captures_nothing() {
        assert!(codes("s = shape {\n  part hull = cube(1)\n  part b = hull([cube(0.5)])\n}")
            .is_empty());
        assert!(codes(
            "s = shape {\n  part b = cube(1)\n  \
             anchor clamp = frame(origin: (0, 0, 0.5), normal: (0, 0, 1), up: (0, 1, 0))\n}"
        )
        .is_empty());
    }

    #[test]
    fn fn_and_shape_named_operator_head_capture_it() {
        assert_eq!(
            codes("s = shape {\n  fn hull(a: Solid): Solid = a\n  part b = hull(cube(1))\n}"),
            vec!["E-SHADOW-HEAD"]
        );
        assert_eq!(
            codes("hull = shape {\n  part s = sphere(0.2)\n}\nd = shape {\n  part a = hull()\n}"),
            vec!["E-SHADOW-HEAD"]
        );
        // the message names what the binding captures, identically in both kernels
        let prog = parse("fn cube(r: distance): Solid = sphere(r)").expect("parses");
        let hit = check(&prog)
            .into_iter()
            .find(|d| d.code == "E-SHADOW-HEAD")
            .expect("E-SHADOW-HEAD emitted");
        assert_eq!(
            hit.msg,
            "fn 'cube' takes the name of the built-in `cube` head. A callable binding may \
             not do that: a call `cube(…)` always means the built-in. Rename it to what it \
             is (e.g. `body`, `chassis`)."
        );
    }

    #[test]
    fn operator_heads_are_sorted_for_binary_search() {
        // `eval.rs` reads the set with `binary_search`
        assert!(OPERATOR_HEADS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_fn_value_under_a_head_name_is_refused() {
        // the VALUE forms of a callable: a let that holds a fn (directly, through
        // another let, at file, shape or block scope) and a parameter or closure
        // binder that receives one (`checker.py::_let_fn_shadow` and twins)
        let big = "fn big(r: distance): Solid = sphere(r)\n";
        for src in [
            format!("{big}let cube = big\ns = shape {{\n  part p = cube(1)\n}}"),
            format!("{big}let maker = big\nlet cube = maker\ns = shape {{\n  part p = sphere(1)\n}}"),
            "s = shape {\n  fn big(r: distance): Solid = sphere(r)\n  let hull = big\n  \
             part p = hull(1)\n}"
                .to_string(),
            format!("{big}fn mk(): Solid = {{\n  let cube = big\n  result cube(1)\n}}\n\
                     s = shape {{\n  part a = mk()\n}}"),
            format!("{big}fn apply(cube: Solid): Solid = cube(1)\ns = shape {{\n  part a = apply(big)\n}}"),
            format!("{big}fn small(r: distance): Solid = cyl(r, r)\ns = shape {{\n  \
                     part a = map([big, small]) of {{ cube -> cube(1) }}\n}}"),
        ] {
            let ew: Vec<&str> = codes(&src).into_iter().filter(|c| !c.starts_with("I-")).collect();
            assert_eq!(ew, vec!["E-SHADOW-HEAD"], "{src}");
        }
        // a let or a parameter that holds a NUMBER is not callable
        assert!(codes("let inset = 0.2\ns = shape {\n  part b = cube(1) |> move((0, 0, inset))\n}")
            .is_empty());
        assert!(codes(
            "fn post(scale: distance): Solid = cyl(0.1, 0.4) |> scale(scale)\n\
             s = shape {\n  part b = post(2)\n}"
        )
        .is_empty());
    }

    #[test]
    fn an_easing_word_in_ease_is_the_curve() {
        // RATIFIED by Alex 2026-10-21: an easing word at an Ease position is its
        // curve whatever binding has its name; W-EASE-WORD names that binding.
        // Before, `let quad = 0.3` made `ease: quad.out` an E-SORT.
        let shape = |ease: &str| {
            format!(
                "s = shape {{\n  param k: angle in 0..1 = 0.5\n  part p = cube(0.1) |> rotz(k)\n  \
                 animate k loop period: 2 ease: {ease}\n}}"
            )
        };
        for ease in ["quad.out", "quad", "(quad |> clamp(0, 0.4))", "clamp(quad.in, 0, 0.4)",
                     "then(quad, sine)", "reverse(quad)"] {
            let src = format!("let quad = 0.3\n{}", shape(ease));
            assert_eq!(codes(&src), vec!["W-EASE-WORD"], "{ease}");
        }
        // a non-easing name in `ease:` reads its binding, and a let hop is not an
        // Ease position: `tame`'s own value scopes as usual
        let tame = format!("let tame: Ease = back.out |> clamp(0, 1)\n{}", shape("tame"));
        assert!(codes(&tame).is_empty());
        // a binding of an easing name that `ease:` never reads gets nothing
        assert!(codes(&format!("let back = 0.3\n{}", shape("sine.inOut"))).is_empty());
    }

    #[test]
    fn a_shape_named_after_a_head_is_refused_alone() {
        // E-SHADOW-HEAD is the ONE code: the checker still types the call as the
        // instance, so `k:` adds no E-ARG on top of the refusal.
        let src = "cube = shape {\n  param k: ratio in 0..1 = 0.5\n  part s = sphere(0.1 + k)\n}\n\
                   d = shape {\n  part a = cube(k: 0.25)\n}";
        assert_eq!(codes(src), vec!["E-SHADOW-HEAD"]);
        // a pipe never instances a shape: `x |> mirror` stays the builtin head
        let piped = "mirror = shape {\n  part s = sphere(0.2)\n}\nd = shape {\n  \
                     part a = cube(1) |> mirror(x)\n}";
        assert!(!codes(piped).contains(&"E-NAME"), "got {:?}", codes(piped));
    }

    #[test]
    fn faces_from_a_head_named_binding_is_the_binding() {
        // the operand of `faces from X(normal: …)` is the NAME X with a filter, for
        // every head word — the builtin `cube` refused `normal:` with E-ARG.
        assert!(codes(
            "d = shape {\n  let cube: Solid = box(min: (-0.5, -0.5, 0.5), max: (0.5, 0.5, 1))\n  \
             part a = sphere(1) ∪ cube\n  \
             finish (faces from cube(normal: (0, 0, 1))) with: material(base_colour: (0, 1, 0))\n}"
        )
        .is_empty());
        // elsewhere a host-less `cap(…)` is the selector beside a `let cap`: refused
        assert!(codes("d = shape {\n  let cap = sphere(1)\n  part a = cap(normal: (0, 0, 1))\n}")
            .contains(&"E-ARG"));
    }

    #[test]
    fn fn_arg_named_operator_head_captures_nothing() {
        assert!(codes("fn f(hull: distance): Solid = cyl(hull, hull)").is_empty());
    }

    #[test]
    fn joint_dof_named_head_captures_nothing() {
        // the DOF handle `round` is not callable: `x |> round(…)` stays the builtin.
        let src = "s = shape {\n  param a: angle in 0..1 = 0\n  part b = cyl(1, 2)\n  \
                   anchor pin = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint sw = hinge b to:pin -> round = a\n}";
        assert!(!codes(src).contains(&"E-SHADOW-HEAD"));
    }

    #[test]
    fn member_named_constant_is_name_const() {
        // `phi` is declared but never referenced (the geometry hardcodes `cube(1)`),
        // so the reference also emits I-UNUSED-PARAM here — matched for faithfulness.
        assert_eq!(
            codes("s = shape {\n  param phi: angle = 0\n  part b = cube(1)\n}"),
            vec!["W-NAME-CONST", "I-UNUSED-PARAM"]
        );
    }

    #[test]
    fn member_named_result_is_result_name() {
        assert_eq!(codes("s = shape {\n  part result = cube(1)\n}"), vec!["W-RESULT-NAME"]);
    }

    #[test]
    fn toplevel_binding_runs_the_shadow_battery() {
        // REVERSED 2026-08-17 (AF-30). This test used to assert the opposite —
        // "top-level names get only the hard reserved-word check … matching the
        // reference's `run`". That was a FIDELITY pin, not a ruling: it recorded
        // what the reference did, and the reference disagreed with its own stated
        // law. `RESEARCH.md`'s "Binding-shadow lints run at EVERY binding site"
        // and `checker.py`'s comment above `_shadow_head` BOTH say the battery
        // runs at "top-level statements", and neither kernel did it. No
        // DECISIONS/DEFERRED entry ever argued for an exemption. Both kernels now
        // run it, so the code matches the documented invariant.
        // A top-level `hull = …` is a `let` of a Solid: it is not callable, so
        // E-SHADOW-HEAD (RATIFIED by Alex 2026-10-21) does not fire and the
        // battery is clean.
        assert!(codes("hull = cube(1)").is_empty());
        assert_eq!(codes("phi = cube(1)"), vec!["W-NAME-CONST"]);
        // a name that shadows nothing is still clean
        assert!(codes("chassis = cube(1)").is_empty());
    }

    #[test]
    fn ordinary_member_name_is_clean() {
        assert!(codes("s = shape {\n  part chassis = cube(1)\n}").is_empty());
    }

    // ---- W-RANGE (param/DOF domain endpoint outside its kind's natural band) ----

    /// A param's W-RANGE codes only (drops the advisory I-UNUSED-PARAM etc.).
    fn wrange(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-RANGE").collect()
    }

    fn esort(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "E-SORT").collect()
    }

    #[test]
    fn let_ann_geometry_mismatch_is_esort() {
        // `: Solid` but the RHS is a Material → E-SORT (check_let_ann).
        assert_eq!(
            esort("s = shape {\n  let x: Solid = material(name: \"m\")\n  part b = cube(1)\n}"),
            vec!["E-SORT"]
        );
        // a matching annotation is clean.
        assert!(esort(
            "s = shape {\n  let x: Solid = cube(1)\n  part b = x\n}"
        )
        .is_empty());
    }

    #[test]
    fn let_ann_numeric_mismatch_is_esort() {
        // a numeric annotation over a geometry RHS → E-SORT.
        assert_eq!(
            esort("s = shape {\n  let a: Angle = cube(1)\n  part b = cube(1)\n}"),
            vec!["E-SORT"]
        );
    }

    #[test]
    fn let_ann_group_solid_hint_and_material_clean() {
        // `: Group` over a welded Solid → E-SORT (the §6-specific branch).
        assert_eq!(
            esort("s = shape {\n  let g: Group = cube(1) ∪ cube(1)\n  part b = g\n}"),
            vec!["E-SORT"]
        );
        // a non-geometry / non-numeric annotation (Material) is accepted as-is.
        assert!(esort(
            "s = shape {\n  let m: Material = material(name: \"m\")\n  part b = cube(1)\n}"
        )
        .is_empty());
    }

    #[test]
    fn top_level_let_ann_mismatch_is_esort() {
        // the top-level `let` path also validates the annotation.
        assert_eq!(esort("let x: Path = cube(1)"), vec!["E-SORT"]);
    }

    #[test]
    fn mount_on_non_surface_host_is_esort() {
        // `grid`/`ring`/`radial`/`linear`/`map`/`scatter … on <Solid>` mounts on a
        // non-Surface host → E-SORT (`_check_mount`, checker.py 442). A Solid is
        // not a chartable face.
        assert_eq!(
            esort("s = shape {\n  part b = grid(rows:2, cols:2) on cube((1,1,1)) of { cube(1) }\n}"),
            vec!["E-SORT"]
        );
        assert_eq!(
            esort("s = shape {\n  part b = ring(count:4, radius:1) on cube((1,1,1)) of { cube(1) }\n}"),
            vec!["E-SORT"]
        );
        assert_eq!(
            esort("s = shape {\n  part b = scatter(count:4) on cube((1,1,1)) of { cube(1) }\n}"),
            vec!["E-SORT"]
        );
    }

    #[test]
    fn mount_ungated_head_and_faces_prov_are_clean() {
        // `place`/`chain`/`connect` are NOT mount-host gated (checker.py runs
        // `_check_mount` only for scatter/radial/grid/linear/map/ring) — no mount
        // E-SORT even on a Solid host (an unrelated E-ARG may co-fire; filter to
        // E-SORT).
        assert!(esort(
            "s = shape {\n  part b = place(at:(0,0,0)) on cube((1,1,1)) of { cube(1) }\n}"
        )
        .is_empty());
        // a `faces from <Solid>` provenance host is EXEMPT — it is a Group(Surface)
        // but charts to its single provenance face (is_faces_prov, checker.py
        // 434-440). Resolved here through one `surface` binding hop.
        assert!(esort(
            "s = shape {\n  let blk: Solid = halfspace(normal:(0,0,1))\n  surface f = faces from blk\n  part b = grid(rows:2, cols:2) on f of { cube(1) }\n}"
        )
        .is_empty());
    }

    #[test]
    fn mount_on_closed_shell_is_ecap() {
        // `<layout> on (∂ solid)` — the host IS a Surface but a CLOSED shell with no
        // single chart → E-CAP (checker.py 447), NOT E-SORT (the two are mutually
        // exclusive). This case is what the fuzz_sem mount lever surfaced.
        assert_eq!(
            codes("s = shape {\n  part b = grid(rows:2, cols:2) on (∂ cube((1,1,1))) of { cube(1) }\n}"),
            vec!["E-CAP"]
        );
    }

    #[test]
    fn mount_on_holed_flat_is_ecap() {
        // `<layout> on <annulus|sector>` — a flat Surface but holed / non-convex, so
        // its chart centre is in the void → E-CAP (checker.py 460).
        assert_eq!(
            codes("s = shape {\n  part b = grid(rows:2, cols:2) on annulus(0.5, 1) of { cube(1) }\n}"),
            vec!["E-CAP"]
        );
        assert_eq!(
            codes("s = shape {\n  part b = grid(rows:2, cols:2) on sector(1, 0, 1.5) of { cube(1) }\n}"),
            vec!["E-CAP"]
        );
    }

    #[test]
    fn mount_metric_pitch_on_curved_selector_is_ecap() {
        // a metric `gap:` on a normalized-only curved selector (conical/spherical/
        // tubular) → E-CAP (checker.py 465); the selector head is resolved through
        // the `on`-clause spine.
        assert_eq!(
            codes("s = shape {\n  part b = grid(gap:0.1) on (conical on cyl(1, 2)) of { cube(1) }\n}"),
            vec!["E-CAP"]
        );
        // a metric-capable selector (cylindrical) does NOT fire.
        assert!(
            codes("s = shape {\n  part b = grid(gap:0.1) on (cylindrical on cyl(1, 2)) of { cube(1) }\n}")
                .iter()
                .all(|c| *c != "E-CAP")
        );
    }

    #[test]
    fn loft_topology_mismatch_is_ecap() {
        // `loft` profiles must agree topologically — both open Paths or both closed
        // loops (a Surface or a closed Path). An open curve lofted to a closed loop
        // is ill-posed → E-CAP (checker.py 5279). Surfaced by the fuzz_sem CSG lever.
        assert_eq!(codes("d = loft(arc((0, 0, 0), 1, 0, 1), disc(1))"), vec!["E-CAP"]);
        assert_eq!(codes("d = loft(circle(1), segment((0,0,0), (1,0,0)))"), vec!["E-CAP"]);
        // matching topology is clean: two open Paths, or two closed loops.
        assert!(codes("d = loft(arc((0, 0, 0), 1, 0, 1), segment((0,0,0), (1,0,0)))")
            .iter()
            .all(|c| *c != "E-CAP"));
        assert!(codes("d = loft(disc(1), quad(1, 1))").iter().all(|c| *c != "E-CAP"));
        // two profiles by position, and nothing else: a third profile used to be
        // dropped, and an unknown named argument used to do nothing (checker.py)
        for src in [
            "d = loft(disc(1), disc(2), disc(3))",
            "d = loft([disc(1)])",
            "d = loft(disc(1))",
            "d = loft(disc(1), disc(2), smooth: true)",
            "d = loft([disc(1), disc(2), disc(3)], ruled: 3)",
            "d = disc(1) |> loft(disc(2), disc(3))",
        ] {
            assert_eq!(codes(src), vec!["E-ARG"], "{src}");
        }
        for src in [
            "d = disc(1) |> loft(disc(2))",
            "d = loft(disc(1), disc(2), ruled: true)",
            "d = loft([disc(1), disc(2)])",
            "d = loft([disc(1), circle(2), disc(3)], ruled: false)",
        ] {
            assert_eq!(codes(src), Vec::<&str>::new(), "{src}");
        }
        assert_eq!(codes("d = loft([disc(1), disc(1), arc((0, 0, 0), 1, 0, 1)])"), vec!["E-CAP"]);
        assert_eq!(codes("d = loft([disc(1), disc(1), cube(1)])"), vec!["E-SORT"]);
        assert_eq!(codes("d = loft(cube(1), disc(1))"), vec!["E-SORT"]);
        assert_eq!(codes("d = loft(disc(1), [disc(1)])"), vec!["E-SORT"]);
        // an Any/unknown operand tolerates (no false positive).
        assert!(codes("s = shape {\n  fn mk() = arc((0, 0, 0), 1, 0, 1)\n  part b = loft(mk(), disc(1))\n}")
            .iter()
            .all(|c| *c != "E-CAP"));
    }

    #[test]
    fn faces_from_inline_operand_is_ebind() {
        // `faces from X` provenance keys on the operand's IDENTITY, so X must NAME
        // the operand (a `let`/part). An inline constructor is a distinct object
        // from the one a boolean consumed → E-BIND (checker.py 5371).
        assert_eq!(codes("d = faces from cube(1)"), vec!["E-BIND"]);
        // a bound reference (a `let`) is clean — it names the operand.
        assert!(codes("s = shape {\n  let cutter = cube(1)\n  part w = faces from cutter\n}")
            .iter()
            .all(|c| *c != "E-BIND"));
        // an inline NON-Solid also trips the sort gate — E-BIND co-fires with E-SORT.
        let cs = codes("d = faces from disc(1)");
        assert!(cs.contains(&"E-BIND"), "expected E-BIND, got {cs:?}");
        assert!(cs.contains(&"E-SORT"), "expected E-SORT too, got {cs:?}");
    }

    #[test]
    fn ratio_outside_unit_band_is_wrange() {
        assert_eq!(wrange("s = shape {\n  param r: ratio in -1..0 = 0\n  part b = cube(1)\n}"), vec!["W-RANGE"]);
        // a ratio wholly inside [0,1] is clean.
        assert!(wrange("s = shape {\n  param r: ratio in 0..1 = 0.5\n  part b = cube(1)\n}").is_empty());
    }

    #[test]
    fn angle_beyond_tau_is_wrange() {
        assert_eq!(wrange("s = shape {\n  param a: angle in 0..10 = 0\n  part b = cube(1)\n}"), vec!["W-RANGE"]);
        // exactly ±tau is fine (`0..tau`, the constant folds).
        assert!(wrange("s = shape {\n  param a: angle in 0..tau = 0\n  part b = cube(1)\n}").is_empty());
    }

    #[test]
    fn nonpositive_scale_is_wrange() {
        assert_eq!(wrange("s = shape {\n  param k: scale in -1..2 = 1\n  part b = cube(1)\n}"), vec!["W-RANGE"]);
    }

    #[test]
    fn degenerate_length_is_wrange() {
        // length lower bound 0 is degenerate — one nudge (upper bound 0.5 is fine).
        assert_eq!(wrange("s = shape {\n  param w: length in 0..0.5 = 0.1\n  part b = cube(1)\n}"), vec!["W-RANGE"]);
    }

    #[test]
    fn animated_length_zero_is_not_wrange() {
        // an animated length is a displacement channel — 0 is its rest, not degenerate.
        let src = "s = shape {\n  param w: length in 0..0.5 = 0\n  animate w loop period:2\n  \
                   part b = cube(1)\n}";
        assert!(wrange(src).is_empty());
    }

    #[test]
    fn animated_joint_dof_length_zero_by_joint_name_is_not_wrange() {
        // a joint DOF's length channel resting at 0, animated by the JOINT's OWN
        // name (the idiomatic spelling — `check_animate`'s `joint_chan` treats
        // `animate rail` as driving DOF `shift`), must not raise the degenerate-
        // zero W-RANGE: `param_is_animated` must recognize the joint-name
        // spelling, not only a literal `animate shift`. Confirmed live corpus
        // false-positive on gantry_arm.aitna:43 before the fix.
        let src = "s = shape {\n  part arm = cube((0.1, 0.1, 1))\n  \
                   anchor rail_axis = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint rail = slide arm to:rail_axis -> shift: length in 0..1.4 rest: 0\n  \
                   animate rail over 0..1.2 pingpong\n}";
        assert!(wrange(src).is_empty(), "got {:?}", wrange(src));
    }

    #[test]
    fn un_animated_joint_dof_length_zero_still_wrange() {
        // false-flag guard: an UN-animated joint DOF resting at 0 must still
        // warn — the joint-name carve-out must not swallow the genuine
        // degenerate case. Fires TWICE (lower bound 0 AND default 0 are each
        // judged separately), matching the reference (`check_text` over the
        // same fixture).
        let src = "s = shape {\n  part arm = cube((0.1, 0.1, 1))\n  \
                   anchor rail_axis = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint rail = slide arm to:rail_axis -> shift: length in 0..1.4 rest: 0\n}";
        assert_eq!(wrange(src), vec!["W-RANGE", "W-RANGE"]);
    }

    #[test]
    fn joint_dof_domain_gets_the_band_lint() {
        // a slide DOF with a ratio domain dipping below 0 warns just like a param.
        let src = "s = shape {\n  part pad = cyl(1, 2)\n  \
                   anchor rail = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint depress = slide pad to:rail -> press: ratio in -1..0 rest: 0\n}";
        assert!(wrange(src).contains(&"W-RANGE"));
    }

    #[test]
    fn material_unit_channel_out_of_range_is_wrange() {
        assert_eq!(wrange("d = material(roughness:2.0)"), vec!["W-RANGE"]);
        assert!(wrange("d = material(roughness:0.4)").is_empty());
    }

    #[test]
    fn material_colour_out_of_range_is_wrange() {
        assert_eq!(wrange("d = material(base_colour:(2, 0, 0))"), vec!["W-RANGE"]);
        assert!(wrange("d = material(base_colour:(0.6, 0.6, 0.65))").is_empty());
    }

    // ---- W-CONST (a param pinned to a single value — steer to `let`) ----

    /// A param's W-CONST codes only (drops the advisory I-UNUSED-PARAM etc.).
    fn wconst(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-CONST").collect()
    }

    #[test]
    fn one_element_choice_set_is_wconst() {
        assert_eq!(
            wconst("s = shape {\n  param a: angle in <0.5> = 0.5\n  part b = cube(1)\n}\n"),
            vec!["W-CONST"]
        );
        // 2+ choices vary — clean.
        assert!(wconst("s = shape {\n  param a: angle in <0.5, 1.0> = 0.5\n  part b = cube(1)\n}\n").is_empty());
    }

    #[test]
    fn degenerate_single_value_range_is_wconst() {
        assert_eq!(
            wconst("s = shape {\n  param a: angle in 1..1 = 1\n  part b = cube(1)\n}\n"),
            vec!["W-CONST"]
        );
        // a real range (distinct bounds) can vary — clean.
        assert!(wconst("s = shape {\n  param a: angle in 0..1 = 0.5\n  part b = cube(1)\n}\n").is_empty());
    }

    #[test]
    fn joint_dof_pinned_domain_is_not_wconst() {
        // `check_joint` calls `check_param_domain` (W-RANGE) directly, never
        // `check_param` — a joint DOF domain does NOT get the W-CONST nudge,
        // unlike a param statement.
        let src = "s = shape {\n  part pad = cyl(1, 2)\n  \
                   anchor rail = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint depress = slide pad to:rail -> press: ratio in 0..0 rest: 0\n}\n";
        assert!(wconst(src).is_empty());
    }

    // ---- E-CONSTR (a param/DOF DEFAULT that contradicts its own `in …` domain) ----

    /// A param's default-in-domain E-CONSTR codes only. (E-CONSTR is not in
    /// SEM_CODES, so parity can't see it — these unit tests + the corpus
    /// cleanliness guard are the whole safety net.)
    fn constr(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "E-CONSTR").collect()
    }

    #[test]
    fn range_default_outside_domain_is_econstr() {
        // ratio 1.5 lies outside the author's own `0..1` — self-contradiction.
        // (angle band is ±tau, so this fires ONLY E-CONSTR — W-RANGE stays silent,
        // isolating the default-in-domain check. Verified against the reference.)
        assert_eq!(
            constr("s = shape {\n  param r: angle in 0..1 = 1.5\n  part b = cube(1)\n}\n"),
            vec!["E-CONSTR"]
        );
    }

    #[test]
    fn choice_default_not_in_set_is_econstr() {
        assert_eq!(
            constr("s = shape {\n  param n: count in <1, 2, 3> = 5\n  part b = cube(1)\n}\n"),
            vec!["E-CONSTR"]
        );
    }

    #[test]
    fn reversed_range_default_inside_is_clean() {
        // a reversed range (lo > hi) is a LEGAL value — judge membership by the
        // interval it spans: 0.5 ∈ [0, 1], so no E-CONSTR (guards over-emission).
        assert!(constr("s = shape {\n  param r: ratio in 1..0 = 0.5\n  part b = cube(1)\n}\n").is_empty());
    }

    #[test]
    fn default_inside_domain_is_clean() {
        assert!(constr("s = shape {\n  param r: ratio in 0..1 = 0.8\n  part b = cube(1)\n}\n").is_empty());
        assert!(constr("s = shape {\n  param n: count in <1, 2, 3> = 2\n  part b = cube(1)\n}\n").is_empty());
    }

    #[test]
    fn non_literal_default_or_bounds_is_clean() {
        // a non-const-foldable default (references another param) can't be judged
        // at compile time — skip, don't guess. Same when a bound isn't literal.
        assert!(constr("s = shape {\n  param lo: length in 0..2 = 1\n  \
                        param w: length in 0..1 = lo\n  part b = cube(1)\n}\n")
            .is_empty());
        assert!(constr("s = shape {\n  param lo: length in 0..2 = 1\n  \
                        param w: length in 0..lo = 1.5\n  part b = cube(1)\n}\n")
            .is_empty());
    }

    #[test]
    fn joint_dof_default_outside_domain_is_econstr() {
        // SCOPE PIN (the mirror of `joint_dof_pinned_domain_is_not_wconst`):
        // unlike W-CONST — which lives in `check_param`'s tail and so NEVER
        // reaches a DOF — the default-in-domain E-CONSTR lives in
        // `check_param_domain`, and `check_joint` synthesizes a `ParamStmt`
        // carrying the DOF's default (`= st.dof_default`) and calls it directly.
        // So a joint DOF whose rest contradicts its domain DOES fire E-CONSTR.
        // (Confirmed against the Python reference via `= 1.5`.)
        let src = "s = shape {\n  \
                   part upper = box((-0.03, -0.03, 0.06), (0.03, 0.03, 0.46))\n  \
                   anchor sh_ax = axis(segment((-0.05, 0, 0.06), (0.05, 0, 0.06)))\n  \
                   joint sh = hinge upper to:sh_ax -> a: angle in 0..1 rest: 1.5\n}\n";
        assert_eq!(constr(src), vec!["E-CONSTR"]);
        // and a DOF whose rest sits inside its domain stays clean.
        let ok = "s = shape {\n  \
                  part upper = box((-0.03, -0.03, 0.06), (0.03, 0.03, 0.46))\n  \
                  anchor sh_ax = axis(segment((-0.05, 0, 0.06), (0.05, 0, 0.06)))\n  \
                  joint sh = hinge upper to:sh_ax -> a: angle in 0..1 rest: 0.5\n}\n";
        assert!(constr(ok).is_empty());
    }

    // ---- W-EASE (a literal bezier control-point time outside [0,1]) ----

    fn wease(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-EASE").collect()
    }

    #[test]
    fn bezier_x1_outside_unit_band_is_wease() {
        assert_eq!(wease("e = bezier(1.5, 0, 1, 1)\n"), vec!["W-EASE"]);
    }

    #[test]
    fn bezier_x2_outside_unit_band_is_wease() {
        assert_eq!(wease("e = bezier(0, 0, 1.5, 1)\n"), vec!["W-EASE"]);
    }

    #[test]
    fn bezier_in_unit_band_is_clean() {
        assert!(wease("e = bezier(0.25, 0, 0.75, 1)\n").is_empty());
        // endpoints 0/1 are inclusive — clean.
        assert!(wease("e = bezier(0, 0, 1, 1)\n").is_empty());
    }

    // ---- E-POLYGON-FLAT (a `polygon` point with a refused non-zero z) ----

    fn epolyflat(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "E-POLYGON-FLAT").collect()
    }

    #[test]
    fn polygon_nonzero_z_is_epolyflat() {
        assert_eq!(
            epolyflat("d = polygon([(0,0,1),(1,0,0),(0,1,0)])\n"),
            vec!["E-POLYGON-FLAT"]
        );
    }

    #[test]
    fn polygon_z_zero_is_clean() {
        assert!(epolyflat("d = polygon([(0,0,0),(1,0,0),(0,1,0)])\n").is_empty());
        // 2-component (no z at all) points are also clean.
        assert!(epolyflat("d = polygon([(0,0),(1,0),(0,1)])\n").is_empty());
    }

    // ---- W-REVOLVE-FLAT (a revolve of a flat XY-plane profile) ----

    fn wrevflat(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-REVOLVE-FLAT").collect()
    }

    fn irevband(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "I-REVOLVE-BAND").collect()
    }

    #[test]
    fn centred_flat_prim_revolve_is_wrevflat() {
        // a bare flat prim on the axis lathes a flat washer.
        assert_eq!(wrevflat("d = disc(1) |> revolve(tau)\n"), vec!["W-REVOLVE-FLAT"]);
        assert_eq!(
            wrevflat("d = sector(1, 0, pi / 2) |> revolve(tau)\n"),
            vec!["W-REVOLVE-FLAT"]
        );
        assert_eq!(wrevflat("d = quad(1, 2) |> revolve(tau)\n"), vec!["W-REVOLVE-FLAT"]);
    }

    #[test]
    fn let_resolved_flat_profile_is_wrevflat() {
        // the profile is a `let`-bound flat prim (mirrors sensor_dome's
        // `let dome_profile = sector(...)` then `dome_profile |> revolve(tau)`).
        let src = "s = shape {\n  let prof = sector(1, 0, pi / 2)\n  \
                   part dome = prof |> revolve(tau)\n}\n";
        assert_eq!(wrevflat(src), vec!["W-REVOLVE-FLAT"]);
    }

    #[test]
    fn off_axis_known_offset_is_irevband_not_wrevflat() {
        // moved OFF the axis by a KNOWN literal offset → the improvement advisory
        // (a real flat ring band), NOT the warning.
        let src = "d = disc(0.2) |> move((1, 0, 0)) |> revolve(tau)\n";
        assert!(wrevflat(src).is_empty());
        assert_eq!(irevband(src), vec!["I-REVOLVE-BAND"]);
    }

    #[test]
    fn polygon_dropped_z_revolve_yields_to_epolyflat() {
        // a z-bearing polygon profile is left to E-POLYGON-FLAT (a HARD error, no
        // extra advisory on top): `lint_revolve_flat` sees the polygon trips
        // `polygon_dropped_z` and returns without adding a W-REVOLVE-FLAT.
        // (E-POLYGON-FLAT itself is emitted by the polygon prim arm; note a
        // literal prim directly under `revolve` is inferred twice by the
        // pre-existing DISTRIBUTIVE_UNARY group-map preamble, so it can appear
        // more than once — orthogonal to this slice, so we assert PRESENCE, not
        // count.)
        let src = "d = polygon([(0,0,1),(1,0,0),(0,1,0)]) |> revolve(tau)\n";
        assert!(wrevflat(src).is_empty());
        assert!(codes(src).contains(&"E-POLYGON-FLAT"));
    }

    #[test]
    fn rotated_profile_revolve_is_clean() {
        // `rotx` tips the profile upright — a genuine solid of revolution, no nudge.
        assert!(wrevflat("d = disc(1) |> rotx(pi / 2) |> revolve(tau)\n").is_empty());
        assert!(irevband("d = disc(1) |> rotx(pi / 2) |> revolve(tau)\n").is_empty());
    }

    #[test]
    fn off_axis_unknown_offset_is_wrevflat() {
        // an off-axis move whose offset is NOT a literal vector → certainty drops,
        // so it falls back to W-REVOLVE-FLAT (not the band advisory).
        let src = "s = shape {\n  param k: distance in 0..1 = 0.5\n  \
                   part b = disc(0.2) |> move((k, 0, 0)) |> revolve(tau)\n}\n";
        assert_eq!(wrevflat(src), vec!["W-REVOLVE-FLAT"]);
        assert!(irevband(src).is_empty());
    }

    // ---- W-FRAMESET-PART (a part whose sort is a FrameSet renders nothing) ----

    fn wframesetpart(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-FRAMESET-PART").collect()
    }

    #[test]
    fn bare_ring_part_is_wframesetpart() {
        assert_eq!(
            wframesetpart("s = shape {\n  part b = ring(count:6, radius: 1)\n}\n"),
            vec!["W-FRAMESET-PART"]
        );
    }

    #[test]
    fn stamped_ring_part_is_not_wframesetpart() {
        // `ring … of { … }` STAMPS geometry per pose — a Group, not a bare
        // FrameSet — so it does NOT get the nudge (mirrors the reference's
        // `"of" in e.blocks or e.clause_expr.get("of")` guard).
        assert!(wframesetpart(
            "s = shape {\n  part b = ring(count:6, radius: 1) of { cube(1) }\n}\n"
        )
        .is_empty());
    }

    #[test]
    fn ordinary_solid_part_is_not_wframesetpart_or_wpathpart() {
        let src = "s = shape {\n  part b = cube(1)\n}\n";
        assert!(codes(src)
            .into_iter()
            .all(|c| c != "W-FRAMESET-PART" && c != "W-PATH-PART"));
    }

    // ---- W-PATH-PART (a part whose sort is a Path renders to zero geometry) ----

    fn wpathpart(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-PATH-PART").collect()
    }

    #[test]
    fn circle_part_steers_to_disc_sibling() {
        let src = "s = shape {\n  part b = circle(1)\n}\n";
        assert_eq!(wpathpart(src), vec!["W-PATH-PART"]);
        let prog = parse(src).expect("fixture parses");
        let hit = check(&prog)
            .into_iter()
            .find(|d| d.code == "W-PATH-PART")
            .expect("W-PATH-PART emitted");
        assert!(hit.msg.contains("disc"), "expected the disc steer, got: {}", hit.msg);
    }

    #[test]
    fn rect_part_steers_to_quad_sibling() {
        let src = "s = shape {\n  part b = rect(1, 2)\n}\n";
        assert_eq!(wpathpart(src), vec!["W-PATH-PART"]);
        let prog = parse(src).expect("fixture parses");
        let hit = check(&prog)
            .into_iter()
            .find(|d| d.code == "W-PATH-PART")
            .expect("W-PATH-PART emitted");
        assert!(hit.msg.contains("quad"), "expected the quad steer, got: {}", hit.msg);
    }

    #[test]
    fn polyline_part_has_no_sibling_generic_message() {
        let src = "s = shape {\n  part b = polyline([(0,0,0),(1,0,0)])\n}\n";
        assert_eq!(wpathpart(src), vec!["W-PATH-PART"]);
        let prog = parse(src).expect("fixture parses");
        let hit = check(&prog)
            .into_iter()
            .find(|d| d.code == "W-PATH-PART")
            .expect("W-PATH-PART emitted");
        assert!(
            hit.msg.contains("sweep"),
            "expected the generic sweep-a-body steer, got: {}",
            hit.msg
        );
    }

    // ---- E-SORT (dimension-by-sort + arg-sort) ----

    #[test]
    fn extrude_dimension_by_sort() {
        // Path outline → Surface (no error); Surface fill → Solid (no error);
        // a Solid operand is neither → E-SORT.
        assert!(codes("d = extrude(circle(1), 0.2)").is_empty());
        assert!(codes("d = extrude(disc(1), 0.2)").is_empty());
        assert_eq!(codes("d = extrude(cube(1), 0.2)"), vec!["E-SORT"]);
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
    fn a_plain_angle_beyond_one_turn_is_w_range() {
        for e in [
            "cube(1) |> rotz(30)",
            "cube(1) |> rotate(-90, (0, 0, 1))",
            "segment((1, 0, 0), (1, 0, 1)) |> revolve(360)",
            "sector(1, a0: 0, a1: 90) |> extrude(0.1)",
            "cube(1 + cos(60))",
            "cube(1) |> rotz(360 / 8)",
        ] {
            assert!(codes(&format!("d = {e}")).contains(&"W-RANGE"), "{e}");
        }
        for e in ["rotz(6.28)", "rotz(-4)", "rotz(2 * tau)", "rotz(400°)", "rotz(3◌)"] {
            assert!(!codes(&format!("d = cube(1) |> {e}")).contains(&"W-RANGE"), "{e}");
        }
        let shape = |body: &str| codes(&format!("s = shape {{\n{body}\n}}"));
        let call = "fn t(a: angle): Solid = cube(1) |> rotz(a)\npart p = t(45)";
        assert!(shape(call).contains(&"W-RANGE"));
        let over = "param spin: angle = 0\npart p = cube(1) |> rotz(spin)\n\
                    animate spin over 0..360 loop period: 2";
        assert!(shape(over).contains(&"W-RANGE"));
        assert!(shape("let a = 45\npart p = cube(1) |> rotz(a)").contains(&"W-RANGE"));
    }

    #[test]
    fn a_relation_needs_a_target_that_exists() {
        let rig = |tail: &str| {
            codes(&format!(
                "s = shape {{\npart body = cube(1)\npart lid = cube(0.5) |> move((0, 0, 1))\n{tail}\n}}"
            ))
        };
        assert!(rig("joint open = hinge lid -> a: angle in 0..1").contains(&"E-DOF"));
        let open = "joint open = hinge lid to: axis((0, 0, 1)) -> a: angle in 0..1";
        assert!(!rig(open).iter().any(|c| c.starts_with("E-")));
        let bad = format!("{open}\njoint bad = spin body to: axis((0, 0, 1)) -> c = open");
        assert!(rig(&bad).contains(&"E-DOF-DRIVER"));
        assert!(rig("attach lid to: body.nothing").contains(&"E-PORT-MISSING"));
    }

    #[test]
    fn a_profile_and_a_size_have_their_sorts() {
        assert_eq!(codes("d = cube(0.1) |> revolve(tau)"), vec!["E-SORT"]);
        assert_eq!(codes("d = quad(1, 1) |> extrude((0, 0, 1))"), vec!["E-SORT"]);
        assert_eq!(codes("d = cube(1) |> shell((0, 0, 1))"), vec!["E-SORT"]);
        assert_eq!(codes("d = cube(1) |> rotz((0, 0, 1))"), vec!["E-SORT"]);
        let solid = "d = sweep(cube(1)) along segment((0, 0, 0), (0, 0, 1))";
        assert_eq!(codes(solid), vec!["E-SORT"]);
        let twice = "d = segment((1, 0, 0), (1, 0, 1)) |> revolve(tau) |> revolve(tau)";
        assert_eq!(codes(twice), vec!["E-CAP"]);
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

    // ---- W-DOF-UNITS (a slide/travel DOF whose units can't be read off) ----

    /// A joint's W-DOF-UNITS codes only.
    fn wdofunits(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-DOF-UNITS").collect()
    }

    #[test]
    fn slide_undecidable_driver_is_wdofunits() {
        // an opaque coupled expression (`sin(phase)`) → kind None → the
        // undecidable variant (build with the historic default).
        let src = "s = shape {\n  param phase: angle in 0..1 = 0.5\n  \
                   part b = cyl(1, 2)\n  \
                   anchor pin = segment((0,0,0), (1,0,0))\n  \
                   joint sw = slide b to:pin -> t = sin(phase)\n}";
        assert_eq!(wdofunits(src), vec!["W-DOF-UNITS"]);
    }

    #[test]
    fn slide_railless_kind_is_wdofunits() {
        // a typed-but-railless kind (`velocity` is not ratio/distance/length).
        let src = "s = shape {\n  part b = cyl(1, 2)\n  \
                   anchor pin = segment((0,0,0), (1,0,0))\n  \
                   joint sw = slide b to:pin -> t: angle in 0..1\n}";
        assert_eq!(wdofunits(src), vec!["W-DOF-UNITS"]);
    }

    #[test]
    fn travel_undecidable_driver_is_wdofunits() {
        // `travel` shares the decider (default = fraction of the path).
        let src = "s = shape {\n  param phase: angle in 0..1 = 0.5\n  \
                   part b = cyl(1, 2)\n  \
                   anchor pin = segment((0,0,0), (1,0,0))\n  \
                   joint sw = travel b to:pin -> t = sin(phase)\n}";
        assert_eq!(wdofunits(src), vec!["W-DOF-UNITS"]);
    }

    #[test]
    fn travel_dof_defaults_to_ratio_no_wdofunits() {
        // a `travel` whose DOF omits its kind/domain gets the parse-time default
        // (`ratio in 0..1`), so its units decide cleanly — no W-DOF-UNITS. Mirrors
        // the reference `parse_joint` travel block.
        let base = "s = shape {\n  part b = cyl(1, 2)\n  \
                    anchor pin = segment((0,0,0), (1,0,0))\n  ";
        // `-> t` (name only) and `-> t: ratio` (no domain) both accept cleanly:
        // the domain default accounts for the freed DOF (no E-DOF) and the ratio
        // kind reads its units (no W-DOF-UNITS).
        for tail in ["joint sw = travel b to:pin -> t\n}", "joint sw = travel b to:pin -> t: ratio\n}"] {
            let src = format!("{base}{tail}");
            assert!(codes(&src).is_empty(), "clean travel: {tail} → {:?}", codes(&src));
        }
    }

    #[test]
    fn bare_travel_is_edof_only_not_wdofunits() {
        // a bare `travel` (no `-> …`) stays an E-DOF error (the DOF is anonymous —
        // a travel must name its DOF), but the defaulted `ratio` kind keeps
        // W-DOF-UNITS quiet — matching the reference's single E-DOF verdict.
        let src = "s = shape {\n  part b = cyl(1, 2)\n  \
                   anchor pin = segment((0,0,0), (1,0,0))\n  \
                   joint sw = travel b to:pin\n}";
        assert_eq!(codes(src), vec!["E-DOF"]);
    }

    #[test]
    fn slide_ratio_and_distance_dofs_are_clean() {
        // a `ratio` DOF (fraction of the rail) and a `distance` DOF (absolute
        // units) both decide cleanly — no nudge.
        let ratio = "s = shape {\n  part b = cyl(1, 2)\n  \
                     anchor pin = segment((0,0,0), (1,0,0))\n  \
                     joint sw = slide b to:pin -> t: ratio in 0..1\n}";
        assert!(wdofunits(ratio).is_empty());
        let dist = "s = shape {\n  part b = cyl(1, 2)\n  \
                    anchor pin = segment((0,0,0), (1,0,0))\n  \
                    joint sw = slide b to:pin -> t: distance in 0..1\n}";
        assert!(wdofunits(dist).is_empty());
    }

    #[test]
    fn hinge_dof_never_gets_wdofunits() {
        // W-DOF-UNITS is a slide/travel row; a hinge's untyped driver stays clean
        // of it (the hinge branch only ever raises E-DOF).
        let src = "s = shape {\n  param phase: angle in 0..1 = 0.5\n  \
                   part b = cyl(1, 2)\n  \
                   anchor pin = axis(segment((0,0,0), (0,0,1)))\n  \
                   joint sw = hinge b to:pin -> t = sin(phase)\n}";
        assert!(wdofunits(src).is_empty());
    }

    // ---- E-CAP (capability facets on the inferred sort) ----

    #[test]
    fn extrude_nonplanar_surface_is_ecap() {
        // a curved (non-Planar) Surface has the right SORT but wrong FACET.
        assert_eq!(codes("d = extrude(cylindrical on cyl(1,2), 0.2)"), vec!["E-CAP"]);
        // a planar surface extrudes cleanly.
        assert!(codes("d = extrude(disc(1), 0.2)").is_empty());
    }

    #[test]
    fn round_of_curved_surface_is_ecap() {
        assert_eq!(codes("d = round(cylindrical on cyl(1,2))"), vec!["E-CAP"]);
    }

    #[test]
    fn fill_open_path_is_ecap() {
        assert_eq!(codes("d = fill(arc((0, 0, 0), 1, 0, 1))"), vec!["E-CAP"]);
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
        // The host must be a FACE (a `planar on …` selector), not the whole solid —
        // a mark on a whole Solid is itself E-SORT (`_inf_charted_embed`).
        let src = "s = shape {\n  part base = cube(1)\n  \
                   surface top = planar(normal: (0, 0, 1)) on base\n  \
                   surface m = disc(0.1) on top @ (50%, 50%)\n}";
        assert!(codes(src).is_empty());
    }

    #[test]
    fn charted_mark_host_gates() {
        // `_inf_charted_embed` (checker.py 480) host/profile gates.
        // a mark on a whole Solid is not a face → E-SORT.
        assert_eq!(
            esort("s = shape {\n  part b = cube(1)\n  \
                   surface m = disc(0.1) on b @ (50%, 50%)\n}"),
            vec!["E-SORT"]
        );
        // a mark on a non-Surface (a Path) → E-SORT.
        assert_eq!(
            esort("s = shape {\n  surface m = disc(0.1) on arc((0, 0, 0), 1, 0, 1) @ (50%, 50%)\n}"),
            vec!["E-SORT"]
        );
        // any flat shape is a mark; a Path, a Solid and a part are not
        for (shape, want) in [
            ("annulus(0.1, 0.2)", None),
            ("(disc(0.2) ∖ disc(0.1))", None),
            ("(quad(0.4) |> round(0.1))", None),
            ("badge", None),
            ("(circle(0.1) |> rotz(1))", Some("E-SORT")),
            ("(cube(1) ∪ cube(2))", Some("E-SORT")),
            ("b", Some("E-SORT")),
            ("cube(1)", Some("E-ARG")),
        ] {
            let got = codes(&format!(
                "s = shape {{\n  part b = cube(1)\n  let badge = ngon(6, 0.1)\n  \
                 surface top = planar(normal: (0, 0, 1)) on b\n  \
                 surface m = {shape} on top @ (50%, 50%)\n  emboss m depth: 0.1\n}}"
            ));
            let errors: Vec<_> = got.iter().filter(|c| c.starts_with("E-")).collect();
            assert_eq!(errors.first().map(|c| **c), want, "{shape}: {got:?}");
        }
        // a closed shell (`∂ solid`) has no single chart → E-CAP.
        let shell = codes("s = shape {\n  part b = cube(1)\n  \
                           surface sh = ∂ b\n  \
                           surface m = disc(0.1) on sh @ (50%, 50%)\n}");
        assert!(shell.contains(&"E-CAP"), "closed-shell mark → E-CAP, got {shell:?}");
    }

    #[test]
    fn map_faces_closure_element_is_not_closed() {
        // TODO "map (faces s)'s element type inherits Closed from the parent
        // shell": on the Python reference, `_inf_Closure` typed an annotated
        // closure param purely from `ann_type` (the OPTIMISTIC full row for a
        // sort, including Closed for Surface — meant so a capability-REQUIRING
        // check doesn't false-positive on an erased row, but wrong for Closed,
        // which gates the OTHER way). A `map(faces s)` closure's `f: Surface`
        // param was thus wrongly typed Closed, so a mark host (`_inf_charted_
        // embed`) refused a per-face element with a diagnostic describing the
        // PARENT shell. `infer_closure` here (line ~6357) never consulted the
        // param annotation at all — every param types `Any` regardless — so
        // this checker never inherited Closed and needs no change; these tests
        // pin that BOTH directions already agree with the (now-)fixed Python
        // reference, so `diag_surface` stays 0-divergent with no Rust edit.
        let panels = "s = shape {\n  part blk = cube((0.5, 0.5, 0.5))\n  \
                      part panels = map(faces(blk)) of { f: Surface -> f |> thicken(0.01) }\n}";
        assert!(codes(panels).is_empty(), "panelling idiom stays clean, got {:?}", codes(panels));

        let badges = "s = shape {\n  part blk = cube((0.5, 0.5, 0.5))\n  \
                      surface badges = map(faces(blk)) of { f: Surface -> (disc(0.1) on f) @ center }\n}";
        assert!(
            codes(badges).is_empty(),
            "a mark host per mapped face is a single open patch, not Closed — got {:?}",
            codes(badges)
        );

        // the `edges` half (§10 "the CHASE" idiom): each closure call gets ONE
        // open edge — never a Closed loop.
        let rails = "s = shape {\n  part blk = cube((0.5, 0.5, 0.5))\n  \
                     part rails = map(edges(blk)) of { e: Path -> sweep(disc(0.02)) along e }\n}";
        assert!(codes(rails).is_empty(), "edge-chase idiom stays clean, got {:?}", codes(rails));

        // control: the gate keeps its teeth — a genuinely CLOSED shell (the
        // whole boundary, not one mapped face) still refuses.
        let shell = codes("s = shape {\n  part blk = cube((0.5, 0.5, 0.5))\n  \
                           surface badge = (disc(0.1) on (∂ blk)) @ center\n}");
        assert!(shell.contains(&"E-CAP"), "closed-shell mark still refuses, got {shell:?}");
    }

    #[test]
    fn finish_uv_bad_mode_is_edelim() {
        // `check_finish` (checker.py 4738): a `uv:` mode outside box/triplanar/
        // generated/chart is E-DELIM.
        assert_eq!(
            codes("s = shape {\n  part b = cube(1)\n  \
                   finish b with:material(name: \"m\") uv:wobble\n}"),
            vec!["E-DELIM"]
        );
        // a valid mode is clean.
        assert!(codes(
            "s = shape {\n  part b = cube(1)\n  \
             finish b with:material(name: \"m\") uv:triplanar\n}"
        )
        .is_empty());
    }

    #[test]
    fn relief_depth_constr_anim_cap() {
        // valid mark host used across the relief-gate cases.
        let mk = |body: &str| {
            format!(
                "s = shape {{\n  part b = cube(1)\n  \
                 surface top = planar(normal: (0, 0, 1)) on b\n  \
                 surface m = disc(0.2) on top @ (50%, 50%)\n{body}\n}}"
            )
        };
        // a valid emboss is clean.
        assert!(codes(&mk("  emboss m depth:0.1")).is_empty());
        // a non-positive depth literal → E-CONSTR (both emboss and engrave).
        assert_eq!(codes(&mk("  emboss m depth:-0.1")), vec!["E-CONSTR"]);
        assert_eq!(codes(&mk("  engrave m depth:0")), vec!["E-CONSTR"]);
        // a mark whose ultimate host is a Surface-shell part → E-CAP.
        let shell = "s = shape {\n  part sh = quad(2, 2)\n  \
                     surface top = planar(normal: (0, 0, 1)) on sh\n  \
                     surface m = disc(0.2) on top @ (50%, 50%)\n  \
                     emboss m depth:0.1\n}";
        assert!(codes(shell).contains(&"E-CAP"), "surface-shell host → E-CAP, got {:?}", codes(shell));
        // an ANIMATED depth param → E-ANIM.
        let anim = "s = shape {\n  param dd: distance in 0..1 = 0.2\n  \
                    animate dd over 0..1 period:1\n  part b = cube(1)\n  \
                    surface top = planar(normal: (0, 0, 1)) on b\n  \
                    surface m = disc(0.2) on top @ (50%, 50%)\n  \
                    emboss m depth:dd\n}";
        assert!(codes(anim).contains(&"E-ANIM"), "animated depth → E-ANIM, got {:?}", codes(anim));
    }

    // ---------------- E-ARG (arity / channels / enum-word slots) ----------------

    #[test]
    fn prim_arity_and_named_are_earg() {
        assert_eq!(codes("d = cyl(1)"), vec!["E-ARG"]); // needs 2 args
        assert_eq!(codes("d = cube(1, 2, 3)"), vec!["E-ARG"]); // needs 1
        assert_eq!(codes("d = cyl(radius:1, height:2, bogus:3)"), vec!["E-ARG"]); // unknown named
        assert_eq!(codes("d = cyl(1, radius:2)"), vec!["E-ARG"]); // radius given twice
        // named + positional that DON'T collide, correct count — clean.
        assert!(codes("d = cyl(radius:1, height:2)").is_empty());
        assert!(codes("d = cyl(1, 2)").is_empty());
    }

    #[test]
    fn prim_clause_is_earg_not_ename() {
        // a Solid can't embed on a face; and the host `foo` must NOT be resolved
        // (the reference's `_infer_named` skips clauses) — so no spurious E-NAME.
        assert_eq!(codes("d = cube(1) on foo"), vec!["E-ARG"]);
    }

    #[test]
    fn material_texture_channels_are_earg() {
        assert_eq!(codes("d = material"), vec!["E-ARG"]); // bare constructor
        assert_eq!(codes("d = texture"), vec!["E-ARG"]);
        assert_eq!(codes("d = material((1,1,1))"), vec!["E-ARG"]); // positional
        assert_eq!(codes("d = material(shininess:0.5)"), vec!["E-ARG"]); // unknown channel
        assert_eq!(codes("d = texture(scale:2)"), vec!["E-ARG"]); // no source
        assert_eq!(codes("d = texture(image:\"x.png\", pattern:checker)"), vec!["E-ARG"]); // both
        assert_eq!(codes("d = texture(pattern:zigzag)"), vec!["E-ARG"]); // unknown pattern
        assert_eq!(codes("d = texture(pattern:checker, pitch:0)"), vec!["E-ARG"]); // pitch <= 0
        assert_eq!(codes("d = texture(pattern:noise, range:(0.1,0.2,0.3))"), vec!["E-ARG"]); // range not a pair
        // valid channels — clean.
        assert!(codes("d = material(base_colour:(0.6,0.6,0.65), roughness:0.4)").is_empty());
        assert!(codes("d = texture(pattern:checker, scale:8)").is_empty());
        // R10: an old `colour` key is E-ARG, and the message names the new key
        assert_eq!(
            diags("d = material(base_color:(1,0,0))"),
            vec![("E-ARG", "`base_color` is spelled `base_colour`".to_string())]
        );
        assert_eq!(
            diags("d = texture(pattern:checker, colors:[(1,0,0),(0,0,1)])"),
            vec![("E-ARG", "`colors` is spelled `colours`".to_string())]
        );
        // `pattern(kind, scale:|pitch:)` — the raw field; every other key is E-ARG
        assert!(codes("d = pattern(wave, scale:8)").is_empty());
        assert!(codes("d = pattern(noise, pitch:0.01)").is_empty());
        assert!(codes("d = pattern(checker)").is_empty());
        assert_eq!(codes("d = pattern(wave, scale:8, colours:[(1,0,0),(0,0,1)])"), vec!["E-ARG"]);
        assert_eq!(codes("d = pattern(wave, scale:8, range:(0.2,0.4))"), vec!["E-ARG"]);
        assert_eq!(codes("d = pattern(scale:8)"), vec!["E-ARG"]); // no kind
        assert_eq!(codes("d = pattern(wave, noise)"), vec!["E-ARG"]); // two kinds
        assert_eq!(codes("d = pattern(swirl)"), vec!["E-ARG"]); // unknown kind
        assert_eq!(codes("d = pattern(8)"), vec!["E-SORT"]); // kind not a name
        assert_eq!(codes("d = pattern(noise, scale:2, pitch:0.5)"), vec!["E-ARG"]);
        assert_eq!(codes("d = pattern(noise, pitch:0)"), vec!["E-ARG"]);
    }

    #[test]
    fn combinator_and_pipe_op_args_are_earg() {
        assert_eq!(codes("d = ring(count:6, wibble:2)"), vec!["E-ARG"]); // typo'd key
        assert_eq!(codes("d = radial(count:6, gap:2)"), vec!["E-ARG"]); // gap/spread hint
        assert_eq!(codes("d = panel(cube(1), 0.2)"), vec!["E-ARG"]); // positional past subject
        // a good combinator key set — clean.
        assert!(codes("d = ring(count:6, radius:2) of { cube(1) }").is_empty());
    }

    #[test]
    fn bare_grid_3tuple_gap_is_earg() {
        // A bare `grid` (no `on` host) is a 2-D rows×cols lattice — a literal
        // 3+-tuple `gap:` has no third axis to price (TODO "bare grid SILENTLY
        // DROPS the z of gap:"; ports checker.py `_inf_Call`). ARITY, not
        // value: refused even when z is 0.
        assert_eq!(
            codes("s = shape {\n  part b = grid(rows:2, cols:2, gap:(0.3, 0.3, 0.9)) of { cube(0.05) }\n}"),
            vec!["E-ARG"]
        );
        assert_eq!(
            codes("s = shape {\n  part b = grid(rows:2, cols:2, gap:(0.3, 0.3, 0.0)) of { cube(0.05) }\n}"),
            vec!["E-ARG"]
        );
        // positional gap (slot 2) is the SAME arity gate.
        assert_eq!(
            codes("s = shape {\n  part b = grid(2, 2, (0.3, 0.3, 0.9)) of { cube(0.05) }\n}"),
            vec!["E-ARG"]
        );
        // a 2-tuple gap stays valid — the intended 2-D metric pitch.
        assert!(codes(
            "s = shape {\n  part b = grid(rows:2, cols:2, gap:(0.3, 0.3)) of { cube(0.05) }\n}"
        )
        .is_empty());
        // a scalar gap is honoured (broadcasts across rows/cols), not refused.
        assert!(codes(
            "s = shape {\n  part b = grid(rows:2, cols:2, gap:0.3) of { cube(0.05) }\n}"
        )
        .is_empty());
        // a non-literal (let-bound) gap can't be sized here — checker-silent;
        // the evaluator carries the matching runtime backstop (compile.rs
        // `grid_gap`).
        assert!(codes(
            "s = shape {\n  let g: Vec3 = (0.3, 0.3, 0.9)\n  part b = grid(rows:2, cols:2, gap:g) of { cube(0.05) }\n}"
        )
        .is_empty());
        // a `grid … on S` (charted mount) was OUT OF SCOPE for THIS gate (the
        // bare-grid-only arity refusal below) — its `gap:` runs through the
        // SEPARATE `_chart_layout`/`chart_layout_grid` path. TODO decision 2
        // (RESEARCH.md "an arg-arity silent-truncation bug hides in TWO
        // places, not one") closed that sibling gap: a charted grid's 3-tuple
        // `gap:` now ALSO fires E-ARG — see
        // `charted_combinator_arg_shape_arity` below, promoted from this
        // negative pin.
        assert!(codes(
            "s = shape {\n  part cutter = cube(1)\n  surface top = planar(normal:(0,0,1)) on cutter\n  part b = grid(rows:2, cols:2, gap:(0.3, 0.3, 0.9)) on top of { cube(0.05) }\n}"
        )
        .contains(&"E-ARG"));
    }

    // TODO decision 2 — the arg-SHAPE sweep. A charted combinator (`grid`/
    // `linear`/`ring`/`radial` … on S`) mounts into a 2-D chart
    // (χ:[0,1]²→Frame, §3.8): `at:` (every charted head), a charted `grid`'s
    // `gap:`/`spread:`, and a charted `linear`'s `offset:`/`gap:`/`spread:`
    // all price at most 2 axes. Ports checker.py `_inf_Call`'s charted-arg-
    // shape block, run_tests.py's matching NEG/POS fixtures.
    #[test]
    fn charted_combinator_arg_shape_arity() {
        let flat_host = "part base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n  \
                          surface top = planar(normal:(0,0,1)) on base\n  ";
        // `at:` — every charted head, 3-tuple refused, 2-tuple stays valid.
        // (Both `at:` literals here are all-scalar — TODO decision 5,
        // DECISIONS.md 2026-07-29 also nudges I-RATIO alongside the E-ARG;
        // `i_ratio_improve_tier` below covers the lint's own fire discipline
        // in isolation.)
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, gap:(0.1,0.1), at:(0.5,0.5,0.9)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-ARG", "I-RATIO"]
        );
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part b = ring(count:4, radius:0.3, at:(0.5,0.5,0.9)) on top of {{ cube(0.02) }}\n}}"
            )),
            vec!["E-ARG", "I-RATIO"]
        );
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, gap:(0.1,0.1), at:(0.5,0.5)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["I-RATIO"]
        );
        // charted `grid` `gap:`/`spread:` — 3-tuple refused, 2-tuple valid.
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, gap:(0.3,0.3,0.9)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-ARG"]
        );
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, spread:(0.2,0.2,0.5)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-ARG", "I-RATIO"]
        );
        assert!(codes(&format!(
            "s = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, gap:(0.3,0.3)) on top of {{ cube(0.05) }}\n}}"
        ))
        .is_empty());
        // charted `linear` — a 3-tuple has no meaning; a dual-axis
        // `(u_spec, v_spec)` (each item itself a tuple/range) has no second
        // axis to price either; a flat 2-tuple IS the range spelling and
        // stays valid.
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part row = linear(count:3, offset:(0.3,0.9,0.9)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-ARG"]
        );
        assert_eq!(
            codes(
                "s = shape {\n  let pad: Surface = disc(0.5)\n  part row = linear(count:5, spread:(0..1, 0.3..0.3)) on pad of { cube(0.02) }\n}"
            ),
            vec!["E-ARG", "I-RATIO"]
        );
        assert_eq!(
            codes(
                "s = shape {\n  let pad: Surface = disc(0.5)\n  part row = linear(count:3, spread:(0.1..0.9)) on pad of { cube(0.02) }\n}"
            ),
            vec!["I-RATIO"]
        );
        // `inset` `size:` — 3-tuple refused, 2-tuple valid.
        assert_eq!(
            codes("s = shape {\n  part base = cube((0.6,0.6,0.1))\n  part hatch = base |> inset(size:(0.4,0.3,0.9)) on (planar(normal:(0,0,1)))\n}"),
            vec!["E-ARG"]
        );
        assert!(codes(
            "s = shape {\n  part base = cube((0.6,0.6,0.1))\n  part hatch = base |> inset(size:(0.4,0.3)) on (planar(normal:(0,0,1)))\n}"
        )
        .is_empty());
    }

    /// TODO "`let` annotations are sort-transparent" (BINDING half, closed
    /// 2026-07-29): a `let x: <numeric-kind> = …` now MINTS the declared sort
    /// onto the bound name (`mint_let_sort`), exactly as `param x: <kind>`
    /// does — so the SAME charted `at:`/`spread:` coordinate-space gate
    /// (`charted_combinator_arg_shape_arity` above, `param`-declared) now also
    /// fires on a `let`-declared distance/ratio. Covers every real binding
    /// site: file-scope `let` (pass 2 of `check`), shape-body `let`
    /// (`walk_member`), and a closure/fn-body block-local `let`
    /// (`walk_member` via `infer_closure`) — mirrors `checker.py`'s
    /// `run_tests.py` NEG/POS additions for the same slice.
    #[test]
    fn let_numeric_kind_mint_reaches_downstream_gates() {
        let flat_host = "part base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n  \
                          surface top = planar(normal:(0,0,1)) on base\n  ";
        // shape-body `let d: Distance` into a charted `at:` — same E-SORT a
        // `param d: distance` fires.
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  let d: Distance = 0.3\n  {flat_host}part b = grid(rows:2, cols:2, at:(d, 0.3)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
        // TWO spellings mint (agent-plans/2026-07-29-numeric-sorts.md): the lowercase
        // PARAM_KIND_SORT keyword (`let d: distance`, mirroring `param d:
        // distance`) is the TODO entry's OWN literal repro spelling AND
        // measured to be the one ~90% of the corpus's numeric `let`
        // annotations actually use — not just the capitalized ANN_SORT
        // spelling above.
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  let d: distance = 0.4\n  {flat_host}part b = grid(rows:2, cols:2, at:(d, 0.5)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
        // the reverse confusion — a `let r: Ratio` into a BARE (worldspace)
        // `at:` — fires the reverse gate a `%` literal fires.
        assert_eq!(
            codes(
                "s = shape {\n  let r: Ratio = 50%\n  part p = grid(rows:2, cols:2, gap:(0.3,0.3), at:(r,0,0)) of { cube(0.05) }\n}"
            ),
            vec!["E-SORT"]
        );
        // boundary: the SAME let-declared distance in `gap:` (metric, charted)
        // or bare `at:` (worldspace) is its legitimate home — stays clean.
        assert!(codes(&format!(
            "s = shape {{\n  let d: Distance = 0.3\n  {flat_host}part b = grid(rows:2, cols:2, gap:(d, 0.3)) on top of {{ cube(0.05) }}\n}}"
        ))
        .is_empty());
        assert!(codes(
            "s = shape {\n  let d: Distance = 0.3\n  part p = grid(rows:2, cols:2, gap:(0.3,0.3), at:(d,0,0)) of { cube(0.05) }\n}"
        )
        .is_empty());
        // an UNANNOTATED let already carried its RHS's inferred sort through (a
        // plain Name lookup) — unchanged by this fix. Fed from a Distance-kind
        // param, the charted `at:` gate still fires.
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  param d: distance in 0..1 = 0.3\n  let e = d\n  {flat_host}part b = grid(rows:2, cols:2, at:(e, 0.3)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
        // cross-numeric-kind CONFORMANCE is deliberately UNCHECKED today (pin,
        // not a decision — agent-plans/2026-07-29-numeric-sorts.md): `let d: Distance = <a
        // Ratio-kind param>` mints Distance with no complaint at the binding
        // site itself.
        assert!(codes(
            "s = shape {\n  param r: ratio in 0..1 = 0.5\n  let d: Distance = r\n  part p = cube(d)\n}"
        )
        .is_empty());
        // a closure/fn-BODY block-local `let` (the `_inf_Block`-equivalent
        // `walk_member` call inside `infer_closure`) mints too.
        assert_eq!(
            codes(
                "fn mk(): Group = {\n  let base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n  let top: Surface = planar(normal:(0,0,1)) on base\n  let d: Distance = 0.3\n  result grid(rows:2, cols:2, at:(d, 0.3)) on top of { cube(0.05) }\n}\ns = shape {\n  part b = mk()\n}"
            ),
            vec!["E-SORT"]
        );
        // file-scope (top-level) `let` mint: the name is declared OUTSIDE any
        // shape and consumed inside one — exercises the `check` pass-2
        // top-level-`Let` binding site specifically (distinct from the
        // shape-body site above).
        assert_eq!(
            codes(&format!(
                "let d: Distance = 0.3\ns = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, at:(d, 0.3)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
    }

    /// agent-plans/2026-07-29-numeric-sorts.md §3.2 / Phase A2 (numeric-sort enforcement
    /// slice): a `%`-literal (`50%`) now mints Ratio in the GENERAL `infer()`
    /// dispatch (`ExprKind::Num`), matching `checker.py::_inf_Num` — not just
    /// the two `leaf_sort`/`numeric_leaf_sorts` helpers local to the charted
    /// at:/spread: gate. Pins that `infer_range` (which calls the general
    /// `infer()`, unrelated to either gate-local helper) now tags a
    /// `50%..80%` Range's element Ratio, so the Range kind-compat gate
    /// (`num_kind_join`/`kind_compat`, `R±R` requires the same tagged
    /// element kind) sees a genuine Ratio-vs-Distance mismatch and fires —
    /// where it used to see Scalar-vs-Distance (untagged-Scalar always
    /// "compatible") and stay silent, a real divergence from the Python
    /// reference (confirmed differentially: this exact source, pre-fix,
    /// parsed clean on Rust and raised E-SORT on Python).
    #[test]
    fn percent_literal_ratio_mint_reaches_range_kind_compat() {
        assert_eq!(
            codes(concat!(
                "s = shape {\n",
                "  param d: distance in 0..2 = 1\n",
                "  let pct = 50%..80%\n",
                "  let dr = 0.1..d\n",
                "  where pct + dr == pct + dr\n",
                "  part c = cube((1, 1, 1))\n",
                "}\n",
            )),
            vec!["E-SORT", "E-SORT"]
        );
    }

    /// agent-plans/2026-07-29-numeric-sorts.md Phase B (numeric-sort enforcement slice, ratified
    /// DECISIONS.md 2026-07-29): ordinary arithmetic's kind propagation
    /// (`kind_join`, `units.rs`) reaches the SAME charted at:/spread: gate the
    /// let-mint test above pins — an UNANNOTATED `let d = f * len` (`f:
    /// ratio`, `len: distance`) now infers `d: Distance` from the RHS
    /// arithmetic alone (`ratio × distance = distance`), so feeding it into a
    /// charted `at:` fires the SAME E-SORT a directly-declared `let d:
    /// Distance` does — proving the propagation isn't just the pure
    /// `kind_join` function in isolation, general inference actually carries
    /// it. Before this phase, `f * len` always erased to Scalar and this
    /// source stayed clean (confirmed differentially via `git stash`, same
    /// method as `percent_literal_ratio_mint_reaches_range_kind_compat`
    /// above).
    #[test]
    fn arithmetic_kind_propagation_reaches_charted_at_gate() {
        let flat_host = "part base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n  \
                          surface top = planar(normal:(0,0,1)) on base\n  ";
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  param f: ratio in 0..1 = 0.5\n  param len: distance in 0..2 = 1\n  let d = f * len\n  {flat_host}part b = grid(rows:2, cols:2, at:(d, 0.3)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
        // the SAME expression in `gap:` (metric, its legitimate home) stays clean.
        assert!(codes(&format!(
            "s = shape {{\n  param f: ratio in 0..1 = 0.5\n  param len: distance in 0..2 = 1\n  let d = f * len\n  {flat_host}part b = grid(rows:2, cols:2, gap:(d, 0.3)) on top of {{ cube(0.05) }}\n}}"
        ))
        .is_empty());
        // a mixed-kind arithmetic result (distance + angle) erases to Scalar —
        // stays clean in the charted `at:` slot (undecidable, not a Distance).
        assert!(codes(&format!(
            "s = shape {{\n  param len: distance in 0..2 = 1\n  param ang: angle in 0..6.28 = 1\n  let d = len + ang\n  {flat_host}part b = grid(rows:2, cols:2, at:(d, 0.3)) on top of {{ cube(0.05) }}\n}}"
        ))
        .is_empty());
    }

    /// `Index / Count = Ratio` (RATIFIED by Alex, 2026-08-17) reaching general
    /// inference, not just the pure `kind_join` table: the ratio kind travels
    /// out of the closure body and into the rotation gate. This is the
    /// DISCRIMINATION the rule buys — a bare `i / n` fed to `rotz` is a
    /// fraction used as radians (refused), while `i / n * tau` is an explicit
    /// turn (clean). The second half only works because the circle constants
    /// carry the Angle kind (`circle_constants_carry_the_angle_kind` above);
    /// before that fix this rule turned the correct spelling into an E-SORT.
    #[test]
    fn index_over_count_is_a_ratio_at_the_rotation_gate() {
        let src = |ang: &str| {
            format!(
                "s = shape {{\n  param n: count in <4,6,8> = 6\n  part p = map(count: n) of {{ i: index -> cube(0.1) |> rotz({ang}) }}\n}}"
            )
        };
        assert_eq!(codes(&src("i / n")), vec!["E-SORT"]);
        assert!(codes(&src("i / n * tau")).is_empty());
        // the corpus idiom — a travel phase — stays clean: a Ratio added to a
        // Ratio driver is a Ratio, which is what the DOF wants.
        assert!(codes(
            "s = shape {\n  param drive: ratio in 0..1 = 0\n  param n: count in <4,6,8> = 6\n  part p = map(count: n) of { i: index -> cube(0.1) |> move((drive + i / n, 0, 0)) }\n}"
        )
        .is_empty());
    }

    /// AF-30 (2026-08-17): a FILE-SCOPE binder runs the same shadow battery a
    /// shape-body member runs. Top-level `let`/`fn`/`shape` ran the hard
    /// reserved-word check alone and the import ALIAS ran nothing, so a name
    /// warned inside a shape body and was silent at file scope. Mirrors
    /// `run_tests.py`'s `_sh_cases` table.
    #[test]
    fn a_file_scope_binder_runs_the_shadow_battery() {
        let tail = "s = shape {\n  part p = sphere(0.1)\n}";
        // a `let` is not callable: it captures no head, so it stays clean
        assert!(codes(&format!("let cube = 0.2\n{tail}")).is_empty());
        assert_eq!(
            codes(&format!("fn cube(r: distance): Solid = sphere(r)\n{tail}")),
            vec!["E-SHADOW-HEAD"]
        );
        assert_eq!(
            codes("cube = shape {\n  part p = sphere(0.1)\n}"),
            vec!["E-SHADOW-HEAD"]
        );
        assert_eq!(codes(&format!("let tau = 0.2\n{tail}")), vec!["W-NAME-CONST"]);
        // the same forms inside a shape body: parity, not drift
        assert!(codes("s = shape {\n  let cube = 0.2\n  part p = sphere(cube)\n}").is_empty());
        assert_eq!(
            codes("s = shape {\n  fn cube(r: distance): Solid = sphere(r)\n  part p = cube(0.1)\n}"),
            vec!["E-SHADOW-HEAD"]
        );
        // a name that shadows nothing stays clean at BOTH scopes
        assert!(codes(&format!("let wall = 0.2\n{tail}")).is_empty());
    }

    /// AF-29 (2026-08-17): a SEAT subject must name a PART. Both sites tested
    /// the AST node kind alone, so a bare name passed whatever it was bound to:
    /// `attach` then SKIPPED at build with its relation edge still on the wire,
    /// and `joint` had no guard at all and put a hinge over a number into the
    /// rig. Mirrors `run_tests.py`'s `_seat_cases` table.
    #[test]
    fn a_seat_subject_must_name_a_part() {
        let host = "  part b = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n  \
                    surface top = planar(normal:(0,0,1)) on b\n  \
                    anchor piv = b @ center\n";
        let src = |decl: &str, head: &str| format!("t = shape {{\n{decl}{host}  {head}\n}}");
        // a `let` subject — geometric or not — is not a part.
        for decl in ["  let n = 0.1\n", "  let n = cube(0.2)\n"] {
            assert_eq!(
                codes(&src(decl, "attach n to:(top) at:(0.5,0.5)")),
                vec!["E-REL-SUBJECT"]
            );
        }
        assert_eq!(
            codes(&src(
                "  let n = 0.1\n",
                "joint sw = hinge n to:(piv) -> a: angle in -1..1 rest: 0"
            )),
            vec!["E-REL-SUBJECT"]
        );
        // a real part is fine …
        assert!(codes(&src("  part lid = cube(0.2)\n", "attach lid to:(top) at:(0.5,0.5)")).is_empty());
        assert!(codes(&src(
            "  part lid = cube(0.2)\n",
            "joint sw = hinge lid to:(piv) -> a: angle in -1..1 rest: 0"
        ))
        .is_empty());
        // … and a FORWARD reference still resolves (the role table is pre-bound).
        assert!(codes(&format!(
            "t = shape {{\n{host}  attach lid to:(top) at:(0.5,0.5)\n  part lid = cube(0.2)\n}}"
        ))
        .is_empty());
    }

    /// AF-24 (2026-08-17): the `W-ANIM-DEAD` reachability walk descends into a
    /// `fn` body. `Call`'s head is not visited by `expr_children`, so the plain
    /// reference closure never saw a call site; an animated param that reached
    /// its transform only THROUGH a `fn` was reported as driving nothing, which
    /// punished the very factoring the cheatsheet asks for. Mirrors
    /// `run_tests.py`'s `_anim_cases` table.
    #[test]
    fn anim_dead_descends_into_a_fn_body() {
        // only the E-/W- tier — the advisory lints are not what this pins.
        let loud = |decl: &str, arg: &str| -> Vec<&'static str> {
            let src = format!(
                "c = shape {{\n  param phase: angle in 0..tau = 0\n{decl}  \
                 part p = sphere(0.2) |> move(({arg}, 0, 0))\n  \
                 animate phase loop period: 2\n}}"
            );
            codes(&src)
                .into_iter()
                .filter(|c| c.starts_with("E-") || c.starts_with("W-"))
                .collect()
        };
        // direct — the param reaches the transform with no `fn` in the way.
        assert!(loud("", "cos(phase)").is_empty());
        // one hop — the AF-24 repro itself.
        assert!(loud("  fn dx(): distance = cos(phase)\n", "dx()").is_empty());
        // two hops — a `fn` that calls a `fn`.
        assert!(loud(
            "  fn wobble(): distance = cos(phase)\n  fn dx(): distance = wobble() * 2\n",
            "dx()"
        )
        .is_empty());
        // a `fn` reached through a `let`, not called from the part directly.
        assert!(loud("  fn dx(): distance = cos(phase)\n  let d = dx()\n", "d").is_empty());
        // STILL DEAD: the `fn` body never names the param.
        assert_eq!(
            loud("  fn dx(k: distance): distance = k * 2\n", "dx(0.5)"),
            vec!["W-ANIM-DEAD"]
        );
        // STILL DEAD: a formal SHADOWS the param, so the body's `phase` is the
        // formal, not the channel. The walk subtracts the formals.
        assert_eq!(
            loud("  fn dx(phase: angle): distance = cos(phase)\n", "dx(0.5)"),
            vec!["W-ANIM-DEAD"]
        );
    }

    /// AF-28 (2026-08-17): `kind_name ::= IDENT | SORT` — sort names are
    /// CASE-INSENSITIVE (`GRAMMAR_SPEC.md:429` gives `param r: Distance` as its
    /// example). This parser accepted the capitalized spelling and then bound
    /// `Scalar` through `param_kind_sort`'s fallback, so the kind silently
    /// vanished. Pinned through a REAL kind-aware gate (the charted `at:` slot
    /// refuses a Distance) so the test proves the KIND binds, not just that the
    /// parse succeeds. Mirrors `run_tests.py`'s `_pk_codes` table.
    #[test]
    fn param_kind_names_are_case_insensitive() {
        let host = "  part b = box((-0.5,-0.5,-0.1),(0.5,0.5,0.1))\n  \
                    surface top = planar(normal:(0,0,1)) on b\n  \
                    part g = grid(rows:2, cols:2, at:(r, 0.3)) on top of { cube(0.05) }\n";
        let src = |kind: &str| format!("t = shape {{\n  param r: {kind} in 0.1..1 = 0.3\n{host}}}");
        assert_eq!(codes(&src("distance")), vec!["E-SORT"]);
        assert_eq!(codes(&src("Distance")), vec!["E-SORT"]);
        assert!(codes(&src("ratio")).is_empty());
        assert!(codes(&src("Ratio")).is_empty());
    }

    /// `Shape` = the UNION of the geometric sorts (RATIFIED by Alex,
    /// 2026-08-17). It is NOT a sort — the op-sem §2 grammar has no `Shape`
    /// production — so the annotation asserts a FAMILY and `check_let_ann`
    /// tests membership (`types::is_shape`). Before this, `ann_sort` mapped
    /// "Shape" to a string no branch read and `let v: Shape = 0.5` checked
    /// clean. Mirrors `run_tests.py`'s `_shape_cases` table.
    #[test]
    fn shape_annotation_is_the_geometric_union() {
        let src = |rhs: &str| {
            format!("t = shape {{\n  let v: Shape = {rhs}\n  part x = cube(0.1)\n}}")
        };
        for rhs in [
            "cube(0.2)",
            "disc(0.2)",
            "circle(0.2)",
            "point(0,0,0)",
            "frame(origin:(0,0,1), normal:(0,0,1), up:(0,1,0))",
            "ring(count:3, radius:0.2)",
            "group([cube(0.1), cube(0.1)])",
        ] {
            assert!(
                codes(&src(rhs)).is_empty(),
                "a geometric RHS must satisfy `: Shape` — {rhs}"
            );
        }
        for rhs in ["0.5", "material(base_colour:(1,0,0))", "true"] {
            assert_eq!(codes(&src(rhs)), vec!["E-SORT"], "non-geometric RHS: {rhs}");
        }
        // The recursion: a `Group` is geometric only when its ELEMENT is. Both
        // bodies read `i`, so neither trips `I-UNIFORM` and `codes` stays clean.
        assert!(codes(&src("map(count: 2) of { i: index -> cube(0.1) |> move((i*0.3,0,0)) }")).is_empty());
        assert_eq!(
            codes(&src("map(count: 2) of { i: index -> i * 0.1 }")),
            vec!["E-SORT"]
        );
    }

    /// AF-27 (RATIFIED by Alex, 2026-08-17): a named constant carries its
    /// numeric KIND from `units::const_kind` — the circle constants are
    /// ANGLES. Before this, `tau` inferred `Scalar`, so `f * tau` on a `ratio`
    /// f stayed a `Ratio` and the rotation gate refused the exact fix its own
    /// message prescribes ("a fraction needs an explicit turn: `rotz (frac *
    /// tau)`"). Pins the fix AND the case the gate is genuinely for.
    #[test]
    fn circle_constants_carry_the_angle_kind() {
        // the prescribed fix now passes the gate it used to fail.
        assert!(codes(
            "s = shape {\n  param f: ratio in 0..1 = 0.25\n  part p = cube(0.1) |> rotz(f * tau)\n}"
        )
        .is_empty());
        assert!(codes(
            "s = shape {\n  param f: ratio in 0..1 = 0.25\n  part p = cube(0.1) |> rotz(f * pi)\n}"
        )
        .is_empty());
        // a BARE fraction as radians still fires — the case the gate is for.
        assert_eq!(
            codes("s = shape {\n  param f: ratio in 0..1 = 0.25\n  part p = cube(0.1) |> rotz(f)\n}"),
            vec!["E-SORT"]
        );
        // a growth constant stays unitless — `f * phi` is still a Ratio, so the
        // gate still refuses it (phi does not make a fraction into an angle).
        assert_eq!(
            codes("s = shape {\n  param f: ratio in 0..1 = 0.25\n  part p = cube(0.1) |> rotz(f * phi)\n}"),
            vec!["E-SORT"]
        );
    }

    /// agent-plans/2026-07-29-numeric-sorts.md Phase C1 (numeric-sort enforcement slice,
    /// ratified DECISIONS.md 2026-07-29): `gap:` is grid's METRIC pitch — a
    /// RATIO-sorted leaf is the DUAL confusion of the DISTANCE-in-
    /// charted-`spread:` gate. Fires on both bare and charted grid; a `%`
    /// literal and a declared `ratio` param both trigger it; moving the same
    /// value to `spread:` (its legitimate home) stays clean.
    #[test]
    fn grid_gap_ratio_is_esort() {
        assert_eq!(
            codes("s = shape {\n  part p = grid(rows:2, cols:2, gap:(50%, 0.3)) of { cube(0.05) }\n}"),
            vec!["E-SORT"]
        );
        let flat_host = "part base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n  \
                          surface top = planar(normal:(0,0,1)) on base\n  ";
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  param f: ratio in 0..1 = 0.3\n  {flat_host}part b = grid(rows:2, cols:2, gap:(f, 0.3)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
        // a RANGED gap: is walked endpoint-wise too.
        assert_eq!(
            codes(&format!(
                "s = shape {{\n  {flat_host}part p = grid(rows:2, cols:2, gap:(0.1..50%, 0.3)) on top of {{ cube(0.05) }}\n}}"
            )),
            vec!["E-SORT"]
        );
        // boundary: a plain distance/scalar gap:, and the SAME ratio moved to
        // spread: (its legitimate home), both stay clean.
        assert!(codes(
            "s = shape {\n  part p = grid(rows:2, cols:2, gap:(0.3, 0.3)) of { cube(0.05) }\n}"
        )
        .is_empty());
        assert!(codes(&format!(
            "s = shape {{\n  {flat_host}part b = grid(rows:2, cols:2, spread:(50%, 0.3)) on top of {{ cube(0.05) }}\n}}"
        ))
        .is_empty());
    }

    /// agent-plans/2026-07-29-numeric-sorts.md Phase C2: rotx/roty/rotz/rotate's first
    /// positional arg is the rotation ANGLE — a Distance/Length/Ratio-sorted
    /// leaf has no rotational meaning. Angle-kind and a bare Scalar both stay
    /// legal (nothing coerces silently).
    #[test]
    fn rotation_angle_arg_kind_is_esort() {
        assert_eq!(
            codes("s = shape {\n  param d: distance in 0..1 = 0.3\n  part p = cube(1) |> rotz(d)\n}"),
            vec!["E-SORT"]
        );
        assert_eq!(
            codes("s = shape {\n  param l: length in 0.1..1 = 0.3\n  part p = cube(1) |> rotx(l)\n}"),
            vec!["E-SORT"]
        );
        assert_eq!(
            codes("s = shape {\n  param f: ratio in 0..1 = 0.3\n  part p = cube(1) |> roty(f)\n}"),
            vec!["E-SORT"]
        );
        assert_eq!(
            codes(
                "s = shape {\n  param d: distance in 0..1 = 0.3\n  part p = cube(1) |> rotate(d, (0,0,1))\n}"
            ),
            vec!["E-SORT"]
        );
        // boundary: an Angle-kind param and a bare Scalar both stay legal.
        assert!(codes(
            "s = shape {\n  param a: angle in 0..6.28 = 0.3\n  part p = cube(1) |> rotz(a)\n}"
        )
        .is_empty());
        assert!(codes("s = shape {\n  part p = cube(1) |> rotz(0.3)\n}").is_empty());
    }

    /// agent-plans/2026-07-29-numeric-sorts.md Phase D (numeric-sort enforcement slice,
    /// ratified DECISIONS.md 2026-07-29): a `fn` param's LOWERCASE numeric-
    /// kind annotation (`fn mk(rr: distance)`, mirroring `param x: distance`
    /// — `ann_type` used to resolve ONLY `ann_sort`'s capitalized table, so
    /// `rr` bound `Any`) now mints, exactly as `let`'s lowercase spelling
    /// does. Observable the same way the `let`-mint tests are: feed the
    /// param into the charted `at:` gate, which only fires on a Distance-kind
    /// leaf.
    #[test]
    fn fn_param_lowercase_numeric_kind_mint_reaches_charted_at_gate() {
        assert_eq!(
            codes(concat!(
                "fn mk(rr: distance): Group = {\n",
                "  let base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n",
                "  let top: Surface = planar(normal:(0,0,1)) on base\n",
                "  result grid(rows:2, cols:2, at:(rr, 0.3)) on top of { cube(0.05) }\n",
                "}\n",
                "s = shape {\n  part p = mk(0.3)\n}\n",
            )),
            vec!["E-SORT"]
        );
        // the CAPITALIZED spelling already worked before this phase — stays
        // working (this phase adds the lowercase table, doesn't remove the
        // capitalized one).
        assert_eq!(
            codes(concat!(
                "fn mk(rr: Distance): Group = {\n",
                "  let base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n",
                "  let top: Surface = planar(normal:(0,0,1)) on base\n",
                "  result grid(rows:2, cols:2, at:(rr, 0.3)) on top of { cube(0.05) }\n",
                "}\n",
                "s = shape {\n  part p = mk(0.3)\n}\n",
            )),
            vec!["E-SORT"]
        );
        // boundary: the same param fed into `gap:` (its legitimate metric
        // home) stays clean — the mint doesn't over-fire.
        assert!(codes(concat!(
            "fn mk(rr: distance): Group = {\n",
            "  let base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n",
            "  let top: Surface = planar(normal:(0,0,1)) on base\n",
            "  result grid(rows:2, cols:2, gap:(rr, 0.3)) on top of { cube(0.05) }\n",
            "}\n",
            "s = shape {\n  part p = mk(0.3)\n}\n",
        ))
        .is_empty());
        // a NON-numeric lowercase `param`-kind word (`bool`) is deliberately
        // NOT minted here (value-sort resolution untouched) — a `fn` param
        // annotated `bool` still resolves via its own path, not this one;
        // pinned as a smoke test that adding the numeric fallback didn't
        // widen scope to non-numeric kinds.
        assert!(codes(concat!(
            "fn mk(b: bool): Solid = cube(1)\n",
            "s = shape {\n  part p = mk(true)\n}\n",
        ))
        .is_empty());
    }

    #[test]
    fn transform_and_math_arity_are_earg() {
        assert_eq!(codes("d = cube(1) |> rotate(0.5)"), vec!["E-ARG"]); // rotate takes angle+axis
        assert_eq!(codes("d = cos(1, 2)"), vec!["E-ARG"]); // MATH1 → 1 arg
        assert_eq!(codes("d = min(1)"), vec!["E-ARG"]); // MATH2 → 2+ args
        assert_eq!(codes("e = bezier(0, 0, 1)"), vec!["E-ARG"]); // bezier → 4
        assert_eq!(codes("e = steps(1, 2)"), vec!["E-ARG"]); // steps → 1
        // correct arities — clean.
        assert!(codes("d = cube(1) |> move((0,0,1))").is_empty());
        assert!(codes("d = cos(1)").is_empty());
        assert!(codes("d = min(1, 2)").is_empty());
        assert!(codes("d = min(1, 2, 3)").is_empty());
        assert!(codes("e = bezier(0, 0, 1, 1)").is_empty());
    }

    #[test]
    fn selector_and_cap_enum_words_are_earg() {
        // the `on` host attaches under the post-freeze parser, so only the enum-word
        // E-ARG fires (no host E-SORT).
        assert_eq!(codes("d = cylindrical(facing:sideways) on cyl(1,2)"), vec!["E-ARG"]);
        assert_eq!(codes("d = faces(cube(1), made: chamfer)"), vec!["E-ARG"]);
        assert!(codes("d = faces(cube(1), normal: (0, 0, 1), made: bevel)").is_empty());
        assert_eq!(codes("d = cap(cyl(1,2), at:middle)"), vec!["E-ARG"]);
        // the valid enum words — clean.
        assert!(codes("d = cylindrical(facing:inward) on cyl(1,2)").is_empty());
        assert!(codes("d = cap(cyl(1,2), at:end)").is_empty());
    }

    #[test]
    fn polyline_shape_and_index_are_earg() {
        assert_eq!(codes("d = polyline[(0,0,0)]"), vec!["E-ARG"]); // 1 point reads as index
        assert_eq!(codes("d = polyline((0,0,0), (1,1,1))"), vec!["E-ARG"]); // not a single list
        assert_eq!(codes("d = polyline([(0,0,0)])"), vec!["E-ARG"]); // < 2 points
        // a proper single list of ≥2 points — clean.
        assert!(codes("d = polyline([(0,0,0), (1,1,1)])").is_empty());
    }

    #[test]
    fn chain_of_list_is_earg() {
        // a fold takes one segment body, not a per-copy list.
        assert!(codes("d = chain of [ cube(1), cyl(1,2) ]").contains(&"E-ARG"));
    }

    #[test]
    fn charted_mark_range_anchor_is_earg() {
        // a charted mark anchors at a POINT — a range coord is E-ARG.
        let src = "s = shape {\n  part base = cube(1)\n  \
                   surface m = disc(0.1) on base\n  emit m @ (0..1)\n}";
        assert!(codes(src).contains(&"E-ARG"));
    }

    #[test]
    fn inline_image_data_uri_shape_is_earg() {
        // a `data:` image that isn't a base64 IMAGE URI is E-ARG.
        assert_eq!(codes("d = texture(image:\"data:text/plain,hello\")"), vec!["E-ARG"]);
        // malformed base64 payload.
        assert_eq!(codes("d = texture(image:\"data:image/png;base64,    /// `cap(at:end)`, `texture(pattern:checker)`, `double_sided front:red`). The    /// `cap(at:end)`, `texture(pattern:checker)`, `double_sided front:red`). The\")"), vec!["E-ARG"]);
        // well-formed base64 but not PNG bytes (wrong magic).
        assert_eq!(codes("d = texture(image:\"data:image/png;base64,AAAA\")"), vec!["E-ARG"]);
    }

    // ---- module system (`check_in`) --------------------------------------

    /// Without a filesystem root, an import binds its alias to `Any` and member
    /// accesses off it stay clean — the static-only [`check`] never touches disk.
    #[test]
    fn import_degrades_without_base_dir() {
        assert!(codes("import \"lib/parts\" as p\nd = p.tank\ne = p.anything\n").is_empty());
    }

    /// The committed `tests/sem_modules/` tree, checked with [`check_in`], gives
    /// the reference's verdict: a clean import types both members, an unknown
    /// member is `E-NAME`, and a cycle / broken / missing import is `E-IMPORT`.
    /// (The full per-entry oracle lives in `tests/sem_parity.rs::module_positives`;
    /// these pin the behaviour at the unit level too.)
    #[test]
    fn check_in_resolves_and_types_modules() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sem_modules");
        let codes_in = |name: &str| -> Vec<&'static str> {
            let src = std::fs::read_to_string(base.join(name)).expect("fixture readable");
            let prog = parse(&src).expect("fixture parses");
            check_in(&prog, &base).into_iter().map(|d| d.code).collect()
        };
        assert!(codes_in("prog_clean.aitna").is_empty());
        assert!(codes_in("prog_diamond.aitna").is_empty());
        assert_eq!(codes_in("prog_unknown_member.aitna"), vec!["E-NAME"]);
        let mut broken = codes_in("prog_broken.aitna");
        broken.sort();
        assert_eq!(broken, vec!["E-IMPORT"]);
        let mut cycle = codes_in("prog_cycle.aitna");
        cycle.sort();
        assert_eq!(cycle, vec!["E-IMPORT", "E-NAME"]);
        // an imported instance's driver keys validate against the imported
        // shape's authoring signature — a good key is clean, a bad one E-NAME.
        assert!(codes_in("prog_import_driver.aitna").is_empty());
        assert_eq!(codes_in("prog_bad_driver.aitna"), vec!["E-NAME"]);
    }

    /// The bad-driver-key `E-NAME` names the qualified shape and lists the
    /// imported drivable set (`az`), so the message guides the fix.
    #[test]
    fn imported_bad_driver_key_message() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sem_modules");
        let src = std::fs::read_to_string(base.join("prog_bad_driver.aitna")).unwrap();
        let prog = parse(&src).unwrap();
        let diags = check_in(&prog, &base);
        let m = &diags.iter().find(|d| d.code == "E-NAME").expect("E-NAME").msg;
        assert!(m.contains("r.scanner"), "message names the shape: {m}");
        assert!(m.contains("wibble"), "message names the bad key: {m}");
        assert!(m.contains("az"), "message lists the drivable set: {m}");
    }

    /// The texts of `run_tests.py` for a name that an import exports (AF-241).
    #[test]
    fn an_unknown_name_points_at_the_import() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sem_modules");
        let text = |body: &str, import: &str| {
            let src = format!("import \"{import}\" as p\nwidget = shape {{ {body} }}\n");
            let diags = check_in(&parse(&src).unwrap(), &base);
            diags.iter().find(|d| d.code == "E-NAME").expect("E-NAME").msg.clone()
        };
        let unknown = "unknown operator or function";
        assert_eq!(
            text("part body = tank |> move((1, 0, 0))", "lib/parts"),
            "unresolved name 'tank' — `tank` is in `p`; write `p.tank`"
        );
        assert_eq!(
            text("part body = extrud(0.1)", "lib/nope"),
            format!("{unknown} 'extrud'"),
            "an import that did not load gives no hint"
        );
        assert_eq!(
            text("part body = p.tank |> move((tnak, 0, 0))", "lib/parts"),
            "unresolved name 'tnak' — did you mean `p.tank`?"
        );
    }

    /// Stage 4b: an `E-IMPORT` diagnostic carries the span of the offending
    /// `import "…"` statement — not the default (1,1) span — even when the
    /// import is NOT on line 1. The span is threaded from the `Stmt::Import`
    /// through `resolve_import` (pass-1 loop) into `err_at`.
    #[test]
    fn import_error_span_points_at_import_stmt() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sem_modules");
        // A leading comment + let push the broken import onto line 3, so a
        // real span cannot be confused with the default (start == 0 → line 1).
        let src = "# header\nlet w = 5\nimport \"nope_missing_xyz\" as m\nd = m.foo\n";
        let prog = parse(src).unwrap();
        let diags = check_in(&prog, &base);
        let imp = diags.iter().find(|d| d.code == "E-IMPORT").expect("E-IMPORT");
        // byte span slices to the whole `import "…" as m` statement on line 3.
        let slice = &src[imp.span.start as usize..imp.span.end as usize];
        assert_eq!(slice, "import \"nope_missing_xyz\" as m", "got {slice:?}");
        assert!(imp.span.start > 0, "span must not be the default (1,1)");
    }

    /// [`check_in_with`] under a [`modules::Resolver`]: confinement rejects an
    /// escaping import as `E-IMPORT`, while an import staying inside the root
    /// still resolves.
    #[test]
    fn confinement_rejects_escaping_import() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sem_modules");
        let confined = crate::modules::Resolver::confined(&base);
        // inside the root → resolves clean
        let inside = parse("import \"lib/parts\" as p\nd = p.tank\n").unwrap();
        assert!(check_in_with(&inside, &base, confined.clone()).is_empty());
        // a `..` traversal escaping the root → E-IMPORT
        let escape = parse("import \"../../../../etc/passwd\" as p\nd = p.x\n").unwrap();
        let codes: Vec<&str> = check_in_with(&escape, &base, confined)
            .iter()
            .map(|d| d.code)
            .collect();
        assert!(codes.contains(&"E-IMPORT"), "escape must be E-IMPORT, got {codes:?}");
    }

    /// [`check_in_with`] serving in-memory overlays: an import resolves from an
    /// overlay buffer with no file on disk, and its member types.
    #[test]
    fn overlay_source_resolves_without_disk() {
        let base = std::path::Path::new("/nonexistent/virtual/ws");
        let mut r = crate::modules::Resolver::default();
        r.add_overlay(base, "lib/parts", "tank = cyl(0.3, 1.0)\n");
        let prog = parse("import \"lib/parts\" as p\nd = p.tank\ne = p.nope\n").unwrap();
        let codes: Vec<&str> = check_in_with(&prog, base, r).iter().map(|d| d.code).collect();
        // `p.tank` resolves from the overlay; only the unknown member is flagged.
        assert_eq!(codes, vec!["E-NAME"]);
    }

    // ---- I-ANIM-LCM (incommensurate animate periods) ----

    fn ianimlcm(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "I-ANIM-LCM").collect()
    }

    /// `limit_denominator(1000)` matches CPython on the values the reference and
    /// its docstring pin.
    #[test]
    fn limit_denominator_matches_cpython() {
        assert_eq!(limit_denominator_1000(1.6), (8, 5));
        assert_eq!(limit_denominator_1000(1.7), (17, 10));
        assert_eq!(limit_denominator_1000(2.7), (27, 10));
        assert_eq!(limit_denominator_1000(3.0), (3, 1));
        assert_eq!(limit_denominator_1000(4.0), (4, 1));
        assert_eq!(limit_denominator_1000(2.4), (12, 5));
        assert_eq!(limit_denominator_1000(6.0), (6, 1));
    }

    /// The three corpus loop_secs, verified by hand against the reference:
    /// centrifuge {1.6, 3} → 24 (> 12 = 4×3, fires); gear_spinner_beacon {3, 1.7}
    /// → 51 (> 12, fires); sweep_scanner {4, 2.7} → 108 (> 16, fires).
    #[test]
    fn corpus_loop_secs_by_hand() {
        let lcm_loop = |ps: &[f64]| -> f64 {
            let fr: Vec<(i128, i128)> = ps.iter().map(|p| limit_denominator_1000(*p)).collect();
            let mut num: i128 = 1;
            let mut den: i128 = 0;
            for &(n, d) in &fr {
                num = lcm_i128(num, n);
                den = gcd_i128(den, d);
            }
            num as f64 / (if den == 0 { 1 } else { den }) as f64
        };
        assert_eq!(lcm_loop(&[1.6, 3.0]), 24.0);
        assert_eq!(lcm_loop(&[3.0, 1.7]), 51.0);
        assert_eq!(lcm_loop(&[4.0, 2.7]), 108.0);
        // idle_beacon {2.4, 6.0} → 12 <= 24 = 4×6, does NOT fire.
        assert_eq!(lcm_loop(&[2.4, 6.0]), 12.0);
    }

    // ---- `spin` desugaring (parser) → semantic parity (differential fuzzer
    // cluster: bare spin over-emitted E-DOF and missed W-ANIM-DEAD). A `spin`
    // desugars to a `hinge` whose DOF defaults to `<joint>: angle in 0..tau`
    // plus an implicit `animate <dof> loop`; these lock the checker verdict that
    // ride on that desugar.
    #[test]
    fn bare_spin_accounts_for_its_dof() {
        // well-formed bare spin: the defaulted DOF accounts for the freed DOF (no
        // E-DOF) and the implicit `animate` is a kinematic channel (no W-ANIM-DEAD).
        // The implicit `animate … loop` states no period either, so it now also
        // carries the periodless-loop advisory (W-ANIM-PERIOD) — a bare spin
        // spins at DEFAULT_PERIOD until an author states a real speed.
        let src = "s = shape {\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint twirl = spin drum to:ax\n}\n";
        assert_eq!(codes(src), vec!["W-ANIM-PERIOD"]);
    }

    #[test]
    fn bare_spin_degenerate_anchor_single_e_dof() {
        // a degenerate anchor (`to:empty`) is exactly ONE E-DOF (the anchor kind),
        // never two — before the desugar the missing DOF default added a second.
        // The implicit `animate` still states no period, so W-ANIM-PERIOD rides
        // alongside it (same reasoning as `bare_spin_accounts_for_its_dof`).
        let src = "s = shape {\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   joint twirl = spin drum to:empty\n}\n";
        assert_eq!(codes(src), vec!["E-DOF", "W-ANIM-PERIOD"]);
    }

    // The texture-sort plan, step 0 closed `0.5 * t` checking as a Scalar; step
    // 2 (R5) makes `*`, `+`, `-` the lifted ring operations, and `-t` is
    // `t * -1`. `/` stays E-SORT. Each mirrors a `run_tests.py` case.
    #[test]
    fn texture_ring_operations_and_their_refusals() {
        let shape = |chan: &str| {
            format!(
                "s = shape {{\n  let t: Texture = texture(pattern: noise, scale: 8)\n  \
                 let c = texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)])\n  \
                 part body = box((0, 0, 0), (1, 1, 1))\n  \
                 finish body with:material({chan})\n}}\n"
            )
        };
        let clean = [
            "roughness: 0.5 * t",
            "roughness: 0.2 + 0.5 * t - 0.1",
            "base_colour: t * c + (0.1, 0.1, 0.1)",
            "base_colour: (0.8, 0.2, 0.1) * t",
            "roughness: smoothstep(t, 0.4, 0.6)",
            "roughness: clamp(remap(t, -0.5, 1.5), 0, 1)",
            "base_colour: remap(c, 0.2, 0.8)",
            "roughness: t |> smoothstep(0.4, 0.6)",
            "base_colour: mix(c, (0, 0, 0), mask: smoothstep(t, 0.45, 0.55))",
            "normal: 0.5 * t + 0.25 * t",
            "roughness: -t",
            "base_colour: -c",
        ];
        for chan in clean {
            assert!(codes(&shape(chan)).is_empty(), "{chan}: {:?}", codes(&shape(chan)));
        }
        let refused = [
            ("roughness: t / 2", "E-SORT"),
            ("base_colour: c * c", "E-SORT"),
            ("base_colour: (0.9, 0.5, 0.5) * c", "E-SORT"),
            ("base_colour: 0.1 + c", "E-SORT"),
            ("roughness: smoothstep(c, 0.4, 0.6)", "E-SORT"),
            ("roughness: smoothstep(0.4, 0.6, t)", "E-SORT"),
            ("roughness: smoothstep(t, 0.5, 0.5)", "E-ARG"),
            ("roughness: clamp(t, 0.5)", "E-ARG"),
            ("emission: t + t", "E-TEX-CHANNEL"),
        ];
        for (chan, code) in refused {
            assert_eq!(codes(&shape(chan)), vec![code], "{chan}");
        }
    }

    #[test]
    fn texture_and_material_annotations_are_checked() {
        let solid = "s = shape {\n  let w: Texture = cube(1)\n  part body = cube(1)\n}\n";
        assert_eq!(codes(solid), vec!["E-SORT"]);
        let texture = "s = shape {\n  \
                       let m: Material = texture(pattern: noise, scale: 8)\n  \
                       part body = cube(1)\n}\n";
        assert_eq!(codes(texture), vec!["E-SORT"]);
        // a constant lifts to a Texture at step 2, so the annotation admits it now
        let constant = "s = shape {\n  \
                        let k: Texture = 0.5\n  \
                        let c: Texture = (0.8, 0.2, 0.1)\n  \
                        part body = box((0, 0, 0), (1, 1, 1))\n  \
                        finish body with:material(base_colour: c, roughness: k)\n}\n";
        assert!(codes(constant).is_empty(), "{:?}", codes(constant));
    }

    #[test]
    fn animated_param_in_a_texture_leaf_warns() {
        let src = "s = shape {\n  \
                   param grain: scale in 2..12 = 4\n  \
                   animate grain period: 2\n  \
                   let worn = texture(pattern: noise, scale: grain)\n  \
                   part body = box((0, 0, 0), (1, 1, 1))\n  \
                   finish body with:material(roughness: worn)\n}\n";
        assert_eq!(codes(src), vec!["W-ANIM-MATERIAL"]);
        // emission_strength is an animatable channel, so it is not this lint
        let glow = "s = shape {\n  \
                    param glow: scale in 0..4 = 1\n  \
                    animate glow period: 1\n  \
                    part lamp = sphere(0.1)\n  \
                    finish lamp with:material(emission: (1, 0.2, 0.1), emission_strength: glow)\n}\n";
        assert!(!codes(glow).contains(&"W-ANIM-MATERIAL"), "{:?}", codes(glow));
    }

    #[test]
    fn dead_spin_joint_is_anim_dead() {
        // the spun subject (`empty`) resolves to no part, so the joint is dead;
        // the implicit `animate twirl loop` on that dead joint is W-ANIM-DEAD.
        let src = "s = shape {\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint twirl = spin empty to:ax\n}\n";
        assert_eq!(codes(src), vec!["W-ANIM-DEAD"]);
    }

    #[test]
    fn coupled_spin_is_not_auto_animated() {
        // a coupled spin (`-> b = driver`) is controlled by its driver — no
        // implicit `loop` is synthesized, so nothing is W-ANIM-DEAD.
        let src = "s = shape {\n  \
                   param drive: angle in 0..tau = 0\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint twirl = spin drum to:ax -> b = drive\n}\n";
        assert!(codes(src).is_empty(), "got {:?}", codes(src));
    }

    #[test]
    fn two_incommensurate_channels_fire() {
        // the joint-DOF boundary fixture: periods 1.6 & 3 → loop 24 > 4×3.
        let src = "s = shape {\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   part lid = cyl(0.5, 0.1) |> move((0, 0, 0.3))\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint spin = hinge drum to:ax -> a: angle in 0..tau\n  \
                   joint tilt = hinge lid to:ax -> b: angle in 0..tau\n  \
                   animate spin loop period: 1.6\n  \
                   animate tilt loop period: 3\n}\n";
        assert_eq!(ianimlcm(src), vec!["I-ANIM-LCM"]);
    }

    #[test]
    fn commensurate_channels_do_not_fire() {
        // divisor-chain periods {2, 4} → loop 4 <= 4×4; no diagnostic.
        let src = "s = shape {\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   part lid = cyl(0.5, 0.1) |> move((0, 0, 0.3))\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint spin = hinge drum to:ax -> a: angle in 0..tau\n  \
                   joint tilt = hinge lid to:ax -> b: angle in 0..tau\n  \
                   animate spin loop period: 2\n  \
                   animate tilt loop period: 4\n}\n";
        assert!(ianimlcm(src).is_empty());
    }

    #[test]
    fn single_channel_never_fires() {
        // fewer than two qualifying channels → no diagnostic.
        let src = "s = shape {\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint spin = hinge drum to:ax -> a: angle in 0..tau\n  \
                   animate spin loop period: 1.6\n}\n";
        assert!(ianimlcm(src).is_empty());
    }

    #[test]
    fn rate_form_is_inverted() {
        // rate: 0.625 → period 1.6, rate: 0.3333.. not used (period wins if both).
        // two rate channels {rate 0.625 → 1.6, rate 0.3333333 → 3.0} → loop 24.
        let src = "s = shape {\n  \
                   part drum = cyl(0.5, 0.5)\n  \
                   part lid = cyl(0.5, 0.1) |> move((0, 0, 0.3))\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint spin = hinge drum to:ax -> a: angle in 0..tau\n  \
                   joint tilt = hinge lid to:ax -> b: angle in 0..tau\n  \
                   animate spin loop rate: 0.625\n  \
                   animate tilt loop rate: 0.3333333\n}\n";
        assert_eq!(ianimlcm(src), vec!["I-ANIM-LCM"]);
    }

    #[test]
    fn pyg_matches_python_format() {
        assert_eq!(pyg(1.6), "1.6");
        assert_eq!(pyg(3.0), "3");
        assert_eq!(pyg(24.0), "24");
        assert_eq!(pyg(0.75), "0.75");
        assert_eq!(pyg(108.0), "108");
    }

    // ---- W-ANIM-MULTI (2+ animated params each hand-driving a rigid transform) ----

    fn wanimmulti(src: &str) -> Vec<&'static str> {
        codes(src).into_iter().filter(|c| *c == "W-ANIM-MULTI").collect()
    }

    #[test]
    fn two_transform_channels_fire() {
        // the boundary fixture: two params each drive a rotation on one part;
        // periods commensurate so no I-ANIM-LCM co-fires.
        let src = "s = shape {\n  param a: angle in 0..tau = 0\n  \
                   param b: angle in 0..tau = 0\n  \
                   part body = cube(1) |> rotz(a) |> rotx(b)\n  \
                   animate a loop period: 1\n  animate b loop period: 1\n}\n";
        assert_eq!(wanimmulti(src), vec!["W-ANIM-MULTI"]);
    }

    #[test]
    fn single_transform_channel_never_fires() {
        // one qualifying transform channel is fine — the limit is 2+.
        let src = "s = shape {\n  param a: angle in 0..tau = 0\n  \
                   part body = cube(1) |> rotz(a)\n  \
                   animate a loop period: 1\n}\n";
        assert!(wanimmulti(src).is_empty());
    }

    #[test]
    fn taint_through_a_let_fires() {
        // idle_beacon's key case: `bob` taints through `let rise = 0.6 + bob`
        // into a `move`, and `turn` drives a `rotz` directly.
        let src = "s = shape {\n  param bob: distance in 0..0.2 = 0\n  \
                   param turn: angle in 0..tau = 0\n  \
                   let rise = 0.6 + bob\n  \
                   part head = sphere(0.12) |> move((0, 0, rise))\n  \
                   part cowl = cone(0.18, 0.12, 0.0) |> rotz(turn)\n  \
                   animate bob loop period: 1\n  animate turn loop period: 1\n}\n";
        assert_eq!(wanimmulti(src), vec!["W-ANIM-MULTI"]);
    }

    #[test]
    fn joint_dof_channels_are_exempt() {
        // two animated JOINT DOFs (native channels): the rig drives any number at
        // once, so W-ANIM-MULTI must NOT fire (only the LCM row can, and here the
        // periods are commensurate so nothing fires).
        let src = "s = shape {\n  part drum = cyl(0.5, 0.5)\n  \
                   part lid = cyl(0.5, 0.1) |> move((0, 0, 0.3))\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint spin = hinge drum to:ax -> a: angle in 0..tau\n  \
                   joint tilt = hinge lid to:ax -> b: angle in 0..tau\n  \
                   animate spin loop period: 1\n  animate tilt loop period: 1\n}\n";
        assert!(wanimmulti(src).is_empty());
    }

    #[test]
    fn coupled_dof_fed_param_is_exempt() {
        // a param that feeds a joint's COUPLED DOF expression is in the coupled
        // ref-closure, so animating it is a native joint channel — exempt. Here
        // `az` drives a rotation directly (would qualify) but also feeds the
        // hinge's coupled DOF `-> a = az`, so it is excused; with only one other
        // qualifying channel left, nothing fires.
        let src = "s = shape {\n  param az: angle in 0..tau = 0\n  \
                   param b: angle in 0..tau = 0\n  \
                   part drum = cyl(0.5, 0.5) |> rotz(az)\n  \
                   part lid = cube(0.4) |> rotx(b)\n  \
                   anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint spin = hinge drum to:ax -> a = az\n  \
                   animate az loop period: 1\n  animate b loop period: 1\n}\n";
        // `az` is exempt (coupled), leaving only `b` → a single channel → clean.
        assert!(wanimmulti(src).is_empty());
    }

    #[test]
    fn interprocedural_locals_fn_fires() {
        // the gait case corpus parity can't cover: two params reach rigid
        // transforms only ACROSS a fn boundary whose body has locals (Python's
        // `A.Block` / our locals-bearing `Expr::Closure`) — the descent gate.
        let src = "s = shape {\n  param phase: angle in 0..tau = 0\n  \
                   param sway: angle in 0..tau = 0\n  \
                   part legs = ring(6, { i -> leg(phase) })\n  \
                   part arms = ring(6, { i -> arm(sway) })\n  \
                   fn leg(p) = {\n    let a = p\n    result rotx(a)\n  }\n  \
                   fn arm(q) = {\n    let c = q\n    result rotz(c)\n  }\n  \
                   animate phase loop period: 1\n  animate sway loop period: 1\n}\n";
        assert_eq!(wanimmulti(src), vec!["W-ANIM-MULTI"]);
    }

    #[test]
    fn interprocedural_no_locals_fn_not_descended() {
        // trap 2: a no-locals fn body is a BARE result expr in Python (not an
        // `A.Block`), so `_param_rigid_drives` does NOT descend into it — the
        // transform inside is invisible and the channels don't qualify. Both fns
        // below are brace-wrapped but have no locals, so neither channel counts.
        let src = "s = shape {\n  param phase: angle in 0..tau = 0\n  \
                   param sway: angle in 0..tau = 0\n  \
                   part legs = ring(6, { i -> leg(phase) })\n  \
                   part arms = ring(6, { i -> arm(sway) })\n  \
                   fn leg(p) = { rotx(p) }\n  \
                   fn arm(q) = { rotz(q) }\n  \
                   animate phase loop period: 1\n  animate sway loop period: 1\n}\n";
        assert!(wanimmulti(src).is_empty());
    }

    #[test]
    fn call_head_is_not_a_reference() {
        // trap 1: a `Call`'s head string is never a referenced name. A param
        // named after nothing here, but the guard is that `rotz(a)` taints `a`,
        // not the head — a param whose name collides with an untainted arg must
        // still resolve only through the argument, never the head token.
        let mut names = HashSet::new();
        names.insert("rotz".to_string());
        // `rotz(a)` must NOT be seen as referencing `rotz` (the head).
        let prog = parse("d = rotz(a)\n").expect("parses");
        let StmtKind::Def { value, .. } = &prog[0].kind else {
            panic!("expected a def");
        };
        assert!(!refs_any(value, &names), "the head `rotz` must not count as a reference");
        let mut ref_a = HashSet::new();
        ref_a.insert("a".to_string());
        assert!(refs_any(value, &ref_a), "the argument `a` must count as a reference");
    }

    // --- relation-resolution codes (check_relation_resolution) ---

    fn rel(src: &str) -> Vec<&'static str> {
        codes(src)
            .into_iter()
            .filter(|c| matches!(*c, "W-REL-OVERRIDE" | "E-RESEAT" | "E-REL-OVERRIDE"))
            .collect()
    }

    #[test]
    fn rel_joint_replaces_attach_is_w_override() {
        // reactor_lid's `handwheel` shape: attach then a hinge on the SAME part —
        // the joint replaces the dead attach → W-REL-OVERRIDE (not E-RESEAT).
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
                   anchor seat = point((0, 0, 1))\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   attach w to:seat\n  \
                   joint sw = hinge w to:pin -> a: angle in 0..tau\n}\n";
        assert_eq!(rel(src), vec!["W-REL-OVERRIDE"]);
    }

    #[test]
    fn rel_attach_replaces_joint_is_w_override() {
        // a joint FIRST, then an attach on the same part (no rider on the joint):
        // the attach replaces the live joint → W-REL-OVERRIDE (replaced_joints).
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
                   anchor seat = point((0, 0, 1))\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint sw = hinge w to:pin -> a: angle in 0..tau\n  \
                   attach w to:seat\n}\n";
        assert_eq!(rel(src), vec!["W-REL-OVERRIDE"]);
    }

    #[test]
    fn rel_two_attaches_is_e_reseat() {
        // attach-replaces-attach is a HARD error (placement single-valued).
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
                   anchor seat = point((0, 0, 1))\n  \
                   attach w to:seat\n  attach w to:seat\n}\n";
        assert_eq!(rel(src), vec!["E-RESEAT"]);
    }

    #[test]
    fn rel_blocked_attach_over_ridden_joint_is_e_rel_override() {
        // `j1` seats `w`, `j2` rides it via `on j1`; the later `attach w` would
        // orphan the dependent chain → blocked (E-REL-OVERRIDE).
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  part w2 = cyl(0.3, 0.1)\n  \
                   anchor seat = point((0, 0, 1))\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint j1 = hinge w to:pin -> a: angle in 0..tau\n  \
                   joint j2 = hinge w2 on j1 to:pin -> c: angle in 0..tau\n  \
                   attach w to:seat\n}\n";
        assert_eq!(rel(src), vec!["E-REL-OVERRIDE"]);
    }

    #[test]
    fn rel_single_attach_is_clean() {
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
                   anchor seat = point((0, 0, 1))\n  attach w to:seat\n}\n";
        assert!(rel(src).is_empty());
    }

    #[test]
    fn rel_attach_and_joint_on_different_parts_is_clean() {
        // an attach on `w` and a joint on `w2` don't interact — no override.
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  part w2 = cyl(0.3, 0.1)\n  \
                   anchor seat = point((0, 0, 1))\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   attach w to:seat\n  \
                   joint sw = hinge w2 to:pin -> a: angle in 0..tau\n}\n";
        assert!(rel(src).is_empty());
    }

    // --- the host-tracing tier (E-REL-CYCLE / AMBIG / CSG, W-REL-OPAQUE / STAMP,
    //     and the multi-seat E-RESEAT) — every relation-family code the checker
    //     fans out. `relx` keeps only those, dropping any co-firing E-SORT etc.
    fn relx(src: &str) -> Vec<&'static str> {
        codes(src)
            .into_iter()
            .filter(|c| c.starts_with("E-REL-") || c.starts_with("W-REL-") || *c == "E-RESEAT")
            .collect()
    }

    #[test]
    fn rel_ambiguous_frame_is_e_rel_ambig() {
        // a surviving attach onto a frame derived from TWO host parts.
        let src = "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  part w = cube(1)\n  \
                   attach w to: frame(a, normal: b)\n}\n";
        assert_eq!(relx(src), vec!["E-REL-AMBIG"]);
    }

    #[test]
    fn rel_attach_cycle_is_e_rel_cycle() {
        // a parents to b, b parents to a → an attach-ancestry cycle (twice, once
        // per start part).
        let src = "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  \
                   attach a to: frame(b)\n  attach b to: frame(a)\n}\n";
        assert_eq!(relx(src), vec!["E-REL-CYCLE", "E-REL-CYCLE"]);
    }

    #[test]
    fn rel_csg_host_is_e_rel_csg() {
        // the attach target's `on` host is a raw CSG expression (E-SORT co-fires,
        // so this is filtered to the relation family).
        let src = "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  part w = cube(1)\n  \
                   attach w to: (frame(a) on (a + b))\n}\n";
        assert_eq!(relx(src), vec!["E-REL-CSG"]);
    }

    #[test]
    fn rel_opaque_wrapper_is_w_rel_opaque() {
        let src = "s = shape {\n  fn wrap(x: Solid) = frame(x)\n  part a = cube(1)\n  \
                   part w = cube(1)\n  attach w to: wrap(a)\n}\n";
        assert_eq!(relx(src), vec!["W-REL-OPAQUE"]);
    }

    #[test]
    fn rel_stamped_seat_is_w_rel_stamp() {
        // a seated part re-referenced inside a body-combinator `of {…}` block.
        let src = "s = shape {\n  part w = cube(1)\n  anchor seat = point((0, 0, 1))\n  \
                   attach w to:seat\n  part decor = place(seat) of { w }\n}\n";
        assert_eq!(relx(src), vec!["W-REL-STAMP"]);
    }

    #[test]
    fn rel_multi_seat_by_joints_is_e_reseat() {
        // two surviving by:-joints seat `w` — the second-source E-RESEAT.
        let src = "s = shape {\n  part w = cube(1)\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint j1 = hinge w to:pin by:pin -> a: angle in 0..tau\n  \
                   joint j2 = hinge w to:pin by:pin -> b: angle in 0..tau\n}\n";
        assert!(relx(src).contains(&"E-RESEAT"));
    }

    // --- check_animate (E-DELIM / W-ANIM-DEAD / E-NAME / E-ANIM / W-DETACH / I-RIG) ---

    /// The `check_animate` codes emitted for `src`, in order (filters out the
    /// co-firing rows a fixture may legitimately carry — W-REL-OVERRIDE / E-RESEAT
    /// / E-DOF — so each test asserts only the channel verdict).
    fn anim(src: &str) -> Vec<&'static str> {
        codes(src)
            .into_iter()
            .filter(|c| {
                matches!(
                    *c,
                    "E-DELIM" | "W-ANIM-DEAD" | "E-NAME" | "E-ANIM" | "W-DETACH" | "I-RIG"
                )
            })
            .collect()
    }

    /// Overwrite the mode of every `animate` in a parsed program (both parsers only
    /// admit `loop`/`pingpong`/`once` in the mode slot, so the `check_animate`
    /// E-DELIM branch is reachable only by building an out-of-vocab mode directly).
    fn set_animate_mode(prog: &mut [Stmt], mode: &str) {
        for st in prog.iter_mut() {
            if let StmtKind::Shape { body, .. } = &mut st.kind {
                for m in body.iter_mut() {
                    if let StmtKind::Animate { mode: md, .. } = &mut m.kind {
                        *md = Some(mode.to_string());
                    }
                }
            }
        }
    }

    #[test]
    fn animate_bad_mode_is_edelim() {
        // a mode outside {loop, pingpong, once} → E-DELIM (built directly, since
        // neither parser will produce it). The param still reaches a transform, so
        // no other channel code co-fires.
        let src = "s = shape {\n  param x: angle in 0..tau = 0\n  \
                   part b = cube(1) |> rotz(x)\n  animate x loop period: 1\n}\n";
        let mut prog = parse(src).expect("parses");
        set_animate_mode(&mut prog, "badmode");
        let got: Vec<&str> = check(&prog).into_iter().map(|d| d.code).collect();
        assert_eq!(got, vec!["E-DELIM"], "expected only E-DELIM, got {got:?}");
    }

    #[test]
    fn animate_valid_mode_is_clean() {
        // a valid mode never trips E-DELIM.
        let src = "s = shape {\n  param x: angle in 0..tau = 0\n  \
                   part b = cube(1) |> rotz(x)\n  animate x pingpong period: 1\n}\n";
        assert!(!codes(src).contains(&"E-DELIM"));
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_joint_channel_is_clean() {
        // a native joint channel (the joint's own name) is animatable by default —
        // no diagnostic.
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint sw = hinge w to:pin -> a: angle in 0..tau\n  \
                   animate sw loop period: 1\n}\n";
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_dead_joint_is_wanimdead() {
        // a joint overridden by a later attach is dead — animating it has no effect.
        // (W-REL-OVERRIDE co-fires; the `anim` filter isolates the channel verdict.)
        let src = "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
                   anchor seat = point((0, 0, 1))\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint sw = hinge w to:pin -> a: angle in 0..tau\n  \
                   attach w to:seat\n  animate sw loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["W-ANIM-DEAD"]);
    }

    #[test]
    fn animate_undeclared_is_ename_not_dead() {
        // a channel naming neither a param nor a joint DOF → E-NAME (NOT W-ANIM-DEAD).
        let src = "s = shape {\n  part b = cube(1)\n  animate nope loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["E-NAME"]);
    }

    #[test]
    fn animate_param_reaching_transform_is_clean() {
        // a param referenced by a part transform reaches output — no W-ANIM-DEAD.
        let src = "s = shape {\n  param x: angle in 0..tau = 0\n  \
                   part b = cube(1) |> rotz(x)\n  animate x loop period: 1\n}\n";
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_param_reaching_nothing_is_wanimdead() {
        // a declared+animated param no part/joint references animates nothing.
        let src = "s = shape {\n  param spin: angle in 0..tau = 0\n  part b = cube(1)\n  \
                   animate spin loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["W-ANIM-DEAD"]);
    }

    #[test]
    fn animate_param_feeding_geometry_is_eanim() {
        // a size under a boolean → E-ANIM (NOT W-DETACH/I-RIG). On its own it is legal.
        let src = "s = shape {\n  param r: length in 0.1..1 = 0.5\n  part p = sphere(r) ∪ cube(0.2)\n  \
                   animate r loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["E-ANIM"]);
        assert!(anim(&src.replace(" ∪ cube(0.2)", "")).is_empty());
    }

    #[test]
    fn animate_param_feeding_topology_label_is_eanim() {
        // a `count:` topology label is a geometry generator on ANY head, not just a
        // primitive — a param feeding it is baked at build time (E-ANIM). The bare
        // `ring(count: n)` frameset is the smallest reproduction.
        let src = "s = shape {\n  param n: count in 3..8 = 6\n  part b = ring(count: n, radius: 1)\n  \
                   animate n loop period: 1\n}\n";
        assert!(anim(src).contains(&"E-ANIM"));
    }

    #[test]
    fn animate_move_replicated_is_wdetach() {
        // a param `move`-driving a replicated assembly slides the mount off → W-DETACH.
        let src = "s = shape {\n  param slip: length in 0..1 = 0.2\n  \
                   part legs = mirror(sphere(1) |> move((slip, 0, 0)), across: x)\n  \
                   animate slip loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["W-DETACH"]);
    }

    #[test]
    fn animate_rot_replicated_is_irig() {
        // the same replicated hand-drive but a ROTATION → I-RIG (info), not W-DETACH.
        let src = "s = shape {\n  param swing: angle in 0..tau = 0\n  \
                   part legs = mirror(sphere(1) |> rotz(swing), across: x)\n  \
                   animate swing loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["I-RIG"]);
    }

    #[test]
    fn animate_move_nonreplicated_is_clean() {
        // a param driving a transform on a NON-replicated part is neither W-DETACH
        // nor I-RIG (a free body may float).
        let src = "s = shape {\n  param slip: length in 0..1 = 0.2\n  \
                   part leg = sphere(1) |> move((slip, 0, 0))\n  \
                   animate slip loop period: 1\n}\n";
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_reaches_via_coupled_dof_driver() {
        // a param driving a SURVIVING joint's coupled DOF reaches output — no DEAD.
        let src = "s = shape {\n  param phase: angle in 0..tau = 0\n  \
                   part w = cyl(0.5, 0.2)\n  \
                   anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
                   joint sw = hinge w to:pin -> a = phase\n  animate phase loop period: 1\n}\n";
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_reaches_via_attach_arg() {
        // a param feeding a (non-dead) attach's `at:` chart coord reaches output.
        let src = "s = shape {\n  param lift: angle in 0..tau = 0\n  \
                   part w = cyl(0.5, 0.2)\n  \
                   surface top = cylindrical on cyl(0.5, 0.2)\n  \
                   attach w to:top at:(0.5, lift)\n  animate lift loop period: 1\n}\n";
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_reaches_via_finish_material() {
        // a param feeding a `finish` material channel reaches output (appearance).
        let src = "s = shape {\n  param glow: ratio in 0..1 = 0.5\n  part b = cube(1)\n  \
                   finish b with: material(emission_strength: glow)\n  \
                   animate glow loop period: 1\n}\n";
        assert!(anim(src).is_empty());
    }

    #[test]
    fn animate_move_replicated_via_place_of_clause_is_wdetach() {
        // `place(fan) of { leaf }` folds the `of` block INTO the `place` call in the
        // Python reference AST (so `_refs_any(place_call, …)` sees `leaf`), but the
        // Rust parser keeps it as an `Expr::Clause` wrapping the call — so
        // `taints_replication` must unwrap the clause head. A `move`-driven placed
        // leaf is still W-DETACH (the iris_hatch corpus asset's exact shape).
        let src = "s = shape {\n  param slip: length in 0..1 = 0.2\n  \
                   let leaf = sphere(1) |> move((slip, 0, 0))\n  \
                   let fan = ring(count: 6, radius: 0)\n  \
                   part blades = place(fan) of { leaf }\n  \
                   animate slip loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["W-DETACH"]);
    }

    #[test]
    fn animate_rot_replicated_via_place_of_clause_is_irig() {
        // the rotation twin of the clause-fold case (iris_hatch itself) → I-RIG.
        let src = "s = shape {\n  param swing: angle in 0..tau = 0\n  \
                   let leaf = sphere(1) |> rotz(swing)\n  \
                   let fan = ring(count: 6, radius: 0)\n  \
                   part blades = place(fan) of { leaf }\n  \
                   animate swing loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["I-RIG"]);
    }

    #[test]
    fn animate_reaching_only_dead_attach_is_wanimdead() {
        // a param feeding ONLY a DEAD attach (replaced by a later attach on the same
        // part) does NOT reach output — the dead relation is exempt → W-ANIM-DEAD.
        let src = "s = shape {\n  param lift: angle in 0..tau = 0\n  \
                   part w = cyl(0.5, 0.2)\n  \
                   surface top = cylindrical on cyl(0.5, 0.2)\n  \
                   attach w to:top at:(0.5, lift)\n  attach w to:top at:(0.5, 0.5)\n  \
                   animate lift loop period: 1\n}\n";
        assert_eq!(anim(src), vec!["W-ANIM-DEAD"]);
    }

    // ---- W-WHERE-REST (`check_where_rest` + `scalar_fold`) ----
    fn has_where_rest(src: &str) -> bool {
        codes(src).contains(&"W-WHERE-REST")
    }

    #[test]
    fn where_false_at_default_fires() {
        // w defaults to 0.8; `w < 0.5` folds to False → outside its design space.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w < 0.5\n  \
                   part b = cube(w)\n}\n";
        assert!(has_where_rest(src));
    }

    #[test]
    fn where_true_at_default_silent() {
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.3\n  where w < 0.5\n  \
                   part b = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_bare_numeric_never_fires() {
        // a non-comparison predicate folds to a NUMBER, never `Bool(false)` — the
        // reference's `v is False` is identity, so `0.0` can't trip it.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w\n  \
                   part b = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_nonfoldable_skipped() {
        // a predicate over a non-constant name folds to None → skipped (never a
        // false positive), regardless of the E-NAME it also earns.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w < other\n  \
                   part b = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_let_resolved_false_fires() {
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  let lim = 0.5\n  \
                   where w < lim\n  part b = cube(w)\n}\n";
        assert!(has_where_rest(src));
    }

    #[test]
    fn where_let_cycle_is_safe_and_silent() {
        // a `let` cycle folds to None (the `seen` guard), no hang, no fire.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  let a = b\n  let b = a\n  \
                   where a < 1\n  part c = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_sqrt_false_fires() {
        // sqrt(0.25) = 0.5; `0.5 > 1` folds to False (MATH1 path).
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.25\n  where sqrt(w) > 1\n  \
                   part b = cube(w)\n}\n";
        assert!(has_where_rest(src));
    }

    #[test]
    fn where_mod_is_floored_percent() {
        // mod(5, 3) = 2 (floored `%`); `2 > 2.5` folds to False.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.5\n  where mod(5, 3) > 2.5\n  \
                   part b = cube(w)\n}\n";
        assert!(has_where_rest(src));
    }

    #[test]
    fn where_deg_is_radians() {
        // deg(180) = pi ≈ 3.14 (degrees→radians); `pi < 3` folds to False.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.5\n  where deg(180) < 3\n  \
                   part b = cube(w)\n}\n";
        assert!(has_where_rest(src));
    }

    #[test]
    fn where_sqrt_domain_error_is_none() {
        // sqrt(-1) is a Python ValueError → None (native NaN mapped to None); the
        // predicate is unfoldable, so no fire.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.5\n  let n = 0 - 1\n  \
                   where sqrt(n) > 0\n  part b = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_div_by_zero_is_none() {
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w / 0 > 1\n  \
                   part b = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_bool_number_mix_is_none() {
        // (w < 1) is Bool, `+ 1` mixes bool with number → None (Python's
        // isinstance-mismatch guard); the whole predicate is unfoldable.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where (w < 1) + 1 == 3\n  \
                   part b = cube(w)\n}\n";
        assert!(!has_where_rest(src));
    }

    #[test]
    fn where_neq_false_fires() {
        // w defaults to 0.8; `w != 0.8` folds to False.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w != 0.8\n  \
                   part b = cube(w)\n}\n";
        assert!(has_where_rest(src));
    }

    // ---- E-CONSTR value-binding cycles (`check_binding_cycles`) ----
    // The message text is asserted verbatim so BOTH variants (generic cycle vs
    // shadowed-param self-reference) are pinned to the reference wording.
    fn constr_msg(src: &str) -> Option<String> {
        let prog = parse(src).expect("fixture parses");
        check(&prog)
            .into_iter()
            .find(|d| d.code == "E-CONSTR")
            .map(|d| d.msg)
    }

    #[test]
    fn bind_cycle_let_self_fires() {
        // `let x = x` — the minimal self-cycle, generic message variant.
        let msg = constr_msg("d = shape {\n  let x = x\n}\n").expect("fires");
        assert_eq!(
            msg,
            "binding cycle through 'x' — the let/part/surface graph must be acyclic (§11)"
        );
    }

    #[test]
    fn bind_cycle_two_cycle_fires() {
        // `let a = b` / `let b = a` — a 2-cycle across two lets.
        assert!(codes("d = shape {\n  let a = b\n  let b = a\n}\n").contains(&"E-CONSTR"));
    }

    #[test]
    fn bind_cycle_shadowed_param_fires() {
        // `part p = … p …` SHADOWS `param p` and reads p: the reference lands the
        // reference on the part (not the param) → self-cycle, shadow-message
        // variant with a rename hint.
        let msg = constr_msg("d = shape {\n  param p: ratio in 0..1 = 0.5\n  part p = cube(p)\n}\n")
            .expect("fires");
        assert_eq!(
            msg,
            "`part p` shadows `param p` and references `p`, so it refers to itself (a cycle) — \
             rename the part (e.g. `p_geo`) to read the param (§11)"
        );
    }

    #[test]
    fn bind_cycle_cross_kind_surface_fires() {
        // The namespace spans kinds: a `surface` that reads a `part` that reads
        // the surface is a cross-kind cycle (both are edges).
        assert!(codes(
            "d = shape {\n  surface s = p.side\n  part p = union(s, cube(1))\n}\n"
        )
        .contains(&"E-CONSTR"));
    }

    #[test]
    fn bind_cycle_acyclic_chain_silent() {
        // NON-FIRE: an acyclic let→part→surface chain must stay clean, so a silent
        // no-op port can't pass. `s` reads `p` reads `b` reads a literal; no back
        // edge. (Also confirms a forward/among-kinds chain is not miscounted.)
        let src = "d = shape {\n  let b = cube(1)\n  part p = bevel(b, 0.1)\n  \
                   surface s = p.side\n}\n";
        assert!(!codes(src).contains(&"E-CONSTR"));
    }

    #[test]
    fn bind_cycle_double_sided_handle_not_an_edge() {
        // `double_sided front:X back:Y` INTRODUCES X/Y as side-handles (binding
        // sites, not references), so a `surface X = part.front`-style binding that
        // names the part back is NOT a cycle. Here the part declares handles fore/
        // aft and a surface binds one of them — must stay clean (no spurious edge
        // from the handle name back into the part).
        let src = "d = shape {\n  \
                   part p = double_sided(cube(1), front: fore, back: aft)\n  \
                   surface s = fore\n}\n";
        assert!(!codes(src).contains(&"E-CONSTR"));
    }

    // ---- E-CONSTR where-predicate (`check_member` WhereStmt, checker.py 2042) ----
    // A `where` must infer to Bool. Any other sort fires E-CONSTR, EXCEPT `Any`
    // (error-recovery from an unresolved name → no double-report with E-NAME).

    #[test]
    fn where_numeric_predicate_fires() {
        // `where 3` — a bare number infers a numeric sort ∉ {Bool, Any} → fires.
        let src = "s = shape {\n  where 3\n  part b = cube(1)\n}\n";
        let msg = constr_msg(src).expect("fires");
        assert!(
            msg.starts_with("`where` must be a boolean predicate, got "),
            "got: {msg}"
        );
    }

    #[test]
    fn where_comparison_predicate_silent() {
        // NON-FIRE: `where w < 0.5` infers Bool — the exempt case, so a silent
        // no-op port can't pass by never firing.
        let src = "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w < 0.5\n  \
                   part b = cube(w)\n}\n";
        assert!(!codes(src).contains(&"E-CONSTR"));
    }

    #[test]
    fn where_unresolved_name_is_e_name_not_e_constr() {
        // `where badname` → E-NAME, and its recovery type is `Any`, so the
        // E-CONSTR exemption prevents a double-report.
        let src = "s = shape {\n  where badname\n  part b = cube(1)\n}\n";
        let cs = codes(src);
        assert!(cs.contains(&"E-NAME"), "expected E-NAME, got: {cs:?}");
        assert!(!cs.contains(&"E-CONSTR"), "must not double-report: {cs:?}");
    }

    // ---- I-TRAVEL-SEG (`check_travel_seg` + `static_aabb` + pathmath) ----
    fn has_travel_seg(src: &str) -> bool {
        codes(src).contains(&"I-TRAVEL-SEG")
    }

    // A rigid box that spans 0.4 ALONG local Z, riding a travel joint on a
    // full-circle arc (r=0.4): the tangent turns >10° across the whole loop.
    const TSEG_POS: &str = "bend_rider = shape {\n  param drive: ratio in 0..1 = 0\n  \
        part cleat = box((-0.05, -0.05, -0.2), (0.05, 0.05, 0.2))\n  \
        joint run = travel cleat to:arc((0, 0, 0), 0.4, 0, 2 * pi) -> t = drive\n}\n";

    #[test]
    fn travel_seg_rigid_on_arc_fires() {
        assert!(has_travel_seg(TSEG_POS));
    }

    #[test]
    fn travel_seg_message_matches_reference() {
        // byte-for-byte with the Python reference (`check_travel_seg`, checker.py
        // 2629) on this fixture: 0.400 span, 100% of length, 60° worst window.
        let prog = parse(TSEG_POS).expect("fixture parses");
        let msg = check(&prog)
            .into_iter()
            .find(|d| d.code == "I-TRAVEL-SEG")
            .expect("fires")
            .msg;
        assert_eq!(
            msg,
            "part 'cleat' spans 0.400 ALONG its travel path, but the path's tangent turns >10° \
             inside that footprint over 100% of its length (worst window 60°) — a travel joint \
             gives the whole part ONE frame, so it cuts those bends as a rigid chord and visibly \
             disconnects from the surface it rides. Split it into short segments (each a few % of \
             the path long), one travel joint per segment with staggered t offsets: the path then \
             draws the shape and the pieces articulate (belt-cleat idiom). Sharp corners (end \
             rollers) are wrap points and don't count — rigid pieces pivot there legitimately."
        );
    }

    #[test]
    fn travel_seg_sharp_corner_silent() {
        // a single sharp 90° corner is a WRAP point (an end roller): excluded from
        // the window sums (≥45°), and a short part → no distributed-curvature signal.
        let src = "kink_rider = shape {\n  param drive: ratio in 0..1 = 0\n  \
            part cleat = box((-0.02, -0.02, -0.03), (0.02, 0.02, 0.03))\n  \
            joint run = travel cleat to:polyline([(0, 0, 0), (0.5, 0, 0), (0.5, 0.5, 0)]) \
            -> t = drive\n}\n";
        assert!(!has_travel_seg(src));
    }

    #[test]
    fn travel_seg_nonstatic_part_silent() {
        // a `sweep` part is not statically readable → `static_aabb` returns None →
        // the joint is skipped (conservative-silent, never a guess).
        let src = "sweep_rider = shape {\n  param drive: ratio in 0..1 = 0\n  \
            let prof: Path = arc((0, 0, 0), 0.05, 0, 2 * pi)\n  \
            part cleat = sweep(disc(0.03), along: prof)\n  \
            joint run = travel cleat to:arc((0, 0, 0), 0.4, 0, 2 * pi) -> t = drive\n}\n";
        assert!(!has_travel_seg(src));
    }

    #[test]
    fn travel_seg_tiny_footprint_silent() {
        // the same full-circle path, but a part only 0.02 deep along travel: its
        // footprint spans too little of the loop, so frac ≤ 1/3 → no fire.
        let src = "tiny_rider = shape {\n  param drive: ratio in 0..1 = 0\n  \
            part cleat = box((-0.02, -0.02, -0.01), (0.02, 0.02, 0.01))\n  \
            joint run = travel cleat to:arc((0, 0, 0), 0.4, 0, 2 * pi) -> t = drive\n}\n";
        assert!(!has_travel_seg(src));
    }

    // ---- I-UNUSED-PARAM (`suggest_unused_params`) ----

    #[test]
    fn unused_param_fires() {
        // `r` is declared but the geometry hardcodes literals → dead knob.
        let src = "s = shape {\n  param r: distance in 0.1..1.0 = 0.5\n  \
            part body = cyl(0.3, 0.2)\n}\n";
        assert!(codes(src).contains(&"I-UNUSED-PARAM"));
    }

    #[test]
    fn param_referenced_in_geometry_silent() {
        // `r` reaches the geometry (`cyl(r, …)`) → not dead.
        let src = "s = shape {\n  param r: distance in 0.1..1.0 = 0.5\n  \
            part body = cyl(r, 0.2)\n}\n";
        assert!(!codes(src).contains(&"I-UNUSED-PARAM"));
    }

    #[test]
    fn param_referenced_only_via_animate_silent() {
        // `drive` appears nowhere as a Name — only as the `animate drive` channel
        // target (a bare string). The walk must still count it as referenced.
        let src = "s = shape {\n  param drive: angle in 0..tau = 0\n  \
            part body = cyl(0.3, 0.2)\n  \
            joint spin = hinge body to:axis(segment(point((0, 0, 0)), (0, 0, 1))) \
            -> a: angle in 0..tau\n  \
            animate drive loop period: 2.0\n}\n";
        assert!(!codes(src).contains(&"I-UNUSED-PARAM"));
    }

    #[test]
    fn param_referenced_only_by_other_param_default_silent() {
        // `a` is referenced ONLY inside `b`'s default expression (`a * 2`); the
        // body walk must descend into param defaults, so `a` is not dead.
        let src = "s = shape {\n  param a: distance in 0.1..1.0 = 0.5\n  \
            param b: distance in 0.1..2.0 = a * 2\n  \
            part body = cyl(b, 0.2)\n}\n";
        assert!(!codes(src).contains(&"I-UNUSED-PARAM"));
    }

    // ---- I-MOUNT (`suggest_joint_mounts` + `subtree` + `ref_closure`) ----

    // Two hinge joints on SEPARATE parts (base, arm) whose `to:` axes both derive
    // from the shared `origin` anchor — connected assembly, disjoint subtrees, no
    // `on` threading.
    const MOUNT_POS: &str = "s = shape {\n  part base = cyl(0.5, 0.2)\n  \
        part arm = box((-0.1, -0.1, 0), (0.1, 0.1, 0.6))\n  \
        anchor origin = point((0, 0, 0))\n  \
        anchor pin_a = axis(segment(origin, (0, 0, 1)))\n  \
        anchor pin_b = axis(segment(origin, (0, 1, 0)))\n  \
        joint ja = hinge base to:pin_a -> a: angle in 0..tau\n  \
        joint jb = hinge arm to:pin_b -> b: angle in 0..tau\n}\n";

    #[test]
    fn mount_shared_dependency_fires() {
        assert!(codes(MOUNT_POS).contains(&"I-MOUNT"));
    }

    #[test]
    fn mount_message_matches_reference() {
        // byte-for-byte with the Python reference (`suggest_joint_mounts`,
        // checker.py 2899) — a single shared member `origin` in the `via` slot.
        let prog = parse(MOUNT_POS).expect("fixture parses");
        let msg = check(&prog)
            .into_iter()
            .find(|d| d.code == "I-MOUNT")
            .expect("fires")
            .msg;
        assert_eq!(
            msg,
            "joints 'ja' (moves 'base') and 'jb' (moves 'arm') share a positional \
             dependency (via origin) but sit in separate subtrees — they were authored \
             as a connected assembly yet won't move together. If one rides on the other, \
             thread the upper onto the lower with `on <lower joint>` (then I-CARRY and \
             --check-rig confirm the rig)."
        );
    }

    #[test]
    fn mount_nested_subtree_silent() {
        // arm rides INSIDE base's subtree (arm = base |> move), so `ta in sb` — the
        // joints are already nested, no mount suggestion. (I-CARRY co-fires because
        // arm depends on the moving base; irrelevant to the mount suppression.)
        let src = "s = shape {\n  part base = cyl(0.5, 0.2)\n  \
            part arm = base |> move((0, 0, 0.5))\n  \
            anchor origin = point((0, 0, 0))\n  \
            anchor pin_a = axis(segment(origin, (0, 0, 1)))\n  \
            anchor pin_b = axis(segment(origin, (0, 1, 0)))\n  \
            joint ja = hinge base to:pin_a -> a: angle in 0..tau\n  \
            joint jb = hinge arm to:pin_b -> b: angle in 0..tau\n}\n";
        assert!(!codes(src).contains(&"I-MOUNT"));
    }

    #[test]
    fn mount_on_threaded_silent() {
        // jb explicitly rides ja via `on` — the author resolved the rig, so I-MOUNT
        // does not second-guess it.
        let src = "s = shape {\n  part base = cyl(0.5, 0.2)\n  \
            part arm = box((-0.1, -0.1, 0), (0.1, 0.1, 0.6))\n  \
            anchor origin = point((0, 0, 0))\n  \
            anchor pin_a = axis(segment(origin, (0, 0, 1)))\n  \
            anchor pin_b = axis(segment(origin, (0, 1, 0)))\n  \
            joint ja = hinge base to:pin_a -> a: angle in 0..tau\n  \
            joint jb = hinge arm on ja to:pin_b -> b: angle in 0..tau\n}\n";
        assert!(!codes(src).contains(&"I-MOUNT"));
    }

    #[test]
    fn mount_single_joint_silent() {
        // fewer than two qualifying joints → the pairwise scan never runs.
        let src = "s = shape {\n  part base = cyl(0.5, 0.2)\n  \
            anchor pin_a = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
            joint ja = hinge base to:pin_a -> a: angle in 0..tau\n}\n";
        assert!(!codes(src).contains(&"I-MOUNT"));
    }

    // ---- I-CARRY (`suggest_carry` + `attach_parent` walk) ----

    #[test]
    fn carry_part_depends_fires_message() {
        // a part (flag) is a moved copy of the moving joint target (hub) but has no
        // attach/joint seat → outside the membership chain. Byte-exact with the
        // reference part-branch message (`suggest_carry`, checker.py 2952).
        let src = "s = shape {\n  part hub = cyl(0.5, 0.2)\n  \
            part flag = hub |> move((1, 0, 0))\n  \
            anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
            joint spin = hinge hub to:pin -> a: angle in 0..tau\n}\n";
        let prog = parse(src).expect("fixture parses");
        let msg = check(&prog)
            .into_iter()
            .find(|d| d.code == "I-CARRY")
            .expect("fires")
            .msg;
        assert_eq!(
            msg,
            "part 'flag' depends on moving 'hub' under joint 'spin', but is outside the \
             resolved attach/joint membership chain — it won't ride with the rig. \
             Express the relation with `attach`/`joint` instead of coordinates."
        );
    }

    #[test]
    fn carry_attach_branch_fires_message() {
        // the attach branch: widget is seated onto an AMBIGUOUS frame (two hosts)
        // that references the moving hub, so `attach_parent` is None (not
        // structurally carried) yet closure(to) contains hub. Byte-exact with the
        // reference attach-branch message (checker.py 2943). E-REL-AMBIG co-fires
        // (the two-host frame), which is why this can't be a single-code boundary.
        let src = "s = shape {\n  part hub = cyl(0.5, 0.2)\n  part other = cube(1)\n  \
            part widget = box((-0.1, -0.1, 0), (0.1, 0.1, 0.3))\n  \
            anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
            joint spin = hinge hub to:pin -> a: angle in 0..tau\n  \
            attach widget to: frame(hub, normal: other)\n}\n";
        let prog = parse(src).expect("fixture parses");
        let diags = check(&prog);
        let msg = diags
            .iter()
            .find(|d| d.code == "I-CARRY")
            .expect("fires")
            .msg
            .clone();
        assert_eq!(
            msg,
            "'widget' is attached onto 'hub', which moves under joint 'spin', but sits \
             outside the joint's `of` subtree — it won't move with it. Nest it inside \
             the joint target so the rig carries it."
        );
    }

    #[test]
    fn carry_structurally_carried_silent() {
        // widget IS attached onto the moving hub (single host) — its seat-ancestry
        // reaches hub's subtree, so the rig carries it: no I-CARRY.
        let src = "s = shape {\n  part hub = cyl(0.5, 0.2)\n  \
            part widget = box((-0.1, -0.1, 0), (0.1, 0.1, 0.3))\n  \
            anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
            joint spin = hinge hub to:pin -> a: angle in 0..tau\n  \
            attach widget to: frame(hub)\n}\n";
        assert!(!codes(src).contains(&"I-CARRY"));
    }

    // ---- E-INSTANCE / I-INERT (`check_instances` + `instancing`) ----
    //
    // NOTE ON VERIFICATION: a stamp `of {…}` body is PARSER-DISJOINT across the
    // pre-freeze (Python reference) and post-freeze (this crate) front ends — the
    // reference needs a SPACED stamp head (`place (X) of …`), the frozen grammar
    // needs a GLUED call (`place(X) of …`), and neither accepts the other's form.
    // So no single-file boundary fixture can host these two diagnostics (unlike
    // I-MOUNT/I-CARRY). Fidelity is instead pinned by (a) the corpus cleanliness
    // guard `corpus_is_instance_clean` in `sem_parity.rs` (0 fires, matching the
    // reference over the whole corpus) and (b) these byte-exact unit tests, each
    // of whose SEMANTIC TWIN was run through the Python reference (`check_text`)
    // and confirmed to emit the identical code + message.

    // A local rigged shape (`leg`, one surviving hinge) stamped by `map` fed a
    // FrameSet (`place(…)`) — the E-INSTANCE form. Reference twin (spaced stamp)
    // emits E-INSTANCE with this exact message.
    const EINST_LOCAL: &str = "leg = shape {\n  \
        part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5))\n  \
        anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
        joint swing = hinge thigh to:hip -> a: angle in 0..tau\n}\n\
        s = shape {\n  \
        part legs = map(place((0, 0, 0), (1, 0, 0))) of { i: index -> leg |> move((i, 0, 0)) }\n}\n";

    #[test]
    fn instance_map_frameset_fires_message() {
        let prog = parse(EINST_LOCAL).expect("fixture parses");
        let msg = check(&prog)
            .into_iter()
            .find(|d| d.code == "E-INSTANCE")
            .expect("fires")
            .msg;
        assert_eq!(
            msg,
            "part 'legs': `map` takes a count, not a FrameSet — to place rigged copies on \
             `place`, write `place (place …) of { i -> leg(…) }`."
        );
    }

    // A local rigged shape whose only joint is INDEPENDENT (`-> a: angle …`),
    // stamped by `place` and fed the shape's animated param `az` — I-INERT.
    const INERT_LOCAL: &str = "leg = shape {\n  \
        param bend: angle in 0..tau = 0\n  \
        part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5)) |> rotz(bend)\n  \
        anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
        joint swing = hinge thigh to:hip -> a: angle in 0..tau\n}\n\
        s = shape {\n  \
        param az: angle in 0..tau = 0\n  \
        animate az loop\n  \
        part legs = place((0, 0, 0), (1, 0, 0)) of { i: index -> leg(bend: az) }\n}\n";

    #[test]
    fn instance_inert_uncoupled_fires_message() {
        let prog = parse(INERT_LOCAL).expect("fixture parses");
        let msg = check(&prog)
            .into_iter()
            .find(|d| d.code == "I-INERT")
            .expect("fires")
            .msg;
        assert_eq!(
            msg,
            "part 'legs': 'leg' is driven by an animated param but none of its joints couple \
             to one (every DOF is independent, `-> dof: kind …`). The instances won't move — \
             couple a joint with `-> dof = <expr using the param>`."
        );
    }

    #[test]
    fn instance_map_count_not_frameset_silent() {
        // `map(count: 3)` — a genuine count, not a stamp call in pos[0]: no
        // E-INSTANCE (and no animated driver → no I-INERT).
        let src = "leg = shape {\n  \
            part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5))\n  \
            anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
            joint swing = hinge thigh to:hip -> a: angle in 0..tau\n}\n\
            s = shape {\n  \
            part legs = map(count: 3) of { i: index -> leg |> move((i, 0, 0)) }\n}\n";
        let cs = codes(src);
        assert!(!cs.contains(&"E-INSTANCE"));
        assert!(!cs.contains(&"I-INERT"));
    }

    #[test]
    fn instance_coupled_joint_silent() {
        // the sub-shape's joint IS coupled (`-> a = bend`, driven by the passed
        // param), so the animated driver reaches a moving DOF: no I-INERT.
        let src = "leg = shape {\n  \
            param bend: angle in 0..tau = 0\n  \
            part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5))\n  \
            anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
            joint swing = hinge thigh to:hip -> a = bend\n}\n\
            s = shape {\n  \
            param az: angle in 0..tau = 0\n  \
            animate az loop\n  \
            part legs = place((0, 0, 0), (1, 0, 0)) of { i: index -> leg(bend: az) }\n}\n";
        assert!(!codes(src).contains(&"I-INERT"));
    }

    #[test]
    fn instance_non_rigged_sub_silent() {
        // the stamped sub-shape has NO joint (not rigged) → skipped entirely,
        // even with `map` fed a FrameSet.
        let src = "plate = shape {\n  part slab = box((-0.1, -0.1, 0), (0.1, 0.1, 0.05))\n}\n\
            s = shape {\n  \
            part legs = map(place((0, 0, 0), (1, 0, 0))) of { i: index -> plate |> move((i, 0, 0)) }\n}\n";
        let cs = codes(src);
        assert!(!cs.contains(&"E-INSTANCE"));
        assert!(!cs.contains(&"I-INERT"));
    }

    // ---- IMPORTED rigged instance (`module_rigs` / imported `iface`) ----
    //
    // A two-file program checked with `check_in_with` + an in-memory overlay, so
    // the import resolves and `leg`'s rig interface rides through `module_rigs`.
    // Its Python twin (a real two-file tree, spaced stamp) was confirmed to fire
    // the identical code + message.
    const LIB_LEG: &str = "leg = shape {\n  \
        param bend: angle in 0..tau = 0\n  \
        part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5)) |> rotz(bend)\n  \
        anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
        joint swing = hinge thigh to:hip -> a: angle in 0..tau\n}\n";

    fn check_imported(entry: &str) -> Vec<SemDiag> {
        let base = Path::new("/virtual/ws");
        let mut r = modules::Resolver::confined(base);
        r.add_overlay(base, "lib/leg", LIB_LEG);
        let prog = parse(entry).expect("entry parses");
        check_in_with(&prog, base, r)
    }

    #[test]
    fn instance_imported_inert_fires_message() {
        let entry = "import \"lib/leg\" as r\n\
            s = shape {\n  \
            param az: angle in 0..tau = 0\n  \
            animate az loop\n  \
            part legs = place((0, 0, 0), (1, 0, 0)) of { i: index -> r.leg(bend: az) }\n}\n";
        let msg = check_imported(entry)
            .into_iter()
            .find(|d| d.code == "I-INERT")
            .expect("imported I-INERT fires")
            .msg;
        assert_eq!(
            msg,
            "part 'legs': 'r.leg' is driven by an animated param but none of its joints couple \
             to one (every DOF is independent, `-> dof: kind …`). The instances won't move — \
             couple a joint with `-> dof = <expr using the param>`."
        );
    }

    #[test]
    fn instance_imported_einstance_fires_message() {
        let entry = "import \"lib/leg\" as r\n\
            s = shape {\n  \
            part legs = map(place((0, 0, 0), (1, 0, 0))) of { i: index -> r.leg |> move((i, 0, 0)) }\n}\n";
        let msg = check_imported(entry)
            .into_iter()
            .find(|d| d.code == "E-INSTANCE")
            .expect("imported E-INSTANCE fires")
            .msg;
        assert_eq!(
            msg,
            "part 'legs': `map` takes a count, not a FrameSet — to place rigged copies on \
             `place`, write `place (place …) of { i -> r.leg(…) }`."
        );
    }

    #[test]
    fn instance_fn_wrapper_resolves() {
        // the of-body is a body-local fn WRAPPER `makeleg(az)` whose body reduces
        // (via `_subst`) to `leg(bend: az)` — a transparent wrapper. Resolution
        // peels it to the rigged `leg`, so I-INERT fires with the RESOLVED name
        // ('leg', not 'makeleg'). Reference twin confirmed to emit the same.
        let src = "leg = shape {\n  \
            param bend: angle in 0..tau = 0\n  \
            part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5)) |> rotz(bend)\n  \
            anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
            joint swing = hinge thigh to:hip -> a: angle in 0..tau\n}\n\
            s = shape {\n  \
            param az: angle in 0..tau = 0\n  \
            animate az loop\n  \
            fn makeleg(x: angle): Group = leg(bend: x)\n  \
            part legs = place((0, 0, 0)) of { i: index -> makeleg(az) }\n}\n";
        let prog = parse(src).expect("fixture parses");
        let msg = check(&prog)
            .into_iter()
            .find(|d| d.code == "I-INERT")
            .expect("fires through the wrapper");
        assert!(msg.msg.starts_with("part 'legs': 'leg' is driven by an animated param"));
    }

    #[test]
    fn instance_imported_coupled_silent() {
        // a coupled variant of the imported leg (`-> a = bend`) → the handle is
        // coupled in `module_rigs`, so the imported I-INERT branch stays silent.
        let base = Path::new("/virtual/ws");
        let mut r = modules::Resolver::confined(base);
        r.add_overlay(
            base,
            "lib/leg",
            "leg = shape {\n  param bend: angle in 0..tau = 0\n  \
             part thigh = box((-0.1, -0.1, 0), (0.1, 0.1, 0.5))\n  \
             anchor hip = axis(segment((0, 0, 0), (0, 1, 0)))\n  \
             joint swing = hinge thigh to:hip -> a = bend\n}\n",
        );
        let entry = "import \"lib/leg\" as r\n\
            s = shape {\n  \
            param az: angle in 0..tau = 0\n  \
            animate az loop\n  \
            part legs = place((0, 0, 0), (1, 0, 0)) of { i: index -> r.leg(bend: az) }\n}\n";
        let prog = parse(entry).expect("entry parses");
        assert!(!check_in_with(&prog, base, r).iter().any(|d| d.code == "I-INERT"));
    }

    // ===== D9 port-spelling law — parser-disjoint / unit-only codes =====
    //
    // Four of the six D9 codes are pinned as COMMON-SUBSET boundary fixtures in
    // `grammar_freeze/gen_sem.py` (E-REL-SUBJECT via the attach site, E-PORT-DEFAULT,
    // E-PORT-MISSING plain, E-PORT-SUBJECT). The remaining trigger paths have NO
    // spelling that both front ends accept AND that emits a single code, so they are
    // pinned here — each twin was run through the Python reference to confirm the
    // target code. The Rust glued spelling (`stamp(args) of [list]` / `of {…}`) is
    // what the post-freeze front end accepts; the reference's space-form twin
    // (`stamp args of [list]`) is noted per case.

    /// E-PORT-VARIANT — a statically-enumerable variant cycle (`of [pad_a, pad_b]`)
    /// whose `by:` port exists on EVERY variant but with DIFFERENT static kinds (a
    /// frame MATES, a point only aligns). PARSER-DISJOINT: the Rust glued
    /// `ring(count:2) of [pad_a, pad_b]` is rejected by the reference; the
    /// reference's space-form twin `ring count:2 of [pad_a, pad_b]` (verified to
    /// emit E-PORT-VARIANT alone) is rejected by the Rust front end.
    #[test]
    fn port_variant_kind_mismatch() {
        let src = "pad_a = shape {\n  part a = cube(1)\n  anchor foot = frame((0,0,0))\n}\n\
                   pad_b = shape {\n  part b = cube(1)\n  anchor foot = point((0,0,0))\n}\n\
                   s = shape {\n  part pads = ring(count:2, radius: 1) of [pad_a, pad_b]\n  \
                   anchor seat = point((0,0,1))\n  attach pads to:seat by:foot\n}\n";
        assert_eq!(codes(src), vec!["E-PORT-VARIANT"]);
    }

    /// E-PORT-MISSING via the variant branch — a variant cycle where the `by:` port
    /// is absent on SOME variant (`pad_b` declares no `foot`). Same parser-disjoint
    /// story; the reference space-form twin emits E-PORT-MISSING alone.
    #[test]
    fn port_missing_variant_branch() {
        let src = "pad_a = shape {\n  part a = cube(1)\n  anchor foot = point((0,0,0))\n}\n\
                   pad_b = shape {\n  part b = cube(1)\n}\n\
                   s = shape {\n  part pads = ring(count:2, radius: 1) of [pad_a, pad_b]\n  \
                   anchor seat = point((0,0,1))\n  attach pads to:seat by:foot\n}\n";
        assert_eq!(codes(src), vec!["E-PORT-MISSING"]);
    }

    /// E-PORT-PLACED — a frame-placed family (`place(ring …) of { f: Frame -> pad @ f }`
    /// with a bare `by:`) keys on the closure param SORT `f: Frame`. The grammar now
    /// CARRIES closure param sorts (the "keep the param sorts" amendment), so the
    /// Rust checker reads it and fires exactly as the reference does — verified to emit
    /// `['E-PORT-PLACED']` alone under the reference's space-form twin.
    #[test]
    fn port_placed_frame_binder_consumed() {
        let src = "s = shape {\n  part pad = cube(1)\n  anchor seat = point((0,0,1))\n  \
                   part fam = place(ring(count:4, radius:0.3)) of { f: Frame -> pad |> move(f) }\n  \
                   attach fam to:seat by:foot\n}\n";
        assert_eq!(codes(src), vec!["E-PORT-PLACED"]);
    }

    /// A Frame binder that is DECLARED but never referenced in the body is NOT a
    /// frame-placed family (the reference's `fparams & refd_names(body)` is empty) —
    /// the copies are still posed by the stamp, so E-PORT-PLACED must NOT fire.
    #[test]
    fn port_placed_frame_binder_unused_is_clean() {
        let src = "s = shape {\n  part pad = cube(1)\n  anchor seat = point((0,0,1))\n  \
                   part fam = place(ring(count:4, radius: 1)) of { f: Frame -> pad }\n  \
                   attach fam to:seat by:foot\n}\n";
        assert!(!codes(src).contains(&"E-PORT-PLACED"));
    }

    /// A non-`Frame` (index) binder is a normal posed stamp — E-PORT-PLACED must not fire.
    #[test]
    fn port_placed_index_binder_is_clean() {
        let src = "s = shape {\n  part pad = cube(1)\n  anchor seat = point((0,0,1))\n  \
                   part fam = place(ring(count:4, radius: 1)) of { i: index -> pad }\n  \
                   attach fam to:seat by:foot\n}\n";
        assert!(!codes(src).contains(&"E-PORT-PLACED"));
    }

    /// E-PORT-MISSING, shape-level-anchor branch (r47 rail_shuttle / r48
    /// periscope_mirror / the coordinator — three independent authors): a
    /// SHAPE-level `anchor foo = (… on subj) …` and a bare `by:foo` where the
    /// subject `subj` is a raw part. The generic "no port" fork used to fire
    /// here with no hint that a same-named binding exists a few lines away;
    /// this pins the byte-identical message both kernels now emit.
    #[test]
    fn port_missing_names_shape_level_anchor() {
        let src = "s = shape {\n  \
                   part tube = cyl(0.07, 0.3)\n  \
                   anchor tube_top = (cap(at:end) on tube) @ center\n  \
                   anchor housing_base = point((0,0,0))\n  \
                   attach tube to:housing_base by:tube_top\n}\n";
        assert_eq!(
            diags(src),
            vec![(
                "E-PORT-MISSING",
                "`anchor tube_top` is a SHAPE-level binding, not a port of 'tube' — \
                 inline its selector: `by:((cap(at:end) on tube) @ center)`."
                    .to_string()
            )]
        );
    }

    // ===== I-HOLLOW concentricity carve-out (r48 barn_door) =====
    //
    // `suggest_hollow` fires on a concentric same-shape inset (`shell` gives
    // the same result more robustly). It must NOT fire on a genuine notch —
    // and a notch can be spelled as bare `box(min, max)` literals with no
    // `|> move` in the pipe chain at all, which the AABB check below catches.

    /// The baseline positive: a literal box inset by the same amount on every
    /// axis, concentric with the outer — I-HOLLOW must fire.
    #[test]
    fn hollow_concentric_inset_fires() {
        let src = "s = shape {\n  \
                   let outer = box((-0.5, -0.4, -0.3), (0.5, 0.4, 0.3))\n  \
                   let inner = box((-0.46, -0.36, -0.26), (0.46, 0.36, 0.26))\n  \
                   part case = outer ∖ inner\n}\n";
        assert!(codes(src).contains(&"I-HOLLOW"));
    }

    /// Two hollows are two rows, each at its own cut. One row without a place was the
    /// answer before, because the text of the two is the same.
    #[test]
    fn each_hollow_has_its_own_row() {
        let cut = "box((-0.5, -0.4, -0.3), (0.5, 0.4, 0.3)) ∖ box((-0.46, -0.36, -0.26), (0.46, 0.36, 0.26))";
        let src = format!("s = shape {{\n  part a = {cut}\n  part b = {cut}\n}}\n");
        assert_eq!(codes(&src).iter().filter(|c| **c == "I-HOLLOW").count(), 2);
    }

    /// A through-cut: the inner box reaches past the outer on the y axis (a
    /// doorway punched clean through a wall) — a genuine notch, `shell`
    /// cannot reproduce it. No `|> move` anywhere; only the literal corner
    /// coordinates differ. Must stay silent (r48 barn_door variant_a/b).
    #[test]
    fn hollow_through_cut_stays_silent() {
        let src = "s = shape {\n  \
                   part panel = box((-1, -0.05, 0), (1, 0.05, 1)) \
                   ∖ box((-0.2, -0.1, 0.3), (0.2, 0.1, 0.7))\n}\n";
        assert!(!codes(src).contains(&"I-HOLLOW"));
    }

    /// An off-centre cut, fully contained within the outer box (no
    /// through-cut) — still a genuine notch, not a concentric inset. Must
    /// stay silent even with no `|> move` in the pipe chain.
    #[test]
    fn hollow_off_centre_contained_cut_stays_silent() {
        let src = "s = shape {\n  \
                   part panel = box((-1, -0.5, 0), (1, 0.5, 1)) \
                   ∖ box((0.2, -0.3, 0.2), (0.6, 0.3, 0.6))\n}\n";
        assert!(!codes(src).contains(&"I-HOLLOW"));
    }

    /// E-REL-SUBJECT, joint site (b): a `by:` mount subject that is neither a Name
    /// nor a Call (`spin a.x …`). COMMON-SUBSET but not single-code — a malformed
    /// joint subject makes BOTH front ends reparse the trailing `-> t: …` as a
    /// phantom `animate t`, so the verdict co-fires W-ANIM-DEAD identically on both
    /// sides (reference and Rust agree). Asserted by `contains`.
    #[test]
    fn rel_subject_joint_by_mount() {
        let src = "s = shape {\n  part a = cyl(1,2)\n  \
                   anchor hp = axis(segment((0,0,0),(0,0,1)))\n  \
                   joint sw = spin a.x to:hp by:foot -> t: angle in 0..tau\n}\n";
        assert!(codes(src).contains(&"E-REL-SUBJECT"));
    }

    /// E-REL-SUBJECT, joint site (c): an instance-call `of` subject with NO `by:`
    /// mount port (`spin turret() to:hp` — without `by:` a joint only annotates an
    /// already-placed part). Same phantom-`animate`/W-ANIM-DEAD co-fire as (b);
    /// both front ends agree.
    #[test]
    fn rel_subject_joint_instance_call() {
        let src = "turret = shape {\n  part t = cyl(1,2)\n  anchor foot = point((0,0,0))\n}\n\
                   s = shape {\n  anchor hp = axis(segment((0,0,0),(0,0,1)))\n  \
                   joint sw = spin turret() to:hp -> a: angle in 0..tau\n}\n";
        assert!(codes(src).contains(&"E-REL-SUBJECT"));
    }

    /// E-PORT-DEFAULT via the `by:` slot (not just `to:`): a bare `by:pylon.foot`
    /// where `pylon` is a shape reads a port off a fresh default. The message's fix
    /// hint switches to the `by:` form (the subject's own port). Common-subset, but
    /// pinned here alongside the slot-symmetric `to:` boundary fixture.
    #[test]
    fn port_default_by_slot() {
        let src = "pylon = shape {\n  part p = cyl(1,2)\n  anchor foot = point((0,0,0))\n}\n\
                   s = shape {\n  part b = cube(1)\n  anchor seat = point((0,0,1))\n  \
                   attach b to:seat by:pylon.foot\n}\n";
        assert_eq!(codes(src), vec!["E-PORT-DEFAULT"]);
    }

    /// Negative: a bare `by:foot` that DOES name a declared port of the subject's
    /// shape instance is clean — the port-spelling law must not false-fire on a
    /// well-formed mount.
    #[test]
    fn port_bare_by_valid_is_clean() {
        let src = "widget = shape {\n  part w = cyl(1,2)\n  anchor foot = point((0,0,0))\n}\n\
                   s = shape {\n  part b = widget()\n  anchor seat = point((0,0,1))\n  \
                   attach b to:seat by:foot\n}\n";
        assert!(codes(src).is_empty(), "valid by:port must not trip the D9 law: {:?}", codes(src));
    }

    /// Negative: a part-dotted `by:b.foot` that names the SUBJECT itself (`b`) is
    /// the subject's own mount — E-PORT-SUBJECT must NOT fire (it targets a
    /// DIFFERENT part). `b` is a prim, so `foot` isn't a real port, but the
    /// subject-identity guard short-circuits before any missing-port check.
    #[test]
    fn port_subject_self_dotted_is_not_subject_error() {
        let src = "s = shape {\n  part b = cube(1)\n  anchor seat = point((0,0,1))\n  \
                   attach b to:seat by:b.foot\n}\n";
        assert!(
            !codes(src).contains(&"E-PORT-SUBJECT"),
            "by:<subject>.<port> is the subject's own mount, not E-PORT-SUBJECT"
        );
    }
}
