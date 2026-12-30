//! The numbers of a link are the numbers of a full build.
//!
//! [`aitna_wasm::BuildSession::slider_link`] gives a program from the sliders to the
//! numbers that the viewport holds. Each case here takes the link of ONE build, writes its
//! numbers at random values into the snapshot of that build, and compares the result with
//! a NEW build at those values: every number and every text of each material, each
//! geometry key, the rest of each joint and the table of each channel. So a slider that
//! changes a thing outside its link fails too.
//!
//! CI runs three examples and 40 random programs. The run over every example is
//! `#[ignore]`d, because a debug build takes minutes for it:
//!
//! ```text
//! cargo test -p aitna-wasm --release --test slider_link -- --ignored
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;

use aitna_core::link::Program;
use aitna_wasm::BuildSession;
use serde_json::{json, Value};

/// SplitMix64.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// What the viewport reads of one build.
struct Built {
    asset: Value,
    scene: Value,
    tracks: Value,
}

fn built(s: &mut BuildSession) -> Option<Built> {
    let ir: Value = serde_json::from_str(&s.ir_wire().ok()?).unwrap();
    ir["asset"].as_object()?;
    let three = s.realize_three("rest", 64, "[]", true).ok()?;
    let tracks = serde_json::from_str(&s.channel_tracks(24).ok()?).unwrap();
    Some(Built {
        asset: ir["asset"].clone(),
        scene: serde_json::from_str(&three.manifest()).unwrap(),
        tracks,
    })
}

struct Linked {
    src: String,
    /// The option of each pick (`param x: Material in <a, b>`) that is not at its default.
    picks: BTreeMap<String, String>,
    base: Built,
    link: Value,
    refused: BTreeMap<String, String>,
}

fn linked(src: &str) -> Option<Linked> {
    linked_with(src, &[])
}

fn linked_with(src: &str, picks: &[(&str, &str)]) -> Option<Linked> {
    let picks: BTreeMap<String, String> =
        (picks.iter().map(|(k, v)| (k.to_string(), v.to_string()))).collect();
    let mut s = BuildSession::new(src, "a.aitna", &json!(picks).to_string(), "{}");
    let base = built(&mut s)?;
    while !s.link_step().is_empty() {}
    let v: Value = serde_json::from_str(&s.slider_link(true)).unwrap();
    let refused = (v["refused"].as_array().unwrap().iter())
        .map(|r| (r[0].as_str().unwrap().into(), r[1].as_str().unwrap().into()))
        .collect();
    Some(Linked {
        src: src.into(),
        picks,
        base,
        link: v["link"].clone(),
        refused,
    })
}

fn close(a: f64, b: f64, scale: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(scale)
}

/// The first difference of two values.
fn difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    let say = || Some(format!("{at}: {a} and {b}"));
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            // a colour or a uniform near 0 is equal below one level of a display
            let same = close(x.as_f64().unwrap(), y.as_f64().unwrap(), 1e-2);
            (!same).then(say).flatten()
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => (x.iter().zip(y).enumerate())
            .find_map(|(i, (x, y))| difference(x, y, &format!("{at}[{i}]"))),
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => x
            .iter()
            .find_map(|(k, x)| difference(x, &y[k], &format!("{at}.{k}"))),
        _ if a == b => None,
        _ => say(),
    }
}

