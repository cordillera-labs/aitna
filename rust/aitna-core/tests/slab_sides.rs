//! `.front` and `.back` belong to the sheet of a slab, and turn with it (op-sem §3.4).
//! `bpy/test_geo.py` holds the same table.

use aitna_core::ast::StmtKind;
use aitna_core::geo::Geo;
use aitna_core::mat4::Vec3;
use aitna_core::select::side;
use std::collections::BTreeMap;

/// The area vector and the area of one side of the part `expr`.
fn paint(expr: &str, front: bool) -> (Vec3, f64) {
    let src = format!(
        "s = shape {{\n  fn rib(x: Scalar): Path = catmull([(x, -0.8, 0), (x, -0.5, 0.6), \
         (x, 0, 0.8), (x, 0.5, 0.6), (x, 0.8, 0)])\n  part p = {expr}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("parses");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .expect("a shape");
    let none = BTreeMap::new();
    let ir = aitna_core::compile::compile_static("s", body, &src, None, &none, &prog).expect(expr);
    let p = &ir.parts[0];
    let m = aitna_core::realize::realize_part(&p.geo, &p.curves).expect(expr).expect(expr);
    let geo: Geo = serde_json::from_value(p.geo.clone()).expect("geo");
    let (mut v, mut area) = ([0.0; 3], 0.0);
    for i in side(&m, &geo, front) {
        let [a, b, c] = m.tris[i].map(|k| m.pos[k as usize]);
        let (u, w) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let n = [0, 1, 2].map(|k| {
            let (x, y) = ((k + 1) % 3, (k + 2) % 3);
            (u[x] * w[y] - u[y] * w[x]) / 2.0
        });
        (0..3).for_each(|k| v[k] += n[k]);
        area += n.iter().map(|c| c * c).sum::<f64>().sqrt();
    }
    (v, area)
}

#[test]
fn a_transform_carries_the_sides_of_a_slab() {
    let slab = "quad(1, 0.6) |> double_sided(front: a, back: b) |> thicken(0.05)";
    let (s, c) = 3f64.sin_cos();
    for (e, want, area) in [
        (slab.to_string(), [0.0, 0.0, 1.0], 0.6),
        (format!("{slab} |> rotx(pi/2)"), [0.0, -1.0, 0.0], 0.6),
        (format!("{slab} |> rotx(-pi/2)"), [0.0, 1.0, 0.0], 0.6),
        (format!("{slab} |> rotx(3)"), [0.0, -s, c], 0.6),
        (format!("{slab} |> roty(-pi/2)"), [-1.0, 0.0, 0.0], 0.6),
        (slab.replace("0.05", "-0.05"), [0.0, 0.0, 1.0], 0.6),
        (format!("{slab} |> scale((1, 1, -1))"), [0.0, 0.0, -1.0], 0.6),
        ("quad(1, 0.6) |> rotx(2) |> extrude(0.05)".into(), [0.0, -2f64.sin(), 2f64.cos()], 0.6),
        (format!("(({slab}) ∖ cube((0.2, 0.2, 1))) |> rotx(pi)"), [0.0, 0.0, -1.0], 0.56),
    ] {
        for (front, sign) in [(true, 1.0), (false, -1.0)] {
            let (v, a) = paint(&e, front);
            assert!((a - area).abs() < 1e-5, "{e}: area {a}");
            (0..3).for_each(|k| {
                assert!((v[k] - sign * area * want[k]).abs() < 1e-5, "{e} front {front}: {v:?}")
            });
        }
    }
}

#[test]
fn a_curved_panel_has_a_whole_side() {
    // AF-81: a rule on one world axis gave 1.6 of 2.9
    let hood = "loft([rib(0), rib(0.4), rib(0.8), rib(1.2)]) |> thicken(0.012)";
    let sheet = paint("loft([rib(0), rib(0.4), rib(0.8), rib(1.2)]) |> thicken(0.0001)", true).1;
    for front in [true, false] {
        let a = paint(hood, front).1;
        assert!((a - sheet).abs() < 0.05, "front {front}: {a} of {sheet}");
    }
}

#[test]
fn a_bare_sheet_is_one_face_for_both_sides() {
    for front in [true, false] {
        assert!((paint("quad(1, 0.6) |> double_sided(front: a, back: b)", front).1 - 0.6).abs() < 1e-9);
    }
}
