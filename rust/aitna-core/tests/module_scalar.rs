//! AF-56: a `let` of an imported module is a value of the importer (`h.r`), read
//! in the MODULE's own scope: its siblings, its own imports, and none of the
//! names of the reader. Each expected number is the one the Python kernel gives.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static_in;

const INNER: &str = "\
let q: distance = 0.7
fn k(x: distance) = x * q
";

/// `g` here is `inner`. The importer uses the alias `g` for another module.
const LIB: &str = "\
import \"inner\" as g
let r: distance = 0.3
let half = r / 2
let nest = g.q + g.k(2)
let at = (r, 0, 1)
fn f(x: distance) = x + r + g.q
";

const MAIN: &str = "\
import \"lib\" as h
import \"other\" as g
let r: distance = 2
let q = h.r
fn via(z: distance) = h.f(r) + z + q
x = shape {
  param half: distance in 0..5 = 3
  part a = cube(h.r) |> move(h.at)
  part b = cube(h.half)
  part c = cube(h.nest)
  part d = cube(h.f(h.half + g.r + half))
  part e = cube(via(0.1))
}
";

/// Compile shape `x` of `main` beside the module files, and give the size along X
/// of each part.
fn sizes(tag: &str, main: &str, files: &[(&str, &str)]) -> Vec<(String, f64)> {
    let dir = std::env::temp_dir().join(format!("aitna-module-scalar-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(format!("{name}.aitna")), text).unwrap();
    }
    let prog = aitna_core::parse(main).expect("the source parses");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "x" => Some(body),
            _ => None,
        })
        .unwrap();
    let ir = compile_static_in("x", body, main, None, &BTreeMap::new(), &prog, Some(&dir));
    std::fs::remove_dir_all(&dir).unwrap();
    let ir = ir.expect("the source compiles");
    ir.parts
        .iter()
        .map(|p| {
            let m = aitna_core::realize::realize_value(&p.geo).unwrap().unwrap();
            let lo = m.pos.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
            let hi = m.pos.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
            (p.id.clone(), hi - lo)
        })
        .collect()
}

fn assert_sizes(got: &[(String, f64)], want: &[(&str, f64)]) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    for ((id, g), (name, w)) in got.iter().zip(want) {
        assert!(id == name && (g - w).abs() < 1e-12, "{id}: {g} for {name}: {w}");
    }
}

#[test]
fn an_imported_let_reads_in_the_scope_of_its_module() {
    let got = sizes("scope", MAIN, &[("inner", INNER), ("lib", LIB), ("other", "let r: distance = 0.11\n")]);
    assert_sizes(
        &got,
        &[
            ("a", 0.3),
            ("b", 0.15),
            ("c", 0.7 + 1.4),
            ("d", (0.15 + 0.11 + 3.0) + 0.3 + 0.7),
            ("e", (2.0 + 0.3 + 0.7) + 0.1 + 0.3),
        ],
    );
}

/// The params, the ports and the finishes of an instanced shape read the imports of
/// the file too.
#[test]
fn an_instanced_shape_reads_an_imported_let() {
    let main = "\
import \"lib\" as h
sub = shape {
  param w: distance in 0..1 = h.r
  part a = cube(w)
  surface lid = planar(normal: h.up) on a
  finish a with: material(roughness: h.r)
}
x = shape {
  part s = sub()
  part q = cube(h.r / 3)
  attach q to:s.lid at:(0.5, 0.5)
}
";
    let lib = "let r: distance = 0.3\nlet up = (0, 0, 1)\n";
    assert_sizes(&sizes("instance", main, &[("lib", lib)]), &[("s::a", 0.3), ("q", 0.3 / 3.0)]);
}
