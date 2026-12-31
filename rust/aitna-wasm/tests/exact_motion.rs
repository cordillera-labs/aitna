//! The joints of a live view follow the exact motion, and not lines between samples.
//!
//! The tracks envelope holds each DOF as a program of the channels
//! ([`aitna_core::anim::Curves`]). These tests evaluate it at phases that no table holds,
//! and compare each DOF with a NEW build whose params hold that value of the channel.

use std::path::PathBuf;

use aitna_core::link::Program;
use aitna_wasm::BuildSession;
use serde_json::{json, Value};

struct Shown {
    src: String,
    asset: Value,
    tracks: Value,
}

fn open(src: &str, params: &Value) -> BuildSession {
    BuildSession::new(src, "a.aitna", &params.to_string(), "{}")
}

fn shown(src: &str) -> Shown {
    let mut s = open(src, &json!({}));
    let ir: Value = serde_json::from_str(&s.ir_wire().ok().unwrap()).unwrap();
    while !s.motion_step().is_empty() {}
    let tracks: Value = serde_json::from_str(&s.channel_tracks(24).ok().unwrap()).unwrap();
    let alone = aitna_wasm::channel_tracks(src, "a.aitna", "{}", "{}", 24).ok().unwrap();
    let alone: Value = serde_json::from_str(&alone).unwrap();
    assert_eq!(alone["curves"], tracks["curves"], "the one-call form");
    Shown { src: src.into(), asset: ir["asset"].clone(), tracks }
}

impl Shown {
    /// Each joint that a channel moves, and those with a function.
    fn joints(&self) -> (usize, usize) {
        let mut all: Vec<&str> = (self.asset["drivers"].as_object().into_iter().flatten())
            .filter(|(c, _)| self.tracks["channels"].get(c.as_str()).is_some())
            .flat_map(|(_, js)| js.as_array().unwrap())
            .filter_map(Value::as_str)
            .collect();
        all.sort();
        all.dedup();
        (all.len(), self.tracks["curves"]["joints"].as_array().map_or(0, Vec::len))
    }

    /// The greatest error of the functions and of the tables at `phases` of each channel.
    fn errors(&self, phases: &[f64]) -> (f64, f64) {
        let (mut exact, mut table) = (0f64, 0f64);
        let Some(program) = Program::from_json(&self.tracks["curves"]["program"]) else {
            return (0.0, 0.0);
        };
        let ids = self.tracks["curves"]["joints"].as_array().unwrap();
        for (channel, track) in self.tracks["channels"].as_object().unwrap() {
            let values: Vec<f64> =
                track["values"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            for u in phases {
                let v = values[0] + (values[values.len() - 1] - values[0]) * u;
                let mut s = open(&self.src, &json!({ channel: v }));
                let ir: Value = serde_json::from_str(&s.ir_wire().ok().unwrap()).unwrap();
                let Some(joints) = ir["asset"]["joints"].as_array() else { continue };
                let rest = |name: &String| {
                    let m = &self.asset["params"][name];
                    m["value"].as_f64().or(m["default"].as_f64()).unwrap()
                };
                let at: Vec<f64> = (program.params.iter())
                    .map(|n| if n == channel { v } else { rest(n) })
                    .collect();
                let out = program.eval(&at).expect("a pose");
                let k = values.partition_point(|x| *x < v).clamp(1, values.len() - 1);
                let f = (v - values[k - 1]) / (values[k] - values[k - 1]);
                for (i, id) in ids.iter().enumerate() {
                    let want = joints.iter().find(|j| j["id"] == *id).unwrap()["rest"].as_f64().unwrap();
                    exact = exact.max((out[i] - want).abs());
                }
                // the way between two samples of a player with no function
                for (id, row) in track["joints"].as_object().unwrap() {
                    let want = joints.iter().find(|j| j["id"] == *id).unwrap()["rest"].as_f64().unwrap();
                    let [a, b] = [k - 1, k].map(|k| row[k].as_f64().unwrap());
                    table = table.max((a + (b - a) * f - want).abs());
                }
            }
        }
        (exact, table)
    }
}

fn example(name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ide/src/examples").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn program(name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../aitna/eval/programs").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// A hinge on a hinge in two copies, a knee with a corner in its motion, a slide, and an angle that jumps by a turn.
#[test]
fn each_kind_of_joint_follows_the_exact_motion() {
    let s = shown(&program("mechanism_probe.aitna"));
    assert_eq!(s.joints(), (7, 7), "each joint has a function");
    let (exact, table) = s.errors(&[0.26, 0.33, 0.9]);
    assert!(exact < 1e-9, "{exact}");
    assert!(table > 1e-2, "a table alone fails this test: {table}");
}

/// A wheel that turns 7 times while the clock runs once, and not at one speed.
#[test]
fn a_quick_wheel_and_a_body_that_two_clocks_move() {
    let s = shown(&wheel("7 * q + 4 * w * sin(5 * q)"));
    assert_eq!(s.joints(), (2, 2));
    let (exact, table) = s.errors(&[0.021, 0.37, 0.9]);
    assert!(exact < 1e-9, "{exact}");
    assert!(table > 0.1, "{table}");
}

fn wheel(turn: &str) -> String {
    format!(
        "car = shape {{
      param q: angle in 0..tau = 0.4
      param w: ratio in 0..1 = 0.25
      fn turned(q: angle): angle = {turn}
      part body = cube((1, 0.4, 0.2))
      part wheel = cyl(0.2, 0.1) |> rotx(pi / 2) |> move((0.3, 0.3, 0))
      anchor way = segment((0, 0, 0), (0, 0, 1))
      joint ride = slide body to:way -> s = 0.2 * sin(q) * w
      joint roll = hinge wheel on ride to:(axis(segment((0.3, 0, 0), (0.3, 1, 0)))) -> a = turned(q)
      animate q loop period: 4
      animate w pingpong period: 3
    }}"
    )
}

