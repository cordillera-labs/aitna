//! No cut leaves a face that lies back on the next one (AF-501), and no cut leaves the box of its
//! solid (AF-482). `test_geo.py::test_doubled_faces` holds the same table.
use std::collections::{BTreeMap, HashMap};

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::review::{review, Options, Tier};

/// The mesh of the part `p`, and its `W-CUT-…` messages.
fn build(part: &str) -> (Mesh, Vec<String>) {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let said = review(&ir, body, Tier::Standard, &[], None, Options::default());
    let said = said.advisories.into_iter().filter(|a| a.code.starts_with("W-CUT")).map(|a| a.code + " " + &a.msg);
    (realize_value(&ir.parts[0].geo).unwrap().expect("a solid"), said.collect())
}

/// The box of the mesh: the largest coordinate along each axis, and along its other way.
fn bounds(m: &Mesh) -> [f64; 6] {
    let end = |k: usize, s: f64| m.pos.iter().map(|p| s * p[k]).fold(f64::MIN, f64::max);
    [end(0, 1.0), end(1, 1.0), end(2, 1.0), end(0, -1.0), end(1, -1.0), end(2, -1.0)]
}

/// The pairs of triangles that share an edge and look opposite ways. A triangle with a height
/// below 1e-5 of the solid does not count: its normal is the rounding of its points.
fn doubled(m: &Mesh) -> usize {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |a: [f64; 3]| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let b = bounds(m);
    let size = norm([b[0] + b[3], b[1] + b[4], b[2] + b[5]]);
    let normals: Vec<Option<[f64; 3]>> = m
        .tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| m.pos[v as usize]);
            let (u, w) = (sub(b, a), sub(c, a));
            let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let long = norm(u).max(norm(w)).max(norm(sub(c, b)));
            (norm(n) > 1e-5 * size * long).then(|| n.map(|x| x / norm(n)))
        })
        .collect();
    let edges = |t: &[u32; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let side: HashMap<(u32, u32), usize> = m.tris.iter().enumerate().flat_map(|(i, t)| edges(t).map(|e| (e, i))).collect();
    side.iter()
        .filter(|(e, &i)| {
            let j = side.get(&(e.1, e.0)).filter(|j| i < **j);
            j.and_then(|&j| normals[i].zip(normals[j])).is_some_and(|(a, b)| a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < -0.9999)
        })
        .count()
}

