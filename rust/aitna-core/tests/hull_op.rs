//! The operator `hull` (op-sem §3.6): its sort, its operands, and the properties of the
//! mesh it gives.

use aitna_core::ast::StmtKind;
use aitna_core::ir::AssetIR;
use aitna_core::mat4::Vec3;
use aitna_core::realize::{realize_part, Mesh};
use std::collections::{BTreeMap, HashMap};

fn compile(src: &str) -> Result<AssetIR, String> {
    let prog = aitna_core::parse(src).expect("parses");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .expect("a shape");
    let none = BTreeMap::new();
    let ir = aitna_core::compile::compile_static("s", body, src, None, &none, &prog)?;
    match ir.skips.first() {
        Some(s) => Err(format!("{s:?}")),
        None => Ok(ir),
    }
}

/// The one part `p` of a shape, realized.
fn build(expr: &str) -> Result<Mesh, String> {
    let src = format!("s = shape {{\n  param h: distance in 0..2 = 0\n  part p = {expr}\n}}\n");
    let p = &compile(&src)?.parts[0];
    realize_part(&p.geo, &p.curves)?.ok_or_else(|| "no mesh".into())
}

fn sorts(expr: &str) -> Vec<&'static str> {
    let src = format!("s = shape {{\n  param h: distance in 0..2 = 1\n  part p = {expr}\n}}\n");
    let prog = aitna_core::parser::parse(&src).expect("parses");
    aitna_core::sem::check(&prog)
        .into_iter()
        .map(|d| d.code)
        .filter(|c| c.starts_with("E-"))
        .collect()
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The area vector and the volume of a mesh.
fn measure(m: &Mesh) -> (Vec3, f64) {
    let (mut area, mut vol) = ([0.0; 3], 0.0);
    for t in &m.tris {
        let [a, b, c] = t.map(|v| m.pos[v as usize]);
        let n = cross(sub(b, a), sub(c, a));
        area = [area[0] + n[0] / 2.0, area[1] + n[1] / 2.0, area[2] + n[2] / 2.0];
        vol += dot(a, cross(b, c)) / 6.0;
    }
    (area, vol)
}

/// Each edge has one face on each side, and both walk it in opposite directions.
fn watertight(m: &Mesh) -> bool {
    let mut dir: HashMap<(u32, u32), usize> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            *dir.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    dir.iter().all(|(&(a, b), &n)| n == 1 && dir.get(&(b, a)) == Some(&1))
}

/// The largest distance of a point of `pts` outside a face of the convex mesh `m`.
fn outside(m: &Mesh, pts: &[Vec3]) -> f64 {
    let mut worst = f64::NEG_INFINITY;
    for t in &m.tris {
        let [a, b, c] = t.map(|v| m.pos[v as usize]);
        let n = cross(sub(b, a), sub(c, a));
        let l = dot(n, n).sqrt();
        if l > 1e-9 {
            for p in pts {
                worst = worst.max(dot(n, sub(*p, a)) / l);
            }
        }
    }
    worst
}

fn volume(expr: &str) -> f64 {
    let m = build(expr).unwrap_or_else(|e| panic!("{expr}: {e}"));
    assert!(watertight(&m), "{expr}: not watertight");
    assert!(outside(&m, &m.pos) < 1e-6, "{expr}: not convex");
    measure(&m).1
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{what}: {a} is not {b}");
}

#[test]
fn two_coaxial_discs_are_the_cylinder() {
    let want = volume("cyl(0.5, 1)");
    close(volume("hull([disc(0.5), disc(0.5) |> move((0, 0, 1))])"), want, "discs");
    close(volume("hull([circle(0.5), circle(0.5) |> move((0, 0, 1))])"), want, "circles");
    close(volume("hull(cyl(0.5, 1))"), want, "a convex solid gives itself");
    close(volume("hull([disc(0.5), disc(0.5) |> move((0, 0, 1))]) |> rotate(0.7, (1, 2, 3))"), want, "turned");
}

