//! The shading normal is the normal of the denoted surface (DECISIONS). Each test
//! compiles a small program, realizes a part the way the GLB writer does
//! (`realize_part` with `PartNode::curves`), and compares `shade::corner_normals`
//! with the closed form of the surface.

use aitna_core::ast::StmtKind;
use aitna_core::realize::{realize_part, Mesh};
use aitna_core::shade::corner_normals;

type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: V) -> V {
    a.map(|x| x / dot(a, a).sqrt())
}
fn face(p: [V; 3]) -> V {
    let (u, v) = (sub(p[1], p[0]), sub(p[2], p[0]));
    unit([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
}
fn dist(a: V, b: V) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// The first part of `t = shape { part a = <expr> }`, and its corner normals.
fn part(expr: &str) -> (Mesh, Vec<[V; 3]>) {
    let src = format!("t = shape {{\n  part a = {expr}\n}}\n");
    let prog = aitna_core::parse(&src).unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body.clone()),
            _ => None,
        })
        .unwrap();
    let ir = aitna_core::compile::compile_static_in(
        "t",
        &body,
        &src,
        None,
        &Default::default(),
        &prog,
        None,
    )
    .unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    let p = &ir.parts[0];
    let m = realize_part(&p.geo, &p.curves).unwrap().expect("a mesh");
    let n = corner_normals(&m);
    assert_eq!(n.len(), m.tris.len());
    for (t, n) in m.tris.iter().zip(&n) {
        let p = t.map(|v| m.pos[v as usize]);
        for n in n {
            assert!((dot(*n, *n) - 1.0).abs() < 1e-12, "{expr}: not a unit vector: {n:?}");
            let f = face(p);
            if f.iter().all(|c| c.is_finite()) {
                assert!(dot(*n, f) > 0.0, "{expr}: {n:?} points away from its face {f:?}");
            }
        }
    }
    (m, n)
}

/// Compare every corner that `want` has an answer for; return how many it had.
fn check(expr: &str, tol: f64, want: impl Fn(V, V) -> Option<V>) -> usize {
    let (m, n) = part(expr);
    let mut seen = 0;
    for (t, n) in m.tris.iter().zip(&n) {
        let p = t.map(|v| m.pos[v as usize]);
        for k in 0..3 {
            if let Some(w) = want(p[k], face(p)) {
                seen += 1;
                let w = unit(w);
                let e = dist(n[k], w);
                assert!(e < tol, "{expr}: at {:?} got {:?}, want {w:?} ({e:.1e})", p[k], n[k]);
            }
        }
    }
    assert!(seen > 0, "{expr}: the closed form covered no corner");
    seen
}

/// Every corner has the normal of its own triangle.
fn all_flat(expr: &str) {
    check(expr, 1e-9, |_, f| Some(f));
}

/// The corners of the faces that are not level: a wall about +Z.
fn wall(f: V) -> bool {
    f[2].abs() < 0.9
}

#[test]
fn a_ball_has_the_direction_from_its_centre() {
    check("sphere(0.7)", 1e-12, |p, _| Some(p));
    check("sphere(0.7) |> move((3, -2, 5))", 1e-12, |p, _| Some(sub(p, [3.0, -2.0, 5.0])));
    // an ellipsoid (x/a)² + (y/b)² + (z/c)² = r² has the gradient of that form
    check("sphere(1) |> scale((1, 2, 0.5))", 1e-12, |p, _| {
        Some([p[0], p[1] / 4.0, p[2] / 0.25])
    });
}

#[test]
fn a_cylinder_and_a_cone_are_round_with_flat_caps() {
    let radial = |p: V, f: V| Some(if wall(f) { [p[0], p[1], 0.0] } else { f });
    check("cyl(0.3, 1)", 1e-12, radial);
    check("cyl(0.3, 1) |> scale((1, 1, 3))", 1e-12, radial);
    // slope of a frustum with radii 0.5 and 0.2 over a height of 1.2
    check("cone(0.5, 1.2, 0.2)", 1e-12, |p, f| {
        let r = p[0].hypot(p[1]);
        Some(if wall(f) { [1.2 * p[0] / r, 1.2 * p[1] / r, 0.3] } else { f })
    });
    // a cone to a point: the rim has the cone normal, the apex the facet's middle
    check("cone(0.5, 1.2)", 1e-12, |p, f| {
        let r = p[0].hypot(p[1]);
        (wall(f) && r > 1e-9).then(|| [1.2 * p[0] / r, 1.2 * p[1] / r, 0.5])
    });
}

