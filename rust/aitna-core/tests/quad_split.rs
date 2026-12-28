//! The shared split of a non-planar quad.
//!
//! Each diagonal of a non-planar quad gives a different surface, so the two
//! realizers must choose the same one (DECISIONS, "A non-planar quad splits at
//! the first corner of its loop"). `aitna/golden/quad_split.json` holds loops
//! with their diagonal, and parts with the volume and the area that Blender
//! measures. `aitna/bpy/test_geo.py` checks the same file on the reference.

use std::collections::BTreeMap;
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::realize::Mesh;
use serde_json::Value;

const REL: f64 = 1e-5;

fn golden() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/golden/quad_split.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("read golden")).expect("json")
}

fn area(m: &Mesh) -> f64 {
    m.tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.pos[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
        })
        .sum()
}

#[test]
fn each_quad_splits_on_the_golden_diagonal() {
    for q in golden()["quads"].as_array().unwrap() {
        let mut m = Mesh::new();
        let l: Vec<u32> = q["loop"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| m.vert([0, 1, 2].map(|k| p[k].as_f64().unwrap())))
            .collect();
        m.face(&l);
        assert_eq!(m.tris.len(), 2, "{}", q["name"]);
        let shared: Vec<u64> = (0u32..4)
            .filter(|i| m.tris.iter().all(|t| t.contains(i)))
            .map(u64::from)
            .collect();
        let want: Vec<u64> = q["diagonal"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert_eq!(shared, want, "{}", q["name"]);
    }
}

#[test]
fn each_twisted_part_has_the_blender_volume_and_area() {
    let g = golden();
    let src: String = g["source"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| format!("{}\n", l.as_str().unwrap()))
        .collect();
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "t" => Some(body.clone()),
            _ => None,
        })
        .expect("shape t");
    let ir = aitna_core::compile::compile_static(
        "t",
        &body,
        &src,
        Some("quad_split.aitna"),
        &BTreeMap::new(),
        &prog,
    )
    .expect("compile");
    let want = g["parts"].as_object().unwrap();
    assert_eq!(ir.parts.len(), want.len());
    let mut bad = Vec::new();
    for p in &ir.parts {
        let m = aitna_core::realize::realize_value(&p.geo)
            .unwrap_or_else(|e| panic!("{}: {e}", p.id))
            .expect("a mesh");
        // The absolute volume: the winding of an OPEN band is not the subject.
        for (what, got) in [("volume", m.signed_volume().abs()), ("area", area(&m))] {
            let w = want[&p.id][what].as_f64().unwrap();
            if (got - w).abs() > REL * w {
                bad.push(format!("{} {what} {got:.7}, want {w}", p.id));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
