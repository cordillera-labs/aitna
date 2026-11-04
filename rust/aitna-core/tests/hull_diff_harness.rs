//! A SCRATCH differential harness for `hull.rs` — not a gate.
//!
//! It reads a JSON case file named by the `HULL_DIFF_IN` environment variable
//! and writes its verdicts to `HULL_DIFF_OUT`. Each case gives a point CLOUD
//! (the candidate part's world vertices) and a list of QUERY points (the
//! rotor's solid sample). The harness answers, per query, what
//! `Hull::contains` says and how far the point sits from the hull surface.
//!
//! The companion runs the reference's `bmesh.ops.convex_hull` + parity ray on
//! the SAME numbers, so the two files diff directly.
//!
//! With no `HULL_DIFF_IN` set, the test is a no-op, so the normal suite is
//! unaffected.

use aitna_core::hull::{convex_hull, HullKind};
use aitna_core::mat4::Vec3;

fn kind_name(k: HullKind) -> &'static str {
    match k {
        HullKind::Empty => "Empty",
        HullKind::Point => "Point",
        HullKind::Segment => "Segment",
        HullKind::Planar => "Planar",
        HullKind::Solid => "Solid",
    }
}

/// The most POSITIVE signed distance from `p` to any face plane: negative
/// inside, positive outside, and its magnitude is the distance to the nearest
/// face for a point near the surface.
fn max_signed(h: &aitna_core::hull::Hull, p: Vec3) -> f64 {
    let mut best = f64::NEG_INFINITY;
    for f in &h.faces {
        let (a, b, c) = (h.verts[f[0]], h.verts[f[1]], h.verts[f[2]]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l <= 0.0 {
            continue;
        }
        let d = (n[0] * (p[0] - a[0]) + n[1] * (p[1] - a[1]) + n[2] * (p[2] - a[2])) / l;
        if d > best {
            best = d;
        }
    }
    best
}

#[test]
fn hull_diff_harness() {
    let Ok(inp) = std::env::var("HULL_DIFF_IN") else {
        return;
    };
    let out = std::env::var("HULL_DIFF_OUT").expect("HULL_DIFF_OUT");
    let text = std::fs::read_to_string(&inp).expect("read input");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("parse input");

    let mut cases = Vec::new();
    for case in doc["cases"].as_array().expect("cases") {
        let name = case["name"].as_str().unwrap_or("?").to_string();
        let cloud: Vec<Vec3> = case["cloud"]
            .as_array()
            .expect("cloud")
            .iter()
            .map(|p| {
                let a = p.as_array().unwrap();
                [
                    a[0].as_f64().unwrap(),
                    a[1].as_f64().unwrap(),
                    a[2].as_f64().unwrap(),
                ]
            })
            .collect();
        let queries: Vec<Vec3> = case["queries"]
            .as_array()
            .expect("queries")
            .iter()
            .map(|p| {
                let a = p.as_array().unwrap();
                [
                    a[0].as_f64().unwrap(),
                    a[1].as_f64().unwrap(),
                    a[2].as_f64().unwrap(),
                ]
            })
            .collect();

        let h = convex_hull(&cloud);
        let verdicts: Vec<bool> = queries.iter().map(|&q| h.contains(q)).collect();
        let dists: Vec<f64> = queries.iter().map(|&q| max_signed(&h, q)).collect();
        cases.push(serde_json::json!({
            "name": name,
            "kind": kind_name(h.kind),
            "eps": h.eps,
            "nverts": h.verts.len(),
            "nfaces": h.faces.len(),
            "volume": h.signed_volume(),
            "contains": verdicts,
            "signed": dists,
            "fraction": h.contained_fraction(&queries),
        }));
    }
    let doc = serde_json::json!({ "cases": cases });
    std::fs::write(&out, serde_json::to_string(&doc).unwrap()).expect("write output");
    eprintln!("hull_diff_harness: wrote {out}");
}
