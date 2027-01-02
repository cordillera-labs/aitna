//! Same-part attach/joint relation resolution — the OVERRIDE-RESOLUTION CORE of
//! the reference `aitna/relation_resolution.py`.
//!
//! This is a faithful port of the attach-identity pass (`attach_subject_names`,
//! reference lines 200–242) plus the per-part resolution loop
//! (`analyze_shape_relations`, reference lines 245–312, minus the two deferred
//! `_csg_clause_hosts` calls). It resolves, per part, which of that part's
//! `attach`/`joint`-as-mount relations SURVIVE and which are DEAD CODE replaced
//! by a later relation, and records the diagnostics the checker fans out into
//! **W-REL-OVERRIDE**, **E-RESEAT**, and **E-REL-OVERRIDE** (see
//! `sem::Sem::check_relation_resolution`).
//!
//! Also implemented here (landed for the checker's E-REL codes + reused by the
//! IR joint layer): the `attach_parent`/cycle/multi-seat/stamp passes (reference
//! lines 55–198 + 313–386) — `attach_parent` (`part → surviving-seat host`),
//! `attach_cycles`, `multi_seat_joint_errors`, `stamped_attach_warnings`, and
//! the ambiguous/opaque/CSG-host diagnostics — all exposed on `RelationAnalysis`.
//!
//! Deferred by design (a later slice): the deepest host-tracing helpers behind a
//! few edge diagnostics (`_traces_to_csg` fine detail, some `_csg_clause_hosts`
//! shapes).
//!
//! Identity: the Python reference keys its dead/surviving sets and the
//! subject-name map on `id(node)` (object identity). Rust has no object id, so
//! this port keys on the statement's **index in `body`** (`usize`) — stable,
//! unique, and already carried by every relation record.

use std::collections::{HashMap, HashSet};

use crate::ast::{Block, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::tree::{defmap, expr_children, follow, letmap, refd_names};

/// One relation (an `attach`, or a `by:`-mount `joint`) on a single part.
#[derive(Clone, Debug)]
struct RelationRecord {
    part: String,
    /// `true` = attach, `false` = joint-as-mount.
    is_attach: bool,
    /// The statement's index in the shape body — the stable node identity.
    index: usize,
    /// The joint's own name (for a joint record); `None` for an attach.
    joint_name: Option<String>,
}

/// Which of the two statement kinds a dead relation was replaced BY, matching the
/// reference `OverrideWarning.replaced_kind`. The name refers to the REPLACED
/// (dead) relation's kind at the point the override fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplacedKind {
    /// A dead ATTACH — replaced by a later attach (E-RESEAT) or a later joint
    /// (W-REL-OVERRIDE), distinguished by `overriding_is_attach`.
    Attach,
    /// Dead JOINT(s) — replaced by a later attach (W-REL-OVERRIDE).
    Joint,
}

/// A resolved override: a relation that a later relation on the same part
/// replaced. Carries enough by value to emit both diagnostics without holding
/// node references (mirrors `checker.py` 2986–3008).
#[derive(Clone, Debug)]
pub struct OverrideWarning {
    /// The body index of the DEAD statement, where the diagnostic belongs.
    pub at: usize,
    /// The part whose seat was overridden.
    pub part: String,
    /// The kind of the DEAD relation.
    pub replaced_kind: ReplacedKind,
    /// Whether the OVERRIDING statement is itself an attach (splits
    /// E-RESEAT from the joint-replaces-attach W-REL-OVERRIDE).
    pub overriding_is_attach: bool,
    /// The overriding joint's name, when the overrider is a joint (case:
    /// joint-replaces-attach → W-REL-OVERRIDE message needs it).
    pub overriding_joint_name: Option<String>,
    /// The dead joint name(s), when an attach replaced live joints
    /// (attach-replaces-joint → W-REL-OVERRIDE message needs them).
    pub replaced_joints: Vec<String>,
}

/// A blocked attach: an attach that WOULD replace live joint(s) which other
/// joints ride via `on` — a hard error (E-REL-OVERRIDE). `(part, blocking joint
/// names)`; mirrors `RelationAnalysis.blocked_attach_errors`.
#[derive(Clone, Debug)]
pub struct BlockedAttach {
    /// The body index of the attach.
    pub at: usize,
    pub part: String,
    pub blocking: Vec<String>,
}

/// The result of the resolution core — the fields the checker emits from now,
/// plus the surviving/dead sets a later W-ANIM-DEAD / W-DETACH slice will read.
/// (`attach_parent`/cycle/multi-seat/stamp/ambiguous/opaque/CSG-host are all
/// exposed below; only the Python `by_part` scratch map stays internal.)
#[derive(Clone, Debug, Default)]
pub struct RelationAnalysis {
    pub override_warnings: Vec<OverrideWarning>,
    pub blocked_attach_errors: Vec<BlockedAttach>,
    /// Body indices of surviving attach statements.
    pub surviving_attach: HashSet<usize>,
    /// Body indices of dead (overridden/blocked) attach statements.
    pub dead_attach: HashSet<usize>,
    /// Names of surviving joints.
    pub surviving_joint_names: HashSet<String>,
    /// Names of dead (overridden) joints.
    pub dead_joint_names: HashSet<String>,
    /// `(part, relation-stmt index)` — an attach/by:-joint target whose `on`/`from`
    /// clause host traces to a raw CSG expression (a `Bin`), which takes no
    /// placement edge (D11.2). Feeds **E-REL-CSG**.
    pub csg_host_attaches: Vec<(String, usize)>,
    /// `part → the single host part its surviving seat parents to` (`None` when the
    /// seat's target derives from zero or several hosts). The parenting graph the
    /// cycle/stamp passes walk; a key exists for every part with a surviving seat.
    pub attach_parent: HashMap<String, Option<String>>,
    /// `attach_parent` keys in INSERTION order (attach seats in decl order, then
    /// `by:`-joint seats in decl order) — the reference iterates the dict in this
    /// order when it emits the top-level `attach` assembly edges
    /// (`evaluator.py:4268`). A `HashMap` loses that, so record it explicitly.
    pub attach_parent_order: Vec<String>,
    /// `(part, attach-stmt index, host names)` — a surviving attach whose target is a
    /// rebuilt frame derived from >1 host part (no clear parent). Feeds
    /// **E-REL-AMBIG**.
    pub ambiguous_attach_errors: Vec<(String, usize, Vec<String>)>,
    /// `(part, attach-stmt index, host)` — a surviving attach with no DIRECT host but
    /// exactly one host reachable through an opaque user-fn wrapper (membership won't
    /// carry through it). Feeds **W-REL-OPAQUE**.
    pub opaque_attach_warnings: Vec<(String, usize, String)>,
    /// `(part, second-joint stmt index, joint names)` — more than one surviving
    /// `by:`-joint seats the same part (a part carries exactly one seat). Feeds a
    /// second **E-RESEAT** source.
    pub multi_seat_joint_errors: Vec<(String, usize, Vec<String>)>,
    /// Attach-ancestry cycles over `attach_parent` (each a de-duplicated part-name
    /// chain). Feeds **E-REL-CYCLE**.
    pub attach_cycles: Vec<Vec<String>>,
    /// `(part, owning-stmt index, combinator head)` — a part with a surviving attach
    /// that is ALSO referenced inside a body-combinator's `of {…}` block (the stamp
    /// re-emits it unseated per copy). Feeds **W-REL-STAMP**.
    pub stamped_attach_warnings: Vec<(String, usize, String)>,
}

