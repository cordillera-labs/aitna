//! The seam of two curved bodies can go through 40° on its way. A `bevel` or a `round` of the
//! whole solid that cuts a part of a seam cuts the whole of it (AF-482).
//! `test_geo.py::test_whole_seams` holds the same table.
use std::collections::{BTreeMap, HashMap, HashSet};

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::region;
use aitna_core::review::{review, Options, Tier};

/// The mesh of the part, and its `W-CUT-…` messages.
fn build(part: &str) -> (Mesh, Vec<String>) {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let said = review(&ir, body, Tier::Standard, &[], None, Options::default());
    let said = said.advisories.into_iter().filter(|a| a.code.starts_with("W-CUT")).map(|a| a.msg).collect();
    (realize_value(&ir.parts[0].geo).unwrap().expect("a solid"), said)
}

fn is_closed(m: &Mesh) -> bool {
    let mut n: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *n.entry((a, b)).or_default() += 1;
            *n.entry((b, a)).or_default() -= 1;
        }
    }
    n.values().all(|c| *c == 0)
}

fn near(p: [f64; 3]) -> [i64; 3] {
    p.map(|x| (x * 1e6).round() as i64)
}

/// The points of each seam of `solid` that turns by more than 40° somewhere: the chains of edges
/// between two points that no operand of `parts` has. A chain ends where three edges meet, because
/// there one of the two walls is another one.
fn seams(solid: &str, parts: &[String]) -> Vec<Vec<[f64; 3]>> {
    let m = build(solid).0;
    let own: HashSet<[i64; 3]> = parts.iter().flat_map(|p| build(p).0.pos).map(near).collect();
    let r = region::merge(&m);
    let of = |v: u32| r.pos[v as usize];
    let mut next: HashMap<u32, Vec<(u32, f64)>> = HashMap::new();
    // a triangle that the boolean left with almost no width has a random normal
    let thin: Vec<bool> = (0..r.regions.len())
        .map(|i| {
            let (mut area, mut long) = (0.0, 0f64);
            for t in r.regions[i].tris.iter().map(|t| r.tris[*t as usize].map(of)) {
                let d = |a: usize, b: usize| [0, 1, 2].map(|k| t[b][k] - t[a][k]);
                let (u, v) = (d(0, 1), d(0, 2));
                let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                area += x.iter().map(|x| x * x).sum::<f64>().sqrt();
                long = [u, v, d(1, 2)].iter().map(|e| e.iter().map(|x| x * x).sum()).fold(long, f64::max);
            }
            area < 1e-3 * long
        })
        .collect();
    for e in r.face_edges().into_iter().filter(|e| !thin[e.r0 as usize] && !thin[e.r1 as usize]) {
        // a line between two facets of one wall turns by at most 7.5° here
        if e.angle > 12f64.to_radians() {
            next.entry(e.a).or_default().push((e.b, e.angle));
            next.entry(e.b).or_default().push((e.a, e.angle));
        }
    }
    let on_seam = |v: u32, next: &HashMap<u32, Vec<(u32, f64)>>| next.get(&v).is_some_and(|n| n.len() == 2) && !own.contains(&near(of(v)));
    let (mut seen, mut out) = (HashSet::new(), Vec::new());
    let mut starts: Vec<u32> = next.keys().copied().filter(|v| on_seam(*v, &next)).collect();
    starts.sort_unstable();
    for s in starts {
        let (mut now, mut chain, mut sharp) = (vec![s], Vec::new(), false);
        while let Some(v) = now.pop() {
            if seen.insert(v) {
                chain.push(of(v));
                for (q, turn) in &next[&v] {
                    sharp |= *turn > 40f64.to_radians();
                    now.extend(Some(*q).filter(|q| on_seam(*q, &next)));
                }
            }
        }
        if sharp {
            out.push(chain);
        }
    }
    out
}

/// How many points of the seams are still in the mesh.
fn left(m: &Mesh, seams: &[Vec<[f64; 3]>]) -> usize {
    let have: HashSet<[i64; 3]> = m.pos.iter().copied().map(near).collect();
    seams.iter().flatten().filter(|p| have.contains(&near(**p))).count()
}

