//! `aitna/environments/speedway.aitna`: each wheel stands on the road.
//!
//! The pace car once leaned away from the banking, and eight cars stood on the ideal oval and not on
//! the curve of the road. No review rule reported either. So this test exports the asset and
//! measures the four wheels of each car against the road mesh below them, at the start line
//! and in the turn. It holds no golden: the road in the same file is the reference.
//!
//! A second test compares the two kernels. It takes about five minutes, so only the
//! nightly workflow runs it. By hand:
//! `cargo test -p aitna-cli --release --test speedway -- --ignored`. Run it after a change of the
//! asset, because no corpus gate reads `aitna/environments`.
//!
//! RUN IT IN RELEASE: `cargo test -p aitna-cli --release --test speedway`. A debug build needs
//! minutes for each export, so the test is ignored there.

use serde_json::Value;
use std::process::Command;

type V = [f64; 3];
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V) -> V {
    mul(a, 1.0 / dot(a, a).sqrt())
}
fn mean(p: &[V]) -> V {
    mul(p.iter().fold([0.0; 3], |s, q| add(s, *q)), 1.0 / p.len() as f64)
}

struct Glb {
    json: Value,
    bin: Vec<u8>,
}

impl Glb {
    fn accessor(&self, i: &Value) -> (&Value, usize) {
        let a = &self.json["accessors"][i.as_u64().unwrap() as usize];
        let v = &self.json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        (a, (a["byteOffset"].as_u64().unwrap_or(0) + v["byteOffset"].as_u64().unwrap_or(0)) as usize)
    }

    /// The corners of the triangles of a mesh, three for each triangle. +Y is up in a GLB.
    fn corners(&self, mesh: usize) -> Vec<V> {
        let mut out = vec![];
        for p in self.json["meshes"][mesh]["primitives"].as_array().unwrap() {
            let (_, at) = self.accessor(&p["attributes"]["POSITION"]);
            let (ia, start) = self.accessor(&p["indices"]);
            let wide = if ia["componentType"] == 5125 { 4 } else { 2 };
            for k in 0..ia["count"].as_u64().unwrap() as usize {
                let b = &self.bin[start + k * wide..start + (k + 1) * wide];
                let i = b.iter().rev().fold(0usize, |s, x| s * 256 + *x as usize);
                let f = |c: usize| {
                    let o = at + i * 12 + c * 4;
                    f32::from_le_bytes(self.bin[o..o + 4].try_into().unwrap()) as f64
                };
                out.push([f(0), f(1), f(2)]);
            }
        }
        out
    }

    /// The corners of the part `name` in the frame of the world.
    fn part(&self, name: &str) -> Vec<V> {
        let nodes = self.json["nodes"].as_array().unwrap();
        let mut at = nodes.iter().position(|n| n["name"] == name).unwrap_or_else(|| panic!("no part {name}"));
        let mut p = self.corners(nodes[at]["mesh"].as_u64().unwrap() as usize);
        loop {
            let n = &nodes[at];
            let num = |key: &str, i: usize, d: f64| n[key][i].as_f64().unwrap_or(d);
            let q: V = [num("rotation", 0, 0.0), num("rotation", 1, 0.0), num("rotation", 2, 0.0)];
            let (w, t) = (num("rotation", 3, 1.0), [num("translation", 0, 0.0), num("translation", 1, 0.0), num("translation", 2, 0.0)]);
            for v in &mut p {
                let u = mul(cross(q, *v), 2.0);
                *v = add(add(add(*v, mul(u, w)), cross(q, u)), t);
            }
            let me = at;
            let parent = nodes.iter().position(|m| m["children"].as_array().is_some_and(|c| c.iter().any(|x| x.as_u64() == Some(me as u64))));
            match parent {
                Some(i) => at = i,
                None => return p,
            }
        }
    }
}

fn export(pace: f64) -> Glb {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/environments/speedway.aitna");
    let out = std::env::temp_dir().join(format!("aitna_speedway_{}_{pace}.glb", std::process::id()));
    // a small stand, no people and four stalls: the road and the cars do not depend on them
    let params = format!(r#"{{"stand_sections":1,"stand_rows":6,"seats_taken":0,"pit_stalls":4,"pace":{pace}}}"#);
    let run = Command::new(env!("CARGO_BIN_EXE_aitna")).args(["export", "glb", "--merge", "none", source, "-o"]).arg(&out).args(["--params", &params]).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let b = std::fs::read(&out).unwrap();
    std::fs::remove_file(&out).unwrap();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    Glb { json: serde_json::from_slice(&b[20..20 + n]).unwrap(), bin: b[28 + n..].to_vec() }
}

/// The ground below the cars, as triangles.
fn ground(g: &Glb) -> Vec<[V; 3]> {
    let names: Vec<String> = g.json["nodes"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap_or("").to_string()).collect();
    let is_ground = |n: &str| {
        n.strip_prefix("road_").is_some_and(|k| k.parse::<u32>().is_ok()) || ["apron", "low_line", "high_line", "finish_line", "marbles", "pit_concrete", "pit_stain"].contains(&n)
    };
    names.iter().filter(|n| is_ground(n)).flat_map(|n| g.part(n).chunks(3).map(|t| [t[0], t[1], t[2]]).collect::<Vec<_>>()).collect()
}

/// The height of `p` above the highest ground triangle over or under it, along the normal of that
/// triangle.
fn height(ground: &[[V; 3]], p: V) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for [a, b, c] in ground {
        let side = |s: &V, e: &V| (e[0] - s[0]) * (p[2] - s[2]) - (e[2] - s[2]) * (p[0] - s[0]);
        let (i, j, k) = (side(a, b), side(b, c), side(c, a));
        if !((i >= 0.0 && j >= 0.0 && k >= 0.0) || (i <= 0.0 && j <= 0.0 && k <= 0.0)) {
            continue;
        }
        let n = cross(sub(*b, *a), sub(*c, *a));
        if n[1].abs() < 1e-9 {
            continue; // the side of a slab
        }
        let n = unit(if n[1] > 0.0 { n } else { mul(n, -1.0) });
        let gap = dot(sub(p, *a), n);
        let y = p[1] - gap / n[1];
        if best.is_none_or(|(top, _)| y > top) {
            best = Some((y, gap));
        }
    }
    best.map(|(_, gap)| gap)
}

