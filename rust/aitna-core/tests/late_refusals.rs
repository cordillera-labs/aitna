//! What the build cannot make, the checker says first, with the same text (AF-399).

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

const AXIS_WORD: &str = "the axis of `rotate` is a vector or a Frame, and `y` is only a word here: \
                         write `roty(angle)` or `rotate(angle, (0, 1, 0))`";
const AXIS_NUMBER: &str =
    "the axis of `rotate` is a vector or a Frame, got Scalar: write `rotate(angle, (0, 0, 1))`";
const CONNECT: &str = "`connect(a, b)` joins the frames of two FrameSets";

const NUMBER: &str = " is a vector (x, y, z), got one number, which has no direction";
const MINUS: &str = "`-x` is `x * -1`: x is a number, a vector, a range or a texture, not ";

/// (the messages of the checker, what the build refused) for one part.
fn both(part: &str) -> (Vec<String>, String) {
    let (said, built) = both_ir(part);
    let skips = built.map(|ir| match ir["skips"].as_array() {
        Some(s) if !s.is_empty() => ir["skips"].to_string(),
        _ => String::new(),
    });
    (said, skips.unwrap_or_else(|e| e))
}

fn both_ir(part: &str) -> (Vec<String>, Result<serde_json::Value, String>) {
    let src = format!("d = shape {{\n  {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("a program");
    let said = aitna_core::sem::check(&prog)
        .into_iter()
        .filter(|d| d.code.starts_with("E-"))
        .map(|d| d.msg)
        .collect();
    let StmtKind::Shape { name, body, .. } = &prog[0].kind else { panic!("a shape") };
    let built = compile_static(name, body, &src, None, &BTreeMap::new(), &prog)
        .map(|ir| serde_json::to_value(&ir).expect("an IR"));
    (said, built)
}

#[test]
fn the_checker_and_the_build_refuse_with_one_text() {
    for (part, text) in [
        ("part a = cube(1) |> rotate(0.25◌, y)", AXIS_WORD),
        ("part a = cube(1) |> rotate(0.25◌, 1)", AXIS_NUMBER),
        ("part a = -cube(1)", MINUS),
        ("part a = cube(1) |> move(1)", NUMBER),
        ("let k = 2\n  part a = cube(1) |> align(frame(origin: (0, 0, 1), normal: k))", NUMBER),
        ("part a = linear(count: 3, offset: 1) of { cube(0.1) }", NUMBER),
        ("part a = connect(cube(1), ring(count: 3, radius: 1))", CONNECT),
        ("part a = connect(ring(count: 3, radius: 1), (0, 0, 1))", CONNECT),
        ("part a = connect(ring(count: 3, radius: 1), radial(count: 3, radius: 1) of { cube(0.1) })", CONNECT),
    ] {
        let (said, built) = both(part);
        assert!(said.len() == 1 && said[0].contains(text), "{part}: {said:?}");
        assert!(built.contains("E-SORT") && built.contains(text), "{part}: {built}");
    }
}

#[test]
fn the_repairs_build() {
    for part in [
        "part a = cube(1) |> roty(0.25◌)",
        "part a = cube(1) |> rotate(0.25◌, (0, 1, 0))",
        "let y = (0, 1, 0)\n  part a = cube(1) |> rotate(0.25◌, y)",
        "part a = cube(1) |> rotate(0.25◌, point(0, 0, 1))",
        "part a = sweep(disc(0.05)) along segment((0, 0, 0), (0, 0, 1))",
        "part a = connect(ring(count: 3, radius: 1), ring(count: 3, radius: 2))",
        "part a = connect(radial(count: 3, radius: 1), radial(count: 3, radius: 1) |> move((0, 0, 1)))",
        "part a = connect(linear(count: 3, offset: (1, 0, 0)), grid(rows: 1, cols: 3))",
        // one number stays a uniform size or step
        "part a = cube(0.1) |> scale(2)",
        "part a = grid(rows: 2, cols: 2, gap: 1) of { cube(0.1) }",
    ] {
        assert_eq!(both(part), (vec![], String::new()), "{part}");
    }
}

/// `f.normal`, `f.up` and `f.right` give their direction where a vector goes (AF-414).
#[test]
fn a_basis_member_of_a_frame_is_a_vector() {
    // normal = +X, up = +Z, right = −Y
    let frame = "let f: Frame = frame(origin: (0, 0, 3), normal: (1, 0, 0), up: (0, 0, 1))";
    let geo = |part: &str| {
        let (said, built) = both_ir(&format!("{frame}\n  part a = {part}"));
        let ir = built.expect("a build");
        assert!(said.is_empty() && ir["skips"] == serde_json::json!([]), "{part}: {said:?} {}", ir["skips"]);
        ir["parts"][0]["geo"].clone()
    };
    for (member, vector) in [
        ("move(f.up)", "move((0, 0, 1))"),
        ("move(f.origin + f.normal * 0.5)", "move((0.5, 0, 3))"),
        ("move((0, 0, f.up.z))", "move((0, 0, 1))"),
        ("rotate(0.25◌, f.normal)", "rotate(0.25◌, (1, 0, 0))"),
        ("align(frame(origin: f.origin, normal: f.up))", "align(frame(origin: (0, 0, 3), normal: (0, 0, 1)))"),
    ] {
        let mat = |part: &str| -> Vec<f64> {
            let g = geo(&format!("cube(1) |> {part}"));
            g["mat"]["m"].as_array().expect("a matrix").iter().map(|x| x.as_f64().unwrap()).collect()
        };
        let (got, want) = (mat(member), mat(vector));
        assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-12), "{member}: {got:?} {want:?}");
    }
}