/// The three shapes of the ruling, and one ball cut out of another. Each seam gets flatter than
/// 40° on its way, and a cut takes all of it.
#[test]
fn a_seam_is_cut_over_its_whole_length() {
    let mut bad = Vec::new();
    for (a, op, b, volumes) in [
        ("cyl(0.1, 0.36)", "∪", "cyl(0.05, 0.26) |> rotate(deg(90), (0, 1, 0)) |> move((0.13, 0.044, 0))", [0.0125648, 0.0126071]),
        ("cyl(0.07, 0.5)", "∪", "cyl(0.055, 0.34) |> move((0, 0, 0.17)) |> rotate(deg(38), (0, 1, 0))", [0.0098536, 0.0098805]),
        ("cyl(0.1, 0.3)", "∖", "cyl(0.04, 0.5) |> rotate(deg(90), (1, 0, 0)) |> move((0.12, 0, 0))", [0.0092245, 0.0092806]),
        ("sphere(0.1178)", "∖", "sphere(0.0956) |> move((-0.071, -0.0261, 0.0298))", [0.0045191, 0.0045304]),
    ] {
        let parts = [format!("({a})"), format!("({b})")];
        let solid = format!("({} {op} {})", parts[0], parts[1]);
        let all = seams(&solid, &parts);
        assert!(!all.is_empty(), "{solid} has a seam");
        for (cut, want) in ["bevel", "round"].iter().zip(volumes) {
            let (m, said) = build(&format!("{solid} |> {cut}(0.012)"));
            let (got, rest) = (m.signed_volume(), left(&m, &all));
            if !is_closed(&m) || !said.is_empty() || rest > 0 || (got - want).abs() > 1e-4 * want {
                bad.push(format!("{solid} {cut}: closed {}, {said:?}, {rest} points left, volume {got:.7}, want {want}", is_closed(&m)));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The law on random solids: the cut leaves a closed solid. With no message, no point of a seam
/// that turns by more than 40° somewhere is left, so no cut ends inside a wall.
#[test]
fn a_cut_of_a_random_solid_ends_nowhere_in_a_wall() {
    let mut state = 482u64;
    let mut roll = |lo: f64, hi: f64| {
        // SplitMix64
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        lo + (hi - lo) * ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let (mut quiet, mut bad) = (0, Vec::new());
    for _ in 0..80 {
        let mut body = || {
            let (r, h) = (roll(0.06, 0.12), roll(0.12, 0.35));
            let shape = match roll(0.0, 4.0) as i32 {
                0 => format!("cyl({r:.4}, {h:.4})"),
                1 => format!("sphere({r:.4})"),
                2 => format!("cone({r:.4}, {h:.4})"),
                _ => format!("cube(({:.4}, {:.4}, {h:.4}))", 2.0 * r, roll(0.1, 0.25)),
            };
            let turn = format!("rotx({:.4}) |> roty({:.4})", roll(-1.5, 1.5), roll(-1.5, 1.5));
            format!("({shape} |> {turn} |> move(({:.4}, {:.4}, {:.4})))", roll(-0.05, 0.05), roll(-0.05, 0.05), roll(-0.05, 0.05))
        };
        let parts = [body(), body()];
        let op = if roll(0.0, 1.0) < 0.7 { "∪" } else { "∖" };
        let cut = if roll(0.0, 1.0) < 0.5 { "bevel" } else { "round" };
        let part = format!("({} {op} {}) |> {cut}({:.4})", parts[0], parts[1], roll(0.001, 0.01));
        let (m, said) = build(&part);
        let rest = if said.is_empty() { left(&m, &seams(&part[..part.rfind(" |>").unwrap()], &parts)) } else { 0 };
        quiet += said.is_empty() as usize;
        if !is_closed(&m) || rest > 0 {
            bad.push(format!("{part}: closed {}, {rest} points left", is_closed(&m)));
        }
    }
    assert!(bad.is_empty(), "{} of 80:\n{}", bad.len(), bad.join("\n"));
    assert!(quiet >= 20, "only {quiet} of 80 have no message");
}