impl Linked {
    fn sliders(&self) -> Vec<&str> {
        self.link["sliders"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }

    fn meta(&self, name: &str) -> (f64, [f64; 2]) {
        let m = &self.base.asset["params"][name];
        let own = m["value"].as_f64().or(m["default"].as_f64()).unwrap();
        (
            own,
            [
                m["domain"][0].as_f64().unwrap(),
                m["domain"][1].as_f64().unwrap(),
            ],
        )
    }

    /// Random values of some of the sliders.
    fn values(&self, rng: &mut Rng) -> BTreeMap<String, f64> {
        let all = self.sliders();
        let one = rng.below(all.len());
        let mut out = BTreeMap::new();
        for (i, name) in all.iter().enumerate() {
            if i == one || rng.below(2) == 0 {
                let [lo, hi] = self.meta(name).1;
                out.insert((*name).to_string(), lo + (hi - lo) * rng.unit());
            }
        }
        out
    }

    /// Compare the link at `values` with a new build. `Ok(false)` when the program holds
    /// no value there: the viewport then waits for the build.
    fn check(&self, values: &BTreeMap<String, f64>) -> Result<bool, String> {
        let program = Program::from_json(&self.link["program"]).expect("a program");
        let mut point: Vec<f64> = (program.params.iter())
            .map(|n| values.get(n).copied().unwrap_or_else(|| self.meta(n).0))
            .collect();
        let Some(out) = program.eval(&point) else {
            return Ok(false);
        };
        let give = |i: &Value| json!(out[i.as_u64().unwrap() as usize]);

        let mut all = json!(self.picks);
        let map = all.as_object_mut().expect("a map");
        map.extend(values.iter().map(|(k, v)| (k.clone(), json!(v))));
        let mut s = BuildSession::new(&self.src, "a.aitna", &all.to_string(), "{}");
        let want = built(&mut s).ok_or("the full build failed")?;

        let mut got = self.base.scene["materials"].clone();
        for (name, places) in self.link["materials"].as_object().unwrap() {
            for p in places["pbr"].as_array().unwrap() {
                let path = p[0].as_array().unwrap();
                let slot = path
                    .iter()
                    .fold(&mut got[name]["pbr"], |v, k| match k.as_u64() {
                        Some(i) => &mut v[i as usize],
                        None => &mut v[k.as_str().unwrap()],
                    });
                *slot = give(&p[1]);
            }
            for p in places["constants"].as_array().unwrap() {
                let at = |k: usize| p[k].as_u64().unwrap() as usize;
                got[name]["shader"]["constants"][at(0)][at(1)] = give(&p[2]);
            }
        }
        if let Some(d) = difference(&got, &want.scene["materials"], "materials") {
            return Err(d);
        }
        let still = |b: &Built| -> Value {
            (b.scene["parts"].as_array().unwrap().iter())
                .map(|p| json!([p["id"], p["geometry"]["key"], p["materials"]]))
                .collect()
        };
        if still(&self.base) != still(&want) {
            return Err("the meshes differ".into());
        }

        let ids: Vec<&str> = self.link["joints"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let list = |b: &Built| b.asset["joints"].as_array().unwrap().clone();
        for (own, full) in list(&self.base).iter().zip(&list(&want)) {
            let k = ids.iter().position(|id| own["id"] == *id);
            let rest = k.map_or(own["rest"].as_f64().unwrap(), |k| out[k]);
            if !close(rest, full["rest"].as_f64().unwrap(), 1.0) {
                return Err(format!(
                    "the rest of {}: {rest} and {}",
                    own["id"], full["rest"]
                ));
            }
        }
        // the motion of the parts with no joint, and the channels that need a build
        for key in ["parts", "rebuild"] {
            if let Some(d) = difference(&self.base.tracks[key], &want.tracks[key], key) {
                return Err(d);
            }
        }
        let empty = serde_json::Map::new();
        for (name, track) in want.tracks["channels"].as_object().unwrap_or(&empty) {
            let own = &self.base.tracks["channels"][name];
            let clock = program.params.iter().position(|p| p == name);
            for (i, x) in track["values"].as_array().unwrap().iter().enumerate() {
                let sample = clock.map(|c| {
                    let keep = std::mem::replace(&mut point[c], x.as_f64().unwrap());
                    let v = program.eval(&point);
                    point[c] = keep;
                    v
                });
                if sample == Some(None) {
                    return Ok(false);
                }
                for (id, full) in track["joints"].as_object().unwrap() {
                    let got = match (ids.iter().position(|j| j == id), &sample) {
                        (Some(k), Some(Some(v))) => v[k],
                        (Some(_), _) => return Err(format!("the table of {name} moves {id}")),
                        _ => own["joints"][id][i].as_f64().unwrap(),
                    };
                    if !close(got, full[i].as_f64().unwrap(), 1.0) {
                        return Err(format!("{id} at {name} = {x}: {got} and {}", full[i]));
                    }
                }
            }
        }
        Ok(true)
    }
}

/// An expression of three ratios. Some forms have no program.
fn expr(rng: &mut Rng, depth: usize) -> String {
    if depth == 0 || rng.below(6) == 0 {
        return match rng.below(5) {
            k @ 0..=2 => ["p", "q", "r"][k].into(),
            _ => format!("{}", (rng.unit() * 200.0).round() / 100.0),
        };
    }
    let mut e = || expr(rng, depth - 1);
    let (a, b) = (e(), e());
    match rng.below(14) {
        0 | 1 => format!("({a} + {b})"),
        2 => format!("({a} - {b})"),
        3 | 4 => format!("({a} * {b})"),
        5 => format!("({a} / (1.5 + {b} * {b}))"),
        6 => format!("min({a}, {b})"),
        7 => format!("max({a}, {b})"),
        8 => format!("abs({a})"),
        9 => format!("(-{a})"),
        10 => format!("sin(3 * {a})"),
        11 => format!("cos(2 * {a})"),
        12 => format!("sqrt(abs({a}))"),
        _ => format!("floor(4 * {a}) / 4"),
    }
}

fn program(rng: &mut Rng) -> String {
    let mut e = || {
        let depth = 1 + rng.below(3);
        expr(rng, depth)
    };
    // most colours stay in their interval
    let unit = |a: String| format!("(0.5 + 0.4 * sin({a}))");
    let size = if e().len() % 9 == 0 {
        unit(e())
    } else {
        "0.5".into()
    };
    format!(
        "thing = shape {{\n  param p: ratio in 0..1 = 0.3\n  param q: ratio in 0..1 = 0.6\n  \
         param r: ratio in 0..1 = 0.9\n  part base = cube((1, 1, 0.2))\n  \
         part arm = cube((0.1, 0.1, {size})) |> move((0, 0, 1))\n  \
         anchor rail = segment((0, 0, 0), (0, 0, 2))\n  \
         joint lift = slide arm to:rail -> s = {}\n  \
         finish base with: material(base_colour: ({}, {}, 0.5), metallic: 0.2, roughness: {})\n  \
         finish arm with: material(base_colour: ({}, 0.3, 0.2), metallic: 0, \
         roughness: smoothstep(pattern(noise, pitch: 0.05 + 0.1 * {}), 0.2 * {}, 0.95))\n}}\n",
        unit(e()),
        unit(e()),
        unit(e()),
        unit(e()),
        unit(e()),
        unit(e()),
        unit(e()),
    )
}

/// `(programs with a link, points where the link held)`.
fn random_programs(seed: u64, count: usize) -> (usize, usize) {
    let mut rng = Rng(seed);
    let (mut live, mut held) = (0, 0);
    for k in 0..count {
        let src = program(&mut rng);
        let l = linked(&src).unwrap_or_else(|| panic!("{seed}/{k} does not build:\n{src}"));
        if l.link.is_null() {
            continue;
        }
        live += 1;
        for _ in 0..3 {
            let values = l.values(&mut rng);
            match l.check(&values) {
                Ok(h) => held += usize::from(h),
                Err(e) => panic!("{seed}/{k} at {values:?}: {e}\n{src}"),
            }
        }
    }
    (live, held)
}

#[test]
fn a_random_program_gives_the_numbers_of_the_full_build() {
    let (live, held) = random_programs(1, 40);
    assert!(
        live >= 30 && held >= 80,
        "the test is empty: {live} programs, {held} points"
    );
}

fn example(name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../ide/src/examples")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn a_wrong_program_fails_the_comparison() {
    let src = "thing = shape {
      param p: ratio in 0..1 = 0.3
      param t: ratio in 0..1 = 0.1
      part base = cube((1, 1, 0.2))
      part arm = cube((0.1, 0.1, 0.5)) |> move((0, 0, 1))
      anchor rail = segment((0, 0, 0), (0, 0, 2))
      joint lift = slide arm to:rail -> s = 0.5 * p
      finish base with: material(base_colour: (0.2, p * p, 0.5), metallic: 0, roughness: 0.4)
    }";
    let l = linked(src).unwrap();
    let values = BTreeMap::from([("p".to_string(), 0.77)]);
    assert_eq!(l.check(&values), Ok(true));
    let steps = l.link["program"]["steps"].as_array().unwrap().len();
    let mut caught = 0;
    for k in 0..steps {
        let mut wrong = linked(src).unwrap();
        let step = &mut wrong.link["program"]["steps"][k];
        match step[0].as_str().unwrap() {
            "const" => step[1] = json!(step[1].as_f64().unwrap() * 1.00001 + 1e-5),
            "mul" => step[0] = json!("add"),
            _ => continue,
        }
        assert!(
            wrong.check(&values).is_err(),
            "step {k} is wrong and nobody saw it"
        );
        caught += 1;
    }
    assert!(caught >= 3, "{caught}");
    // a place that the link leaves out
    let mut short = linked(src).unwrap();
    short.link["materials"] = json!({});
    assert!(short.check(&values).is_err());
}

/// Each of these params reaches a thing that no program says, so the slider waits.
#[test]
fn what_a_program_cannot_say_refuses_the_slider() {
    let with = |body: &str| {
        format!(
            "thing = shape {{\n param p: ratio in 0.2..1 = 0.4\n param q: ratio in 0..1 = 0.5\n \
             part base = cube((1, 1, 0.2))\n {body}\n \
             finish base with: material(base_colour: (q, 0.5, 0.5), metallic: 0, roughness: 0.4)\n}}"
        )
    };
    for (what, body) in [
        ("a size", "part b = cube((p, 0.1, 0.1)) |> move((0, 0, 1))"),
        ("a place of a solid", "part b = cube((0.1, 0.1, 0.1)) |> move((0, p, 1))"),
        ("both, with a colour",
         "part b = cube((p, 0.1, 0.1)) |> move((0, 0, 1))\n finish b with: material(base_colour: (p, 0.5, 0.5), metallic: 0, roughness: 0.4)"),
        ("a random number",
         "part b = cube((0.1, 0.1, 0.1)) |> move((0, 0, 1))\n finish b with: material(base_colour: (hash(p), 0.5, 0.5), metallic: 0, roughness: 0.4)"),
        ("the number of copies",
         "part row = map(count: floor(1 + 3 * p)) of { k: index -> cube((0.1, 0.1, 0.1)) |> move((0.2 * k, 0, 1)) }"),
    ] {
        let src = with(body);
        let l = linked(&src).unwrap_or_else(|| panic!("{what} does not build"));
        assert!(l.refused.contains_key("p"), "{what}: {:?}", l.refused);
        assert_eq!(l.sliders(), ["q"], "{what}");
        assert_eq!(l.check(&BTreeMap::from([("q".to_string(), 0.9)])), Ok(true), "{what}");
    }
}

/// A channel can move a part that has no joint. A slider beside it stays right, and a
/// slider of that motion waits for the build.
#[test]
fn a_part_that_moves_with_no_joint_keeps_its_motion() {
    let src = "thing = shape {
      param hue: ratio in 0..1 = 0.3
      param far: distance in 0.1..1 = 0.5
      param t: ratio in 0..1 = 0
      part base = cube((1, 1, 0.2))
      part lid = cube((0.2, 0.2, 0.2)) |> move((far * t, 0, 1))
      finish base with: material(base_colour: (hue, 0.5, 0.5), metallic: 0, roughness: 0.4)
      animate t loop
    }";
    let l = linked(src).unwrap();
    assert!(l.base.tracks["parts"]["t"].is_object(), "{}", l.base.tracks);
    assert_eq!(l.sliders(), ["hue"]);
    assert!(l.refused.contains_key("far"));
    let values = BTreeMap::from([("hue".to_string(), 0.8)]);
    assert_eq!(l.check(&values), Ok(true));
}

