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
    let three = s.realize_three("preview", 64, "[]", true).ok()?;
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
    let v: Value = loop {
        while !s.link_step().is_empty() {}
        let v: Value = serde_json::from_str(&s.slider_link(true)).unwrap();
        if v["again"] != true {
            break v;
        }
    };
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

    /// The option of a pick in this build.
    fn option<'a>(&'a self, name: &str) -> &'a str {
        let own = self.base.asset["params"][name]["default"].as_str();
        self.picks
            .get(name)
            .map_or_else(|| own.expect("a pick"), String::as_str)
    }

    /// Random values of some of the sliders. A pick gets the name of an option.
    fn values(&self, rng: &mut Rng) -> BTreeMap<String, Value> {
        let all = self.sliders();
        let one = rng.below(all.len());
        let mut out = BTreeMap::new();
        for (i, name) in all.iter().enumerate() {
            if i == one || rng.below(2) == 0 {
                let m = &self.base.asset["params"][*name];
                let choices = m
                    .get("options")
                    .or(m.get("choice_labels").map(|_| &m["domain"]));
                let value = match choices {
                    Some(all) => all[rng.below(all.as_array().unwrap().len())].clone(),
                    None => {
                        let [lo, hi] = self.meta(name).1;
                        json!(lo + (hi - lo) * rng.unit())
                    }
                };
                out.insert((*name).to_string(), value);
            }
        }
        out
    }

    /// Compare the link at `values` with a new build. `Ok(false)` when the program holds
    /// no value there: the viewport then waits for the build.
    fn check<V: Clone + Into<Value>>(&self, values: &BTreeMap<String, V>) -> Result<bool, String> {
        let values: BTreeMap<String, Value> =
            (values.iter().map(|(k, v)| (k.clone(), v.clone().into()))).collect();
        let program = Program::from_json(&self.link["program"]).expect("a program");
        let mut point: Vec<f64> = (program.params.iter())
            .map(|n| match n.split_once('.') {
                Some((pick, c)) => {
                    let option = values
                        .get(pick)
                        .map_or(self.option(pick), |v| v.as_str().unwrap());
                    self.link["picks"][pick][option][c.parse::<usize>().unwrap()]
                        .as_f64()
                        .unwrap()
                }
                None => values
                    .get(n)
                    .map_or_else(|| self.meta(n).0, |v| v.as_f64().unwrap()),
            })
            .collect();
        let Some(out) = program.eval(&point) else {
            return Ok(false);
        };
        let give = |i: &Value| json!(out[i.as_u64().unwrap() as usize]);

        let mut all = json!(self.picks);
        let map = all.as_object_mut().expect("a map");
        map.extend(values.clone());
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
            for p in places["marks"].as_array().unwrap() {
                let at = |k: usize| p[k].as_u64().unwrap() as usize;
                got[name]["marks"]["rows"][at(0)][at(1)] = give(&p[2]);
            }
        }
        if let Some(d) = difference(&got, &want.scene["materials"], "materials") {
            return Err(d);
        }
        let rasters = |b: &Built| -> Vec<Value> {
            let all = b.scene["textures"].as_array().unwrap();
            all.iter().map(|t| t["key"].clone()).collect()
        };
        if rasters(&self.base) != rasters(&want) {
            return Err("the rasters differ".into());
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
fn random_programs(seed: u64, count: usize, picks: bool) -> (usize, usize) {
    let mut rng = Rng(seed);
    let (mut live, mut held) = (0, 0);
    for k in 0..count {
        let mut src = program(&mut rng);
        if picks {
            src = with_picks(&src);
        }
        let l = linked(&src).unwrap_or_else(|| panic!("{seed}/{k} does not build:\n{src}"));
        if l.link.is_null() {
            continue;
        }
        live += usize::from(!picks || l.sliders().contains(&"tint"));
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
    let (live, held) = random_programs(1, 40, false);
    assert!(
        live >= 30 && held >= 80,
        "the test is empty: {live} programs, {held} points"
    );
}

/// A random program in which `r` picks a number, and a colour and a joint read a picked `Vec3`.
fn with_picks(src: &str) -> String {
    let changes = [
        (
            "param r: ratio in 0..1 = 0.9",
            "param r: ratio in <low, high, 0.5> = high\n  \
          param tint: Vec3 in <navy, sand, rust> = sand",
        ),
        ("base_colour: (", "base_colour: 0.5 * tint + 0.5 * ("),
        ("-> s = ", "-> s = 0.2 * tint.y + "),
    ];
    let named = "low = 0.2\nhigh = 0.85\nnavy = (0.05, 0.1, 0.35)\nsand = (0.8, 0.68, 0.35)\nrust = 0.5 * sand\n";
    let new = changes
        .iter()
        .fold(src.to_string(), |s, (a, b)| s.replace(a, b));
    named.to_string() + &new
}

#[test]
fn a_random_program_with_picks_gives_the_numbers_of_the_full_build() {
    let (live, held) = random_programs(3, 40, true);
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
        ("the length of a path",
         "part b = cube((0.1, 0.1, 0.1)) |> move((0, 0, 1))\n finish b with: material(base_colour: (0.2 * length(arc((0, 0, 0), p, 0, pi)), 0.5, 0.5), metallic: 0, roughness: 0.4)"),
        ("the alpha of a decal that shows nothing now",
         "surface m = quad(0.3, 0.3) on (planar(normal: (0, 0, 1)) on base) @ center\n finish m with: material(base_colour: (1, 0, 0), alpha: max(0, p - 0.5))"),
        ("the wear of a decal",
         "surface m = quad(0.3, 0.3) on (planar(normal: (0, 0, 1)) on base) @ center\n finish m with: material(base_colour: (1, 0, 0), alpha: smoothstep(pattern(noise, pitch: 0.2, frame: frame(normal: (0, 0, 1))), 0.4, 0.4 + p))"),
    ] {
        let src = with(body);
        let l = linked(&src).unwrap_or_else(|| panic!("{what} does not build"));
        assert!(l.refused.contains_key("p"), "{what}: {:?}", l.refused);
        assert_eq!(l.sliders(), ["q"], "{what}: {:?}", l.refused);
        assert_eq!(l.check(&BTreeMap::from([("q".to_string(), 0.9)])), Ok(true), "{what}");
    }
}

/// The viewport holds each channel below a decal as a number, and the decal is a mask.
#[test]
fn each_channel_below_a_decal_is_instant() {
    let l = linked(
        "thing = shape {\n param p: ratio in 0.2..1 = 0.4\n param q: ratio in 0..1 = 0.5\n \
         part base = cube((1, 1, 0.2))\n \
         surface m = quad(0.3, 0.3) on (planar(normal: (0, 0, 1)) on base) @ center\n \
         finish m with: material(base_colour: (1, 0, 0), roughness: 0.4)\n \
         finish base with: material(base_colour: (q, 0.5, 0.5), metallic: 0, roughness: p)\n}",
    )
    .expect("it builds");
    assert_eq!(l.sliders(), ["p", "q"], "{:?}", l.refused);
    let at = BTreeMap::from([("q".to_string(), 0.9), ("p".into(), 0.8)]);
    assert_eq!(l.check(&at), Ok(true));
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

/// A pick of a shape is no slider, and each of its options has a program of its own. A pick
/// of a colour is a slider, and the program of one option gives the numbers of the other.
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
                ["lift", "tone", "tint"],
                "{tint}, {top}: {:?}",
                l.refused
            );
            assert!(!l.refused.contains_key("top"));
            for u in [0.0, 0.35, 0.9] {
                let at = BTreeMap::from([("tone".to_string(), u), ("lift".to_string(), 1.0 - u)]);
                assert_eq!(l.check(&at), Ok(true), "{tint}, {top}, {u}");
            }
            seen.insert(l.link["program"].to_string() + &l.link["materials"].to_string());
            let other = if tint == "navy" { "sand" } else { "navy" };
            let at = BTreeMap::from([
                ("tone".to_string(), json!(0.5)),
                ("tint".into(), json!(other)),
            ]);
            assert_eq!(l.check(&at), Ok(true));
            // the link of another shape is wrong, and the comparison sees it
            let mut wrong = linked_with(src, &[("tint", tint), ("top", top)]).unwrap();
            let other = if top.starts_with("dull") {
                "bright"
            } else {
                "dull"
            };
            wrong
                .picks
                .insert("top".into(), format!("{other}(tone: tone)"));
            assert!(wrong.check(&at).is_err());
        }
    }
    assert_eq!(
        seen.len(),
        2,
        "each shape has a program of its own, and the colours have one"
    );
}