/// `tyres` are the corners of the four tyres of one car.
fn check_car(name: &str, tyres: &[V], ground: &[[V; 3]], on_track: bool) {
    const TYRE: f64 = 0.345;
    // four wheels: 2.8 m apart along the car and 1.9 m across it
    let mut hubs: Vec<Vec<V>> = vec![];
    for p in tyres {
        match hubs.iter_mut().find(|h| dot(sub(h[0], *p), sub(h[0], *p)) < 0.9 * 0.9) {
            Some(h) => h.push(*p),
            None => hubs.push(vec![*p]),
        }
    }
    assert_eq!(hubs.len(), 4, "{name}: four wheels");
    let h: Vec<V> = hubs.iter().map(|w| mean(w)).collect();
    let far = |i: usize| dot(sub(h[0], h[i]), sub(h[0], h[i]));
    let mut order = [1, 2, 3];
    order.sort_by(|a, b| far(*a).total_cmp(&far(*b))); // the axle, the wheelbase, the diagonal
    let (across, along) = (sub(h[order[0]], h[0]), unit(sub(h[order[1]], h[0])));
    let up = unit(cross(along, across));
    let up = if up[1] > 0.0 { up } else { mul(up, -1.0) };
    for hub in &h {
        let gap = height(ground, sub(*hub, mul(up, TYRE))).unwrap_or_else(|| panic!("{name}: no ground below a wheel"));
        assert!(gap.abs() < 0.010, "{name}: a wheel is {:.1} mm from the road", gap * 1000.0);
    }
    // the heading of the lap at this place: two straights and two half circles
    if on_track {
        let (lap, share) = (1600.0, 0.54);
        let half = lap * (1.0 - share) / 4.0;
        let c = mean(&h);
        let radial = unit([c[0] - c[0].clamp(-half, half), 0.0, c[2]]);
        let off = dot(along, radial).abs().asin().to_degrees();
        assert!(off < 1.0, "{name}: the car points {off:.2} degrees off the lap");
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "run it in release: two exports of a large asset")]
fn each_wheel_stands_on_the_road() {
    for (k, pace) in [0.0, 0.3].into_iter().enumerate() {
        let g = export(pace);
        let road = ground(&g);
        check_car(&format!("pace car at {pace}"), &g.part("leader__tyres"), &road, true);
        if k == 0 {
            let all = g.part("race_tyres");
            let cars = 24 + 4;
            assert_eq!(all.len() % cars, 0);
            for (i, one) in all.chunks(all.len() / cars).enumerate() {
                check_car(&format!("car {i}"), one, &road, i < 24);
            }
        }
    }
}

/// The Python reference and Rust write the same wire for a small racetrack: the shortest lap, one
/// section of the stand with six rows, and four stalls. Every part of the asset is in it.
#[test]
#[ignore = "five minutes: the Python reference compiles the whole asset"]
fn both_kernels_write_the_same_wire() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let mut text = std::fs::read_to_string(format!("{root}/aitna/environments/speedway.aitna")).unwrap();
    // `aitna compile` takes no parameters, so the small values become the defaults of a copy
    for (name, value) in [("lap", "800"), ("stand_sections", "1"), ("stand_rows", "6"), ("pit_stalls", "4")] {
        let at = text.find(&format!("\n  param {name}: ")).unwrap_or_else(|| panic!("no param {name}"));
        let from = at + text[at..].find(" = ").unwrap() + 3;
        let to = from + text[from..].find(char::is_whitespace).unwrap();
        text.replace_range(from..to, value);
    }
    let dir = std::env::temp_dir().join(format!("aitna_speedway_wire_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("small.aitna"), text).unwrap();
    let compare = r#"
import sys
from grammar_freeze import ir_equiv as q
root, binary = sys.argv[1:]
ref = q.python_wires("small.aitna", root)
port = q.rust_wires(binary, root)[0]["small.aitna"]
assert set(ref) == set(port) == {"pace_car", "speedway"}, (list(ref), list(port))
for name, wire in ref.items():
    assert isinstance(wire, str), wire
    assert wire == port[name].get("wire"), f"{name}: the wires differ"
"#;
    let run = Command::new("python3").args(["-c", compare]).arg(&dir).arg(env!("CARGO_BIN_EXE_aitna")).current_dir(root).env("PYTHONPATH", root).output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}