/// A param of an instance has a domain of its own, and a value outside it is an error. So
/// the program stops at the edge of that domain, inside the domain of the slider.
#[test]
fn a_program_stops_at_the_domain_of_an_instance() {
    let src = "block = shape {
      param tone: ratio in 0.1..0.6 = 0.2
      param size: length = 1
      part base = cube((size, 1, 0.2))
      finish base with: material(base_colour: (tone, 0.5, 0.5), metallic: 0, roughness: 0.4)
    }
    thing = shape {
      param p: ratio in 0..1 = 0.4
      part a = block(tone: p)
    }";
    let l = linked(src).unwrap();
    assert_eq!(l.sliders(), ["p"], "{:?}", l.refused);
    let at = |v: f64| BTreeMap::from([("p".to_string(), v)]);
    for inside in [0.1, 0.35, 0.6] {
        assert_eq!(l.check(&at(inside)), Ok(true), "{inside}");
    }
    for outside in [0.0, 0.099, 0.601, 1.0] {
        assert_eq!(l.check(&at(outside)), Ok(false), "{outside}");
        let params = json!({ "p": outside }).to_string();
        let mut s = BuildSession::new(src, "a.aitna", &params, "{}");
        assert!(built(&mut s).is_none(), "the build accepts {outside}");
    }
}