const COLOURS: &str = "navy = (0.05, 0.1, 0.35)\nsand = (0.8, 0.68, 0.45)\n";

/// A picked colour that decides more than the numbers of a link waits for its build, and the
/// other sliders of the shape stay.
#[test]
fn a_pick_that_decides_a_form_is_refused() {
    for (what, body) in [
        ("a size", "part b = cube((tint.x, 0.1, 0.1)) |> move((0, 0, 1))"),
        ("a place", "part b = cube((0.1, 0.1, 0.1)) |> move(tint + (0, 0, 1))"),
        ("a condition", "part b = cube((0.1 + 0.1 * (tint.x > 0.5), 0.1, 0.1)) |> move((0, 0, 1))"),
        ("a shape that knows another option",
         "part b = knob(tint: tint) |> move((0, 0, 1))"),
        ("an option that reads a param",
         "param paint: Vec3 in <warm, sand> = warm\n let warm: Vec3 = (q, 0.2, 0.1)\n part b = cube((0.1, 0.1, 0.1)) |> move((0, 0, 1))\n \
          finish b with: material(base_colour: paint, metallic: 0, roughness: 0.4)"),
    ] {
        let src = format!(
            "{COLOURS}knob = shape {{\n param tint: Vec3 in <navy, (0, 1, 0)> = navy\n part k = sphere(0.1)\n \
             finish k with: material(base_colour: tint, metallic: 0, roughness: 0.4)\n}}\n\
             thing = shape {{\n param q: ratio in 0..1 = 0.5\n param tint: Vec3 in <navy, sand> = navy\n \
             part base = cube((1, 1, 0.2))\n {body}\n \
             finish base with: material(base_colour: q * tint, metallic: 0, roughness: 0.4)\n}}"
        );
        let l = linked(&src).unwrap_or_else(|| panic!("{what} does not build"));
        let (name, live) = if body.contains("param paint") { ("paint", vec!["q", "tint"]) } else { ("tint", vec!["q"]) };
        assert!(l.refused.contains_key(name), "{what}: {:?}", l.refused);
        assert_eq!(l.sliders(), live, "{what}: {:?}", l.refused);
        assert_eq!(l.check(&BTreeMap::from([("q".to_string(), 0.9)])), Ok(true), "{what}");
    }
}