/// The `.name` a statement declares as a shape member, if any — matching the
/// Python `getattr(s, "name", None)`. `ImportStmt` carries an `alias`, not a
/// `name`, so it contributes nothing (kept faithful: an import does not reserve
/// a minted subject name).
pub(crate) fn declared_name(st: &Stmt) -> Option<&str> {
    match &st.kind {
        StmtKind::Let { name, .. }
        | StmtKind::Fn { name, .. }
        | StmtKind::Param { name, .. }
        | StmtKind::Named { name, .. }
        | StmtKind::Def { name, .. }
        | StmtKind::Joint { name, .. }
        | StmtKind::Animate { name, .. }
        | StmtKind::Shape { name, .. } => Some(name),
        _ => None,
    }
}

/// The head identifier of a call expression (`Expr::Call { head, .. }`), when the
/// head is a plain `Name` — the Python `Call.head` string. A non-`Name` head (or
/// an empty name) is treated as "no head" (the Python `subj.head` falsy guard).
fn call_head(e: &Expr) -> Option<&str> {
    if let ExprKind::Call { head, .. } = &e.kind {
        if let ExprKind::Name(s) = &head.kind {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

/// `attach_subject_names(sd)` with `shape_names=None` — the way
/// `analyze_shape_relations` calls it. Maps each relation statement's BODY INDEX
/// to the subject PART NAME it seats, covering anonymous instance-call subjects
/// (`attach beacon(r:1) to:…` mints `beacon`, then `beacon_2`, … in statement
/// order, skipping every declared member name). A bare `Name` subject stays as
/// its id (the bare-shape-name mint needs a `shape_names` table, which the core
/// never passes, so that branch is inert here).
pub(crate) fn attach_subject_names(body: &[Stmt]) -> HashMap<usize, String> {
    let declared: std::collections::HashSet<String> =
        body.iter().filter_map(declared_name).map(str::to_string).collect();
    let mut taken = declared;
    let mut out: HashMap<usize, String> = HashMap::new();

    // Mint `base`, then `base_2`, `base_3`, … skipping every taken name.
    let auto = |taken: &mut std::collections::HashSet<String>, base: &str| -> String {
        // the head can name a variant of a shape (`picks.rs`)
        let base = crate::vocab::plain(base);
        let mut name = base.clone();
        let mut k = 1;
        while taken.contains(&name) {
            k += 1;
            name = format!("{base}_{k}");
        }
        taken.insert(name.clone());
        name
    };

    for (idx, st) in body.iter().enumerate() {
        // subject = the attach's `subject`, or a `by:`-mount joint's `of`.
        let subj: &Expr = match &st.kind {
            StmtKind::Attach { subject, .. } => subject,
            StmtKind::Joint { of, by: Some(_), .. } => of,
            _ => continue,
        };
        match &subj.kind {
            // shape_names is None in the core, so a bare Name is always a part
            // reference (never a bare-shape-name mint).
            ExprKind::Name(id) => {
                out.insert(idx, id.clone());
            }
            _ => {
                if let Some(head) = call_head(subj) {
                    out.insert(idx, auto(&mut taken, head));
                }
            }
        }
    }
    out
}

/// `analyze_shape_relations(sd)` (reference 245–312, minus the two deferred
/// `_csg_clause_hosts` calls and the whole 313–386 host/cycle/stamp tail).
/// Resolves same-part attach/joint replacement for one shape body.
pub fn analyze_shape_relations(body: &[Stmt]) -> RelationAnalysis {
    let mut out = RelationAnalysis::default();
    // joint-name → the joints that ride it via `on <name>`.
    let mut dependents: HashMap<String, HashSet<String>> = HashMap::new();
    let subj_names = attach_subject_names(body);
    // The host-tracing helpers need the part-name set + the coordinate defmap
    // (`refgraph.defmap`) — shared read-only across every trace.
    let part_names: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let dm = defmap(body);

    // Build the per-part relation lists, preserving first-seen part order (the
    // Python dict's insertion order) so the diagnostic stream is deterministic.
    let mut order: Vec<String> = Vec::new();
    let mut by_part: HashMap<String, Vec<RelationRecord>> = HashMap::new();
    let push_rec = |order: &mut Vec<String>,
                        by_part: &mut HashMap<String, Vec<RelationRecord>>,
                        rec: RelationRecord| {
        if !by_part.contains_key(&rec.part) {
            order.push(rec.part.clone());
        }
        by_part.entry(rec.part.clone()).or_default().push(rec);
    };

    for (idx, st) in body.iter().enumerate() {
        // dependents: a joint that rides another via `on <Name>`.
        if let StmtKind::Joint { name, on: Some(Expr { kind: ExprKind::Name(host), .. }), .. } = &st.kind {
            dependents.entry(host.clone()).or_default().insert(name.clone());
        }
        // by_part: attach subjects, then joint subjects (by name-of or by:-mint).
        if let StmtKind::Attach { to, .. } = &st.kind {
            if let Some(part) = subj_names.get(&idx) {
                push_rec(
                    &mut order,
                    &mut by_part,
                    RelationRecord {
                        part: part.clone(),
                        is_attach: true,
                        index: idx,
                        joint_name: None,
                    },
                );
                // `on <CSG>` in the attach target takes no placement edge (D11.2).
                if to_has_csg_host(&part_names, &dm, to.as_ref()) {
                    out.csg_host_attaches.push((part.clone(), idx));
                }
            }
        } else if let StmtKind::Joint { name, of, to, by, .. } = &st.kind {
            let part = match &of.kind {
                ExprKind::Name(id) => Some(id.clone()),
                _ => subj_names.get(&idx).cloned(),
            };
            if let Some(part) = part {
                push_rec(
                    &mut order,
                    &mut by_part,
                    RelationRecord {
                        part: part.clone(),
                        is_attach: false,
                        index: idx,
                        joint_name: Some(name.clone()),
                    },
                );
                // a by:-mount joint SEATS its part like an attach — same CSG trap.
                if by.is_some() && to_has_csg_host(&part_names, &dm, to.as_ref()) {
                    out.csg_host_attaches.push((part, idx));
                }
            }
        }
    }

    // Resolution loop: per part, walk relations in statement order tracking the
    // one live attach + the live joints, recording dead code as we go.
    for part in &order {
        let rels = &by_part[part];
        let mut active_attach: Option<usize> = None; // body index of the live attach
        let mut live_joints: Vec<RelationRecord> = Vec::new();
        for rec in rels {
            if rec.is_attach {
                // joints (live, on this part) that other joints ride via `on`
                // BLOCK the attach — replacing them would orphan the riders.
                let mut blocking: Vec<String> = live_joints
                    .iter()
                    .filter_map(|j| j.joint_name.as_ref())
                    .filter(|jn| dependents.get(*jn).is_some_and(|d| !d.is_empty()))
                    .cloned()
                    .collect();
                blocking.sort();
                if !blocking.is_empty() {
                    out.blocked_attach_errors.push(BlockedAttach {
                        at: rec.index,
                        part: part.clone(),
                        blocking,
                    });
                    out.dead_attach.insert(rec.index);
                    continue;
                }
                if let Some(prev) = active_attach {
                    // attach-replaces-attach → E-RESEAT (hard error).
                    out.dead_attach.insert(prev);
                    out.override_warnings.push(OverrideWarning {
                        at: prev,
                        part: part.clone(),
                        replaced_kind: ReplacedKind::Attach,
                        overriding_is_attach: true,
                        overriding_joint_name: None,
                        replaced_joints: Vec::new(),
                    });
                } else if !live_joints.is_empty() {
                    // attach-replaces-joints → W-REL-OVERRIDE.
                    let dead: Vec<String> = live_joints
                        .iter()
                        .filter_map(|j| j.joint_name.clone())
                        .collect();
                    for d in &dead {
                        out.dead_joint_names.insert(d.clone());
                    }
                    out.override_warnings.push(OverrideWarning {
                        at: live_joints[0].index,
                        part: part.clone(),
                        replaced_kind: ReplacedKind::Joint,
                        overriding_is_attach: true,
                        overriding_joint_name: None,
                        replaced_joints: dead,
                    });
                    live_joints.clear();
                }
                active_attach = Some(rec.index);
            } else {
                // a joint on this part: it replaces any live attach seat.
                if let Some(prev) = active_attach {
                    // joint-replaces-attach → W-REL-OVERRIDE.
                    out.dead_attach.insert(prev);
                    out.override_warnings.push(OverrideWarning {
                        at: prev,
                        part: part.clone(),
                        replaced_kind: ReplacedKind::Attach,
                        overriding_is_attach: false,
                        overriding_joint_name: rec.joint_name.clone(),
                        replaced_joints: Vec::new(),
                    });
                    active_attach = None;
                }
                live_joints.push(rec.clone());
            }
        }
        if let Some(idx) = active_attach {
            out.surviving_attach.insert(idx);
        }
        for j in &live_joints {
            if let Some(jn) = &j.joint_name {
                out.surviving_joint_names.insert(jn.clone());
            }
        }
    }

    // Per part, trace the FIRST surviving attach's target to its host part(s):
    // >1 host → E-REL-AMBIG; ==1 → the parenting edge; ==0 → try the opaque
    // wrappers (W-REL-OPAQUE). Iterating `order` keeps `attach_parent`'s
    // effective key order == the reference's dict-insertion order.
    for part in &order {
        for rec in &by_part[part] {
            if rec.is_attach && out.surviving_attach.contains(&rec.index) {
                let to = attach_to(&body[rec.index]);
                let mut hosts: Vec<String> =
                    attach_host_parts(&part_names, &dm, to, &mut HashSet::new())
                        .into_iter()
                        .collect();
                hosts.sort();
                if hosts.len() > 1 {
                    out.ambiguous_attach_errors
                        .push((part.clone(), rec.index, hosts.clone()));
                }
                if !out.attach_parent.contains_key(part) {
                    out.attach_parent_order.push(part.clone());
                }
                out.attach_parent.insert(
                    part.clone(),
                    if hosts.len() == 1 { Some(hosts[0].clone()) } else { None },
                );
                if hosts.is_empty() {
                    let mut hidden: Vec<String> =
                        attach_hidden_host_parts(&part_names, &dm, to, &mut HashSet::new())
                            .into_iter()
                            .collect();
                    hidden.sort();
                    if hidden.len() == 1 {
                        out.opaque_attach_warnings
                            .push((part.clone(), rec.index, hidden.remove(0)));
                    }
                }
                break;
            }
        }
    }

    // A surviving `by:`-joint SEATS its part like an attach (same host edge). A
    // part carries at most ONE seat — a second surviving by:-joint is E-RESEAT.
    // If the part has no attach seat yet, its by:-joint supplies the parent edge.
    for part in &order {
        let seat_joints: Vec<&RelationRecord> = by_part[part]
            .iter()
            .filter(|rec| {
                !rec.is_attach
                    && rec
                        .joint_name
                        .as_ref()
                        .is_some_and(|jn| out.surviving_joint_names.contains(jn))
                    && joint_has_by(&body[rec.index])
            })
            .collect();
        if seat_joints.is_empty() {
            continue;
        }
        if seat_joints.len() > 1 {
            let names: Vec<String> = seat_joints
                .iter()
                .filter_map(|r| r.joint_name.clone())
                .collect();
            out.multi_seat_joint_errors
                .push((part.clone(), seat_joints[1].index, names));
        }
        if !out.attach_parent.contains_key(part) {
            let rec = seat_joints[0];
            let to = joint_to(&body[rec.index]);
            let mut hosts: Vec<String> =
                attach_host_parts(&part_names, &dm, to, &mut HashSet::new())
                    .into_iter()
                    .collect();
            hosts.sort();
            if hosts.len() > 1 {
                out.ambiguous_attach_errors
                    .push((part.clone(), rec.index, hosts.clone()));
            }
            out.attach_parent_order.push(part.clone());
            out.attach_parent.insert(
                part.clone(),
                if hosts.len() == 1 { Some(hosts[0].clone()) } else { None },
            );
        }
    }

    // Detect surviving-attach ancestry cycles (a pure walk over `attach_parent`),
    // in `order` so the canonical cycle tuple matches the reference.
    for part in &order {
        if !out.attach_parent.contains_key(part) {
            continue;
        }
        let mut chain: Vec<String> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut cur = part.clone();
        while out.attach_parent.contains_key(&cur) {
            if let Some(&start) = seen.get(&cur) {
                let mut cyc: Vec<String> = chain[start..].to_vec();
                cyc.push(cur.clone());
                if !out.attach_cycles.contains(&cyc) {
                    out.attach_cycles.push(cyc);
                }
                break;
            }
            seen.insert(cur.clone(), chain.len());
            chain.push(cur.clone());
            match out.attach_parent.get(&cur).and_then(Clone::clone) {
                Some(nxt) => cur = nxt,
                None => break,
            }
        }
    }

    // Footgun: a part with a SURVIVING seat that is ALSO referenced inside a
    // body-combinator's `of {…}` block re-emits it unseated per copy. `subjects`
    // = parts with a surviving attach (the `attach_parent` keys).
    let subjects: HashSet<&str> = out.attach_parent.keys().map(String::as_str).collect();
    if !subjects.is_empty() {
        let mut seen_pairs: HashSet<(String, usize, usize)> = HashSet::new();
        for (idx, st) in body.iter().enumerate() {
            // only statements carrying a value expr, and never an attach itself.
            let Some(expr) = stmt_expr(st) else { continue };
            for (ord, call) in body_combinator_calls(expr).into_iter().enumerate() {
                let mut body_names: HashSet<String> = HashSet::new();
                for blk in of_blocks(call) {
                    refd_names_block(blk, &mut body_names);
                }
                let mut matched: Vec<&str> = subjects
                    .iter()
                    .copied()
                    .filter(|s| body_names.contains(*s))
                    .collect();
                matched.sort_unstable();
                let head = base_call_head(call).unwrap_or("").to_string();
                for s in matched {
                    // per (subject, combinator-call node) — the call's identity is
                    // its (statement, ordinal-within-statement) position.
                    if seen_pairs.insert((s.to_string(), idx, ord)) {
                        out.stamped_attach_warnings
                            .push((s.to_string(), idx, head.clone()));
                    }
                }
            }
        }
    }

    out
}

/// A statement's target (`to`) expression, for the host trace. An attach's `to`
/// (or a joint's — see [`joint_to`]); `None` for anything else / a bare seat.
fn attach_to(st: &Stmt) -> Option<&Expr> {
    match &st.kind {
        StmtKind::Attach { to, .. } => to.as_ref(),
        _ => None,
    }
}

/// A joint's `to` target expression.
fn joint_to(st: &Stmt) -> Option<&Expr> {
    match &st.kind {
        StmtKind::Joint { to, .. } => to.as_ref(),
        _ => None,
    }
}

/// Whether a joint statement carries a `by:` mount slot.
fn joint_has_by(st: &Stmt) -> bool {
    matches!(&st.kind, StmtKind::Joint { by: Some(_), .. })
}

/// `getattr(st, "expr", None)`, excluding `AttachStmt` — the value expression the
/// stamp pass scans. The reference reads `.expr` off `let`/`part`/`anchor`/
/// `surface`/`where`/`emit`/expr statements; a `fn` carries a `body`, not an
/// `expr`, so (like the reference) its combinators are NOT scanned.
fn stmt_expr(st: &Stmt) -> Option<&Expr> {
    match &st.kind {
        StmtKind::Let { value, .. }
        | StmtKind::Named { value, .. }
        | StmtKind::Def { value, .. } => Some(value),
        StmtKind::Where(e) | StmtKind::Emit(e) => Some(e),
        _ => None,
    }
}

// --- host-tracing helpers (reference `relation_resolution.py` 55–198) ---
//
// The Python AST folds a call's trailing relation clauses and `of {…}` blocks
// INTO the `Call` node (`Call.clause_expr` / `Call.blocks` / `Call.head`); the
// Rust AST keeps each clause as an OUTER `Expr::Clause` wrapper nesting over the
// base `Expr::Call`. These navigators recover the Python accessors on the Rust
// clause chain.

/// Peel `Expr::Clause` wrappers (following `.head`) to the innermost `Expr::Call`.
/// `None` if the peeled node isn't a call (Python `isinstance(node, A.Call)`).
fn base_call(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        ExprKind::Call { .. } => Some(e),
        ExprKind::Clause { head, .. } => base_call(head),
        _ => None,
    }
}

/// Is a `Clause` wrapper an `of {…}` BLOCK (Python `Call.blocks`) rather than a
/// `clause_expr` entry? The parser routes `of` to `blocks` only when it is
/// followed by a closure `{…}`; a bare `of x` stays a clause_expr entry.
fn is_of_block(word: &str, arg: &Expr) -> bool {
    word == "of" && matches!(&arg.kind, ExprKind::Closure { .. })
}

/// Python `call.clause_expr.get(word)` — the arg of the outermost clause wrapper
/// with this `word` (skipping `of {…}` blocks). Used for `on`/`from`.
fn clause_arg<'a>(e: &'a Expr, word: &str) -> Option<&'a Expr> {
    let mut cur = e;
    while let ExprKind::Clause { word: w, head, arg } = &cur.kind {
        if w == word && !is_of_block(w, arg) {
            return Some(arg);
        }
        cur = head;
    }
    None
}