/// The link of a build with another option is the link of that option: its colour, its form
/// and the travel of its joint. A pick itself is no slider.
#[test]
fn a_link_reads_the_option_of_each_pick() {
    let src = "dull = shape {
      param tone: ratio in 0..1 = 0.2
      part lid = cube((0.4, 0.4, 0.1))
      finish lid with: material(base_colour: (tone, 0.5, 0.5), metallic: 0, roughness: 0.9)
    }
    bright = shape {
      param tone: ratio in 0..1 = 0.2
      part lid = sphere(0.2)
      finish lid with: material(base_colour: (0.1, 0.9 * tone, 0.3), metallic: 1, roughness: 0.1 + 0.5 * tone)
    }
    navy = (0.05, 0.1, 0.35)
    sand = (0.8, 0.68, 0.45)
    thing = shape {
      param tone: ratio in 0..1 = 0.4
      param lift: ratio in 0..1 = 0.3
      param tint: Vec3 in <navy, sand> = navy
      param top: Shape in <dull(tone: tone), bright(tone: tone)> = dull(tone: tone)
      part base = cube((1, 1, 0.2))
      part cap = top |> move((0, 0, 0.6))
      part arm = cube((0.1, 0.1, 0.5)) |> move((0, 0, 1))
      anchor rail = segment((0, 0, 0), (0, 0, 2))
      joint slide_arm = slide arm to:rail -> s = 0.5 * lift
      finish base with: material(base_colour: tint * (0.2 + 0.7 * tone), metallic: 0, roughness: 0.4)
    }";
    let mut seen = std::collections::BTreeSet::new();
    for tint in ["navy", "sand"] {
        for top in ["dull(tone: tone)", "bright(tone: tone)"] {
            let l = linked_with(src, &[("tint", tint), ("top", top)]).expect("it builds");
            assert_eq!(
                l.sliders(),
                ["lift", "tone"],
                "{tint}, {top}: {:?}",
                l.refused
            );
            assert!(!l.refused.contains_key("tint") && !l.refused.contains_key("top"));
            for u in [0.0, 0.35, 0.9] {
                let at = BTreeMap::from([("tone".to_string(), u), ("lift".to_string(), 1.0 - u)]);
                assert_eq!(l.check(&at), Ok(true), "{tint}, {top}, {u}");
            }
            seen.insert(l.link["program"].to_string() + &l.link["materials"].to_string());
            // the link of another option is wrong, and the comparison sees it
            let mut wrong = linked_with(src, &[("tint", tint), ("top", top)]).unwrap();
            wrong.picks.insert(
                "tint".into(),
                if tint == "navy" { "sand" } else { "navy" }.into(),
            );
            let at = BTreeMap::from([("tone".to_string(), 0.5)]);
            assert!(wrong.check(&at).is_err());
        }
    }
    assert_eq!(seen.len(), 4, "each option has a program of its own");
}

