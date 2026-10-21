//! AF-21 regression (AUTHORING_ISSUES.md): a `by:`-seating joint whose `to:`
//! anchor reads a FIELD off another anchor (`deck.origin`) used to fail
//! compile with `cannot evaluate Field(…, "origin")`, even though the
//! checker passed the source clean and the Python reference realized it
//! without incident.
//!
//! Root cause: `Env::eval`'s generic `ExprKind::Field` arm (`eval.rs`) only
//! resolved a Field access against `inst_ports` (a rigged instance's mount
//! handle). The frame-basis selector the reference's `_ev_FieldAcc`
//! supports for ANY Frame-valued base (`evaluator.py:342-353` — `.origin`/
//! `.pos`/`.normal`/`.axis`/`.up`/`.right` on a `let`/`anchor`-bound Frame)
//! had been ported ONLY at the joint `to:` top level
//! (`compile::eval_joint_target` / `compile::mate_target`), so a Field
//! access nested inside another expression — `deck.origin + (…)` building a
//! second anchor, exactly the winch/desk_fan idiom — fell through to the
//! instance-port arm and errored, even though `deck` itself evaluated fine.
//!
//! `by:` is what makes the bug OBSERVABLE: a bare (non-`by:`) joint on a
//! non-Frame target never calls the seat solver, so the same nested-Field
//! failure was swallowed as "does not seat" (`bare_joint_seats`) or silently
//! defaulted the pivot/axis to the origin (`eval_joint_target`'s `Err(_) =>
//! {}` arm) — wrong, but not loud. A `by:` mount runs the seat solver
//! (`statement_attach_mat` → `mate_target`) with `?`, so the same failure
//! propagates and aborts the whole compile.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

/// The AF-21 minimal repro, verbatim from AUTHORING_ISSUES.md.
const SRC: &str = "\
p8 = shape {
  part base = box((-1, -0.2, 0), (1, 0.2, 0.1))
  anchor deck = (planar(normal: (0, 0, 1)) on base) @ center
  part car = box((-0.2, -0.2, 0), (0.2, 0.2, 0.15))
  anchor track = axis(segment(deck.origin + (-1, 0, 0), deck.origin + (1, 0, 0)))
  joint ride = slide car to:track by:(planar(normal: (0, 0, -1)) on car)
    -> shift: length in 0.1..1 rest: 0.1
}
";

fn shape_body(prog: &[aitna_core::ast::Stmt], name: &str) -> Vec<aitna_core::ast::Stmt> {
    prog.iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name: n, body } if n == name => Some(body.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("shape '{name}' not found"))
}

#[test]
fn af21_by_joint_reads_field_off_another_anchor() {
    let prog = aitna_core::parse(SRC).expect("AF-21 repro must parse");
    let body = shape_body(&prog, "p8");
    let ir = compile_static(
        "p8",
        &body,
        SRC,
        Some("af21_repro.aitna"),
        &BTreeMap::new(),
        &prog,
    )
    .unwrap_or_else(|e| panic!("AF-21 repro must compile — got: {e}"));

    // `track = axis(segment(deck.origin + (-1,0,0), deck.origin + (1,0,0)))`,
    // with `deck` at (0,0,0.1) (the top face centre of `base`, a 0.1-thick
    // slab) — pivot at the segment midpoint, axis the chord, exactly as the
    // Python reference resolves it (verified against `eval_assembly` directly).
    let track = ir
        .anchors
        .iter()
        .find(|a| a.id == "track")
        .expect("track anchor must compile");
    assert_eq!(track.kind, "axis");
    assert_eq!(track.origin, vec![0.0, 0.0, 0.1]);
    assert_eq!(track.axis.as_deref(), Some([2.0, 0.0, 0.0].as_slice()));

    let joint = ir
        .joints
        .iter()
        .find(|j| j.id == "ride")
        .expect("the by: joint must compile");
    assert_eq!(joint.pivot, vec![0.0, 0.0, 0.1]);
    assert_eq!(joint.axis, vec![2.0, 0.0, 0.0]);
    assert_eq!(joint.rest, 0.1);

    // The seat baked from `by:` must be a real transform, not an unset/identity
    // fallback from a swallowed error — `car`'s part node carries an `Xf`.
    let car = ir.parts.iter().find(|p| p.id == "car").expect("car part");
    assert_eq!(
        car.geo.get("$").and_then(|v| v.as_str()),
        Some("Xf"),
        "the by: seat must bake into car's geo as an Xf, got: {:?}",
        car.geo
    );
}

/// The same nested-Field read, without `by:` — before the fix this silently
/// defaulted the joint's pivot/axis to the origin/+Z instead of erroring, so
/// pin the CORRECT resolved values here too (a bare joint must not regress
/// into the old silent-wrong-default once the loud crash is gone).
#[test]
fn af21_bare_joint_reads_field_off_another_anchor() {
    let src = SRC.replace(" by:(planar(normal: (0, 0, -1)) on car)", "");
    let prog = aitna_core::parse(&src).expect("AF-21 bare-joint variant must parse");
    let body = shape_body(&prog, "p8");
    let ir = compile_static(
        "p8",
        &body,
        &src,
        Some("af21_bare.aitna"),
        &BTreeMap::new(),
        &prog,
    )
    .unwrap_or_else(|e| panic!("AF-21 bare-joint variant must compile — got: {e}"));

    let joint = ir
        .joints
        .iter()
        .find(|j| j.id == "ride")
        .expect("the bare joint must compile");
    assert_eq!(joint.pivot, vec![0.0, 0.0, 0.1]);
    assert_eq!(joint.axis, vec![2.0, 0.0, 0.0]);
}