/// Python `call.clause_expr.values()` — every clause arg in the chain except
/// `of {…}` blocks.
fn clause_args(e: &Expr) -> Vec<&Expr> {
    let mut out = Vec::new();
    let mut cur = e;
    while let ExprKind::Clause { word, head, arg } = &cur.kind {
        if !is_of_block(word, arg) {
            out.push(arg.as_ref());
        }
        cur = head;
    }
    out
}

/// Python `Call.head` string of `base_call(e)` (Python `node.head`).
fn base_call_head(e: &Expr) -> Option<&str> {
    match &base_call(e)?.kind {
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(s) if !s.is_empty() => Some(s.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// A named arg of `base_call(e)` (Python `node.named[key]` / `key in node.named`).
fn call_named<'a>(e: &'a Expr, key: &str) -> Option<&'a Expr> {
    if let Some(Expr { kind: ExprKind::Call { named, .. }, .. }) = base_call(e) {
        for (k, v) in named {
            if k == key {
                return Some(v);
            }
        }
    }
    None
}

/// The positional args of `base_call(e)` (Python `node.pos`).
fn call_pos(e: &Expr) -> &[Expr] {
    match base_call(e) {
        Some(Expr { kind: ExprKind::Call { pos, .. }, .. }) => pos,
        _ => &[],
    }
}

/// All named-arg values of `base_call(e)` (Python `node.named.values()`).
fn call_named_values(e: &Expr) -> Vec<&Expr> {
    match base_call(e) {
        Some(Expr { kind: ExprKind::Call { named, .. }, .. }) => named.iter().map(|(_, v)| v).collect(),
        _ => Vec::new(),
    }
}

/// Python `call.blocks.values()` (each `.body`) — the `of {…}` closure block
/// bodies in the chain.
fn of_blocks(e: &Expr) -> Vec<&Block> {
    let mut out = Vec::new();
    let mut cur = e;
    while let ExprKind::Clause { word, head, arg } = &cur.kind {
        if word == "of" {
            if let ExprKind::Closure { body, .. } = &arg.kind {
                out.push(body.as_ref());
            }
        }
        cur = head;
    }
    out
}

/// `refgraph.refd_names` over a block body (its `let`/`fn` locals' driving exprs
/// + its result), mirroring [`sem::expr_children`]'s `Closure` descent.
fn refd_names_block(block: &Block, out: &mut HashSet<String>) {
    for local in &block.locals {
        match &local.kind {
            StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => refd_names(value, out),
            StmtKind::Fn { body, defaults, .. } => {
                defaults.iter().for_each(|(_, e)| refd_names(e, out));
                refd_names(body, out);
            }
            _ => {}
        }
    }
    refd_names(&block.result, out);
}

/// [`attach_host_parts`] over a whole shape body — the entry point the SEAT PASS
/// uses. A bare joint that turns out to seat (the one-seating-law) takes the same
/// host edge an `attach` would, but only the EVALUATED target sort says whether it
/// seats, so the edge is registered at seat time rather than here.
pub fn seat_host_parts(body: &[Stmt], to: Option<&Expr>) -> HashSet<String> {
    let dm = crate::tree::defmap(body);
    let part_names: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    attach_host_parts(&part_names, &dm, to, &mut HashSet::new())
}

/// `_attach_host_parts`: the host part(s) an attach/seat target is structurally
/// derived from. The hosts of [`attach_host_ports`], without their ports.
fn attach_host_parts(
    parts: &HashSet<&str>,
    dm: &HashMap<&str, &Expr>,
    node: Option<&Expr>,
    seen: &mut HashSet<String>,
) -> HashSet<String> {
    attach_host_ports(parts, dm, node, seen).into_iter().map(|(host, _)| host).collect()
}

/// A host part, and the first member a target reads off it (`arm.pad.origin` gives
/// `("arm", Some("pad"))`). The port matters only for a host that is an instance.
pub(crate) type HostPort = (String, Option<String>);

/// `_attach_host_ports` (`relation_resolution.py`): follows `Name` through the defmap
/// (with a seen set), `At`/`Field` to their base, and the `frame`/`pivot`/`on`/`from`
/// constructors to their host arguments.
fn attach_host_ports(
    parts: &HashSet<&str>,
    dm: &HashMap<&str, &Expr>,
    node: Option<&Expr>,
    seen: &mut HashSet<String>,
) -> HashSet<HostPort> {
    let Some(node) = node else {
        return HashSet::new();
    };
    match &node.kind {
        ExprKind::Name(id) => {
            if !seen.insert(id.clone()) {
                return HashSet::new();
            }
            if parts.contains(id.as_str()) {
                return HashSet::from([(id.clone(), None)]);
            }
            attach_host_ports(parts, dm, dm.get(id.as_str()).copied(), seen)
        }
        ExprKind::At(base, _) => attach_host_ports(parts, dm, Some(base), seen),
        ExprKind::Field(base, name) => attach_host_ports(parts, dm, Some(base), seen)
            .into_iter()
            .map(|(host, port)| (host, port.or_else(|| Some(name.clone()))))
            .collect(),
        _ => {
            // A selector spelled WITHOUT parentheses (`cylindrical on barrel`) is a
            // `Clause` over a bare `Name` here, where the reference has a `Call` that
            // carries a `clause_expr`. Its host is the `on`/`from` clause as well.
            let head = base_call(node).and_then(|_| base_call_head(node)).unwrap_or("");
            let args = match head {
                "frame" => vec![
                    call_named(node, "origin").or_else(|| call_pos(node).first()),
                    call_named(node, "normal"),
                    call_named(node, "up"),
                ],
                "pivot" => vec![
                    call_pos(node).first().or_else(|| call_named(node, "origin")),
                    call_named(node, "about").or_else(|| call_named(node, "normal")),
                ],
                // any other call: the host is its `on`/`from` clause.
                _ => {
                    let host = clause_arg(node, "on").or_else(|| clause_arg(node, "from"));
                    return attach_host_ports(parts, dm, host, seen);
                }
            };
            args.into_iter()
                .flat_map(|arg| attach_host_ports(parts, dm, arg, &mut seen.clone()))
                .collect()
        }
    }
}

/// [`attach_host_ports`] over a whole shape body.
pub(crate) fn host_ports(body: &[Stmt], to: Option<&Expr>) -> HashSet<HostPort> {
    let dm = crate::tree::defmap(body);
    attach_host_ports(&part_names(body), &dm, to, &mut HashSet::new())
}

fn part_names(body: &[Stmt]) -> HashSet<&str> {
    body.iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// `relation_resolution.seat_expressions`: member → the expression that says where it
/// is mounted. That is the `to:` of its surviving `attach`, else the `to:` of its first
/// surviving joint, else the host evidence of its distribution site. A joint is only a
/// CANDIDATE: a joint on an axis or a path does not mount its part, and the caller
/// keeps the joints that registered a host.
pub(crate) fn seat_expressions(body: &[Stmt]) -> HashMap<String, &Expr> {
    let rel = analyze_shape_relations(body);
    let subjects = attach_subject_names(body);
    let mut out: HashMap<String, &Expr> = HashMap::new();
    for attach_pass in [true, false] {
        for (idx, st) in body.iter().enumerate() {
            let (part, to) = match &st.kind {
                StmtKind::Attach { to, .. }
                    if attach_pass && rel.surviving_attach.contains(&idx) =>
                {
                    (subjects.get(&idx).cloned(), to)
                }
                StmtKind::Joint { name, of, to, .. }
                    if !attach_pass && rel.surviving_joint_names.contains(name) =>
                {
                    let part = match &of.kind {
                        ExprKind::Name(id) => Some(id.clone()),
                        _ => subjects.get(&idx).cloned(),
                    };
                    (part, to)
                }
                _ => continue,
            };
            if let (Some(part), Some(to)) = (part, to.as_ref()) {
                out.entry(part).or_insert(to);
            }
        }
    }
    let lets = letmap(body);
    for st in body {
        if let StmtKind::Named { tag: NamedTag::Part, name, value } = &st.kind {
            if let Some(evidence) = site_evidence(value, &lets) {
                out.entry(name.clone()).or_insert(evidence);
            }
        }
    }
    out
}

/// The expression a stamped part is laid out on (`relation_resolution._site_evidence`):
/// the `on` clause of a stamping call, or the frames handed to `place`.
fn site_evidence<'a>(value: &'a Expr, lets: &HashMap<&'a str, &'a Expr>) -> Option<&'a Expr> {
    let call = unwrap_stamp_call(value, lets);
    let head = base_call_head(call)?;
    if STAMP_HOST_HEADS.contains(&head) {
        clause_arg(call, "on")
    } else if head == "place" {
        call_pos(call).first()
    } else {
        None
    }
}

