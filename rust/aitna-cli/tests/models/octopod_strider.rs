//! The octopod walks: these tests measure the gait on the realized meshes.
//!
//! Each pose is one `aitna realize` of the asset with its params set, so the numbers come
//! from the triangles that a user sees and not from the formulas of the asset. The station
//! stands still and the dial turns under it. A foot is planted when its sole keeps one place
//! on the dial, touches it and stays level.
//!
//! RELEASE ONLY, like the mesh gate: the poses and the reviews take minutes in debug.
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

type P3 = [f64; 3];
type Parts = BTreeMap<String, Vec<P3>>;

const TAU: f64 = std::f64::consts::TAU;
/// The part of a cycle that a foot is on the dial (`duty` in the asset).
const DUTY: f64 = 5.0 / 8.0;
/// The yaw pin of a leg from the axis of the station (`hip_r` in the asset).
const HIP: f64 = 1.72;
/// Poses per cycle.
const POSES: usize = 16;
/// A low spider, the default and a stilt walker.
const STATURES: [f64; 3] = [0.0, 0.62, 1.0];

/// The source up to the main shape, and the main shape.
fn source() -> (String, String) {
    let path = "../../aitna/eval/programs/octopod_strider.aitna";
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
    let (head, main) = text.split_once("\noctopod_strider = shape {").expect("main shape");
    (head.to_string(), main.to_string())
}

/// The asset with each `param NAME: … = DEFAULT` of the main shape replaced.
fn walker(params: &[(&str, f64)]) -> String {
    let (head, main) = source();
    let mut left: Vec<&str> = params.iter().map(|p| p.0).collect();
    let mut body = String::new();
    for line in main.lines() {
        let name = line
            .strip_prefix("  param ")
            .and_then(|l| l.split(':').next());
        match params.iter().find(|p| Some(p.0) == name) {
            Some((n, v)) => {
                let (decl, _) = line.rsplit_once(" = ").expect("a param default");
                body.push_str(&format!("{decl} = {v}\n"));
                left.retain(|l| l != n);
            }
            None => body.push_str(&format!("{line}\n")),
        }
    }
    assert!(left.is_empty(), "no such param: {left:?}");
    format!("{head}\noctopod_strider = shape {{{body}")
}

fn run(args: &[&str], text: &str) -> serde_json::Value {
    static N: AtomicUsize = AtomicUsize::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("aitna_octopod_{}_{id}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("octopod.aitna");
    std::fs::write(&path, text).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(args)
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)))
}

/// The world-space vertices of each part.
fn realize(text: &str) -> Parts {
    let out = run(&["realize", "--json"], text);
    out["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let name = p["name"].as_str().unwrap().to_string();
            let flat: Vec<f64> = p["positions"]
                .as_array()
                .unwrap_or_else(|| panic!("{name} has no mesh: {p}"))
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect();
            (name, flat.chunks(3).map(|c| [c[0], c[1], c[2]]).collect())
        })
        .collect()
}

/// `f` of each item, on four threads: a pose is one process.
fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let (next, f) = (AtomicUsize::new(0), &f);
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            return mine;
                        };
                        mine.push((i, f(item)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    out.sort_by_key(|r| r.0);
    out.into_iter().map(|r| r.1).collect()
}

fn mean(pts: &[P3]) -> P3 {
    assert!(!pts.is_empty(), "no vertices to measure");
    [0, 1, 2].map(|i| pts.iter().map(|p| p[i]).sum::<f64>() / pts.len() as f64)
}
fn dist(a: P3, b: P3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
fn heights(pts: &[P3]) -> (f64, f64) {
    pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])))
}

/// The centres of the pins of `link` that are `half` long on each side of the plane of leg
/// `k`. That plane holds the yaw pin and the middle of the sole.
fn pins(link: &[P3], sole: P3, k: usize, half: f64) -> Vec<P3> {
    let turn = TAU * k as f64 / 8.0;
    let hip = [-HIP * turn.sin(), HIP * turn.cos()];
    let out = [sole[0] - hip[0], sole[1] - hip[1]];
    let l = out[0].hypot(out[1]);
    let across = |p: &P3| ((p[0] - hip[0]) * out[1] - (p[1] - hip[1]) * out[0]) / l;
    let mut groups: Vec<Vec<P3>> = Vec::new();
    for p in link.iter().filter(|p| (across(p).abs() - half).abs() < 1e-6) {
        let flat = |q: &P3| {
            let a = across(q);
            [q[0] - a * out[1] / l, q[1] + a * out[0] / l, q[2]]
        };
        match groups.iter_mut().find(|g| dist(flat(&g[0]), flat(p)) < 0.14) {
            Some(g) => g.push(*p),
            None => groups.push(vec![*p]),
        }
    }
    groups.iter().map(|g| mean(g)).collect()
}

/// How far the eye of a ram is from the nearest of the `pins`. The two outer rims of the eye
/// have the radius 0.044 and are 0.025 from its middle, so they are 0.0506 from the pin.
fn eye_gap(rod: &[P3], pins: &[P3]) -> f64 {
    let gap = |pin: &P3| {
        let eye: Vec<P3> = rod.iter().filter(|p| (dist(**p, *pin) - 0.0506).abs() < 0.001).copied().collect();
        if eye.len() < 32 { f64::MAX } else { dist(mean(&eye), *pin) }
    };
    pins.iter().map(gap).fold(f64::MAX, f64::min)
}