/// An option can give a material another form: here the light goes on. The pick
/// waits for its build then, and it takes no other slider with it.
#[test]
fn a_pick_that_changes_a_shader_leaves_the_other_sliders() {
    let src = format!(
        "{COLOURS}thing = shape {{
      param tone: ratio in 0..1 = 0.4
      param tint: Vec3 in <navy, sand> = navy
      param style: index in <0, 1, 2> = 0
      fn is(a: Scalar): Scalar = max(0, 1 - abs(style - a))
      part base = cube((1, 1, 0.2))
      part lid = cube((1, 1, 0.2)) |> move((0, 0, 1))
      finish base with: material(base_colour: (tone, 0.2, 0.1), metallic: 0,
        roughness: 0.5, emission: (1, 1, 1), emission_strength: is(1) + 0.5 * is(2))
      finish lid with: material(base_colour: tint, metallic: 0, roughness: 0.4)
    }}"
    );
    let l = linked(&src).unwrap();
    assert_eq!(l.sliders(), ["tone", "tint"], "{:?}", l.refused);
    assert!(l.refused.contains_key("style"));
    let at = BTreeMap::from([
        ("tone".to_string(), json!(0.9)),
        ("tint".into(), json!("sand")),
    ]);
    assert_eq!(l.check(&at), Ok(true));
}