/// `_traces_to_csg` (reference 113–133): does an `on`/`from` host trace (through
/// transparent `Name` hops) to a raw CSG expression (a `Bin` — but NOT a `..`
/// range, which is a distinct node in the reference AST)? A named PART is fine.
fn traces_to_csg(
    parts: &HashSet<&str>,
    dm: &HashMap<&str, &Expr>,
    node: Option<&Expr>,
    seen: &mut HashSet<String>,
) -> bool {
    let Some(node) = node else {
        return false;
    };
    match &node.kind {
        // a range (`a..b`) is a domain value, never a CSG expression.
        ExprKind::Range(_, _) => false,
        ExprKind::Bin(_, _, _) => true,
        ExprKind::Pipe(l, _) => traces_to_csg(parts, dm, Some(l), seen),
        ExprKind::Name(id) => {
            if seen.contains(id) {
                return false;
            }
            seen.insert(id.clone());
            if parts.contains(id.as_str()) {
                return false;
            }
            match dm.get(id.as_str()) {
                Some(bound) => traces_to_csg(parts, dm, Some(bound), seen),
                None => false,
            }
        }
        _ => false,
    }
}

/// `_csg_clause_hosts` (reference 136–146) reduced to a predicate: does the attach
/// target contain any `on`/`from` clause whose host [`traces_to_csg`]?
fn to_has_csg_host(parts: &HashSet<&str>, dm: &HashMap<&str, &Expr>, node: Option<&Expr>) -> bool {
    let Some(node) = node else {
        return false;
    };
    if base_call(node).is_some() {
        let host = clause_arg(node, "on").or_else(|| clause_arg(node, "from"));
        if traces_to_csg(parts, dm, host, &mut HashSet::new()) {
            return true;
        }
    }
    let mut kids = Vec::new();
    expr_children(node, &mut kids);
    kids.iter().any(|c| to_has_csg_host(parts, dm, Some(c)))
}