/// Each option of each pick of two real models, beside the defaults of the other picks.
#[test]
#[ignore = "minutes: run it in release"]
fn every_option_of_the_examples_gives_the_numbers_of_the_full_build() {
    let cabinet = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/eval/programs/hall_cabinet.aitna");
    let sources = [
        (std::fs::read_to_string(cabinet).unwrap(), 0),
        (example("night_runner.aitna"), 4),
    ];
    let mut rng = Rng(5);
    for (src, points) in sources {
        let base = linked(&src).expect("it builds");
        let params = base.base.asset["params"].as_object().unwrap().clone();
        let picks = (params.iter()).filter(|(_, m)| m["default"].is_string());
        let mut options = 0;
        for (name, m) in picks {
            for o in m["options"].as_array().expect("the options") {
                let o = o.as_str().unwrap();
                let l = linked_with(&src, &[(name, o)]).unwrap_or_else(|| panic!("{name} = {o}"));
                options += 1;
                eprintln!("{name} = {o}: {:?}", l.sliders());
                assert_eq!(l.sliders().is_empty(), points == 0);
                for _ in 0..points {
                    let values = l.values(&mut rng);
                    if let Err(e) = l.check(&values) {
                        panic!("{name} = {o} at {values:?}: {e}");
                    }
                }
            }
        }
        assert!(options >= 10, "{options}");
    }
}