/// A planted foot does not slip, tilt or sink, a foot in the swing stays above the dial, and
/// each ram holds its pin.
#[test]
fn the_feet_stay_on_the_dial_and_the_rams_on_their_pins() {
    let cases: Vec<(f64, usize)> =
        STATURES.iter().flat_map(|s| (0..POSES).map(move |i| (*s, i))).collect();
    let drive = |i: usize| TAU * (i as f64 + 0.5) / POSES as f64;
    let poses = parallel(&cases, |(stature, i)| {
        realize(&walker(&[("stature", *stature), ("drive", drive(*i))]))
    });
    for (s, poses) in poses.chunks(POSES).enumerate() {
        let stature = STATURES[s];
        for k in 0..8 {
            let mut places: Vec<P3> = Vec::new();
            for (i, parts) in poses.iter().enumerate() {
                let leg = |part: &str| &parts[&format!("legs__{k}__{part}")][..];
                let at = format!("stature {stature}, leg {k}, pose {i}");
                let sole = mean(leg("sole"));
                let (low, high) = heights(leg("sole"));
                assert!(low > -1e-9, "{at}: the sole is at {low}");
                assert!((high - low - 0.022).abs() < 1e-9, "{at}: the sole tilts");
                let crank = eye_gap(leg("fold_rod"), &pins(leg("tibia"), sole, k, 0.11));
                let lug = eye_gap(leg("lift_rod"), &pins(leg("femur"), sole, k, 0.08));
                assert!(crank < 1e-6 && lug < 1e-6, "{at}: the rams are {crank} and {lug} off");
                let cycle = ((i as f64 + 0.5) / POSES as f64 + 3.0 * k as f64 / 8.0) % 1.0;
                if cycle < DUTY {
                    assert!(low.abs() < 1e-9, "{at}: a planted sole is at {low}");
                    // the turn of the dial, from the middle of its first mark
                    let n = parts["dial_marks"].len() / 24;
                    let mark = mean(&parts["dial_marks"][..n]);
                    let turn = mark[1].atan2(mark[0]);
                    let (sin, cos) = (-turn).sin_cos();
                    places.push([sole[0] * cos - sole[1] * sin, sole[0] * sin + sole[1] * cos, sole[2]]);
                } else {
                    assert!(low > 1e-4, "{at}: the foot drags at {low}");
                }
            }
            // one place for each step that the cycle holds: the second is one sector on
            let first = places[0];
            for p in &places {
                let step = (p[1].atan2(p[0]) - first[1].atan2(first[0])) / (TAU / 24.0);
                let slip = (step - step.round()).abs() * TAU / 24.0 * p[0].hypot(p[1]);
                assert!(step.abs() < 1.5 && slip < 1e-6, "stature {stature}, leg {k}: slips {slip}");
                assert!((p[0].hypot(p[1]) - first[0].hypot(first[1])).abs() < 1e-6);
            }
        }
    }
}

/// No part goes through another one in the whole motion, at both ends of each size.
#[test]
fn nothing_collides_from_the_spider_to_the_stilt_walker() {
    let cases: Vec<(f64, f64)> =
        STATURES.iter().flat_map(|s| [(*s, 0.12), (*s, 0.3)]).collect();
    let said = parallel(&cases, |(stature, step)| {
        // the review starts at the params, and at 0 each scanner is on its first ray
        let text = walker(&[("stature", *stature), ("step_height", *step), ("look", 0.0)]);
        let out = run(&["review", "--json", "--tier=animation"], &text);
        assert_eq!(out["part_errors"], serde_json::json!({}));
        // this tier names the joints that it does not sweep, and the test below sweeps them
        assert!(out["not_run"].as_array().unwrap().iter().all(|n| n["reason"] == "tier"), "{}", out["not_run"]);
        let loud = |a: &&serde_json::Value| !a["code"].as_str().unwrap().starts_with("I-");
        let all = out["advisories"].as_array().unwrap().iter().filter(loud);
        all.map(|a| a["msg"].to_string()).collect::<Vec<_>>()
    });
    for (case, said) in cases.iter().zip(said) {
        assert!(said.is_empty(), "{case:?}: {said:?}");
    }
}

/// The same in the whole box of the params: the stature, the step and both clocks at once.
#[test]
fn nothing_collides_at_any_mix_of_the_params() {
    let (head, main) = source();
    let text = format!("{head}\noctopod_strider = shape {{{main}");
    let out = run(&["review", "--json", "--tier=mechanism"], &text);
    assert_eq!(out["not_run"], serde_json::json!([]));
    let advisories = out["advisories"].as_array().unwrap();
    let loud = advisories.iter().filter(|a| !a["code"].as_str().unwrap().starts_with("I-"));
    let said: Vec<_> = loud.map(|a| &a["msg"]).collect();
    assert!(said.is_empty(), "{said:?}");
}