/// The stamping heads that mount copies onto a named host through an `on`
/// clause (`relation_resolution._STAMP_HOST_HEADS`). `place` seats a `FrameSet`
/// it is handed, `map` never reads `on`, and `chain` self-hosts its copies, so
/// none of the three registers a host edge.
const STAMP_HOST_HEADS: [&str; 5] = ["grid", "linear", "ring", "radial", "scatter"];

/// Peel `At` / `Field` / `Pipe` wrappers to the expression a stamping call sits
/// under (`relation_resolution._unwrap_stamp_call`). `part bank = (grid … on S
/// of {…}) |> move(…)` still counts, and the host is the STAMP's. A `let` name
/// (`lets`, a [`letmap`]) stands for its expression.
fn unwrap_stamp_call<'a>(e: &'a Expr, lets: &HashMap<&'a str, &'a Expr>) -> &'a Expr {
    let mut cur = e;
    // a cyclic `let` must not hang the checker
    for _ in 0..64 {
        cur = follow(cur, lets);
        match &cur.kind {
            ExprKind::At(base, _) | ExprKind::Field(base, _) => cur = base,
            ExprKind::Pipe(left, _) => cur = left,
            _ => break,
        }
    }
    cur
}

/// `part -> the host part(s) its surface mount names`, for a PART statement
/// defined by a stamping call carrying an `on` clause
/// (`relation_resolution.stamped_host_parts`).
///
/// The surface-mount half of AF-2: `part bank = grid rows:3 cols:2 on (planar on
/// frame …) of { bolt_hex }` mounts a bank on a host and registers NO
/// `attach_parent` edge, so nothing else resolves its host. The geometry review
/// reads this edge, so `W-FLOAT` stays silent on a bank that rides a surface.
pub fn stamped_host_parts(body: &[Stmt]) -> HashMap<String, HashSet<String>> {
    let dm = defmap(body);
    let part_names: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let lets = letmap(body);
    let mut out: HashMap<String, HashSet<String>> = HashMap::new();
    for st in body {
        let StmtKind::Named { tag: NamedTag::Part, name, value } = &st.kind else {
            continue;
        };
        let call = unwrap_stamp_call(value, &lets);
        let Some(head) = base_call_head(call) else { continue };
        if !STAMP_HOST_HEADS.contains(&head) {
            continue;
        }
        let Some(host) = clause_arg(call, "on") else { continue };
        let hosts =
            attach_hidden_host_parts(&part_names, &dm, Some(host), &mut HashSet::new());
        if !hosts.is_empty() {
            out.insert(name.clone(), hosts);
        }
    }
    out
}

