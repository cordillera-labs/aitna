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
//! Deferred by design (a later slice): the host-tracing helpers
//! (`_attach_host_parts`, `_traces_to_csg`, `_csg_clause_hosts`, …), the
//! `attach_parent`/cycle/multi-seat/stamp passes (reference lines 55–198 +
//! 313–386), and the codes they feed (E-REL-CYCLE, E-REL-AMBIG, E-REL-CSG,
//! W-REL-OPAQUE, W-REL-STAMP). The core ported here reaches into NONE of that
//! machinery — it needs no defmap and no `refgraph`.
//!
//! Identity: the Python reference keys its dead/surviving sets and the
//! subject-name map on `id(node)` (object identity). Rust has no object id, so
//! this port keys on the statement's **index in `body`** (`usize`) — stable,
//! unique, and already carried by every relation record.

use std::collections::HashMap;

use crate::ast::{Expr, Stmt};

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
    pub part: String,
    pub blocking: Vec<String>,
}

/// The result of the resolution core — the fields the checker emits from now,
/// plus the surviving/dead sets a later W-ANIM-DEAD / W-DETACH slice will read.
/// (The deferred `by_part`/`attach_parent`/cycle/csg/opaque/stamp fields of the
/// Python `RelationAnalysis` are intentionally not exposed.)
#[derive(Clone, Debug, Default)]
pub struct RelationAnalysis {
    pub override_warnings: Vec<OverrideWarning>,
    pub blocked_attach_errors: Vec<BlockedAttach>,
    /// Body indices of surviving attach statements.
    pub surviving_attach: std::collections::HashSet<usize>,
    /// Body indices of dead (overridden/blocked) attach statements.
    pub dead_attach: std::collections::HashSet<usize>,
    /// Names of surviving joints.
    pub surviving_joint_names: std::collections::HashSet<String>,
    /// Names of dead (overridden) joints.
    pub dead_joint_names: std::collections::HashSet<String>,
}

/// The `.name` a statement declares as a shape member, if any — matching the
/// Python `getattr(s, "name", None)`. `ImportStmt` carries an `alias`, not a
/// `name`, so it contributes nothing (kept faithful: an import does not reserve
/// a minted subject name).
fn declared_name(st: &Stmt) -> Option<&str> {
    match st {
        Stmt::Let { name, .. }
        | Stmt::Fn { name, .. }
        | Stmt::Param { name, .. }
        | Stmt::Named { name, .. }
        | Stmt::Def { name, .. }
        | Stmt::Joint { name, .. }
        | Stmt::Animate { name, .. }
        | Stmt::Shape { name, .. } => Some(name),
        _ => None,
    }
}

/// The head identifier of a call expression (`Expr::Call { head, .. }`), when the
/// head is a plain `Name` — the Python `Call.head` string. A non-`Name` head (or
/// an empty name) is treated as "no head" (the Python `subj.head` falsy guard).
fn call_head(e: &Expr) -> Option<&str> {
    if let Expr::Call { head, .. } = e {
        if let Expr::Name(s) = head.as_ref() {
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
fn attach_subject_names(body: &[Stmt]) -> HashMap<usize, String> {
    let declared: std::collections::HashSet<String> =
        body.iter().filter_map(declared_name).map(str::to_string).collect();
    let mut taken = declared;
    let mut out: HashMap<usize, String> = HashMap::new();

    // Mint `base`, then `base_2`, `base_3`, … skipping every taken name.
    let auto = |taken: &mut std::collections::HashSet<String>, base: &str| -> String {
        let mut name = base.to_string();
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
        let subj: &Expr = match st {
            Stmt::Attach { subject, .. } => subject,
            Stmt::Joint { of, by: Some(_), .. } => of,
            _ => continue,
        };
        match subj {
            // shape_names is None in the core, so a bare Name is always a part
            // reference (never a bare-shape-name mint).
            Expr::Name(id) => {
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
    let mut dependents: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    let subj_names = attach_subject_names(body);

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
        if let Stmt::Joint { name, on: Some(Expr::Name(host)), .. } = st {
            dependents.entry(host.clone()).or_default().insert(name.clone());
        }
        // by_part: attach subjects, then joint subjects (by name-of or by:-mint).
        if let Stmt::Attach { .. } = st {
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
                // (deferred: _csg_clause_hosts on the attach `to`.)
            }
        } else if let Stmt::Joint { name, of, .. } = st {
            let part = match of {
                Expr::Name(id) => Some(id.clone()),
                _ => subj_names.get(&idx).cloned(),
            };
            if let Some(part) = part {
                push_rec(
                    &mut order,
                    &mut by_part,
                    RelationRecord {
                        part,
                        is_attach: false,
                        index: idx,
                        joint_name: Some(name.clone()),
                    },
                );
                // (deferred: _csg_clause_hosts on the joint `to` when by: is set.)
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

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// Parse a `s = shape { … }` program and return the shape body.
    fn body_of(src: &str) -> Vec<Stmt> {
        let prog = parse(src).expect("fixture parses");
        for st in prog {
            if let Stmt::Shape { body, .. } = st {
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
}
