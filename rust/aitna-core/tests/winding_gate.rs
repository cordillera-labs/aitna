//! Winding gate: every CLOSED lathe in the corpus realizes OUTWARD-wound.
//!
//! The divergence-theorem volume of a closed, outward-wound mesh is positive
//! (RESEARCH, "A revolved solid winds OUTWARD"). The gate realizes each corpus
//! part that holds a `Revolve` node, in its own frame, with `realize_value`.
//! It refuses a closed part with a negative volume. The `revolve` arm was the
//! one arm that broke the law. The gate counts the closed lathes it sees, so it
//! fails if the arm stops orienting a closed lathe, and it fails if the corpus
//! stops covering one.
//!
//! The whole corpus is covered by the other half: `mesh_equiv_gate` compares the
//! signed volume of every part with a Blender golden, and the geometry suite
//! (`test_closed_solids_wound_outward`) refuses a negative closed golden. Only
//! the lathes are realized here because the whole-corpus realize takes 15
//! minutes in a debug build.

use std::collections::HashMap;
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::realize::Mesh;

/// Closed means every undirected edge, after welding coincident positions,
/// has exactly two incident triangles.
fn is_closed(m: &Mesh) -> bool {
    if m.tris.is_empty() {
        return false;
    }
    let key = |p: [f64; 3]| {
        [
            (p[0] * 1e6).round() as i64,
            (p[1] * 1e6).round() as i64,
            (p[2] * 1e6).round() as i64,
        ]
    };
    let mut ids: HashMap<[i64; 3], u32> = HashMap::new();
    let id: Vec<u32> = m
        .pos
        .iter()
        .map(|&p| {
            let n = ids.len() as u32;
            *ids.entry(key(p)).or_insert(n)
        })
        .collect();
    let mut count: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &m.tris {
        let v = [id[t[0] as usize], id[t[1] as usize], id[t[2] as usize]];
        for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
            if a == b {
                continue;
            }
            *count.entry(if a < b { (a, b) } else { (b, a) }).or_insert(0) += 1;
        }
    }
    count.values().all(|&n| n == 2)
}

#[test]
fn every_closed_corpus_lathe_is_wound_outward() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "aitna"))
        .collect();
    files.sort();
    let (mut lathes, mut bad) = (0usize, Vec::new());
    for path in files {
        let src = std::fs::read_to_string(&path).unwrap();
        let Ok(prog) = aitna_core::parse(&src) else { continue };
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let shapes: Vec<_> = prog
            .iter()
            .filter_map(|st| match &st.kind {
                StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
                _ => None,
            })
            .collect();
        let Some(&(name, body)) = shapes
            .iter()
            .find(|(n, _)| *n == stem)
            .or_else(|| shapes.last())
        else {
            continue;
        };
        let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            aitna_core::compile::compile_static_in(
                name,
                body,
                &src,
                Some(&stem),
                &std::collections::BTreeMap::new(),
                &prog,
                Some(&dir),
            )
        }));
        let Ok(Ok(ir)) = compiled else { continue };
        for p in ir.parts.iter().filter(|p| p.geo.to_string().contains("\"Revolve\"")) {
            let realized = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aitna_core::realize::realize_value(&p.geo)
            }));
            let Ok(Ok(Some(m))) = realized else { continue };
            if !is_closed(&m) {
                continue;
            }
            lathes += 1;
            let v = m.signed_volume();
            if v < 0.0 {
                bad.push(format!("{stem}::{} volume {v:.6}", p.id));
            }
        }
    }
    assert!(lathes >= 5, "the gate saw only {lathes} closed lathes");
    assert!(
        bad.is_empty(),
        "closed parts wound INWARD (negative volume):\n{}",
        bad.join("\n")
    );
}
