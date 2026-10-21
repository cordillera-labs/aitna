//! Kernel-divergence regression (found 2026-08-15, `agent-plans/2026-08-14-
//! joint-seat-and-travel.md`, "Measured 2026-08-15"; RESEARCH.md carries the
//! full entry): a `slide` joint whose `by:` slot carries an INLINE `axis(…)`
//! selector checked clean and realized correctly in the Python reference, but
//! the Rust realizer refused it with `unsupported head 'axis'`.
//!
//! Root cause: `Env::eval` (`eval.rs`) had no `"axis"` builtin head — only the
//! separate anchor-declaration walker (`compile::eval_anchor`, used for a
//! NAMED `anchor a = axis(…)`) understood the spelling. An INLINE `by:(axis(
//! …))` reaches `Env::eval` directly (`compile::statement_attach_mat`'s
//! `Some(e) => source_handle(env.eval(e)?)?` arm), so it hit the generic
//! "unsupported head" fallthrough before `source_handle` ever saw a value to
//! classify. The mate math itself (`seat::SourceHandle::Axis`, co-align —
//! origins coincident, opsem §5) was already ported and already used by the
//! named-anchor path; the fix widens `Env::eval` with a general `"axis"`
//! builtin (mirroring `_call_axis`, evaluator.py:1129) and gives
//! `compile::source_handle` a `Val::Axis` arm that reuses the existing
//! `SourceHandle::Axis` mate.
//!
//! This test pins the POSED geometry (not just that compile succeeds): the
//! car's world AABB at four `rest:` values, measured against a headless-
//! Blender build of the same program on the Python reference (differential
//! measurement, session scratchpad — not committed). Both kernels agree to
//! float precision.

use std::collections::{BTreeMap, HashMap};

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, rest_part_worlds};
use aitna_core::rigmath::{Joint, JointKind};

const SRC: &str = "\
tslide_probe = shape {
  part rail = box((-0.5, -0.04, 0.0), (0.5, 0.04, 0.10))
  part car = box((-0.06, -0.05, 0.10), (0.06, 0.05, 0.16))
  anchor ridge = axis(segment((-0.5, 0, 0.10), (0.5, 0, 0.10)))
  joint run = slide car to:ridge by:(axis(segment((-0.06, 0, 0.10), (0.06, 0, 0.10))))
    -> s: ratio in 0..1 rest: REST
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

/// The car part's world-space AABB at the given `rest:` value, built through
/// the same path `aitna realize --json` uses (`aitna-cli::realize_parts`):
/// compile, realize the part geo, then apply `rest_part_worlds`.
fn car_aabb_at_rest(rest: f64) -> ([f64; 3], [f64; 3]) {
    let src = SRC.replace("REST", &rest.to_string());
    let prog = aitna_core::parse(&src).expect("tslide_probe must parse");
    let body = shape_body(&prog, "tslide_probe");
    let ir = compile_static(
        "tslide_probe",
        &body,
        &src,
        Some("tslide_probe.aitna"),
        &BTreeMap::new(),
        &prog,
    )
    .unwrap_or_else(|e| panic!("tslide_probe must compile at rest={rest} — got: {e}"));

    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: [j.pivot[0], j.pivot[1], j.pivot[2]],
            axis: [j.axis[0], j.axis[1], j.axis[2]],
            path_pieces: j.path_pieces.clone(),
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let worlds = rest_part_worlds(&joints, &owner);

    let car = ir
        .parts
        .iter()
        .find(|p| p.id == "car")
        .expect("car part must compile");
    let mut mesh = realize_value(&car.geo)
        .unwrap_or_else(|e| panic!("car must realize at rest={rest} — got: {e}"))
        .expect("car must have a mesh");
    if let Some(w) = worlds.get("car") {
        mesh.transform(w);
    }

    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &mesh.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// The inline-`axis` `by:` compiles and realizes at all — before the fix,
/// `compile_static` itself failed with `unsupported head 'axis'`.
#[test]
fn inline_axis_by_compiles_and_realizes() {
    let (lo, hi) = car_aabb_at_rest(0.5);
    assert!(
        lo[0].is_finite() && hi[0].is_finite(),
        "car must realize a finite AABB"
    );
}

/// The posed AABB, pinned against the Python reference (measured by a
/// headless-Blender build of the same program, session scratchpad probe,
/// 2026-08-15): the mate co-aligns the `by:`/`to:` axis ORIGINS (both segment
/// midpoints, at x=0 for this program), upright preserved, then `s:` adds
/// `s·(rail length)` = `s·1.0` along +x from the seated pose (the bare-Path
/// additive law). The car (width 0.12 in x, at [-0.06, 0.06] as authored)
/// lands at `[-0.06 + s, 0.06 + s]` in x; y and z are untouched.
#[test]
fn inline_axis_by_matches_reference_measured_aabb() {
    struct Case {
        rest: f64,
        want_lo: [f64; 3],
        want_hi: [f64; 3],
    }
    let cases = [
        Case {
            rest: 0.0,
            want_lo: [-0.06, -0.05, 0.10],
            want_hi: [0.06, 0.05, 0.16],
        },
        Case {
            rest: 0.25,
            want_lo: [0.19, -0.05, 0.10],
            want_hi: [0.31, 0.05, 0.16],
        },
        Case {
            rest: 0.5,
            want_lo: [0.44, -0.05, 0.10],
            want_hi: [0.56, 0.05, 0.16],
        },
        Case {
            rest: 1.0,
            want_lo: [0.94, -0.05, 0.10],
            want_hi: [1.06, 0.05, 0.16],
        },
    ];
    for Case {
        rest,
        want_lo,
        want_hi,
    } in cases
    {
        let (lo, hi) = car_aabb_at_rest(rest);
        for k in 0..3 {
            assert!(
                (lo[k] - want_lo[k]).abs() < 1e-9,
                "rest={rest}: lo[{k}] = {}, want {}",
                lo[k],
                want_lo[k]
            );
            assert!(
                (hi[k] - want_hi[k]).abs() < 1e-9,
                "rest={rest}: hi[{k}] = {}, want {}",
                hi[k],
                want_hi[k]
            );
        }
    }
}