/// `part -> the SINGLE host part its distribution site mounts copies on`
/// (`relation_resolution.distribution_site_hosts`).
///
/// The IR records a surviving seat's host, and a distribution site is one
/// producer of a seat (`spec/aitna_asset_ir.md`, "Seat hosts"): a stamping call
/// with an `on` clause ([`STAMP_HOST_HEADS`]), or a `place` handed frames laid
/// on a host (its first positional argument is the host evidence). The walk is
/// [`attach_hidden_host_parts`], the same walk [`stamped_host_parts`] uses. A
/// site whose evidence names zero or several parts records nothing.
pub fn distribution_site_hosts(body: &[Stmt]) -> HashMap<String, String> {
    let dm = defmap(body);
    let part_names: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let lets = letmap(body);
    let mut out: HashMap<String, String> = HashMap::new();
    for st in body {
        let StmtKind::Named { tag: NamedTag::Part, name, value } = &st.kind else {
            continue;
        };
        let Some(evidence) = site_evidence(value, &lets) else { continue };
        let hosts =
            attach_hidden_host_parts(&part_names, &dm, Some(evidence), &mut HashSet::new());
        if hosts.len() == 1 {
            out.insert(name.clone(), hosts.into_iter().next().unwrap());
        }
    }
    out
}

/// `part -> the host of its recorded seat`, over every STATIC seat producer
/// (`relation_resolution.seat_host_map`): a surviving `attach`/seating joint
/// first, else the distribution site's host. The instance-record overlay reads
/// this map.
pub fn seat_host_map(body: &[Stmt]) -> HashMap<String, String> {
    let rel = analyze_shape_relations(body);
    let mut hosts: HashMap<String, String> = rel
        .attach_parent
        .iter()
        .filter_map(|(p, h)| h.clone().map(|h| (p.clone(), h)))
        .collect();
    for (p, h) in distribution_site_hosts(body) {
        hosts.entry(p).or_insert(h);
    }
    hosts
}

/// `_attach_hidden_host_parts` (reference 149–181): like [`attach_host_parts`] but
/// the non-`frame`/`pivot` call branch unions over ALL positional + named + clause
/// arguments — host evidence reachable through an OPAQUE wrapper (warnings only).
fn attach_hidden_host_parts(
    parts: &HashSet<&str>,
    dm: &HashMap<&str, &Expr>,
    node: Option<&Expr>,
    seen: &mut HashSet<String>,
) -> HashSet<String> {
    let Some(node) = node else {
        return HashSet::new();
    };
    match &node.kind {
        ExprKind::Name(id) => {
            if seen.contains(id) {
                return HashSet::new();
            }
            seen.insert(id.clone());
            if parts.contains(id.as_str()) {
                return HashSet::from([id.clone()]);
            }
            match dm.get(id.as_str()) {
                Some(bound) => attach_hidden_host_parts(parts, dm, Some(bound), seen),
                None => HashSet::new(),
            }
        }
        ExprKind::At(base, _) => attach_hidden_host_parts(parts, dm, Some(base), seen),
        ExprKind::Field(base, _) => attach_hidden_host_parts(parts, dm, Some(base), seen),
        _ => {
            if base_call(node).is_none() {
                // A selector spelled WITHOUT parentheses (`cylindrical on
                // drum`) is a `Clause` over a bare `Name` here, where the
                // reference has a `Call` carrying a `clause_expr` — and the
                // reference's hidden walk unions over that call's clause args.
                // Descend into the clause args instead of giving up, exactly
                // as [`attach_host_parts`] already does.
                let mut hosts = HashSet::new();
                for arg in clause_args(node) {
                    hosts.extend(attach_hidden_host_parts(parts, dm, Some(arg), &mut seen.clone()));
                }
                return hosts;
            }
            let head = base_call_head(node).unwrap_or("");
            if head == "frame" || head == "pivot" {
                return attach_host_parts(parts, dm, Some(node), &mut seen.clone());
            }
            let mut hosts = HashSet::new();
            for arg in call_pos(node) {
                hosts.extend(attach_hidden_host_parts(parts, dm, Some(arg), &mut seen.clone()));
            }
            for arg in call_named_values(node) {
                hosts.extend(attach_hidden_host_parts(parts, dm, Some(arg), &mut seen.clone()));
            }
            for arg in clause_args(node) {
                hosts.extend(attach_hidden_host_parts(parts, dm, Some(arg), &mut seen.clone()));
            }
            hosts
        }
    }
}

