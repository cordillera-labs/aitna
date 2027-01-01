//! A board that a combinator turns keeps its grain and its end grain (R13, R18), and the wall of a cut shows
//! the grain of the solid that is cut (AF-487). `test_geo.py::test_grain_of_a_copy` reads the same table.
//!
//! The test is exact. Each triangle of a copy must read the surface of the ORIGINAL board: its three texture
//! points lie on one face of that board, as far from each other as the three corners.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::csg::patterned;
use aitna_core::realize::{realize_part, Mesh};

const BOARD: [[f64; 3]; 2] = [[-0.2, -0.03, 0.0], [0.2, 0.03, 0.03]];

fn parts(body: &str) -> Vec<Mesh> {
    let src = format!(
        "fn plank(): Solid = box((-0.2, -0.03, 0), (0.2, 0.03, 0.03))\nboard = shape {{\n  part b = plank()\n}}\nt = shape {{\n{body}}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog.last().unwrap().kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap_or_else(|e| panic!("{src}: {e:?}"));
    let made = |p: &aitna_core::ir::PartNode| patterned(true, || realize_part(&p.geo, &p.curves));
    ir.parts.iter().map(|p| made(p).unwrap().expect("a solid")).collect()
}

/// The triangles, those that do not read the board, and those that read one of its ends.
fn read(meshes: &[Mesh]) -> [usize; 3] {
    let mut out = [0; 3];
    let far = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt();
    for m in meshes {
        for (i, t) in m.tris.iter().enumerate() {
            let pos = t.map(|v| m.pos[v as usize]);
            let tex = pos.map(|p| m.tex_of(i).xform_point(p));
            let rigid = (0..3).all(|k| (far(pos[k], pos[(k + 1) % 3]) - far(tex[k], tex[(k + 1) % 3])).abs() < 1e-5);
            let inside = tex.iter().all(|q| (0..3).all(|k| q[k] > BOARD[0][k] - 1e-5 && q[k] < BOARD[1][k] + 1e-5));
            let face = (0..3).find(|&k| BOARD.iter().any(|b| tex.iter().all(|q| (q[k] - b[k]).abs() < 1e-5)));
            out[0] += 1;
            out[1] += usize::from(!(rigid && inside && face.is_some()));
            out[2] += usize::from(face == Some(0));
        }
    }
    out
}

#[test]
fn a_board_that_a_combinator_turns_keeps_its_grain() {
    let cases: serde_json::Value = serde_json::from_str(include_str!("grain_cases.json")).unwrap();
    for c in cases.as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let first = c["let"].as_str().map_or(String::new(), |l| format!("  let {l}\n"));
        let [all, wrong, ends] = read(&parts(&format!("{first}  part a = {}\n", c["solid"].as_str().unwrap())));
        if c["open"].is_null() {
            assert!(wrong == 0 && ends > 0, "{name}: {wrong} of {all} triangles read another place, {ends} an end");
        } else {
            assert!(wrong > 0, "{name} is right now: take its `open` out of the table");
        }
    }
}

/// The mirrored half of a welded pair, with a cut through its middle.
#[test]
fn the_wall_of_a_cut_shows_the_grain_of_the_solid() {
    let half = "box((0.1, 0, 0), (0.5, 0.4, 0.4))";
    let meshes = parts(&format!(
        "  part a = weld(mirror(axis: x) of {{ {half} }}) ∖ box((-0.3, -0.1, 0.2), (0.3, 0.5, 0.5))\n"
    ));
    let m = &meshes[0];
    for (i, t) in m.tris.iter().enumerate() {
        for p in t.map(|v| m.pos[v as usize]) {
            let tex = m.tex_of(i).xform_point(p);
            assert!((tex[0] - p[0].abs()).abs() < 1e-6, "{p:?} reads {tex:?}");
        }
    }
}