#[test]
fn every_kind_of_operand_gives_its_points() {
    close(volume("hull(cube(1) ∖ cyl(0.2, 3))"), 1.0, "a boolean");
    close(volume("hull(edges(cube(1)))"), 1.0, "edges");
    let pyramid = 1.0 / 3.0;
    for base in [
        "quad(1)",
        "rect(1)",
        "(quad(1) ∖ disc(0.2))",
        "polyline([(-0.5, -0.5, 0), (0.5, -0.5, 0), (0.5, 0.5, 0), (-0.5, 0.5, 0)])",
        "segment((-0.5, -0.5, 0), (0.5, -0.5, 0)), segment((0.5, 0.5, 0), (-0.5, 0.5, 0))",
        "[(-0.5, -0.5, 0), point(0.5, -0.5, 0)], [(0.5, 0.5), (-0.5, 0.5)]",
        "group([(-0.5, -0.5, 0), (0.5, -0.5, 0)]), group([group([(0.5, 0.5, 0), (-0.5, 0.5, 0)])])",
    ] {
        close(volume(&format!("hull([{base}, (0, 0, 1)])")), pyramid, base);
    }
    // a corner that `round` cuts away is no point
    assert!(volume("hull([quad(1) |> round(0.2), (0, 0, 1)])") < pyramid - 0.01);
    close(volume("hull([radial(4, 1) of { quad(0.1) }, (0, 0, 1)])"),
          volume("hull(group([radial(4, 1) of { quad(0.1) }, group([(0, 0, 1)])]))"), "nested");
}

#[test]
fn a_list_and_loose_operands_are_one_form() {
    let (a, b, c) = ("disc(0.3)", "disc(0.2) |> move((1, 0, 0))", "(0, 1, 0)");
    for (shape, z) in [("", ""), (" |> extrude(0.1)", "")] {
        let want = build(&format!("hull([{a}, {b}, {c}]){shape}{z}")).unwrap();
        for e in [
            format!("hull({a}, {b}, {c})"),
            format!("hull([{a}, {b}], {c})"),
            format!("hull({a}, group([{b}]), [{c}])"),
            format!("{a} |> hull({b}, {c})"),
            format!("[{a}, {b}] |> hull({c})"),
        ] {
            assert_eq!(build(&format!("{e}{shape}")).expect(&e), want, "{e}");
        }
    }
    close(volume("disc(0.5) |> hull(disc(0.5) |> move((0, 0, 1)))"), volume("cyl(0.5, 1)"), "a pipe");
    // each operand counts for the sort
    assert_eq!(sorts("hull(disc(1), disc(1) |> move((0, 0, 1))) |> extrude(1)"), vec!["E-SORT"]);
}

#[test]
fn a_flat_set_is_a_region_when_the_text_shows_it() {
    let slot = "hull([disc(0.3), disc(0.3) |> move((1, 0, 0))])";
    let m = build(slot).expect("a region");
    let (area, _) = measure(&m);
    let disc = measure(&build("disc(0.3)").unwrap()).0[2];
    close(area[2], disc + 0.6, "the slot has the area of a disc and a rectangle, front up");
    close(volume(&format!("{slot} |> extrude(0.2)")), 0.2 * (disc + 0.6), "extrude");
    close(volume(&format!("{slot} |> move((0, 0, h)) |> extrude(0.2)")), 0.2 * (disc + 0.6), "moved");
    // a reflection does not turn the front
    let m = build(&format!("{slot} |> scale((-1, 1, 1))")).unwrap();
    close(measure(&m).0[2], disc + 0.6, "mirrored");
}

