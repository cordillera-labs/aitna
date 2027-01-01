//! The corner where the top of a low post meets the wall of a higher one (AF-482). The ball of the
//! fill pivots there over the rim, and the round of the rim runs out beside it.
//! `test_geo.py::test_post_corner` holds the same table.
use std::collections::{BTreeMap, HashMap};

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::review::{review, Options, Tier};

/// The mesh of the part, and its `W-CUT-…` messages.
fn build(part: &str) -> (Mesh, Vec<String>) {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let said = review(&ir, body, Tier::Standard, &[], None, Options::default());
    let said = said.advisories.into_iter().filter(|a| a.code.starts_with("W-CUT")).map(|a| a.code + " " + &a.msg);
    (realize_value(&ir.parts[0].geo).unwrap().expect("a solid"), said.collect())
}

/// The largest angle, in degrees, between two triangles that share an edge. A triangle with a
/// height below 0.02 mm does not count: its normal is the rounding of its points. The mesh must be
/// closed.
fn largest_turn(m: &Mesh) -> f64 {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |a: [f64; 3]| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let mut side: HashMap<(u32, u32), usize> = HashMap::new();
    let mut normals: Vec<Option<[f64; 3]>> = Vec::new();
    for (i, t) in m.tris.iter().enumerate() {
        let [a, b, c] = t.map(|v| m.pos[v as usize]);
        let (u, w) = (sub(b, a), sub(c, a));
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let long = norm(u).max(norm(w)).max(norm(sub(c, b)));
        normals.push((norm(n) > 2e-5 * long).then(|| n.map(|x| x / norm(n))));
        for k in 0..3 {
            assert!(side.insert((t[k], t[(k + 1) % 3]), i).is_none(), "an edge with three faces");
        }
    }
    let mut most: f64 = 0.0;
    for (e, &i) in &side {
        let j = *side.get(&(e.1, e.0)).expect("a closed mesh");
        if let (Some(a), Some(b)) = (normals[i], normals[j]) {
            most = most.max((a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0).acos().to_degrees());
        }
    }
    most
}

const POSTS: &str = "(cyl(0.1, 0.3) ∪ (cyl(0.1, 0.18) |> move((0.05, 0, -0.06))))";

/// The round has its whole radius at the corner, and no step stays there. An arc of 90° has four
/// steps, so no edge turns by more than 22.5°, and the facets of a wall add a little.
#[test]
fn a_round_goes_on_over_the_corner_of_two_posts() {
    let raised = POSTS.replace("-0.06", "0");
    let level = "(cyl(0.1, 0.2) ∪ (cyl(0.1, 0.2) |> move((0.05, 0, 0))))";
    let other = "(cyl(0.1196, 0.2878) ∪ (cyl(0.0941, 0.2845) |> move((0.0677, 0.0361, 0.035))))";
    let mut bad = Vec::new();
    for (solid, radius, want, most) in [
        (POSTS, 0.012, 0.01113002, 23.0),
        (POSTS, 0.006, 0.01116436, 23.0),
        (&raised, 0.012, 0.01113166, 23.0),
        (level, 0.012, 0.0081932, 23.0),
        (other, 0.0046, 0.01593424, 32.0),
    ] {
        let (m, said) = build(&format!("{solid} |> round({radius})"));
        let (got, turn) = (m.signed_volume(), largest_turn(&m));
        if !said.is_empty() || (got - want).abs() > 1e-4 * want || turn > most {
            bad.push(format!("{solid} round({radius}): {said:?}, volume {got}, want {want}, an edge of {turn}°"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The last ball touches a line between two facets here, and the outline goes back on that line. Its two edges
/// crossed or not by a rounding, so the radius was whole at one place and not at the other.
#[test]
fn the_place_of_the_solid_does_not_change_its_cut() {
    let solid = "(cyl(0.5, 1.6) ∪ (cyl(0.5, 1) |> move((0.135, 0, -0.3))))";
    for at in ["", " |> move((0.47, 0.48, 0.12))"] {
        let (m, said) = build(&format!("({solid}{at}) |> round(0.0335)"));
        assert!(said.is_empty() && (m.signed_volume() - 1.38574).abs() < 1e-5, "{at}: {said:?}, {}", m.signed_volume());
    }
}

/// A `bevel` of one step has its whole width at the corner, and no edge of the band turns by more than
/// the 45° of a chamfer. It was 0.18 mm wide.
#[test]
fn a_bevel_keeps_its_width_at_the_corner_of_two_posts() {
    for (solid, width, want) in
        [(POSTS, 0.012, 0.01107805), (POSTS, 0.006, 0.01115093), (&POSTS.replace("-0.06", "0"), 0.012, 0.0110807)]
    {
        let (m, said) = build(&format!("{solid} |> bevel({width})"));
        let (got, turn) = (m.signed_volume(), largest_turn(&m));
        assert!(said.is_empty(), "{said:?}");
        assert!((got - want).abs() < 1e-5 * want, "bevel({width}) of {solid}: {got}, want {want}");
        assert!(turn < 46.0, "an edge of {turn} degrees");
    }
}

/// Where the low top is too narrow for the ball, the message gives the radius that was asked and the
/// one that is built.
#[test]
fn a_top_with_no_room_for_the_ball_gives_both_radii() {
    let solid = "(cyl(0.1118, 0.3) ∪ (cyl(0.0643, 0.1553) |> move((-0.0432, 0.0391, -0.0137))))";
    let (m, said) = build(&format!("{solid} |> round(0.0047)"));
    assert!(largest_turn(&m) < 23.0);
    assert!(said.len() == 1 && said[0].contains("width 0.004700, and it is built 0.003569 wide"), "{said:?}");
}

/// A post that leans goes round the end of its flat face with a tip of 2°. The corner of the new
/// outline was 50 widths away from it, outside the solid, with no message.
#[test]
fn a_sharp_tip_sends_no_corner_away() {
    for (r, h, lean, at, radius) in [
        (0.0706, 0.1122, 0.2714, "(-0.0089, 0.0442, 0.0148)", 0.0039),
        (0.0618, 0.1062, 0.1886, "(-0.0138, 0.0327, -0.0059)", 0.0075),
    ] {
        let solid = format!("(cyl(0.1, 0.3) ∪ (cyl({r}, {h}) |> rotx({lean}) |> move({at})))");
        let ((plain, _), (m, said)) = (build(&solid), build(&format!("{solid} |> round({radius})")));
        let end = |m: &Mesh, k: usize, s: f64| m.pos.iter().map(|p| s * p[k]).fold(f64::MIN, f64::max);
        for k in 0..3 {
            for s in [1.0, -1.0] {
                assert!(end(&m, k, s) < end(&plain, k, s) + 1e-6, "{solid} goes out of its box");
            }
        }
        assert!(said.len() == 1 && said[0].starts_with("W-CUT-NARROW"), "{solid}: {said:?}");
    }
}