/// The whole flat face of a cut has one grain: that of the block and not of the turned pins in it, and that of the
/// half that did not move. `test_geo.py::_CUT_FACES` has the same solids.
#[test]
fn a_flat_face_of_a_cut_has_one_grain() {
    let pins = "(box((-0.6, -0.4, 0), (0.6, 0.4, 0.5)) ∖ cyl(0.2, 2)) ∪ weld(radial(count: 5, radius: 0.42) of { cyl(0.06, 0.9) })";
    let halves = "weld(mirror(axis: x) of { box((0, 0, 0), (0.5, 0.4, 0.4)) })";
    let cases = [
        (format!("({pins}) ∩ box((-2, 0.03, -2), (2, 2, 2))"), 1, 0.03),
        (format!("({pins}) ∖ box((0, -2, 0.25), (2, 0.03, 2))"), 2, 0.25),
        (format!("{halves} ∖ box((-2, 0.1, 0.2), (2, 0.3, 2))"), 2, 0.2),
    ];
    for (solid, axis, at) in cases {
        let m = &parts(&format!("  part a = {solid}\n"))[0];
        let mut seen = 0;
        for (i, t) in m.tris.iter().enumerate() {
            let pos = t.map(|v| m.pos[v as usize]);
            if pos.iter().all(|p| (p[axis] - at).abs() < 1e-6) {
                seen += 1;
                for p in pos {
                    let tex = m.tex_of(i).xform_point(p);
                    assert!((0..3).all(|k| (tex[k] - p[k]).abs() < 1e-6), "{solid}: {p:?} reads {tex:?}");
                }
            }
        }
        assert!(seen > 0, "{solid} has no such face");
        assert!(m.tex.iter().any(|&k| k != m.tex[0]), "{solid} holds one grain only");
    }
}

/// A plain colour reads no texture space, so two flush boards stay one flat face.
#[test]
fn a_part_with_no_pattern_keeps_its_triangles() {
    let src = "t = shape {\n  part a = weld(place(ring(count: 3, radius: 0)) of { box((-0.2, -0.03, 0), (0.2, 0.03, 0.03)) })\n}\n";
    let prog = aitna_core::parse(src).unwrap();
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, src, None, &BTreeMap::new(), &prog).unwrap();
    let tris = |on| patterned(on, || realize_part(&ir.parts[0].geo, &[])).unwrap().unwrap().tris.len();
    let plain = tris(false);
    assert!(plain < tris(true));
    // the store of cuts does not give the one for the other
    assert_eq!(plain, tris(false));
}

/// A flat face that stays in pieces for its pattern keeps ONE provenance id, so a finish paints the same area.
#[test]
fn a_pattern_moves_no_paint() {
    let turned = |a: u32, long: f64| {
        format!("weld(place(ring(count: 1, radius: 0, start: {a}°)) of {{ box((-{long}, -0.03, 0), ({long}, 0.03, 0.03)) }})")
    };
    let src = format!(
        "t = shape {{\n  part a = ((box((-0.2, -0.03, 0), (0.2, 0.03, 0.03)) ∪ {}) ∪ cyl(0.05, 0.06)) ∪ {}\n}}\n",
        turned(60, 0.25),
        turned(120, 0.3)
    );
    let prog = aitna_core::parse(&src).unwrap();
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let areas = |on| {
        let m = patterned(on, || realize_part(&ir.parts[0].geo, &[])).unwrap().unwrap();
        let mut out = BTreeMap::<u32, f64>::new();
        for (i, t) in m.tris.iter().enumerate() {
            let [a, b, c] = t.map(|v| m.pos[v as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            *out.entry(m.prov_of(i)).or_default() += n.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0;
        }
        (m.tris.len(), out)
    };
    let ((few, plain), (many, split)) = (areas(false), areas(true));
    assert!(few < many, "the program has a face with two texture spaces");
    assert!(plain.len() > 2 && plain.keys().eq(split.keys()));
    for (id, a) in &plain {
        assert!((a - split[id]).abs() < 1e-7, "{id}: {a} and {}", split[id]);
    }
}