#[test]
fn a_mirrored_part_points_outward() {
    let src = "mirror(axis: x) of { sphere(0.2) |> move((1, 0, 0)) }";
    let n = check(src, 1e-12, |p, _| Some(sub(p, [p[0].signum(), 0.0, 0.0])));
    assert_eq!(n % 2, 0);
}

#[test]
fn an_extruded_disc_an_annulus_and_a_sector_have_round_walls() {
    check("disc(0.4) |> extrude(0.2)", 1e-9, |p, f| {
        Some(if wall(f) { [p[0], p[1], 0.0] } else { f })
    });
    check("annulus(0.2, 0.4) |> extrude(0.2)", 1e-9, |p, f| {
        let s = if p[0].hypot(p[1]) < 0.3 { -1.0 } else { 1.0 };
        Some(if wall(f) { [s * p[0], s * p[1], 0.0] } else { f })
    });
    // the two straight sides of a sector stay flat, up to the corner
    check("sector(0.4, 0, 1.2) |> extrude(0.2)", 1e-9, |p, f| {
        let round = wall(f) && dot(f, unit([p[0], p[1], 0.0])) > 0.9 && p[0].hypot(p[1]) > 0.1;
        Some(if round { [p[0], p[1], 0.0] } else { f })
    });
}

/// The tube about the unit circle quarter that `elbow` draws, and a tube about a
/// `catmull`: the normal is the direction from the rail to the point.
#[test]
fn a_swept_tube_has_the_direction_from_its_rail() {
    // a straight tube
    check("sweep(disc(0.05)) along (polyline([(0, 0, 0), (0, 0, 1)]))", 1e-6, |p, f| {
        wall(f).then_some([p[0], p[1], 0.0])
    });
    // a tube on an arc of radius 1 is a torus: the normal is the direction from the
    // nearest point of the rail. The two end rings use the direction of one chord,
    // so they lean from the rail's tangent by half a step.
    let torus = |ends: bool| {
        move |p: V, f: V| {
            let (r, a) = (p[0].hypot(p[1]), p[1].atan2(p[0]));
            let cap = (f[0] * -a.sin() + f[1] * a.cos()).abs() > 0.9;
            let inner = (0.1..1.4).contains(&a);
            (!cap && (inner || ends)).then(|| [p[0] - p[0] / r, p[1] - p[1] / r, p[2]])
        }
    };
    let expr = "sweep(disc(0.05)) along (arc((0, 0, 0), 1, 0, 1.5))";
    assert!(check(expr, 1e-3, torus(false)) > 1000);
    check(expr, 0.06, torus(true));
}

#[test]
fn a_corner_of_a_rail_stays_sharp() {
    // two straight pipes: every wall normal is normal to its own pipe
    check(
        "sweep(disc(0.05)) along (polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)]))",
        2e-2,
        |p, f| {
            let on_x = p[0] < 0.9;
            (wall([0.0, 0.0, 0.0]) && on_x && f[0].abs() < 0.1).then(|| [0.0, p[1], p[2]])
        },
    );
}

#[test]
fn a_lathe_follows_its_meridian() {
    // a torus: the meridian is a circle of radius 0.1 about (0.5, 0)
    let expr = "circle(0.1) |> rotate(pi / 2, (1, 0, 0)) |> move((0.5, 0, 0)) |> revolve(tau)";
    check(expr, 1e-9, |p, _| {
        let r = p[0].hypot(p[1]);
        let c = [0.5 * p[0] / r, 0.5 * p[1] / r, 0.0];
        Some(sub(p, c))
    });
    // straight sides of a polyline meridian meet at a sharp ring
    check("polyline([(0.2, 0, 0), (0.2, 0, 1), (0.4, 0, 1.5)]) |> revolve(tau)", 1e-9, |p, f| {
        let r = p[0].hypot(p[1]);
        let (x, y) = (p[0] / r, p[1] / r);
        let s = dot(f, [x, y, 0.0]).signum();
        let level = f[2].abs() < 1e-6;
        Some(if level { [s * x, s * y, 0.0] } else { [s * 0.5 * x, s * 0.5 * y, -s * 0.2] })
    });
}