/// A picked colour goes through the instances that know the same options, as in
/// `inlaid_table`, and a copy with the same colour by name keeps it.
#[test]
fn a_picked_colour_goes_through_an_instance() {
    let src = format!(
        "{COLOURS}inner = shape {{
      param wood: Vec3 in <sand, navy> = sand
      param soft: ratio in 0..1 = 0.5
      part p = cube((0.2, 0.2, 0.2))
      finish p with: material(base_colour: 1.2 * wood + (0.1, 0, 0), metallic: 0, roughness: soft)
    }}
    outer = shape {{
      param wood: Vec3 in <navy, sand> = navy
      part a = inner(wood: wood)
    }}
    thing = shape {{
      param tint: Vec3 in <navy, sand> = navy
      param gloss: ratio in <0.2, 0.9, 0.4> = 0.9
      part a = outer(wood: tint)
      part b = inner(wood: navy, soft: gloss) |> move((1, 0, 0))
      part c = inner(wood: tint, soft: gloss * tint.x) |> move((2, 0, 0))
    }}"
    );
    for option in ["navy", "sand"] {
        let l = linked_with(&src, &[("tint", option)]).unwrap();
        assert_eq!(l.sliders(), ["gloss", "tint"], "{:?}", l.refused);
        for (tint, gloss) in [("navy", 0.2), ("sand", 0.4), ("sand", 0.9)] {
            let at = BTreeMap::from([
                ("tint".to_string(), json!(tint)),
                ("gloss".into(), json!(gloss)),
            ]);
            assert_eq!(l.check(&at), Ok(true), "{option} to {tint}, {gloss}");
        }
    }
}

/// A slider that decides a number of copies has a program while that number stays.
#[test]
fn a_program_stops_where_a_count_changes() {
    let src = "thing = shape {
      param p: ratio in 0.2..1 = 0.5
      part base = cube((1, 1, 0.2))
      part row = map(count: floor(1 + 3 * p)) of { k: index -> cube((0.1, 0.1, 0.1)) |> move((0.2 * k, 0, 1)) }
      finish base with: material(base_colour: (p, 0.5, 0.5), metallic: 0, roughness: 0.4)
    }";
    let l = linked(src).unwrap();
    assert_eq!(l.sliders(), ["p"], "{:?}", l.refused);
    for (v, holds) in [
        (0.2, false),
        (0.33, false),
        (0.34, true),
        (0.66, true),
        (0.67, false),
        (1.0, false),
    ] {
        let at = BTreeMap::from([("p".to_string(), v)]);
        assert_eq!(l.check(&at), Ok(holds), "{v}");
    }
}

/// The pattern of the strike craft: an index picks the colours of a paint, also inside a wear
/// pattern and through an instance that knows the same choices. A second index picks how worn
/// the paint is, and it gives the worn part no copies on a fresh model.
const LIVERY: &str = "fn is(a: Scalar, k: Scalar): Scalar = max(0, 1 - abs(a - k))
    fn hull_of(k: Scalar): Vec = is(k, 0) * (0.7, 0.66, 0.56) + is(k, 1) * (0.02, 0.2, 0.21) + is(k, 2) * (0.8, 0.36, 0.01)
    fn worn(k: Scalar, paint: Vec): Texture = mix(paint, is(k, 1) * (0.24, 0.24, 0.235) + is(k, 2) * (0.17, 0.05, 0.02) + is(k, 3) * (0.12, 0.07, 0.04),
      mask: (is(k, 1) * 0.3 + is(k, 2) * 0.55 + is(k, 3) * 0.6) * smoothstep(pattern(noise, pitch: 0.2) + 0.6 * pattern(wave, pitch: 0.5), 0.6, 0.9))
    wing = shape {
      param livery: index in <0, 1, 2> = 0
      param condition: index in <0, 1, 2, 3> = 0
      part coat = cube((1, 1, 0.2))
      part aged = map(count: min(condition, 1)) of { k: index -> cube((1, 1, 0.2)) |> move((0, 0, 1)) }
      finish coat with: material(base_colour: 0.9 * hull_of(livery), metallic: 0, roughness: 0.4)
      finish aged with: material(base_colour: worn(condition, hull_of(livery)), metallic: 0, roughness: 0.6)
    }
    thing = shape {
      param tone: ratio in 0..1 = 0.4
      param livery: index in <0, 1, 2> = 0
      param condition: index in <0, 1, 2, 3> = CONDITION
      part lamp = sphere(0.2) |> move((0, 0, 3))
      part a = wing(livery: livery, condition: condition)
      part b = wing(livery: 1, condition: condition) |> move((2, 0, 0))
      finish lamp with: material(base_colour: (tone, 0.2, 0.1), metallic: 0, roughness: 0.5)
    }";