#[test]
fn the_text_decides_the_sort() {
    // `extrude` of a solid is E-SORT, so this reads the sort of the hull
    let flat = |e: &str| sorts(&format!("hull({e}) |> extrude(0.1)")).is_empty();
    for e in [
        "[disc(1), disc(1) |> move((h, 0, 0))]",
        "[disc(h), quad(1) |> rotz(0.3) |> scale(h)]",
        "[disc(1) |> move((0, 0, 0.5)), disc(1) |> move((h, 0, 1 - 0.5))]",
        "[disc(1) |> move((0, 0, -0.5)), (1, h, -0.5), disc(1) |> move((h, 0, 0.5 - 1))]",
        "[(0, 0), (1, 0), (0, h)]",
        "circle(1)",
        "weld([disc(1), disc(1) |> move((1, 0, 0))])",
        "radial(6, h) of { disc(0.1) }",
        "map(4) of { i: index -> disc(0.1) |> move((i, 0, 0)) }",
        "linear(4, (h, 0, 0)) of { disc(0.1) }",
        "[disc(1), arc((0, 0, 0), 2, 0, 1)]",
        "mirror(x) of { disc(0.1) |> move((1, 0, 0)) }",
        "[plane(size: 1), arc(center: (0, 0, 0), radius: 2, a0: 0, a1: 1)]",
    ] {
        assert!(flat(e), "{e} is flat");
    }
    for e in [
        "[disc(1), disc(1) |> move((0, 0, h))]",
        "[disc(1), disc(1) |> move((0, 0, 1))]",
        "[disc(1), disc(1) |> rotx(h)]",
        "[disc(1), cube(1)]",
        "[(0, 0, 0), (1, 0, 0), (0, 1, h)]",
        "linear(4, (0, 0, h)) of { disc(0.1) }",
    ] {
        assert!(!flat(e), "{e} is a solid");
    }
}

#[test]
fn a_name_does_not_change_the_sort() {
    let src = "fn end(r: distance): Surface = disc(r)\n\
               fn slot(r: distance, l: distance): Surface = {\n  let a = end(r)\n  \
               result hull([a, a |> move((l, 0, 0))])\n}\n\
               s = shape {\n  let z = 0\n  let to = (1, 0, z)\n  \
               let both = [disc(0.1), disc(0.1) |> move(to)]\n  \
               part p = hull(both) |> extrude(0.1)\n  part q = slot(0.2, 1) |> extrude(0.1)\n  \
               part r = both |> hull() |> extrude(0.1)\n}\n";
    let prog = aitna_core::parser::parse(src).expect("parses");
    let bad: Vec<_> =
        aitna_core::sem::check(&prog).into_iter().filter(|d| d.code.starts_with("E-")).collect();
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(compile(src).expect("compiles").parts.len(), 3);
}

#[test]
fn a_flat_set_with_the_sort_solid_is_refused() {
    // `h` is 0 at build
    for e in ["[disc(1), disc(1) |> move((1, 0, h))]", "[disc(1) |> rotx(h), (3, 0, h)]"] {
        let err = build(&format!("hull({e})")).expect_err(e);
        assert!(err.contains("all points lie in one plane"), "{err}");
    }
    for e in ["[(0, 0, 0), (1, 1, 1), (2, 2, 2)]", "segment((0, 0, 0), (1, 0, 0))", "(1, 2, 3)", "[]"] {
        let err = build(&format!("hull({e})")).expect_err(e);
        assert!(err.contains("fewer than three points"), "{err}");
    }
}

#[test]
fn the_word_flat_states_the_sort() {
    // `h` is 0 at build
    for e in [
        "disc(0.3) |> move((0, 0, h)), disc(0.3) |> move((1, 0, h)), flat: true",
        "[disc(0.3) |> rotx(1), disc(0.3) |> rotx(1) |> move((1, 0, 0))], flat: true",
        "[disc(0.3) |> rotx(h + pi / 2), disc(0.3) |> rotx(pi / 2) |> move((1, 0, 0))], flat: true",
    ] {
        let area = measure(&build("disc(0.3)").unwrap()).0[2] + 0.6;
        assert!(sorts(&format!("hull({e}) |> extrude(0.1)")).is_empty(), "{e}");
        close(volume(&format!("hull({e}) |> extrude(0.1)")), 0.1 * area, e);
    }
    assert_eq!(sorts("hull(disc(1), flat: false) |> extrude(1)"), vec!["E-SORT"]);
    for e in ["disc(1), flat: 1", "disc(1), ruled: true"] {
        assert_eq!(sorts(&format!("hull({e})")), vec!["E-ARG"], "{e}");
        assert!(build(&format!("hull({e})")).unwrap_err().contains("E-ARG"), "{e}");
    }
    for (e, text) in [
        ("disc(1), flat: false", "all points lie in one plane"),
        ("disc(1), (0, 0, 1), flat: true", "do not lie in one plane"),
        ("disc(1), cube(1), flat: true", "does not take a solid"),
    ] {
        let err = build(&format!("hull({e})")).expect_err(e);
        assert!(err.contains(text), "{e}: {err}");
    }
}