#[test]
fn a_loft_of_two_discs_is_a_cone() {
    check("loft(disc(0.4), disc(0.2) |> move((0, 0, 1)))", 1e-9, |p, f| {
        let r = p[0].hypot(p[1]);
        Some(if wall(f) { [p[0] / r, p[1] / r, 0.2] } else { f })
    });
}

/// The uniform Catmull-Rom of `p` with doubled ends, and its derivative, at section
/// parameter `x` in `0..=p.len() - 1`.
fn catmull(p: &[f64], x: f64) -> (f64, f64) {
    let i = (x as usize).min(p.len() - 2);
    let t = x - i as f64;
    let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]);
    let (c1, c2, c3) = (c - a, 2.0 * a - 5.0 * b + 4.0 * c - d, 3.0 * b - a - 3.0 * c + d);
    (0.5 * (2.0 * b + t * (c1 + t * (c2 + t * c3))), 0.5 * (c1 + t * (2.0 * c2 + t * 3.0 * c3)))
}

#[test]
fn a_loft_through_discs_has_the_normal_of_its_exact_surface() {
    let (r, z) = ([0.4, 0.6, 0.3, 0.5], [0.0, 0.5, 1.0, 1.4]);
    let list = |up: bool| {
        let mut s: Vec<String> =
            r.iter().zip(z).map(|(r, z)| format!("disc({r}) |> move((0, 0, {z}))")).collect();
        if !up {
            s.reverse();
        }
        format!("loft([{}])", s.join(", "))
    };
    // the wall at the height of `p` is a lathe of the scalar curves `r` and `z`
    let normal = |p: V| {
        let (mut lo, mut hi) = (0.0, 3.0);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if catmull(&z, mid).0 < p[2] {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let ((_, dr), (_, dz)) = (catmull(&r, lo), catmull(&z, lo));
        let h = p[0].hypot(p[1]);
        [p[0] / h * dz, p[1] / h * dz, -dr]
    };
    for up in [true, false] {
        check(&list(up), 1e-9, |p, f| Some(if f[2].abs() > 1.0 - 1e-9 { f } else { normal(p) }));
    }
    // straight joins: a cone on each side of the middle section, and an edge there
    check(
        "loft([disc(0.4), disc(0.6) |> move((0, 0, 1)), disc(0.4) |> move((0, 0, 2))], ruled: true)",
        1e-9,
        |p, f| {
            let h = p[0].hypot(p[1]);
            let cap = f[2].abs() > 1.0 - 1e-9;
            Some(if cap { f } else { [p[0] / h, p[1] / h, 0.2 * f[2].signum()] })
        },
    );
}

#[test]
fn a_loft_that_ends_in_a_point_is_smooth_up_to_the_point() {
    // straight joins to an apex: one cone, whose normal at the apex is that of its facet
    check(
        "loft([circle(1), circle(0.5) |> move((0, 0, 1)), circle(0) |> move((0, 0, 2))], ruled: true)",
        1e-3,
        |p, _| {
            let h = p[0].hypot(p[1]);
            (h > 1e-9).then(|| [p[0] / h, p[1] / h, 0.5])
        },
    );
}

#[test]
fn deliberate_facets_stay_flat() {
    for expr in [
        "box((0, 0, 0), (1, 2, 3))",
        "prism(6, 0.3, 1)",
        "prism(32, 0.3, 1)",
        "ngon(8, 0.3) |> extrude(0.2)",
        "polygon([(0, 0), (1, 0), (1, 0.4), (0.3, 0.8)]) |> extrude(0.2)",
        "polyline([(0, 0, 0), (0.1, 0.02, 0), (0.2, 0, 0)]) |> extrude(0.2)",
        "loft(ngon(8, 0.4), ngon(8, 0.2) |> move((0, 0, 0.5)))",
        "cube(1) |> bevel(0.1)",
        "prism(8, 0.5, 0.4) |> bevel(0.05)",
        "cube(1) ∖ (cube(0.5) |> move((0.5, 0.5, 0.5)))",
        "cube(1) |> fracture(dist: grid, nx: 2, ny: 2, nz: 1, gap: 0.02)",
    ] {
        all_flat(expr);
    }
}

#[test]
fn a_boolean_keeps_each_operands_surface_and_a_sharp_edge() {
    // a drilled block: the wall of the hole points at the axis, the rest is flat
    let bore = |p: V, f: V| {
        let on = p[0].hypot(p[1]) < 0.21 && f[2].abs() < 0.5;
        Some(if on { [-p[0], -p[1], 0.0] } else { f })
    };
    check("cube(1) ∖ cyl(0.2, 2)", 2e-5, bore);
    // a ball cut by a box: the cap keeps the ball's normal and the cut is flat
    check("sphere(0.5) ∩ box((-1, -1, 0), (1, 1, 1))", 2e-3, |p, f| {
        Some(if f[2] < -0.999 { f } else { p })
    });
    // each half of a broken cylinder is still round
    check(
        "cyl(0.3, 1) |> fracture(dist: grid, nx: 2, ny: 1, nz: 1, gap: 0.02)",
        2e-3,
        |p, f| {
            let r = p[0].hypot(p[1]);
            (r > 0.29 && dot(f, [p[0] / r, p[1] / r, 0.0]) > 0.99).then(|| [p[0], p[1], 0.0])
        },
    );
}

#[test]
fn a_round_blends_and_a_chamfer_does_not() {
    // The rounded cube has half-side 0.5 and radius 0.1. The nearest point of the
    // inner cube gives the exact normal of a flat, of an arc and of a corner ball.
    let inner = |p: V| p.map(|c| c.clamp(-0.4, 0.4));
    check("cube(1) |> round(0.1)", 1e-6, |p, _| Some(sub(p, inner(p))));
    // two rounds that use up the wall between them: a ball of radius 0.1 on a core
    check("cyl(0.3, 0.2) |> round(0.1)", 2e-2, |p, f| {
        let (r, thin) = (p[0].hypot(p[1]), !f.iter().all(|c| c.is_finite()));
        let s = ((r - 0.2) / r).max(0.0);
        (!thin && f[2].abs() < 0.999).then(|| [s * p[0], s * p[1], p[2]])
    });
    // the 2-D boolean rounds its points more coarsely than the 3-D one
    let seen = check("quad(0.038, 0.038) ∖ disc(0.011) |> extrude(0.008)", 1e-3, |p, f| {
        let hole = wall(f) && p[0].hypot(p[1]) < 0.012;
        hole.then(|| [-p[0], -p[1], 0.0])
    });
    assert_eq!(seen, 48 * 2 * 3);
    // the same with flat walls: a pill
    check("box((0, 0, 0), (1, 1, 0.2)) |> round(0.1)", 2e-2, |p, f| {
        let core = [p[0].clamp(0.1, 0.9), p[1].clamp(0.1, 0.9), 0.1];
        f.iter().all(|c| c.is_finite()).then(|| sub(p, core))
    });
    // a chamfered cylinder: the band is a cone at 45°, sharp to the wall and cap
    let r2 = std::f64::consts::FRAC_1_SQRT_2;
    let seen = check("cyl(0.5, 1) |> bevel(0.1)", 1e-2, |p, f| {
        let r = p[0].hypot(p[1]);
        let band = f[2].abs() > 0.3 && f[2].abs() < 0.9;
        band.then(|| [r2 * p[0] / r, r2 * p[1] / r, r2 * f[2].signum()])
    });
    assert_eq!(seen, 2 * 48 * 2 * 3);
    check("cyl(0.5, 1) |> bevel(0.1)", 1e-6, |p, f| {
        (!(0.3..0.9).contains(&f[2].abs())).then(|| if wall(f) { [p[0], p[1], 0.0] } else { f })
    });
}

#[test]
fn an_open_loft_sheet_is_round_where_its_sections_are() {
    // two equal arcs: a patch of a cylinder, with the front of profile × ruling
    let arc = |r: f64, z: f64| format!("arc((0, 0, {z}), {r}, 0.2, 2.6)");
    let seen = check(&format!("loft({}, {})", arc(0.5, 0.0), arc(0.5, 1.0)), 1e-12, |p, _| {
        Some([p[0], p[1], 0.0])
    });
    assert_eq!(seen, 24 * 2 * 3);
    // the other order puts the front on the inside
    check(&format!("loft({}, {})", arc(0.5, 1.0), arc(0.5, 0.0)), 1e-12, |p, _| {
        Some([-p[0], -p[1], 0.0])
    });
    // unequal arcs: a patch of a cone with a slope of 0.3 over a height of 1
    check(&format!("loft({}, {})", arc(0.5, 0.0), arc(0.2, 1.0)), 1e-12, |p, _| {
        let r = p[0].hypot(p[1]);
        Some([p[0] / r, p[1] / r, 0.3])
    });
    // the facets of a polyline are denoted
    all_flat("loft(polyline([(0, 0, 0), (1, 0.2, 0), (2, 0, 0)]), polyline([(0, 0, 1), (1, 0.2, 1), (2, 0, 1)]))");
}

#[test]
fn a_shell_and_a_thickened_sheet_are_round_on_both_sides() {
    check("cyl(0.3, 1) |> shell(0.02)", 1e-9, |p, f| {
        let s = if p[0].hypot(p[1]) > 0.31 { 1.0 } else { -1.0 };
        wall(f).then(|| [s * p[0], s * p[1], 0.0])
    });
    let expr = "polyline([(0.3, 0, 0), (0.3, 0, 1)]) |> revolve(tau) |> thicken(0.02)";
    check(expr, 1e-9, |p, f| {
        let s = dot(f, [p[0], p[1], 0.0]).signum();
        wall(f).then(|| [s * p[0], s * p[1], 0.0])
    });
}

#[test]
fn the_remeshing_ops_use_the_crease_fallback() {
    // no source surface survives a voxel remesh; the ball part is still smooth
    let (m, n) = part("smoothmin(sphere(0.3), sphere(0.3) |> move((0.4, 0, 0)), k: 0.05)");
    let far: Vec<f64> = m
        .tris
        .iter()
        .zip(&n)
        .flat_map(|(t, n)| (0..3).map(move |k| (t[k], n[k])))
        .filter_map(|(v, n)| {
            let p = m.pos[v as usize];
            (p[0] < -0.1).then(|| dist(n, unit(p)))
        })
        .collect();
    let mean = far.iter().sum::<f64>() / far.len() as f64;
    assert!(mean < 0.05, "mean error {mean}");
}

/// The wire holds the points of a rail and not its curve. A reader of the wire must still put
/// each section where the export puts it, so the start of a curved rail is on the wire.
#[test]
fn a_reader_of_the_wire_sweeps_the_same_solid() {
    let src = "t = shape {
  let bend: Path = catmull([(0, 0, 0), (0.3, 0, 0.3), (0.3, 0.4, 0.6), (0, 0.5, 0.9)])
  part a = sweep(quad(0.12, 0.05)) along bend
  part b = sweep(quad(0.12, 0.05), scale: { s -> 1 - 0.7 * s }) along bend
  part c = sweep(quad(0.12, 0.05), up: (0, 1, 0)) along bend
}
";
    let prog = aitna_core::parse(src).expect("parse");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body.clone()),
            _ => None,
        })
        .unwrap();
    let ir = aitna_core::compile::compile_static_in(
        "t", &body, src, None, &Default::default(), &prog, None,
    )
    .expect("compile");
    assert_eq!(ir.parts.len(), 3);
    for p in &ir.parts {
        assert!(!p.curves.is_empty());
        let exact = realize_part(&p.geo, &p.curves).unwrap().unwrap();
        let read = aitna_core::realize::realize_value(&p.geo).unwrap().unwrap();
        assert_eq!(exact.pos, read.pos, "{}", p.id);
    }
}