/// `points` builds at random values for each example. The result is the number of the
/// sliders with a program, and the number of the points where it held.
fn examples(names: &[String], seed: u64, points: usize) -> (usize, usize) {
    let mut rng = Rng(seed);
    let (mut sliders, mut held) = (0, 0);
    for name in names {
        let l = linked(&example(name)).unwrap_or_else(|| panic!("{name} does not build"));
        let live = l.sliders().len();
        sliders += live;
        for _ in 0..if live > 0 { points } else { 0 } {
            let values = l.values(&mut rng);
            match l.check(&values) {
                Ok(h) => held += usize::from(h),
                Err(e) => panic!("{name} at {values:?}: {e}"),
            }
        }
        eprintln!("{name}: {live} live, {held} points so far");
    }
    (sliders, held)
}

/// The law on three real models, in each run of CI: joints with a clock, materials with
/// patterns beside a clock, and one slider that feeds both.
#[test]
fn three_examples_give_the_numbers_of_the_full_build() {
    let names = ["stewart_platform", "iris_hatch", "solar_concentrator"];
    let names = names.map(|n| format!("{n}.aitna"));
    assert_eq!(examples(&names, 7, 2), (13, 6));
}

#[test]
#[ignore = "minutes: run it in release"]
fn every_example_gives_the_numbers_of_the_full_build() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ide/src/examples");
    let mut names: Vec<_> = (std::fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".aitna"))
        .collect();
    names.sort();
    let (sliders, held) = examples(&names, 11, 6);
    let (live, points) = random_programs(2, 600);
    eprintln!("{sliders} sliders of the examples; {live} random programs, {points} points");
    assert!(sliders >= 28, "{sliders} sliders are instant, and 28 were");
    assert!(held >= 40, "{held}");
}
