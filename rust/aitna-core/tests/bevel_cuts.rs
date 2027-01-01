//! `bevel(r, segments: n)` is n flat faces, `round` is an arc, and `edge @ lo..hi` is a part
//! of an edge with a plain stop. `test_geo.py::test_bevel_cuts` holds the same areas.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::shade::corner_normals;

fn build(part: &str) -> Result<Mesh, String> {
    build_program(&format!(
        "t = shape {{\n  let post: Solid = box((-0.6, -0.1, -0.1), (0.3, 0.1, 0.1))\n  \
         surface top = planar(normal: (0, 0, 1)) on post\n  \
         surface front = planar(normal: (0, -1, 0)) on post\n  let span = 0.1..0.7\n  part p = {part}\n}}\n"
    ))
}

/// The first part of the last shape of `src`.
fn build_program(src: &str) -> Result<Mesh, String> {
    let prog = aitna_core::parse(src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[prog.len() - 1].kind else { panic!("a shape") };
    let ir = compile_static("t", body, src, None, &BTreeMap::new(), &prog)?;
    Ok(realize_value(&ir.parts[0].geo)?.expect("a solid"))
}

fn area(m: &Mesh) -> f64 {
    m.tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| m.pos[v as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            n.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0
        })
        .sum()
}

/// The volume and the area. An overlap of triangles changes the area alone.
#[test]
fn a_part_of_an_edge_has_a_plain_stop() {
    for (cut, vol, want) in [
        // 0.63 of full width 0.06, then a stop 0.06 long: 0.0018 · (0.63 + 0.06 / 3)
        ("bevel(((∂ top) ∩ (∂ front)) @ 0.0..0.7, radius: 0.06)", 0.036 - 0.0018 * 0.65, 0.775575),
        ("round(((∂ top) ∩ (∂ front)) @ 0.3..0.7, radius: 0.05)", 0.0357693, 0.791186),
        // no room for a stop of 0.08 on the last 0.045 of the edge: the cut is narrower
        ("bevel(((∂ top) ∩ (∂ front)) @ 0.3..0.95, radius: 0.08)", 0.0353786, 0.784053),
        // the range reads the edge of `post`, in the frame of `post`
        ("bevel(((∂ top) ∩ (∂ front)) @ 0.0..0.7, radius: 0.06) |> rotz(pi)", 0.036 - 0.0018 * 0.65, 0.775575),
    ] {
        let m = build(&format!("post |> {cut}")).unwrap();
        assert!((m.signed_volume() - vol).abs() < 1e-6, "{cut}: volume {}", m.signed_volume());
        assert!((area(&m) - want).abs() < 2e-5, "{cut}: area {}", area(&m));
    }
    let start = build("post |> bevel(((∂ top) ∩ (∂ front)) @ 0.0..0.7, radius: 0.06)").unwrap();
    assert!(!start.pos.contains(&[-0.6, -0.1, 0.1]), "fraction 0 is the end first in x");
}

/// The end that fraction 0 names, for a transform before and after the cut. The cut goes
/// from that end to 0.4, so it removes that corner and leaves the other one.
#[test]
fn a_transform_after_the_cut_does_not_swap_its_ends() {
    let half = |s: &str| {
        format!("{s} |> bevel(((∂ (planar(normal: (0, 0, 1)) on {s})) ∩ (∂ (planar(normal: (0, -1, 0)) on {s}))) @ 0.0..0.4, radius: 0.05)")
    };
    let has = |part: &str, p: [f64; 3]| {
        build(part).unwrap().pos.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-9))
    };
    let cut = half("post");
    for (pose, first, last) in [
        ("", [-0.6, -0.1, 0.1], [0.3, -0.1, 0.1]),
        (" |> move((2, 1, 0))", [1.4, 0.9, 0.1], [2.3, 0.9, 0.1]),
        (" |> rotz(pi)", [0.6, 0.1, 0.1], [-0.3, 0.1, 0.1]),
        (" |> scale((-2, 1, 1))", [1.2, -0.1, 0.1], [-0.6, -0.1, 0.1]),
    ] {
        let part = format!("{cut}{pose}");
        assert!(!has(&part, first) && has(&part, last), "after the cut:{pose}");
    }
    // a transform INSIDE the solid of the selector comes first: the order reads its result
    for (pose, first, last) in [
        (" |> move((2, 1, 0))", [1.4, 0.9, 0.1], [2.3, 0.9, 0.1]),
        // the front of the post, which the turn put at the back
        (" |> rotz(pi)", [-0.3, 0.1, 0.1], [0.6, 0.1, 0.1]),
        (" |> scale((-2, 1, 1))", [-0.6, -0.1, 0.1], [1.2, -0.1, 0.1]),
    ] {
        let part = half(&format!("(post{pose})"));
        assert!(!has(&part, first) && has(&part, last), "before the cut:{pose}");
    }
}