#[test]
fn a_livery_goes_through_an_instance_and_a_wear_pattern() {
    for own in 0..4 {
        let l = linked(&LIVERY.replace("CONDITION", &own.to_string())).unwrap();
        // a fresh model has no worn part, so each other condition adds one
        let live: &[&str] = if own == 0 {
            &["tone", "livery"]
        } else {
            &["tone", "condition", "livery"]
        };
        assert_eq!(l.sliders(), live, "{own}: {:?}", l.refused);
        for livery in 0..3 {
            for condition in 0..4 {
                if own == 0 && condition != 0 {
                    continue;
                }
                let at = BTreeMap::from([
                    ("livery".to_string(), f64::from(livery)),
                    ("condition".into(), f64::from(condition)),
                    ("tone".into(), 0.8),
                ]);
                let holds = (own == 0) == (condition == 0);
                assert_eq!(l.check(&at), Ok(holds), "{own}: {livery}, {condition}");
            }
        }
    }
}

/// A worn wing with an emblem of two colours below a bar, and a triangle that glows. The
/// choice `livery` tints each of them, and `squadron` picks the emblem.
const MARKED: &str = "fn is(a: Scalar, k: Scalar): Scalar = max(0, 1 - abs(a - k))
    fn coat(k: Scalar): Vec = is(k, 0) * (0.7, 0.66, 0.56) + is(k, 1) * (0.02, 0.2, 0.21) + is(k, 2) * (0.8, 0.36, 0.01)
    fn ink(k: Scalar): Vec = is(k, 0) * (0.5, 0.02, 0.03) + is(k, 1) * (0.9, 0.9, 0.85) + is(k, 2) * (0.03, 0.03, 0.04)
    let badge: Vec3 = (0.95, 0.72, 0.06)
    let mint: Vec3 = (0.1, 0.6, 0.4)
    thing = shape {
      param livery: index in <0, 1, 2> = 0
      param squadron: Vec3 in <badge, mint> = badge
      param gloss: ratio in 0..1 = 0.4
      part wing = cube((2, 1, 0.2))
      surface top = planar(normal: (0, 0, 1)) on wing
      surface plate = (disc(0.3) on top) @ (40%, 50%)
      surface star = (disc(0.18) on top) @ (45%, 50%)
      surface bar = (quad(0.5, 0.08) on top) @ (40%, 50%)
      surface tag = (ngon(3, 0.15) on top) @ (75%, 50%)
      finish wing with: HOST
      finish plate with: material(base_colour: ink(livery), metallic: 0, roughness: gloss)
      finish star with: material(base_colour: squadron, metallic: 0.2, roughness: 0.3)
      finish bar with: material(base_colour: 0.5 * coat(livery), metallic: 0, roughness: 0.5)
      finish tag with: material(base_colour: ink(livery), metallic: 0, roughness: 0.5, emission: squadron, emission_strength: 0.5)
    }";

