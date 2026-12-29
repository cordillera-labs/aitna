//! The constructs that `grammar_freeze/generative.py` found the checker to accept and the
//! Rust kernel not to build. Each expected number is a closed form, not a measurement.

use aitna_core::realize::{realize_value, Mesh};

/// `(area, signed volume, sum of the area vectors)` of the one part of `expr`.
fn measure(expr: &str) -> (f64, f64, [f64; 3]) {
    let m = mesh(expr).unwrap_or_else(|| panic!("{expr}: no mesh"));
    let (mut area, mut volume, mut out) = (0.0, 0.0, [0.0; 3]);
    for t in &m.tris {
        let [a, b, c] = t.map(|i| m.pos[i as usize]);
        let (u, w): ([f64; 3], [f64; 3]) =
            (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        area += n.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0;
        volume += (0..3).map(|k| a[k] * n[k]).sum::<f64>() / 6.0;
        for k in 0..3 {
            out[k] += n[k] / 2.0;
        }
    }
    (area, volume, out)
}

fn mesh(expr: &str) -> Option<Mesh> {
    let src = format!("s = shape {{\n  part p = {expr}\n}}\n");
    let prog = aitna_core::parse(&src).unwrap_or_else(|e| panic!("{expr}: {}", e.message()));
    let aitna_core::ast::StmtKind::Shape { name, body } = &prog[0].kind else { unreachable!() };
    let ir = aitna_core::compile::compile_static_in(
        name,
        body,
        &src,
        None,
        &Default::default(),
        &prog,
        None,
    )
    .unwrap_or_else(|e| panic!("{expr}: {e}"));
    assert!(ir.skips.is_empty(), "{expr}: {:?}", ir.skips);
    realize_value(&ir.parts[0].geo).unwrap_or_else(|e| panic!("{expr}: {e}"))
}

fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-6, "{what}: got {got}, want {want}");
}

#[test]
fn a_fill_is_the_region_of_its_path() {
    let (area, _, n) = measure("fill(rect(1, 2))");
    near(area, 2.0, "area");
    near(n[2], 2.0, "the front is +z, as for `quad`");
    near(measure("(rect(1, 2) |> fill()) |> extrude(0.25)").1, 0.5, "volume");
}

/// The section of a bored solid keeps the hole, and its front is on the side of `normal:`.
#[test]
fn a_section_is_the_cut_face() {
    near(measure("section(cube(1), plane(normal: (1, 0, 1)))").0, 2f64.sqrt(), "a tilted plane");
    let bored = "section(cube(1) ∖ box((-0.2, -0.2, -1), (0.2, 0.2, 1)), \
                 plane(normal: (0, 0, -1), at: (0, 0, 0.3)))";
    let (area, _, n) = measure(bored);
    near(area, 0.84, "area");
    near(n[2], -0.84, "front");
    assert!(mesh("section(cube(1), plane(normal: (0, 0, 1), at: (0, 0, 3)))").is_none());
}

#[test]
fn faces_are_a_collection() {
    near(measure("faces(cube(1))").0, 6.0, "all the faces");
    near(measure("faces(cube(1) |> move((3, 0, 0)), normal: (1, 0, 0))").2[0], 1.0, "one face");
    near(measure("map(faces(cube(1))) of { f -> f |> thicken(0.1) }").1, 0.6, "six slabs");
    near(measure("map([cube(1), cube(2)]) of { s -> s |> move((5, 0, 0)) }").1, 9.0, "a list");
}

/// Each copy stands on the measured top of the one before it.
#[test]
fn a_chain_of_solids_stacks() {
    let m = mesh("chain(count: 3, gap: 0.5) of { i -> cube(1 + i) }").unwrap();
    let z = |f: fn(f64, f64) -> f64| m.pos.iter().map(|p| p[2]).reduce(f).unwrap();
    near(z(f64::min), 0.0, "base");
    near(z(f64::max), 1.0 + 0.5 + 2.0 + 0.5 + 3.0, "top");
}

#[test]
fn the_empty_solid_holds_its_laws() {
    for same in ["cube(1) ∪ ∅", "∅ ∪ cube(1)", "cube(1) ∖ ∅"] {
        near(measure(same).1, 1.0, same);
    }
    for none in ["∅", "cube(1) ∩ ∅", "∅ ∩ cube(1)", "∅ ∖ cube(1)"] {
        assert!(mesh(none).is_none(), "{none}");
    }
}

/// A boolean on a uniform group maps over its copies (op-sem §3.5).
#[test]
fn a_boolean_maps_over_the_copies() {
    let cut = "linear(count: 3, offset: (2, 0, 0)) of { cube(1) } ∩ box((-9, -9, 0), (9, 9, 9))";
    near(measure(cut).1, 1.5, "half of each copy");
}

/// `mesh` names its shape `s`. The binder `s` is the element and not that shape.
#[test]
fn a_binder_hides_a_shape_of_the_same_name() {
    near(measure("map([cube(1)]) of { s -> s |> move((5, 0, 0)) }").1, 1.0, "the element");
}

#[test]
fn a_named_side_and_a_component_are_values() {
    let back = mesh("cube(0.1) |> align(quad(1, 1).back @ (0.5, 0.5)) |> move((0, 0, 1))");
    assert!(back.is_some());
    let at = "ring(count: 1, radius: 2) of { f: Frame -> \
              box((0, 0, 0), (1, 1, 1)) |> move((f.origin.x, f.origin.y, 3)) }";
    let m = mesh(at).unwrap();
    near(m.pos.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min), 2.0, "f.origin.x");
}

/// A layout of a jointed shape keeps its joints under a pipe on the whole layout, and a
/// chain can be the body of a layout (AF-232). Each link rides the leaf of the one below.
#[test]
fn a_moved_layout_of_a_jointed_shape_keeps_its_joints() {
    let src = "link = shape {\n  param bend: angle in -1..1 = 0\n  \
               part bar = cube((0.1, 0.1, 0.3)) |> move((0, 0, 0.15))\n  \
               joint flex = hinge bar to:(axis(segment((-1, 0, 0), (1, 0, 0)))) -> b = bend\n}\n\
               s = shape {\n  part p = (mirror(axis: x) of {\n    \
               (chain(count: 2) of { link() }) |> move((1, 0, 0))\n  }) |> move((0, 5, 0))\n}\n";
    let prog = aitna_core::parse(src).expect("parses");
    let aitna_core::ast::StmtKind::Shape { name, body } = &prog[1].kind else { unreachable!() };
    let ir = aitna_core::compile::compile_static_in(
        name, body, src, None, &Default::default(), &prog, None,
    )
    .expect("compiles");
    let rows: Vec<_> =
        ir.joints.iter().map(|j| (j.id.as_str(), j.pivot.clone(), j.parent.as_deref())).collect();
    assert_eq!(
        rows,
        [
            ("p::0__0__flex", vec![1.0, 5.0, 0.0], None),
            ("p::0__1__flex", vec![1.0, 5.0, 0.3], Some("p::0__0__flex")),
            ("p::1__0__flex", vec![-1.0, 5.0, 0.0], None),
            ("p::1__1__flex", vec![-1.0, 5.0, 0.3], Some("p::1__0__flex")),
        ]
    );
}

/// `square` and `plane` are a `quad` with equal sides, by position and by name.
#[test]
fn a_square_is_a_quad_with_equal_sides() {
    for e in ["square(2)", "square(size: 2)", "plane(2)", "plane(size: 2)", "quad(2)"] {
        near(measure(e).0, 4.0, e);
    }
}