/// The repaired cases, with the whole width, or with the width that the message gives.
#[test]
fn a_cut_has_one_face_at_each_place() {
    let of = |solid: &str, edges: &str, cut: &str| format!("{solid} |> {}", cut.replace("E", &format!("edges({solid}, {edges})")));
    let slot = "(cyl(0.071, 0.26) ∖ (cube((0.2694, 0.054, 0.1025)) |> rotz(1.5707963) |> move((0.0446, -0.0628, 0.03))))";
    let blocks = "(cube((0.1604, 0.0525, 0.1548)) ∪ (cube((0.0859, 0.1848, 0.1452)) |> move((0.1012, -0.0238, -0.0261))))";
    let oval = "((disc(0.0575) |> scale((1, 0.6, 1))) |> extrude(0.2221))";
    let post = "(cyl(0.0936, 0.1131) |> rotx(-0.3624) |> roty(0.2133) |> move((0.0908, -0.0585, -0.0109)))";
    let mut bad = Vec::new();
    for (part, want, built) in [
        // the end of a cut at an inside corner of a flat face
        (of(slot, "normal: (0, -1, 0)", "bevel(E, radius: 0.0013)"), 0.00354963, None),
        // the volume by hand: each corner of the three outlines gives or takes 0.2346 r²
        (of(blocks, "direction: (0, 0, 1)", "round(E, radius: 0.0042)"), 0.00346284, None),
        // two points of a curve that go to one new corner
        (format!("({oval} ∪ {post}) |> round(0.014)"), 0.0043472, None),
        (
            "(cyl(0.0657, 0.1606) ∖ (cube((0.2447, 0.1107, 0.1241)) |> rotx(1.5707963) |> roty(1.5707963) |> rotz(0.9118) |> move((0.0601, 0.068, -0.0386)))) |> round(0.0177)".into(),
            0.0017193,
            None,
        ),
        // no room: the widest cut that does not fold
        ("(((disc(0.0959) |> scale((1, 0.6, 1))) |> extrude(0.1715)) ∪ (cone(0.1009, 0.2032) |> rotx(1.5707963) |> move((0.0868, -0.0152, 0.0057)))) |> round(0.014)".into(), 0.00479025, Some("0.01312")),
    ] {
        let (m, said) = build(&part);
        let (got, n) = (m.signed_volume(), doubled(&m));
        let told = match built {
            None => said.is_empty(),
            Some(w) => said.len() == 1 && said[0].contains(&format!("it is built {w} wide")),
        };
        if n > 0 || !told || (got - want).abs() > 2e-4 * want {
            bad.push(format!("{part}: {n} doubled, {said:?}, volume {got}, want {want}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A strip on a round wall can go round the wall and leave the solid. The widest cut that stays in
/// the box is built.
#[test]
fn a_cut_stays_in_the_box_of_its_solid() {
    let solid = "(sphere(0.0925) ∪ (cyl(0.1079, 0.1431) |> roty(1.0046) |> move((-0.0987, 0.0442, -0.0676))))";
    let ((plain, _), (m, said)) = (build(solid), build(&format!("{solid} |> round(0.0094)")));
    assert!(bounds(&m).iter().zip(bounds(&plain)).all(|(a, b)| *a < b + 1e-5));
    assert!(said.len() == 1 && said[0].starts_with("W-CUT-NARROW"), "{said:?}");
}

/// A sharp edge of 14° and an edge of 90° meet at the ends of this slot. The tangents of the arc
/// there are 1.2 and 4.9 mm long, and no circle has both. The arc left the solid by 14.7 mm.
#[test]
fn an_arc_between_two_uneven_cuts_stays_in_the_corner() {
    let solid = "((cube((0.1795, 0.2011, 0.3270)) |> move((-0.0590, 0.0582, -0.0471))) ∖ (cube((0.1920, 0.1944, 0.1322)) |> roty(0.2398) |> move((-0.0461, 0.0017, -0.0151))))";
    let ((plain, _), (m, said)) = (build(solid), build(&format!("{solid} |> round(edges({solid}, normal: (1, 0, 0)), radius: 0.0049)")));
    assert!(bounds(&m).iter().zip(bounds(&plain)).all(|(a, b)| *a < b + 1e-6), "{said:?}");
    assert!(said.is_empty() && doubled(&m) == 0, "{said:?}");
}

/// The slot of a cone runs out along an edge of this block, and a strip folds there at each width. Then
/// the message says that the cut folds a face.
#[test]
fn a_fold_at_each_width_has_a_message() {
    let solid = "((cube((0.1635, 0.1720, 0.3197)) |> rotx(1.5707963) |> move((0.0028, -0.0577, -0.0120))) ∖ (cone(0.0951, 0.2449) |> rotx(1.5707963) |> move((0.0425, -0.0509, 0.0381))))";
    let (m, said) = build(&format!("{solid} |> round(0.002)"));
    assert!(doubled(&m) == 0 || said.len() == 1 && said[0].starts_with("W-CUT-WIDE"), "{said:?}");
}

/// The laws on random solids. A cut that says nothing leaves no doubled face, and no cut leaves the
/// box of its solid.
#[test]
fn a_cut_of_a_random_solid_stays_in_its_box_and_lies_double_nowhere() {
    let mut state = 501u64;
    let mut roll = |lo: f64, hi: f64| {
        // SplitMix64
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        lo + (hi - lo) * ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut bad = Vec::new();
    for _ in 0..80 {
        let mut body = || {
            let (r, h) = (roll(0.06, 0.12), roll(0.12, 0.35));
            let shape = match roll(0.0, 4.0) as i32 {
                0 => format!("cyl({r:.4}, {h:.4})"),
                1 => format!("sphere({r:.4})"),
                2 => format!("cone({r:.4}, {h:.4})"),
                _ => format!("cube(({:.4}, {:.4}, {h:.4}))", 2.0 * r, roll(0.1, 0.25)),
            };
            let quarter = ["0", "1.5707963"][roll(0.0, 2.0) as usize];
            let lean = if roll(0.0, 1.0) < 0.5 { 0.0 } else { roll(-0.6, 0.6) };
            format!("({shape} |> rotx({quarter}) |> roty({lean:.4}) |> move(({:.4}, {:.4}, {:.4})))", roll(-0.08, 0.08), roll(-0.08, 0.08), roll(-0.05, 0.05))
        };
        let bodies = [body(), body()];
        let solid = bodies.join(if roll(0.0, 1.0) < 0.6 { " ∪ " } else { " ∖ " });
        let solid = format!("({solid})");
        let (op, width) = (if roll(0.0, 1.0) < 0.5 { "bevel" } else { "round" }, roll(0.001, 0.015));
        let way = ["direction: (0, 0, 1)", "direction: (0, 1, 0)", "normal: (0, 0, 1)", "normal: (1, 0, 0)"][roll(0.0, 4.0) as usize];
        let all = roll(0.0, 1.0) < 0.5;
        let part = if all { format!("{solid} |> {op}({width:.4})") } else { format!("{solid} |> {op}(edges({solid}, {way}), radius: {width:.4})") };
        let ((plain, _), (m, said)) = (build(&solid), build(&part));
        if said.is_empty() && doubled(&m) > 0 {
            bad.push(format!("{part}: {} doubled, and no message", doubled(&m)));
        }
        if bounds(&m).iter().zip(bounds(&plain)).any(|(a, b)| *a > b + 1e-5) {
            bad.push(format!("{part}: out of its box"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
