//! Rotation pivots (ratified DECISIONS.md 2026-08-15, evidence r46): `about: p`
//! desugars to EXACTLY the pre-centering idiom — T(p)·R·T(−p), applied as the
//! same three `apply_mat` steps `move((-p)) |> rot |> move(p)` takes — so the
//! evaluated `Geo` tree is byte-identical to the manual spelling (no ε, no
//! regold: structural `Geo` equality). `rotate(a, F)` rotates about the axis
//! line (F.origin, F.normal) the same way. Twin of
//! `aitna/bpy/test_eval.py::test_rotation_pivot_about`.

use aitna_core::ast::{NamedTag, StmtKind};
use aitna_core::eval::Env;
use aitna_core::geo::Geo;

/// Evaluate the single shape in `src` and return its parts as `(name, Geo)`.
fn parts(src: &str) -> Vec<(String, Geo)> {
    let prog = aitna_core::parse(src).expect("fixture parses");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .expect("one shape");
    let mut env = Env::from_body(body);
    let mut out = Vec::new();
    for st in body {
        if let StmtKind::Named {
            tag: NamedTag::Part,
            name,
            value,
        } = &st.kind
        {
            let g = env.eval(value).expect("eval").geo().expect("geometry");
            out.push((name.clone(), g));
        }
    }
    out
}

fn part(src: &str) -> Geo {
    parts(src).remove(0).1
}

#[test]
fn about_point_equals_the_manual_pre_centering_idiom() {
    let a = part(
        "t = shape { part p = cube(0.2) |> move((0.4, 0, 0)) \
         |> rotz(0.3, about: (0.1, 0.2, 0.3)) }",
    );
    let b = part(
        "t = shape { part p = cube(0.2) |> move((0.4, 0, 0)) \
         |> move((-0.1, -0.2, -0.3)) |> rotz(0.3) |> move((0.1, 0.2, 0.3)) }",
    );
    assert_eq!(a, b, "about: (x,y,z) must equal the manual idiom exactly");
}

#[test]
fn about_center_measures_the_subjects_own_centroid() {
    // cube(0.2) |> move((0.4,0,0)) centres at (0.4, 0, 0) — the same AABB
    // centre `subj @ center` measures (`geom::geo_centroid`).
    let a = part(
        "t = shape { part p = cube(0.2) |> move((0.4, 0, 0)) \
         |> rotz(0.3, about: center) }",
    );
    let b = part(
        "t = shape { part p = cube(0.2) |> move((0.4, 0, 0)) \
         |> move((-0.4, 0, 0)) |> rotz(0.3) |> move((0.4, 0, 0)) }",
    );
    assert_eq!(
        a, b,
        "about: center must equal the manual centroid idiom exactly"
    );
}

#[test]
fn about_origin_is_the_default_spelled_out() {
    let a = part("t = shape { part p = cube(0.2) |> rotz(0.3, about: origin) }");
    let b = part("t = shape { part p = cube(0.2) |> rotz(0.3) }");
    assert_eq!(
        a, b,
        "about: origin must be byte-identical to today's default"
    );
    // a point expression that IS the origin stays the default path too
    let c = part("t = shape { part p = cube(0.2) |> rotx(0.4, about: (0, 0, 0)) }");
    let d = part("t = shape { part p = cube(0.2) |> rotx(0.4) }");
    assert_eq!(c, d);
}

#[test]
fn rotate_frame_form_pivots_on_the_frames_axis_line() {
    let a = part(
        "t = shape { part p = cube(0.2) \
         |> rotate(0.7, frame(origin: (0.2, 0, 0), normal: (0, 1, 0))) }",
    );
    let b = part(
        "t = shape { part p = cube(0.2) |> move((-0.2, 0, 0)) \
         |> rotate(0.7, (0, 1, 0)) |> move((0.2, 0, 0)) }",
    );
    assert_eq!(
        a, b,
        "rotate(a, F) must equal the manual axis idiom about F.origin"
    );
}

#[test]
fn frame_form_refuses_a_second_pivot_and_center_needs_geometry() {
    let prog = aitna_core::parse(
        "t = shape { part p = cube(0.2) \
         |> rotate(0.3, frame(origin: (0.4, 0, 0), normal: (0, 0, 1)), about: center) }",
    )
    .expect("parses");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .unwrap();
    let mut env = Env::from_body(body);
    for st in body {
        if let StmtKind::Named {
            tag: NamedTag::Part,
            value,
            ..
        } = &st.kind
        {
            let err = env.eval(value).expect_err("two pivots must refuse");
            assert!(err.contains("already pivots"), "{err}");
        }
    }
}