/// The clock also shapes a solid, and that part of the compile reads it as a plain number.
#[test]
fn a_clock_that_shapes_a_solid_too_still_has_a_function() {
    let s = shown(&wheel("7 * q").replace("cube((1, 0.4, 0.2))", "cube((1 + 0.1 * q, 0.4, 0.2))"));
    assert_eq!(s.joints(), (2, 2));
    assert!(s.errors(&[0.021, 0.9]).0 < 1e-9);
}

/// A part that turns with no joint has a table and no function. Its poses are dense enough
/// that the straight way between two of them follows the arc.
#[test]
fn a_part_with_no_joint_follows_its_arc() {
    let s = shown(
        "x = shape {
      param q: angle in 0..tau = 0
      param p: ratio in 0..1 = 0
      part orbit = cube((0.1, 0.1, 0.1)) |> move((cos(q), sin(q), 0))
      part wheel = cyl(0.2, 0.05) |> rotx(pi / 2 + p * p * pi) |> move((3, 0, 0))
      animate q loop period: 4
      animate p pingpong period: 4
    }",
    );
    let parts = &s.tracks["parts"];
    let row = parts["q"]["parts"]["orbit"]["t"].as_array().unwrap();
    assert!((60..150).contains(&row.len()), "{} poses", row.len());
    let at = |k: usize| [0, 1].map(|i| row[k][i].as_f64().unwrap());
    // the middle of each straight way against the circle: the least distance from its centre
    let centre = [0, 1].map(|i| {
        let all = (0..row.len()).map(|k| at(k)[i]);
        all.clone().fold(f64::MAX, f64::min) / 2.0 + all.fold(f64::MIN, f64::max) / 2.0
    });
    for k in 1..row.len() {
        let [x, y] = [0, 1].map(|i| (at(k - 1)[i] + at(k)[i]) / 2.0 - centre[i]);
        assert!((x.hypot(y) - 1.0).abs() < 1.5e-3, "{k}: {}", x.hypot(y));
    }
    let wheel = parts["p"]["parts"]["wheel"]["q"].as_array().unwrap().len();
    assert!((30..150).contains(&wheel), "{wheel} poses");
}

/// No function gives a `hash`, so the joint keeps its table.
#[test]
fn a_joint_with_a_random_number_keeps_its_table() {
    let s = shown(&wheel("q + hash(floor(4 * q))"));
    assert_eq!(s.tracks["curves"]["joints"], json!(["ride"]));
}

/// Every example: `cargo test -p aitna-wasm --release --test exact_motion -- --ignored`.
#[test]
#[ignore]
fn every_example_follows_the_exact_motion() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ide/src/examples");
    let mut names: Vec<String> = (std::fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".aitna"))
        .collect();
    names.sort();
    for n in names {
        let s = shown(&example(&n));
        let (exact, table) = s.errors(&[0.0137, 0.29, 0.517, 0.731, 0.9]);
        let steps = s.tracks["curves"]["program"]["steps"].as_array().map_or(0, Vec::len);
        println!("{n}: {:?} {steps} steps, function {exact:e}, table {table:e}", s.joints());
        let (all, have) = s.joints();
        assert!(all == have && exact < 1e-9, "{n}");
    }
}