/// The corners both realizers must agree on (`aitna/golden/shading_normals.json`).
/// `aitna/bpy/test_geo.py` checks the same file on Blender.
#[test]
fn the_golden_corners_hold() {
    use serde_json::{json, Value};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/golden/shading_normals.json");
    let mut g: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let src: String =
        g["source"].as_array().unwrap().iter().map(|l| format!("{}\n", l.as_str().unwrap())).collect();
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body.clone()),
            _ => None,
        })
        .unwrap();
    let ir = aitna_core::compile::compile_static_in(
        "t",
        &body,
        &src,
        None,
        &Default::default(),
        &prog,
        None,
    )
    .expect("compile");
    let regold = std::env::var("REGOLD").is_ok();
    let mut out = serde_json::Map::new();
    for p in &ir.parts {
        let m = realize_part(&p.geo, &p.curves).unwrap().expect("a mesh");
        let n = corner_normals(&m);
        let rows: Vec<[V; 3]> = m
            .tris
            .iter()
            .zip(&n)
            .flat_map(|(t, n)| {
                let q = t.map(|v| m.pos[v as usize]);
                (0..3).map(move |k| [q[k], face(q), n[k]])
            })
            .filter(|r| r[1].iter().all(|c| c.is_finite()))
            .collect();
        if regold {
            let step = (rows.len() / 24).max(1) | 1; // odd, so the corner index varies
            let r6 = |v: V| v.map(|c| (c * 1e6).round() / 1e6 + 0.0);
            let s: Vec<_> = rows.iter().step_by(step).map(|r| r.map(r6)).collect();
            out.insert(p.id.clone(), json!(s));
            continue;
        }
        let want = g["corners"][&p.id].as_array().unwrap_or_else(|| panic!("no golden: {}", p.id));
        assert!(!want.is_empty());
        for w in want {
            let w: [V; 3] = serde_json::from_value(w.clone()).unwrap();
            let best = rows
                .iter()
                .filter(|r| dist(r[0], w[0]) < 2e-6 && dist(r[1], w[1]) < 1e-3)
                .map(|r| dist(r[2], w[2]))
                .fold(f64::INFINITY, f64::min);
            assert!(best < 1e-5, "{}: {w:?} is off by {best}", p.id);
        }
    }
    if regold {
        g["corners"] = Value::Object(out);
        let mut s = serde_json::to_string_pretty(&g).unwrap();
        // one corner on one line
        for (a, b) in [("\n          ", " "), ("\n        ]", " ]"), ("\n        [", " ["), ("\n      ]", " ]")] {
            s = s.replace(a, b);
        }
        std::fs::write(&path, s + "\n").unwrap();
    }
}

