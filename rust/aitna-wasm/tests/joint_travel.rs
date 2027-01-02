//! The travel of a freed joint in the GLB, measured against its RAIL (AF-395). A golden
//! would hold a wrong travel as well as a right one.

use serde_json::Value;

/// The keys of the one track of the node `node`: translations, or rotations.
fn keys(src: &str, params: &str, node: &str) -> Vec<Vec<f64>> {
    let out = aitna_wasm::realize_glb_with_overlays(
        src, "s.aitna", params, "{}", None, None, None, None,
        None, None, None,
    );
    let b = out.glb();
    assert!(b.len() > 20, "{src}\n{}", out.review());
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let bin = &b[28 + n..];
    let at = |v: &Value| v.as_u64().unwrap_or(0) as usize;
    let mut found = Vec::new();
    for a in doc["animations"].as_array().into_iter().flatten() {
        for c in a["channels"].as_array().unwrap() {
            if doc["nodes"][at(&c["target"]["node"])]["name"] != node {
                continue;
            }
            let acc = &doc["accessors"][at(&a["samplers"][at(&c["sampler"])]["output"])];
            let off = at(&doc["bufferViews"][at(&acc["bufferView"])]["byteOffset"]);
            let wide = if acc["type"] == "VEC4" { 4 } else { 3 };
            let f = |i: usize| {
                let o = off + 4 * i;
                f32::from_le_bytes(bin[o..o + 4].try_into().unwrap()) as f64
            };
            let rows: Vec<Vec<f64>> = (0..at(&acc["count"]))
                .map(|k| (0..wide).map(|i| f(k * wide + i)).collect())
                .collect();
            if rows.iter().any(|r| r != &rows[0]) {
                found.push(rows);
            }
        }
    }
    assert!(found.len() <= 1, "{node} has {} tracks\n{src}", found.len());
    found.pop().unwrap_or_default()
}

/// The largest distance between two keys.
fn travel(keys: &[Vec<f64>]) -> f64 {
    let d = |a: &Vec<f64>, b: &Vec<f64>| {
        a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f64>().sqrt()
    };
    keys.iter().flat_map(|a| keys.iter().map(move |b| d(a, b))).fold(0.0, f64::max)
}

fn slide(dof: &str, over: &str) -> String {
    format!(
        "s = shape {{
  param rail: distance in 0.1..1 = 0.27
  part a = cube(0.02)
  joint j = slide a to:(segment((0, 0, 0), (0, rail, 0))) -> d: {dof} rest: 0
  animate j {over} pingpong period: 2
}}"
    )
}

#[test]
fn a_ratio_slide_goes_to_the_end_of_its_rail() {
    let far = |dof: &str, over: &str, params: &str| travel(&keys(&slide(dof, over), params, "j"));
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} and not {b}");
    near(far("ratio in 0..1", "", ""), 0.27);
    near(far("ratio in 0..1", "over 0.25..0.75", ""), 0.135);
    near(far("ratio in 0..1", "over 1..0", ""), 0.27);
    // The rail of the build, and not that of the defaults.
    near(far("ratio in 0..1", "", r#"{"rail": 0.5}"#), 0.5);
    near(far("distance in 0..rail", "", r#"{"rail": 0.5}"#), 0.5);
}

#[test]
fn a_fraction_of_a_closed_rail_moves_nothing() {
    let src = "s = shape {
  part a = cube(0.02)
  let way: Path = polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 0, 0)])
  joint j = slide a to:way -> d: ratio in 0..1 rest: 0
  animate j pingpong period: 2
}";
    assert_eq!(keys(src, "", "j"), Vec::<Vec<f64>>::new());
}

/// Numbers in `0..1` from a seed (splitmix64).
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    }
    fn within(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// The LAW: a joint in `ratio` and the same joint in its own unit give one clip, and a
/// slide moves by its share of the rail. Also for an instance with a scale.
#[test]
fn a_ratio_and_its_own_unit_give_one_clip() {
    let mut r = Rng(395);
    for case in 0..80 {
        let hinge = case % 3 == 2;
        let p: Vec<f64> = (0..3).map(|_| r.within(-0.8, 0.8)).collect();
        let len = p.iter().map(|x| x * x).sum::<f64>().sqrt();
        let whole = if hinge { std::f64::consts::TAU } else { len };
        let (lo, hi) = (r.within(-0.4, 0.3), r.within(0.35, 1.2));
        let rest = r.within(lo, hi);
        let over = (r.unit() < 0.5).then(|| (r.within(lo, 0.3), r.within(0.35, hi)));
        let scale = (r.unit() < 0.5).then(|| r.within(0.3, 3.0));
        let reversed = if r.unit() < 0.3 { " reversed" } else { "" };
        let mode = ["", "loop", "pingpong", "once"][(r.unit() * 3.99) as usize];
        let source = |kind: &str, k: f64| {
            let range = |(a, b): (f64, f64)| format!("{}..{}", a * k, b * k);
            let line = format!("segment((0, 0, 0), ({}, {}, {}))", p[0], p[1], p[2]);
            let (joint, line) =
                if hinge { ("hinge", format!("(axis({line}))")) } else { ("slide", format!("({line})")) };
            let over = over.map_or(String::new(), |o| format!("over {} ", range(o)));
            let one = format!(
                "one = shape {{\n  part a = cube((0.02, 0.03, 0.04))\n  joint j = {joint} a \
                 to:{line}{reversed} -> d: {kind} in {} rest: {}\n  animate j {over}{mode} period: 2\n}}",
                range((lo, hi)),
                rest * k
            );
            match scale {
                Some(s) => format!(
                    "{one}\ntop = shape {{\n  part base = cube(0.01)\n  part it = one() |> scale({s})\n}}"
                ),
                None => one,
            }
        };
        let node = if scale.is_some() { "it::j" } else { "j" };
        let own = if hinge { "angle" } else { "distance" };
        let (a, b) = (source("ratio", 1.0), source(own, whole));
        let (x, y) = (keys(&a, "", node), keys(&b, "", node));
        assert_eq!(x.len(), y.len(), "{a}\n{b}");
        assert!(x.len() > 10, "nothing moves\n{a}");
        for (u, v) in x.iter().zip(&y) {
            // A quaternion and its negative are one rotation.
            let sign = if u.iter().zip(v).map(|(p, q)| p * q).sum::<f64>() < 0.0 && hinge { -1.0 } else { 1.0 };
            let far = u.iter().zip(v).map(|(p, q)| (p - sign * q).abs()).fold(0.0, f64::max);
            assert!(far < 2e-6, "{far}: {u:?} and {v:?}\n{a}\n{b}");
        }
        if !hinge {
            let (from, to) = over.unwrap_or((lo, hi));
            let want = (to - from) * len * scale.unwrap_or(1.0);
            assert!((travel(&x) - want).abs() < 2e-6, "{} and not {want}\n{a}", travel(&x));
        }
    }
}