/// The host is a number, a pattern that the viewport draws, and one with bumps. The colour of
/// each mark is a slider on all of them, and so is the look of the host.
#[test]
fn the_marks_and_their_host_are_sliders() {
    let worn = "mix(coat(livery), (0.2, 0.2, 0.2), mask: 0.8 * smoothstep(pattern(noise, pitch: 0.2), 0.5, 0.8))";
    for (host, shader) in [
        ("material(base_colour: coat(livery), metallic: 0.1, roughness: gloss)".to_string(), false),
        (format!("material(base_colour: {worn}, metallic: 0, roughness: gloss)"), true),
        (format!("material(base_colour: {worn}, metallic: 0, roughness: 0.6, normal: texture(pattern: noise, scale: 8))"), true),
    ] {
        let l = linked(&MARKED.replace("HOST", &host)).unwrap();
        assert_eq!(l.sliders(), ["gloss", "livery", "squadron"], "{host}: {:?}", l.refused);
        let materials = l.base.scene["materials"].as_object().unwrap();
        let marked: Vec<&Value> = materials.values().filter(|m| m.get("marks").is_some()).collect();
        let [m] = marked[..] else { panic!("{host}: one slot has decals") };
        // two rows for each of four materials: the masks need two textures
        assert_eq!(m["marks"]["rows"].as_array().unwrap().len(), 8, "{host}");
        assert_eq!(m["marks"]["masks"].as_array().unwrap().len(), 2, "{host}");
        assert_eq!(m.get("shader").is_some(), shader, "{host}");
        assert!(m["pbr"]["pbrMetallicRoughness"].get("baseColorTexture").is_none(), "{host}");
        for livery in 0..3 {
            for (squadron, gloss) in [("badge", 0.9), ("mint", 0.1)] {
                let at = BTreeMap::from([
                    ("livery".to_string(), json!(livery)),
                    ("squadron".into(), json!(squadron)),
                    ("gloss".into(), json!(gloss)),
                ]);
                assert_eq!(l.check(&at), Ok(true), "{host}: {at:?}");
            }
        }
    }
}

/// A mark on a round host and a mark with the wear of its host are masks too.
#[test]
fn a_mark_on_a_ball_and_a_worn_mark_are_masks() {
    for (host, face) in [
        ("sphere(0.3)", "spherical"),
        ("cone(0.3, 0.5)", "conical(axis: (0, 0, 1))"),
        ("sweep(disc(0.06)) along arc((0, 0, 0), 0.3, 0, 1.6)", "tubular"),
    ] {
        let l = linked(&format!(
            "{COLOURS}let wear: Texture = smoothstep(pattern(noise, pitch: 0.05, frame: frame(normal: (0, 0, 1))), 0.4, 0.6)
            thing = shape {{
              param q: ratio in 0.3..0.7 = 0.5
              param tint: Vec3 in <navy, sand> = navy
              part body = {host}
              part plain = cube((0.1, 0.1, 0.1)) |> move((1, 0, 0))
              surface skin = {face} on body
              surface plate = quad(0.06, 0.04) on skin @ (30%, 50%)
              finish [body, plain] with: material(base_colour: mix(tint, (0.2, 0.2, 0.2), mask: wear), metallic: 0, roughness: q)
              finish plate with: material(base_colour: (q, 0, 0), metallic: 0, roughness: 0.5, alpha: 1 - wear)
            }}"
        ))
        .unwrap();
        assert_eq!(l.sliders(), ["q", "tint"], "{host}: {:?}", l.refused);
        let at = BTreeMap::from([("q".to_string(), json!(0.6)), ("tint".into(), json!("sand"))]);
        assert_eq!(l.check(&at), Ok(true), "{host}");
        let marked = l.base.scene["materials"].as_object().unwrap().values().filter(|m| m.get("marks").is_some());
        assert_eq!(marked.count(), 1, "{host}");
    }
}