/// The walls of an extruded rounded region are smooth over each corner arc, and tangent to
/// the flat walls. The caps stay flat.
#[test]
fn an_extruded_rounded_region_has_smooth_corners() {
    check("quad(1, 0.6) |> round(0.1) |> extrude(0.2)", 1e-9, |p, f| {
        let core = [p[0] - p[0].clamp(-0.4, 0.4), p[1] - p[1].clamp(-0.2, 0.2), 0.0];
        Some(if wall(f) { core } else { f })
    });
}

/// The ball of a fill that runs over a rim, and the ball of the round beside it (AF-482). From each
/// point of the corner, its normal leads to the centre of one of them: 0.012 outside the wall of the
/// high post, or 0.012 inside the wall of the low one. The facets of the walls give 0.2 mm.
#[test]
fn the_corner_of_two_posts_has_the_normals_of_its_balls() {
    let (m, n) = part("(cyl(0.1, 0.3) ∪ (cyl(0.1, 0.18) |> move((0.05, 0, -0.06)))) |> round(0.012)");
    let (tip, w, mut seen) = ([0.025, -0.0968, 0.03], 0.012, 0);
    for (t, n) in m.tris.iter().zip(&n) {
        let p = t.map(|v| m.pos[v as usize]);
        if p.iter().any(|x| dist(*x, tip) > 0.03) || p.iter().all(|x| (x[2] - 0.03).abs() < 1e-6) {
            continue; // the flat top
        }
        for (x, n) in p.iter().zip(n) {
            let centre = |k: f64| [x[0] + k * n[0], x[1] + k * n[1]];
            let (c, d) = (centre(w), centre(-w));
            let off = (c[0].hypot(c[1]) - 0.112).abs().min(((d[0] - 0.05).hypot(d[1]) - 0.088).abs());
            assert!(off < 3e-4, "{x:?} {n:?}: {off}");
            seen += 1;
        }
    }
    assert!(seen > 500, "{seen}");
}
