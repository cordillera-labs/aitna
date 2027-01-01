//! The wall of a cut AFTER a `bend` shows the grain of the bent wood (plan of the bend, §17).
//! `test_geo.py::test_grain_of_a_bend_cut` reads the same table.
//!
//! `arc`: the board follows an arc of radius 200 mm about Z, so the straight place of each point is known.
//! `one_grain`: the texture space does not jump at an edge of the solid. The sides of the board have the right
//! grain without this step, so a wall that agrees with them at its rim, and with itself, has it too.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::csg::patterned;
use aitna_core::realize::{realize_part, Mesh};
use serde_json::Value;

const BOW: &str = "bow: Path = arc((0, 0, 0), 0.2, 10°, 170°)";

/// The mesh of a part with a pattern, and of one without.
fn made(let_: &str, solid: &str) -> [Mesh; 2] {
    let src = format!("t = shape {{\n  let {let_}\n  part a = {solid}\n}}\n");
    let prog = aitna_core::parse(&src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let StmtKind::Shape { body, .. } = &prog.last().unwrap().kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let p = &ir.parts[0];
    [true, false].map(|on| patterned(on, || realize_part(&p.geo, &p.curves)).unwrap_or_else(|e| panic!("{src}: {e}")).expect("a solid"))
}

fn cases(kind: &str) -> Vec<Value> {
    let all: Value = serde_json::from_str(include_str!("bend_cut_cases.json")).unwrap();
    all[kind].as_array().unwrap().clone()
}

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt()
}

/// The largest jump of the texture space at a vertex, over the triangles that share an edge.
fn jump(m: &Mesh) -> f64 {
    let mut at: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    let mut worst = 0.0f64;
    for (i, t) in m.tris.iter().enumerate() {
        for c in 0..3 {
            let (v, w) = (t[c], t[(c + 1) % 3]);
            if let Some(&o) = at.get(&(w, v)) {
                for p in [v, w].map(|v| m.pos[v as usize]) {
                    worst = worst.max(far(m.tex_of(i).xform_point(p), m.tex_of(o).xform_point(p)));
                }
            }
            at.insert((v, w), i);
        }
    }
    worst
}

/// The new edges on the walls change no form: the solid is closed, and it has the volume of the same cut
/// without a pattern.
fn same_form(name: &str, m: &Mesh, plain: &Mesh) {
    let mut edges: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for t in &m.tris {
        (0..3).for_each(|c| *edges.entry((t[c], t[(c + 1) % 3])).or_default() += 1);
    }
    assert!(edges.iter().all(|(&(a, b), n)| edges.get(&(b, a)) == Some(n)), "{name}: open");
    let (a, b) = (m.signed_volume(), plain.signed_volume());
    assert!((a / b - 1.0).abs() < 1e-6, "{name}: volume {a} and {b}");
}

#[test]
fn the_wall_of_a_cut_after_a_bend_has_the_grain_of_its_place() {
    for c in cases("arc") {
        let name = c["name"].as_str().unwrap();
        let [m, plain] = made(BOW, c["solid"].as_str().unwrap());
        same_form(name, &m, &plain);
        let mut worst = 0.0f64;
        for (i, t) in m.tris.iter().enumerate() {
            for p in t.map(|v| m.pos[v as usize]) {
                let q = m.tex_of(i).xform_point(p);
                let along = 0.2 * (p[1].atan2(p[0]) - std::f64::consts::FRAC_PI_2);
                let off = p[0].hypot(p[1]) - 0.2;
                worst = worst.max(far([q[0].abs(), q[1].abs(), q[2]], [along.abs(), off.abs(), p[2]]));
            }
        }
        // between two steps of the path a point of the mesh lies up to 0.43 mm inside the arc, and each triangle
        // stretches the grain by one amount
        assert!(worst < 1.5e-3, "{name}: {:.1} mm", 1e3 * worst);
    }
}

#[test]
fn the_grain_goes_on_from_the_bent_wood_into_the_cut() {
    let mut wrong = Vec::new();
    for c in cases("one_grain") {
        let name = c["name"].as_str().unwrap();
        let [m, plain] = made(c["let"].as_str().unwrap(), c["solid"].as_str().unwrap());
        same_form(name, &m, &plain);
        let j = jump(&m);
        if j > 1e-5 {
            wrong.push(format!("{name}: the grain jumps by {:.2} mm", 1e3 * j));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