/// `_body_combinator_calls` (reference 184–197): every node whose clause chain
/// carries ≥1 `of {…}` block — a `mirror`/`ring`/… stamp that re-emits its block
/// body as independent copies. Returned in pre-order (matching the reference's
/// recursion), so a per-statement ordinal is a stable node identity.
fn body_combinator_calls(node: &Expr) -> Vec<&Expr> {
    let mut raw = Vec::new();
    collect_body_combinator_calls(node, &mut raw);
    // A single folded Python `Call` is ONE identity; in Rust a clause chain is
    // several wrappers, and `of_blocks` reports non-empty for every wrapper at or
    // above the `of` block (when a non-`of` clause trails it). Keep one entry per
    // base-call identity — the first (outermost) — so each stamp counts once.
    let mut seen: HashSet<usize> = HashSet::new();
    let mut out = Vec::new();
    for n in raw {
        let key = base_call(n).map_or(0, |c| c as *const Expr as usize);
        if seen.insert(key) {
            out.push(n);
        }
    }
    out
}

fn collect_body_combinator_calls<'a>(node: &'a Expr, out: &mut Vec<&'a Expr>) {
    if !of_blocks(node).is_empty() {
        out.push(node);
    }
    let mut kids = Vec::new();
    expr_children(node, &mut kids);
    for c in kids {
        collect_body_combinator_calls(c, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// Parse a `s = shape { … }` program and return the shape body.
    fn body_of(src: &str) -> Vec<Stmt> {
        let prog = parse(src).expect("fixture parses");
        for st in prog {
            if let StmtKind::Shape { body, .. } = st.kind {
                return body;
            }
        }
        panic!("no shape in fixture");
    }

    #[test]
    fn subject_names_bare_name_stays() {
        // a bare Name subject stays as-is (no mint without a shape table).
        let body = body_of(
            "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
             anchor seat = point((0, 0, 1))\n  attach w to:seat\n}\n",
        );
        let names = attach_subject_names(&body);
        // statements: 0 part, 1 anchor, 2 attach.
        assert_eq!(names.get(&2).map(String::as_str), Some("w"));
    }

    #[test]
    fn subject_names_anonymous_instance_call_mints() {
        // an anonymous instance-CALL subject mints after its head; a second one
        // mints the `_2` sibling (statement order), never colliding.
        let body = body_of(
            "s = shape {\n  anchor seat = point((0, 0, 1))\n  \
             attach beacon(r:1) to:seat\n  attach beacon(r:1) to:seat\n}\n",
        );
        let names = attach_subject_names(&body);
        // statements: 0 anchor, 1 attach beacon, 2 attach beacon.
        assert_eq!(names.get(&1).map(String::as_str), Some("beacon"));
        assert_eq!(names.get(&2).map(String::as_str), Some("beacon_2"));
    }

    #[test]
    fn analyze_joint_replaces_attach_sets() {
        // attach then hinge on `w`: the attach dies, the joint survives.
        let body = body_of(
            "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
             anchor seat = point((0, 0, 1))\n  \
             anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
             attach w to:seat\n  \
             joint sw = hinge w to:pin -> a: angle in 0..tau\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.override_warnings.len(), 1);
        let ov = &a.override_warnings[0];
        assert_eq!(ov.part, "w");
        assert_eq!(ov.replaced_kind, ReplacedKind::Attach);
        assert!(!ov.overriding_is_attach);
        assert_eq!(ov.overriding_joint_name.as_deref(), Some("sw"));
        // the attach (statement index 3) is dead; the joint survives.
        assert!(a.dead_attach.contains(&3));
        assert!(a.surviving_attach.is_empty());
        assert!(a.surviving_joint_names.contains("sw"));
        assert!(a.blocked_attach_errors.is_empty());
    }

    #[test]
    fn analyze_attach_replaces_joint_carries_replaced_joints() {
        let body = body_of(
            "s = shape {\n  part w = cyl(0.5, 0.2)\n  \
             anchor seat = point((0, 0, 1))\n  \
             anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
             joint sw = hinge w to:pin -> a: angle in 0..tau\n  \
             attach w to:seat\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.override_warnings.len(), 1);
        let ov = &a.override_warnings[0];
        assert_eq!(ov.replaced_kind, ReplacedKind::Joint);
        assert_eq!(ov.replaced_joints, vec!["sw".to_string()]);
        assert!(a.dead_joint_names.contains("sw"));
        // the attach (index 4) survives.
        assert!(a.surviving_attach.contains(&4));
    }

    #[test]
    fn analyze_blocked_attach_records_blocking_joint() {
        let body = body_of(
            "s = shape {\n  part w = cyl(0.5, 0.2)\n  part w2 = cyl(0.3, 0.1)\n  \
             anchor seat = point((0, 0, 1))\n  \
             anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
             joint j1 = hinge w to:pin -> a: angle in 0..tau\n  \
             joint j2 = hinge w2 on j1 to:pin -> c: angle in 0..tau\n  \
             attach w to:seat\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.blocked_attach_errors.len(), 1);
        assert_eq!(a.blocked_attach_errors[0].part, "w");
        assert_eq!(a.blocked_attach_errors[0].blocking, vec!["j1".to_string()]);
        assert!(a.override_warnings.is_empty());
    }

    // --- clause-navigation helpers, in isolation over built Exprs ---

    fn name(s: &str) -> Expr {
        ExprKind::Name(s.to_string()).bare()
    }
    fn call(head: &str, pos: Vec<Expr>, named: Vec<(&str, Expr)>) -> Expr {
        ExprKind::Call {
            head: Box::new(ExprKind::Name(head.to_string()).bare()),
            pos,
            named: named.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        }
        .bare()
    }
    fn clause(word: &str, head: Expr, arg: Expr) -> Expr {
        ExprKind::Clause {
            word: word.to_string(),
            head: Box::new(head),
            arg: Box::new(arg),
        }
        .bare()
    }
    fn closure_of(result: Expr) -> Expr {
        ExprKind::Closure {
            params: Vec::new(),
            body: Box::new(Block {
                locals: Vec::new(),
                result: Box::new(result),
            }),
        }
        .bare()
    }

    #[test]
    fn helper_base_call_and_clause_nav() {
        // `frame(a) on h` == Clause{on, head: frame(a), arg: h}
        let e = clause("on", call("frame", vec![name("a")], vec![]), name("h"));
        assert!(matches!(base_call(&e), Some(Expr { kind: ExprKind::Call { .. }, .. })));
        assert_eq!(base_call_head(&e), Some("frame"));
        assert!(matches!(clause_arg(&e, "on"), Some(Expr { kind: ExprKind::Name(n), .. }) if n == "h"));
        assert!(clause_arg(&e, "from").is_none());
        assert_eq!(clause_args(&e).len(), 1);
        assert!(of_blocks(&e).is_empty());
        // a bare Name is not a call.
        assert!(base_call(&name("x")).is_none());
        assert!(base_call_head(&name("x")).is_none());
    }

    #[test]
    fn helper_of_block_nav() {
        // `mirror axis:y of { w }` == Clause{of, head: mirror(axis:y), arg: {w}}
        let e = clause(
            "of",
            call("mirror", vec![], vec![("axis", name("y"))]),
            closure_of(name("w")),
        );
        assert_eq!(base_call_head(&e), Some("mirror"));
        // an of-block is NOT a clause_expr entry.
        assert!(clause_args(&e).is_empty());
        assert!(clause_arg(&e, "of").is_none());
        let blocks = of_blocks(&e);
        assert_eq!(blocks.len(), 1);
        let mut names = HashSet::new();
        refd_names_block(blocks[0], &mut names);
        assert!(names.contains("w"));
    }

    #[test]
    fn helper_nested_clause_chain() {
        // `grid(...) on host of { key }`
        //   == Clause{of, head: Clause{on, head: grid, arg: host}, arg: {key}}
        let inner = clause("on", call("grid", vec![], vec![]), name("host"));
        let e = clause("of", inner, closure_of(name("key")));
        assert_eq!(base_call_head(&e), Some("grid"));
        assert!(matches!(clause_arg(&e, "on"), Some(Expr { kind: ExprKind::Name(n), .. }) if n == "host"));
        assert_eq!(of_blocks(&e).len(), 1);
        // clause_args = [host] (the of-block is excluded).
        let ca = clause_args(&e);
        assert_eq!(ca.len(), 1);
        assert!(matches!(&ca[0].kind, ExprKind::Name(n) if n == "host"));
        // exactly one combinator call (dedup across the chain wrappers).
        assert_eq!(body_combinator_calls(&e).len(), 1);
    }

    // --- each new analysis field, over parsed bodies ---

    #[test]
    fn analyze_ambiguous_frame_two_hosts() {
        let body = body_of(
            "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  part w = cube(1)\n  \
             attach w to: frame(a, normal: b)\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.ambiguous_attach_errors.len(), 1);
        assert_eq!(a.ambiguous_attach_errors[0].0, "w");
        assert_eq!(
            a.ambiguous_attach_errors[0].2,
            vec!["a".to_string(), "b".to_string()]
        );
        // an ambiguous seat has no single parent edge.
        assert_eq!(a.attach_parent.get("w"), Some(&None));
    }

    #[test]
    fn analyze_attach_cycle_two_parts() {
        let body = body_of(
            "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  \
             attach a to: frame(b)\n  attach b to: frame(a)\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.attach_parent.get("a"), Some(&Some("b".to_string())));
        assert_eq!(a.attach_parent.get("b"), Some(&Some("a".to_string())));
        assert!(!a.attach_cycles.is_empty());
        for cyc in &a.attach_cycles {
            // the reference closes the chain by repeating the start, e.g. [a, b, a].
            assert_eq!(cyc.len(), 3);
            assert_eq!(cyc.first(), cyc.last());
            assert!(cyc.contains(&"a".to_string()) && cyc.contains(&"b".to_string()));
        }
    }

    #[test]
    fn analyze_csg_host_attach() {
        // `on (a + b)` in the attach target traces to a raw Bin. (No common-subset
        // boundary: the CSG host also trips E-SORT, so this is unit-only.)
        let body = body_of(
            "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  part w = cube(1)\n  \
             attach w to: (frame(a) on (a + b))\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.csg_host_attaches.len(), 1);
        assert_eq!(a.csg_host_attaches[0].0, "w");
    }

    #[test]
    fn analyze_multi_seat_by_joints() {
        // two surviving by:-joints seat part `w` — the E-RESEAT multi-seat source.
        let body = body_of(
            "s = shape {\n  part w = cube(1)\n  \
             anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n  \
             joint j1 = hinge w to:pin by:pin -> a: angle in 0..tau\n  \
             joint j2 = hinge w to:pin by:pin -> b: angle in 0..tau\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.multi_seat_joint_errors.len(), 1);
        assert_eq!(a.multi_seat_joint_errors[0].0, "w");
        assert_eq!(
            a.multi_seat_joint_errors[0].2,
            vec!["j1".to_string(), "j2".to_string()]
        );
    }

    #[test]
    fn analyze_opaque_host_through_userfn() {
        let body = body_of(
            "s = shape {\n  fn wrap(x: Solid) = frame(x)\n  part a = cube(1)\n  \
             part w = cube(1)\n  attach w to: wrap(a)\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.opaque_attach_warnings.len(), 1);
        assert_eq!(a.opaque_attach_warnings[0].0, "w");
        assert_eq!(a.opaque_attach_warnings[0].2, "a");
        // the direct trace found no host, so no clean parent edge.
        assert_eq!(a.attach_parent.get("w"), Some(&None));
    }

    #[test]
    fn analyze_stamped_seated_part() {
        // A part with a surviving attach that is ALSO referenced in a body
        // combinator's `of {…}` block. (Unit-only: `of {…}` has no common-subset
        // spelling — the Rust front end takes the glued `place(seat) of {…}`.)
        let body = body_of(
            "s = shape {\n  part w = cube(1)\n  anchor seat = point((0, 0, 1))\n  \
             attach w to: seat\n  \
             part decor = place(seat) of { w }\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.stamped_attach_warnings.len(), 1);
        assert_eq!(a.stamped_attach_warnings[0].0, "w");
        assert_eq!(a.stamped_attach_warnings[0].2, "place");
    }

    #[test]
    fn analyze_clean_single_host_attach_is_quiet() {
        let body = body_of(
            "s = shape {\n  part a = cube(1)\n  part w = cube(1)\n  \
             attach w to: frame(a)\n}\n",
        );
        let a = analyze_shape_relations(&body);
        assert_eq!(a.attach_parent.get("w"), Some(&Some("a".to_string())));
        assert!(a.ambiguous_attach_errors.is_empty());
        assert!(a.opaque_attach_warnings.is_empty());
        assert!(a.csg_host_attaches.is_empty());
        assert!(a.multi_seat_joint_errors.is_empty());
        assert!(a.attach_cycles.is_empty());
        assert!(a.stamped_attach_warnings.is_empty());
    }
}