/// What a mask cannot say waits for the build: the place of a mark, and a colour in the texture
/// of a mark. The colour of its host stays a slider.
#[test]
fn a_mark_that_needs_a_new_raster_is_refused() {
    for (what, place, look) in [
        ("a place", "(q * 100%, 50%)", "material(base_colour: (1, 0, 0), metallic: 0, roughness: 0.5)"),
        ("a texture", "(50%, 50%)",
         "material(base_colour: texture(pattern: checker, scale: 8, colours: [(q, 0, 0), (1, 1, 1)]), metallic: 0, roughness: 0.5)"),
    ] {
        let l = linked(&format!(
            "{COLOURS}thing = shape {{
              param q: ratio in 0.3..0.7 = 0.5
              param tint: Vec3 in <navy, sand> = navy
              part wing = cube((2, 1, 0.2))
              surface top = planar(normal: (0, 0, 1)) on wing
              surface plate = (disc(0.2) on top) @ {place}
              finish wing with: material(base_colour: tint, metallic: 0, roughness: 0.5)
              finish plate with: {look}
            }}"
        ))
        .unwrap();
        assert_eq!(l.sliders(), ["tint"], "{what}: {:?}", l.refused);
        assert!(l.refused.contains_key("q"), "{what}");
    }
}

/// The real craft with `condition` at `own`.
fn strike_craft(own: u32) -> Linked {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/strike_craft.aitna");
    let src = std::fs::read_to_string(path).unwrap();
    let default = "param condition: index in <0, 1, 2, 3> = 0\n  # the badge";
    assert!(src.contains(default));
    linked(&src.replace(default, &default.replace("= 0", &format!("= {own}")))).expect("it builds")
}

/// Each livery of the real craft in each condition.
#[test]
#[ignore = "minutes: run it in release"]
fn the_livery_of_the_strike_craft_is_instant() {
    for own in 0..4 {
        let l = strike_craft(own);
        assert!(l.sliders().contains(&"livery"), "{own}: {:?}", l.refused);
        for livery in 0..5 {
            let at = BTreeMap::from([("livery".to_string(), f64::from(livery))]);
            assert_eq!(l.check(&at), Ok(true), "{own}: {at:?}");
        }
    }
}

/// Each condition of a worn craft, with a livery. A fresh one has other parts, so there it waits.
#[test]
#[ignore = "minutes: run it in release"]
fn the_condition_of_a_worn_strike_craft_is_instant() {
    for own in 0..4 {
        let l = strike_craft(own);
        assert_eq!(l.sliders().contains(&"condition"), own > 0, "{own}: {:?}", l.refused);
        for livery in (0..5).filter(|_| own > 0) {
            let at = BTreeMap::from([
                ("livery".to_string(), f64::from(livery)),
                ("condition".into(), f64::from(1 + livery % 3)),
            ]);
            assert_eq!(l.check(&at), Ok(true), "{own}: {at:?}");
        }
    }
}

/// Wear of weight 0 is a texture of one value, so its paint is a number: alone, in a product, and below a mark.
#[test]
fn a_texture_of_one_value_is_a_number() {
    let l = linked(&format!(
        "{COLOURS}let wear: Texture = smoothstep(pattern(noise, pitch: 0.05), 0.4, 0.6)
        thing = shape {{
          param tint: Vec3 in <navy, sand> = navy
          let worn: Texture = mix(tint, (0.1, 0.1, 0.1), mask: 0 * wear)
          part a = cube((0.5, 0.5, 0.1))
          part b = cube((0.5, 0.5, 0.1)) |> move((1, 0, 0))
          surface m = quad(0.2, 0.1) on (planar(normal: (0, 0, 1)) on b) @ center
          finish a with: material(base_colour: worn, metallic: 0, roughness: 0.5)
          finish b with: material(base_colour: 0.72 * worn, metallic: 0, roughness: 0.5)
          finish m with: material(base_colour: 0.5 * tint, metallic: 0, roughness: 0.5)
        }}"
    ))
    .unwrap();
    assert_eq!(l.sliders(), ["tint"], "{:?}", l.refused);
    assert_eq!(l.check(&BTreeMap::from([("tint".to_string(), json!("sand"))])), Ok(true));
}