/// `-x` is `x * -1` on each sort that has the multiplication: one IR for both spellings.
#[test]
fn a_prefix_minus_is_a_multiplication() {
    for (minus, times) in [
        ("part a = cube(1) |> move(-(1, 0, 2))", "part a = cube(1) |> move((1, 0, 2) * -1)"),
        ("fn f(v: Vec = -(1, 0, 2)): Solid = cube(1) |> move(-v)\n  part a = f()",
         "fn f(v: Vec = (1, 0, 2) * -1): Solid = cube(1) |> move(v * -1)\n  part a = f()"),
        ("let v = (1, 0, 0.1)\n  part a = cube(1) |> move(-v)", "let v = (1, 0, 0.1)\n  part a = cube(1) |> move(v * -1)"),
        ("part a = cube(1) |> move(-frame(origin: (0, 0, 1), normal: (0, 1, 0)).normal)",
         "part a = cube(1) |> move(frame(origin: (0, 0, 1), normal: (0, 1, 0)).normal * -1)"),
        ("param k: angle in -(0..1) = 0\n  part a = cube(1) |> rotz(k)",
         "param k: angle in (0..1) * -1 = 0\n  part a = cube(1) |> rotz(k)"),
        ("part a = cube(1)\n  finish a with: material(normal: -texture(pattern: noise, scale: 8))",
         "part a = cube(1)\n  finish a with: material(normal: texture(pattern: noise, scale: 8) * -1)"),
    ] {
        let ir = |part: &str| {
            let (said, built) = both_ir(part);
            let mut ir = built.expect("a build");
            assert!(said.is_empty() && ir["skips"] == serde_json::json!([]), "{part}: {said:?} {}", ir["skips"]);
            strip(&mut ir);
            ir
        };
        assert_eq!(ir(minus), ir(times), "{minus}");
    }
}

/// Drop the source positions.
fn strip(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(m) => {
            m.retain(|k, _| !k.starts_with("source") && !k.contains("span") && k != "expr" && k != "line" && k != "col");
            m.values_mut().for_each(strip);
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
        _ => {}
    }
}

/// One file, shape or block declares a name one time, and the joints have names of their own
/// (AF-420).
#[test]
fn a_name_has_one_declaration() {
    let codes = |src: &str| {
        let prog = aitna_core::parse(src).expect("a program");
        aitna_core::checker::check(&prog).into_iter().map(|d| (d.code.label(), d.msg)).collect::<Vec<_>>()
    };
    for (src, place) in [
        ("d = shape {\n  part a = cube(1)\n  part a = cube(2)\n}\n", "this shape already has a part"),
        ("d = shape {\n  let a = 1\n  part a = cube(2)\n}\n", "this shape already has a let"),
        ("let a = 1\nfn a(): Scalar = 2\n", "this file already has a let"),
        ("fn f(): Scalar = {\n  let a = 1\n  let a = 2\n  result a\n}\n", "this block already has a let"),
        ("fn f(a: Scalar, a: Scalar = 2): Scalar = a\n", "this fn already has a param"),
    ] {
        let said = codes(src);
        assert!(said.len() == 1 && said[0].0 == "E-BIND" && said[0].1.contains(place), "{src}: {said:?}");
    }
    let joint = "d = shape {\n  part a = cube(1)\n  joint a = hinge a to: axis((0, 0, 1)) -> x: angle in 0..1 rest: 0\n}\n\
                 e = shape {\n  part a = cube(1)\n}\n";
    assert_eq!(codes(joint), vec![]);
}