#[test]
fn a_range_that_has_no_meaning_is_refused() {
    for (part, says) in [
        ("post |> bevel((∂ top) @ 0.2..0.7, radius: 0.02)", "closed rim"),
        ("post |> bevel(((∂ top) ∩ (∂ front)) @ 0.7..0.3, radius: 0.02)", "goes up"),
        ("post |> move(((∂ top) ∩ (∂ front)) @ 0.5)", "not built"),
        ("(sweep(disc(0.1)) along (segment((0, 0, 0), (0, 0, 1)))) @ 0.2..0.7", "a part of a Path"),
    ] {
        let e = build(part).err().unwrap_or_else(|| panic!("{part} builds"));
        assert!(e.contains(says), "{part}: {e}");
    }
}

/// The number of directions of the shading normals.
fn directions(part: &str) -> usize {
    let mut seen: Vec<[i64; 3]> = corner_normals(&build(part).unwrap())
        .iter()
        .flatten()
        .map(|n| n.map(|x| (x * 1e4).round() as i64))
        .collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

#[test]
fn a_cut_of_a_bevel_is_flat_and_a_round_is_smooth() {
    // the four side edges: the six faces of the box, and n flat cuts for each edge
    let edges = |op: &str| format!("post |> {op}(edges(post, direction: (1, 0, 0)), radius: 0.03");
    for n in [1, 2, 3, 5] {
        assert_eq!(directions(&format!("{}, segments: {n})", edges("bevel"))), 6 + 4 * n);
    }
    // the band of a `round` has the normals of its two faces at its edges, and 3 between them
    assert_eq!(directions(&format!("{})", edges("round"))), 6 + 4 * 3);
}

/// A `group` of edges is one selector, and a range does not stop where the next one starts.
#[test]
fn a_group_of_edges_is_one_selector() {
    for (cut, removed) in [
        ("bevel(group([brow @ 0.1..0.3, brow @ 0.6..0.9]), radius: 0.05)", 0.00125 * (0.45 + 4.0 * 0.05 / 3.0)), // two ranges of one edge
        ("bevel(group([brow @ 0.1..0.5, brow @ 0.3..0.7]), radius: 0.05)", 0.00125 * (0.54 + 2.0 * 0.05 / 3.0)), // ranges that overlap are one
        ("bevel(group([brow @ 0.1..0.5, brow @ 0.5..0.7]), radius: 0.05)", 0.00125 * (0.54 + 2.0 * 0.05 / 3.0)), // ranges that touch are one
        ("bevel(group([brow @ 0.1..0.5, brow @ 0.6..0.7]), radius: 0.05)", 0.0449551 * 0.0449551 / 2.0 * (0.45 + 4.0 * 0.0449551 / 3.0)), // half of the 0.09 between them is the room
        ("bevel(group([brow @ 0.1..0.3, group([sill])]), radius: 0.05)", 0.00125 * (0.18 + 2.0 * 0.05 / 3.0 + 0.9)), // a range and a whole edge
        ("bevel(brow @ span, radius: 0.05)", 0.00125 * (0.54 + 2.0 * 0.05 / 3.0)), // a range with a name
        ("bevel(group([brow @ 0.1..0.3, brow]), radius: 0.05)", 0.00125 * 0.9), // the whole edge has the range
    ] {
        let cut = cut.replace("brow", "((∂ top) ∩ (∂ front))");
        let cut = cut.replace("sill", "((∂ (planar(normal: (0, 0, -1)) on post)) ∩ (∂ front))");
        let got = 0.036 - build(&format!("post |> {cut}")).unwrap().signed_volume();
        assert!((got - removed).abs() < 1e-7, "{cut}: removes {got}, want {removed}");
    }
    let err = build("post |> bevel(group([post]), radius: 0.05)").unwrap_err();
    assert!(err.contains("cuts the edges of a solid"), "{err}");
}

/// Two rounded edges that meet at a corner whose third edge stays sharp meet in a mitre, so
/// each height of a rounded rim has the plan of the solid, moved in by one distance (AF-250).
/// The control is a box with ALL its edges rounded, whose corners are balls.
#[test]
fn a_rounded_rim_meets_in_a_mitre_at_a_sharp_corner() {
    let box_plan = [[0.0, 0.0], [0.9, 0.0], [0.9, 0.2], [0.0, 0.2]];
    let wedge = [[0.0, 0.0], [1.0, 0.0], [0.2, 0.5]];
    let penta: Vec<[f64; 2]> = (0..5).map(|k| (k as f64 * std::f64::consts::TAU / 5.0).sin_cos()).map(|(s, c)| [0.3 * c, 0.3 * s]).collect();
    let rim = "∂ (planar(normal: (0, 0, 1)) on s)";
    for (solid, plan, cut, r, n) in [
        ("post", &box_plan[..], format!("round({rim}, radius: 0.05)"), 0.05, 4),
        ("extrude(polygon([(0, 0), (1, 0), (0.2, 0.5)]), 0.2)", &wedge[..], format!("round({rim}, radius: 0.05)"), 0.05, 4),
        ("prism(5, 0.3, 0.2)", &penta[..], format!("round({rim}, radius: 0.03)"), 0.03, 4),
        ("post", &box_plan[..], format!("bevel({rim}, radius: 0.05, segments: 3)"), 0.05, 3),
    ] {
        // the plan moved in by d: A − P d + d² Σ cot(θ/2)
        let (mut a, mut p, mut c) = (0.0, 0.0, 0.0);
        for k in 0..plan.len() {
            let [u, v, w] = [k, k + 1, k + 2].map(|i| plan[i % plan.len()]);
            let (e, f) = ([v[0] - u[0], v[1] - u[1]], [w[0] - v[0], w[1] - v[1]]);
            a += (u[0] * v[1] - u[1] * v[0]) / 2.0;
            p += e[0].hypot(e[1]);
            c += ((e[0] * f[1] - e[1] * f[0]).atan2(e[0] * f[0] + e[1] * f[1]) / 2.0).tan();
        }
        let plan_at = |d: f64| a - p * d + c * d * d;
        let mut want = a * (0.2 - r);
        for k in 0..n {
            let at = |k: i32| (f64::from(k) * std::f64::consts::FRAC_PI_2 / f64::from(n)).sin_cos();
            let ((s0, c0), (s1, c1)) = (at(k), at(k + 1));
            let (d0, d1) = (r * (1.0 - c0), r * (1.0 - c1));
            want += r * (s1 - s0) * (plan_at(d0) + 4.0 * plan_at((d0 + d1) / 2.0) + plan_at(d1)) / 6.0;
        }
        let got = build(&format!("{solid} |> {}", cut.replace("on s)", &format!("on ({solid}))")))).unwrap().signed_volume();
        assert!((got - want).abs() < 1e-7, "{solid} |> {cut}: volume {got}, want {want}");
    }
    let all = build("post |> round(0.05)").unwrap().signed_volume();
    // Blender has 0.0331426 when each facet of its balls is cut along the shorter diagonal, as
    // here. The count of facets is the same, and the places are almost the same
    assert!((all - 0.0331428).abs() < 1e-7, "all the edges: {all}");
}

/// Where all the edges of a corner are cut in n steps, the corner is a ball of the same
/// radius. `bevel.rs::emit_blocks` chooses where the vertices sit, and EACH of them is on the
/// ball. The mesh stays closed: each edge has one triangle on each side.
#[test]
fn each_vertex_of_a_ball_corner_is_on_the_ball() {
    // the half sizes of `post` are 0.45, 0.1 and 0.1, about (-0.15, 0, 0)
    for n in 2..=9 {
        let m = build(&format!("post |> bevel(0.04, segments: {n})")).unwrap();
        let mut seen = 0;
        for q in &m.pos {
            let past = [(q[0] + 0.15).abs() - 0.41, q[1].abs() - 0.06, q[2].abs() - 0.06];
            if past.iter().all(|d| *d > 1e-9) {
                let far = past.iter().map(|d| d * d).sum::<f64>().sqrt();
                assert!((far - 0.04).abs() < 1e-9, "{n} steps: a vertex is {far} from the centre");
                seen += 1;
            }
        }
        // the points inside a triangle grid of blocks, for 8 corners
        let (half, odd) = (n / 2, n % 2);
        let inside = if odd == 1 { 3 * half * half } else { 3 * half * (half - 1) + 1 };
        assert_eq!(seen, 8 * inside, "{n} steps");
        let mut sides = std::collections::HashMap::new();
        for t in &m.tris {
            for k in 0..3 {
                *sides.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        assert!(sides.iter().all(|((a, b), c)| *c == 1 && sides.get(&(*b, *a)) == Some(&1)), "{n} steps: closed");
    }
}

/// A chamfer of width w moves each corner of a face by w from both edges, also when the face
/// has a hole. Blender puts 8 of these 24 corners in the wrong place, by 0.0025 at most (AF-215).
#[test]
fn a_hole_in_a_face_does_not_move_the_corners_of_its_chamfer() {
    let (half, w) = ([0.31, 0.25, 0.21], 0.018);
    let m = build("(cube((0.62, 0.5, 0.42)) ∖ cyl(0.15, 0.63)) |> bevel(0.018)").unwrap();
    for corner in 0..8 {
        let sign = [0, 1, 2].map(|k| if corner >> k & 1 == 0 { 1.0 } else { -1.0 });
        for face in 0..3 {
            let want = [0, 1, 2].map(|k| sign[k] * if k == face { half[k] } else { half[k] - w });
            let near = m.pos.iter().map(|q| (0..3).map(|k| (q[k] - want[k]).powi(2)).sum::<f64>().sqrt());
            assert!(near.fold(f64::MAX, f64::min) < 1e-7, "no vertex at {want:?}");
        }
    }
}

/// A box with a boss and a bore, all its edges cut by w: each height is a polygon, so the
/// volume is exact. A rim of a 48-gon moves by w / cos(π / 48) at its vertices. The
/// reference has 0.35025652 (AF-215).
#[test]
fn a_chamfer_beside_a_boss_and_a_bore_has_the_exact_volume() {
    let w = 0.03;
    let turn = std::f64::consts::TAU / 48.0;
    let gon = |r: f64| 24.0 * turn.sin() * r * r;
    let over = |f: &dyn Fn(f64) -> f64| w * (f(0.0) + 4.0 * f(w / 2.0) + f(w)) / 6.0;
    let rim = |r: f64, side: f64| over(&|t| gon(r + side * (w - t) / (turn / 2.0).cos()));
    let (a, b, boss, bore) = (0.5, 0.4, 0.25, 0.12);
    let face = over(&|t| 4.0 * (a - w + t) * (b - w + t) - 2.0 * t * t);
    let want = 2.0 * face + (4.0 * a * b - 2.0 * w * w) * (0.4 - 2.0 * w)
        + rim(boss, 1.0) + gon(boss) * (0.35 - 2.0 * w) + rim(boss, -1.0)
        - gon(bore) * (0.75 - 2.0 * w) - 2.0 * rim(bore, 1.0);
    let got = build("((cube((1, 0.8, 0.4)) ∪ (cyl(0.25, 0.5) |> move((0, 0, 0.3)))) ∖ cyl(0.12, 3)) |> bevel(0.03)");
    let got = got.unwrap().signed_volume();
    assert!((got - want).abs() < 3e-8, "volume {got}, want {want}");
}

/// A box cuts a plate from a lofted block, and the cut leaves points inside straight edges.
/// The mitre at such a point was rounding noise, and it put a point 0.6 m outside.
#[test]
fn a_bevel_of_a_cut_from_a_lofted_block_stays_in_it() {
    for (low, high) in [(0.27, 0.4), (0.27, 0.44), (0.27, 0.3), (0.28, 0.44)] {
        let m = build_program(&format!(
            "fn sec(w: Scalar, d: Scalar, bow: Scalar): Surface = fill(catmull([
  (-w / 2, 0, 0), (-w / 2 - 0.004, -d * 0.45, 0), (-w / 2 + 0.008, -d + 0.05, 0), (-w / 2 + 0.05, -d + 0.004, 0),
  (-w * 0.32, -d - bow * 0.1, 0), (-w * 0.17, -d - bow * 0.7, 0), (0, -d - bow, 0), (w * 0.17, -d - bow * 0.7, 0),
  (w * 0.32, -d - bow * 0.1, 0), (w / 2 - 0.05, -d + 0.004, 0), (w / 2 - 0.008, -d + 0.05, 0), (w / 2 + 0.004, -d * 0.45, 0),
  (w / 2, 0, 0), (w * 0.25, 0.03, 0), (-w * 0.25, 0.03, 0), (-w / 2, 0, 0)]))
t = shape {{
  let block: Solid = loft([sec(0.978, 0.394, 0.03) |> move((0, 0, 0.15)), sec(1.062, 0.45, 0.035) |> move((0, 0, 0.325)),
    sec(1.176, 0.518, 0.045) |> move((0, 0, 0.5)), sec(1.2, 0.524, 0.045) |> move((0, 0, 0.675)),
    sec(1.084, 0.46, 0.035) |> move((0, 0, 0.85))]) ∖ box((-1, 0, 0), (1, 1, 1))
  part p = bevel((block ∖ (block |> move((0, 0.022, 0)))) ∩ box((-0.398, -1, {low}), (0.398, -0.3, {high})), radius: 0.003)
}}
"
        ))
        .unwrap();
        for q in &m.pos {
            let inside = q[0].abs() < 0.3981 && q[1] > -0.58 && q[1] < -0.4 && q[2] > low - 1e-4 && q[2] < high + 1e-4;
            assert!(inside, "a corner of the bevel at {q:?}");
        }
    }
}