#[test]
fn the_front_of_a_flat_hull_does_not_depend_on_the_order() {
    // the first of z, y, x that is not 0 is positive
    for (pts, want) in [
        ("(0, 0, 0), (1, 0, 0), (0, 1, 1)", [0.0, -0.5, 0.5]),
        ("(0, 1, 1), (1, 0, 0), (0, 0, 0)", [0.0, -0.5, 0.5]),
        ("(0, 0, 0), (1, 0, 0), (0, 0, 1)", [0.0, 0.5, 0.0]),
        ("(0, 0, 1), (1, 0, 0), (0, 0, 0)", [0.0, 0.5, 0.0]),
        ("(0, 0, 0), (0, 1, 0), (0, 0, 1)", [0.5, 0.0, 0.0]),
        ("(0, 0, 1), (0, 1, 0), (0, 0, 0)", [0.5, 0.0, 0.0]),
    ] {
        let a = measure(&build(&format!("hull({pts}, flat: true)")).unwrap()).0;
        (0..3).for_each(|i| close(a[i], want[i], pts));
    }
}

#[test]
fn a_value_without_points_is_refused() {
    for (e, code) in [
        ("3", "E-SORT"),
        ("[cube(1), 3]", "E-SORT"),
        ("frame(origin: (0, 0, 1), normal: (0, 0, 1))", "E-SORT"),
        ("ring(5, 1)", "E-SORT"),
        ("cube(1) @ center", "E-SORT"),
        ("halfspace(normal: (0, 0, 1))", "E-CAP"),
        ("[cube(1), halfspace(normal: (0, 0, 1)) |> move((0, 0, 1))]", "E-CAP"),
        ("halfspace(normal: (0, 0, 1)) ∩ halfspace(normal: (1, 0, 0))", "E-CAP"),
        ("planar(normal: (0, 0, 1)) on cube(1)", "E-CAP"),
        ("faces(cube(1))", "E-CAP"),
        ("", "E-ARG"),
        ("cube(1), 3", "E-SORT"),
        ("cube(1), halfspace(normal: (0, 0, 1))", "E-CAP"),
    ] {
        assert_eq!(sorts(&format!("hull({e})")), vec![code], "{e}");
    }
    assert!(sorts("hull(cube(1) ∩ halfspace(normal: (0, 0, 1)))").is_empty());
}

/// A fixed-seed SplitMix64.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn to(&mut self, lo: f64, hi: f64) -> f64 {
        // three decimals, so that the text has the value
        ((lo + (hi - lo) * self.unit()) * 1000.0).round() / 1000.0
    }
}