/// The colour of the inlay is a slider of the real table, at each option of it.
#[test]
#[ignore = "a minute: run it in release"]
fn the_wood_of_the_inlaid_table_is_instant() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/inlaid_table.aitna");
    let l = linked(&std::fs::read_to_string(path).unwrap()).expect("it builds");
    assert_eq!(l.sliders(), ["lift", "inlay"], "{:?}", l.refused);
    let options = l.link["picks"]["inlay"].as_object().unwrap().clone();
    assert_eq!(options.len(), 5);
    for option in options.keys() {
        for lift in [0.0, 0.017, 0.03] {
            let at = BTreeMap::from([
                ("inlay".to_string(), json!(option)),
                ("lift".into(), json!(lift)),
            ]);
            assert_eq!(l.check(&at), Ok(true), "{option}, {lift}");
        }
    }
}

/// The paint of the crate lies below a stencil, and it is a slider. The file of the pieces names
/// its materials as the link does, and at each option it has the numbers of the link: so the
/// name is the key by which the viewport paints the pieces (`ide/shared/explosion.js`).
#[test]
fn the_paint_of_the_crate_is_instant_on_its_pieces_too() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ide/site/small/crate.aitna");
    let src = std::fs::read_to_string(path).unwrap();
    let l = linked(&src).expect("it builds");
    assert_eq!(l.sliders(), ["paint"], "{:?}", l.refused);
    let program = Program::from_json(&l.link["program"]).unwrap();
    let painted = l.link["materials"].as_object().unwrap();
    assert_eq!(painted.len(), 2, "the walls and the stencil: {painted:?}");
    for (option, colour) in l.link["picks"]["paint"].as_object().unwrap() {
        let at = BTreeMap::from([("paint".to_string(), json!(option))]);
        assert_eq!(l.check(&at), Ok(true), "{option}");

        let rgb: Vec<f64> = (colour
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap()))
        .collect();
        let out = program.eval(&rgb).unwrap();
        let glb = aitna_wasm::pieces_glb_native(
            &src,
            "crate.aitna",
            &json!(at).to_string(),
            None,
            &Default::default(),
            aitna_wasm::Decals::Baked,
        );
        let glb = glb.unwrap().expect("pieces");
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        for (name, rec) in painted {
            let mut same =
                (doc["materials"].as_array().unwrap().iter()).filter(|m| m["name"] == **name);
            let m = same
                .next()
                .unwrap_or_else(|| panic!("no {name} in the pieces"));
            assert!(same.next().is_none(), "two materials with the name {name}");
            if !m["pbrMetallicRoughness"]["baseColorTexture"].is_null() {
                continue; // the raster of the file holds the paint and the stencil
            }
            for place in rec["pbr"].as_array().unwrap() {
                let have = (place[0].as_array().unwrap().iter()).fold(m, |v, k| match k.as_u64() {
                    Some(i) => &v[i as usize],
                    None => &v[k.as_str().unwrap()],
                });
                let want = out[place[1].as_u64().unwrap() as usize];
                assert!(
                    close(have.as_f64().unwrap(), want, 1e-9),
                    "{option}, {name}: {place}"
                );
            }
        }
    }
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
                let live: &[&str] = if points == 0 {
                    &["colour"]
                } else {
                    &["accent_hue", "neon_power", "paint_hue"]
                };
                assert_eq!(l.sliders(), live);
                for _ in 0..points.max(1) {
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

/// The law on one small machine, in each run of CI: joints with a clock, a material with a
/// pattern beside a clock, a pick of a colour, and one slider that feeds a joint and a material.
#[test]
fn a_small_machine_gives_the_numbers_of_the_full_build() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/eval/programs/mechanism_probe.aitna");
    let l = linked(&std::fs::read_to_string(path).unwrap()).expect("it builds");
    assert_eq!(l.sliders(), ["grime", "lift", "power", "tint"], "{:?}", l.refused);
    let mut rng = Rng(7);
    for _ in 0..8 {
        let values = l.values(&mut rng);
        assert_eq!(l.check(&values), Ok(true), "{values:?}");
    }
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
    let (live, points) = random_programs(2, 600, false);
    let (picked, more) = random_programs(4, 600, true);
    eprintln!("{sliders} sliders of the examples; {live} random programs, {points} points");
    eprintln!("{picked} random programs with a pick that is instant, {more} points");
    assert!(sliders >= 28, "{sliders} sliders are instant, and 28 were");
    assert!(held >= 40, "{held}");
}