/// The law of the class: a cut at the edges of a convex solid takes material away, so no point
/// of the result is outside the solid. The solid is a ball in a box, so the test is exact.
#[test]
fn a_cut_of_a_convex_solid_stays_in_it() {
    let mut out = Vec::new();
    for x in [0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5] {
        for (low, high) in [(0.1, 0.6), (0.2, 0.7), (0.15, 0.55), (0.3, 0.9)] {
            for cut in ["bevel", "round"] {
                for r in [0.003, 0.01] {
                    let src = format!("(sphere(1) ∩ box((-{x}, -2, {low}), ({x}, 0, {high}))) |> {cut}({r})");
                    let m = build(&src).unwrap();
                    let far = |q: &[f64; 3]| {
                        let ball = q.iter().map(|c| c * c).sum::<f64>().sqrt() - 1.0;
                        [ball, q[0].abs() - x, q[1], low - q[2], q[2] - high].into_iter().fold(f64::MIN, f64::max)
                    };
                    let worst = m.pos.iter().map(far).fold(f64::MIN, f64::max);
                    if worst > 1e-6 {
                        out.push(format!("{worst:.6} {src}"));
                    }
                }
            }
        }
    }
    assert!(out.is_empty(), "{} cuts leave the solid:\n{}", out.len(), out.join("\n"));
}