#[test]
fn the_hull_of_random_shapes_has_the_properties_of_a_hull() {
    let mut r = Rng(20261228);
    for trial in 0..60 {
        let n = 2 + trial % 4;
        let mut parts: Vec<String> = Vec::new();
        for _ in 0..n {
            let (a, b) = (r.to(0.05, 0.6), r.to(0.05, 0.8));
            let head = match (r.unit() * 8.0) as usize {
                0 => format!("sphere({a})"),
                1 => format!("cyl({a}, {b})"),
                2 => format!("cube(({a}, {b}, {}))", r.to(0.001, 0.5)),
                3 => format!("disc({a})"),
                4 => format!("(quad({a}, {b}) |> round({}))", a.min(b) / 4.0),
                5 => format!("circle({a})"),
                6 => format!("cone({a}, {b})"),
                _ => format!("ngon(5, {a})"),
            };
            parts.push(format!(
                "{head} |> rotate({}, ({}, {}, 1)) |> move(({}, {}, {}))",
                r.to(-3.0, 3.0), r.to(-1.0, 1.0), r.to(-1.0, 1.0),
                r.to(-1.0, 1.0), r.to(-1.0, 1.0), r.to(-1.0, 1.0)
            ));
        }
        let src = format!("hull([{}])", parts.join(", "));
        let m = build(&src).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert!(watertight(&m), "{src}: not watertight");
        assert!(outside(&m, &m.pos) < 1e-6, "{src}: not convex");
        let (_, vol) = measure(&m);
        for p in &parts {
            // a path has no mesh of its own
            if let Ok(q) = build(p) {
                assert!(outside(&m, &q.pos) < 1e-6, "{src}: {p} is outside");
                assert!(vol >= measure(&q).1 - 1e-9, "{src}: smaller than {p}");
            }
        }
        parts.reverse();
        let back = build(&format!("hull([{}])", parts.join(", "))).unwrap();
        assert!((measure(&back).1 - vol).abs() < 1e-12 * vol.max(1.0), "{src}: the order counts");
        assert_eq!(back.pos, m.pos, "{src}: the order counts");
        // the hull of a hull is that hull
        assert!((measure(&build(&format!("hull({src})")).unwrap()).1 - vol).abs() < 1e-9);
    }
}

#[test]
fn degenerate_sets_stay_closed() {
    let grid = |z: f64| {
        let row = |i: usize| (0..12).map(move |j| format!("({}, {}, {z})", i as f64 / 11.0, j as f64 / 11.0));
        (0..12).flat_map(row).collect::<Vec<_>>().join(", ")
    };
    // coplanar and collinear points of a face go, and the eight corners stay
    let e = format!("hull([{}, {}, {}])", grid(0.0), grid(1.0), grid(0.0));
    let m = build(&e).unwrap();
    assert_eq!((m.pos.len(), m.tris.len()), (8, 12));
    close(volume(&e), 1.0, "a grid with duplicates");
    // very thin, and very small
    close(volume("hull([quad(1), quad(1) |> move((0, 0, 0.0001))])"), 1e-4, "thin");
    close(volume("hull([disc(1), disc(1) |> move((0, 0, 1))]) |> scale(0.001)") * 1e9,
          volume("cyl(1, 1)"), "small");
    let m = build(&format!("hull([{}])", grid(0.0))).unwrap();
    assert_eq!((m.pos.len(), m.tris.len()), (4, 2), "a flat grid is its square");
}

#[test]
fn a_curved_hull_shades_smooth_and_a_polytope_shades_flat() {
    let smooth = |e: &str| {
        let m = build(e).unwrap();
        let n = aitna_core::shade::corner_normals(&m);
        m.tris.iter().zip(n).filter(|(t, n)| {
            let f = aitna_core::shade::face_normal(t.map(|v| m.pos[v as usize]));
            n.iter().any(|c| dot(*c, f) < 0.9999)
        }).count()
    };
    assert_eq!(smooth("hull([disc(0.5), disc(0.5) |> move((0, 0, 1))])"), 96, "the wall");
    assert_eq!(smooth("hull([circle(0.5), circle(0.5) |> move((0, 0, 1))])"), 96, "paths");
    assert!(smooth("hull([disc(0.3), disc(0.3) |> move((1, 0, 0))]) |> extrude(0.2)") > 90, "a slot");
    assert_eq!(smooth("hull([ngon(32, 0.5), ngon(32, 0.5) |> move((0, 0, 1))])"), 0, "a prism");
    assert_eq!(smooth("hull(cube(1))"), 0);
}
