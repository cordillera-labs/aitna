//! The pieces of a `fracture` exist for each seed, they are closed, and at `gap: 0` their
//! volumes add up to the volume of the solid (AF-389).
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_value;

/// The volume of `part p = <expr>`, or why it has none.
fn volume(expr: &str) -> Result<f64, String> {
    let src = format!("s = shape {{\n  part p = {expr}\n}}\n");
    let prog = aitna_core::parse(&src).expect(expr);
    let StmtKind::Shape { name, body } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static(name, body, &src, None, &BTreeMap::new(), &prog)?;
    let mesh = realize_value(&ir.parts[0].geo)?.ok_or("no mesh")?;
    Ok(mesh.signed_volume())
}

const SOLIDS: [&str; 5] = [
    "cube((0.4, 0.3, 0.1))",
    // a thin plate, a rod, and a plate far from the origin
    "cube((0.4, 0.26, 0.004))",
    "cube((0.02, 0.02, 1.5))",
    "cube((0.4, 0.3, 0.02)) |> move((30, -20, 5))",
    "cyl(0.3, 0.5)",
];

/// Each failure of the seeds `seeds` with these counts.
fn sweep(seeds: std::ops::Range<u32>, counts: &[u32]) -> (u32, Vec<String>) {
    let (mut cases, mut bad) = (0, Vec::new());
    for s in SOLIDS {
        let whole = volume(s).expect(s);
        for dist in ["voronoi", "poisson"] {
            for n in counts {
                for seed in seeds.clone() {
                    cases += 1;
                    let e = format!("({s}) |> fracture(dist: {dist}, count: {n}, seed: {seed})");
                    match volume(&e) {
                        Ok(v) if (v - whole).abs() <= 1e-4 * whole => {}
                        Ok(v) => bad.push(format!("{e}: {v} of {whole}")),
                        Err(why) => bad.push(format!("{e}: {why}")),
                    }
                }
            }
        }
    }
    (cases, bad)
}

#[test]
fn each_seed_gives_all_the_pieces() {
    // the repro of AF-389: with the gap that it has, and with none
    volume("cube((0.4, 0.3, 0.1)) |> fracture(dist: voronoi, count: 8, gap: 0.004, seed: 17)").expect("the repro");
    // a crack almost along the face of a cell
    volume("cube((0.4, 0.3, 0.02)) |> move((30, -20, 5)) |> fracture(dist: voronoi, count: 60, seed: 38)").expect("a crack on a face");
    let (cases, bad) = sweep(0..4, &[2, 9, 30]);
    assert!(bad.is_empty(), "{} of {cases}\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}

/// The wide sweep, by hand after a change of the cells or of the kernel:
/// `cargo test --release -p aitna-core --test fracture_sweep -- --ignored --nocapture`
#[test]
#[ignore = "about a minute in release"]
fn many_seeds_give_all_the_pieces() {
    let (cases, bad) = sweep(0..150, &[2, 5, 9, 30, 60]);
    println!("{} of {cases} fail", bad.len());
    assert!(bad.is_empty(), "{} of {cases}\n{}", bad.len(), bad[..bad.len().min(30)].join("\n"));
}
