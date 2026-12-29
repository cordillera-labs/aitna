//! The hexapod walks: these tests measure the gait on the realized meshes.
//!
//! Each pose is one `aitna realize` of the asset with its `drive` param set, so the
//! numbers come from the triangles that a user sees and not from the formulas of the
//! asset. A foot is planted when its sole moves with the slats of the track, touches
//! them and stays level. A ram is connected when the bore of its eye is concentric
//! with the pin that it holds.
//!
//! RELEASE ONLY, like the mesh gate: the poses and the reviews take minutes in debug.
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

type P3 = [f64; 3];
type Parts = BTreeMap<String, Vec<P3>>;

const TAU: f64 = std::f64::consts::TAU;
/// The part of a cycle that a foot is on the ground (`duty` in the asset).
const DUTY: f64 = 14.0 / 24.0;
/// Poses per cycle: 24 keys of the exported clip, and one pose between two keys.
const POSES: usize = 48;

fn programs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/eval/programs")
}

/// The source up to the main shape, with absolute imports, and the main shape.
fn source() -> (String, String) {
    let lib = programs().join("../../assets/lib").canonicalize().unwrap();
    let text = std::fs::read_to_string(programs().join("hexapod.aitna")).unwrap();
    let text = text.replace("\"../../assets/lib/", &format!("\"{}/", lib.display()));
    let (head, main) = text.split_once("\nhexapod = shape {").expect("main shape");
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
    format!("{head}\nhexapod = shape {{{body}")
}

fn run(args: &[&str], text: &str) -> serde_json::Value {
    static N: AtomicUsize = AtomicUsize::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("aitna_hexapod_{}_{id}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hexapod.aitna");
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

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn mean<'a>(pts: impl Iterator<Item = &'a P3>) -> P3 {
    let (mut c, mut n) = ([0.0; 3], 0.0);
    for p in pts {
        for i in 0..3 {
            c[i] += p[i];
        }
        n += 1.0;
    }
    assert!(n > 0.0, "no vertices to measure");
    c.map(|x| x / n)
}
fn low(pts: &[P3]) -> f64 {
    pts.iter().map(|p| p[2]).fold(f64::MAX, f64::min)
}
fn high(pts: &[P3]) -> f64 {
    pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max)
}

/// What one pose shows, one entry per leg.
struct Pose {
    drive: f64,
    slats: P3,
    chassis: P3,
    soles: Vec<Vec<P3>>,
    /// The largest distance from an eye to its place on the pin, both rams.
    ram_gap: f64,
}

/// How far the bore of the `eye` is from concentric with the pin of `frame`. The pin
/// is the cylinder whose end faces are `half` from the middle plane of the leg, and
/// `across` is the normal of that plane.
fn eye_gap(frame: &[P3], eye: &[P3], middle: P3, across: P3, half: f64, bore: f64) -> f64 {
    let ends = |side: f64| {
        mean(
            frame
                .iter()
                .filter(|p| (dot(sub(**p, middle), across) - side * half).abs() < 1e-5),
        )
    };
    let (a, b) = (ends(1.0), ends(-1.0));
    let centre = mean([a, b].iter());
    let radii: Vec<f64> = eye
        .iter()
        .map(|p| {
            let q = sub(*p, centre);
            (dot(q, q) - dot(q, across).powi(2)).max(0.0).sqrt()
        })
        .filter(|r| *r < bore + 0.004)
        .collect();
    assert!(
        radii.len() >= 24,
        "the eye is not on the pin: {} vertices near it",
        radii.len()
    );
    radii.iter().map(|r| (r - bore).abs()).fold(0.0, f64::max)
}

fn pose(params: &[(&str, f64)], drive: f64) -> Pose {
    let mut all = params.to_vec();
    all.push(("drive", drive));
    let parts = realize(&walker(&all));
    let leg = |k: usize, part: &str| &parts[&format!("legs__{k}__{part}")];
    let ram_gap = (0..6)
        .flat_map(|k| {
            // the turning axis of the ankle fork is the normal of the leg plane
            let sole = mean(leg(k, "sole").iter());
            let hip = mean(leg(k, "bracket").iter());
            let out = [sole[0] - hip[0], sole[1] - hip[1]];
            // refine it on the saddle, a box that turns with the coxa
            let across = widest_edge(leg(k, "saddle"), out);
            let middle = mean(leg(k, "coxa_frame").iter());
            [
                eye_gap(
                    leg(k, "femur_frame"),
                    leg(k, "lift_ram__piston"),
                    middle,
                    across,
                    0.032,
                    0.009,
                ),
                eye_gap(
                    leg(k, "tibia_frame"),
                    leg(k, "fold_ram__piston"),
                    middle,
                    across,
                    0.030,
                    0.009,
                ),
            ]
        })
        .fold(0.0, f64::max);
    Pose {
        drive,
        slats: mean(parts["ground__slats"].iter()),
        chassis: mean(parts["chassis"].iter()),
        soles: (0..6).map(|k| leg(k, "sole").clone()).collect(),
        ram_gap,
    }
}

/// The horizontal edge direction of a level box that is most nearly across `out`.
fn widest_edge(corners: &[P3], out: [f64; 2]) -> P3 {
    let n = (out[0] * out[0] + out[1] * out[1]).sqrt();
    let guess = [-out[1] / n, out[0] / n, 0.0];
    let c = corners[0];
    let best = corners
        .iter()
        .map(|p| sub(*p, c))
        .filter(|e| norm(*e) > 1e-6 && e[2].abs() < 1e-9)
        .map(|e| {
            let l = norm(e);
            e.map(|x| x / l)
        })
        .max_by(|a, b| dot(*a, guess).abs().total_cmp(&dot(*b, guess).abs()))
        .unwrap();
    best
}

/// The measured gait of one setting. All lengths are in metres.
#[derive(Debug)]
struct Gait {
    slip: f64,
    sink: f64,
    hover: f64,
    tilt: f64,
    clearance: f64,
    bob: f64,
    ram_gap: f64,
    fewest: usize,
}

fn walk(params: &[(&str, f64)], poses: usize) -> Gait {
    let drives: Vec<f64> = (0..poses)
        .map(|i| (i as f64 + 0.25) * TAU / poses as f64)
        .collect();
    let track = parallel(&drives, |d| pose(params, *d));
    let mut g = Gait {
        slip: 0.0,
        sink: 0.0,
        hover: 0.0,
        tilt: 0.0,
        clearance: f64::MAX,
        bob: 0.0,
        ram_gap: 0.0,
        fewest: 6,
    };
    let phase = |d: f64, k: usize| (d / TAU + 0.5 * k as f64).rem_euclid(1.0);
    for k in 0..6 {
        // one stance: the poses in the order of the phase of this leg
        let mut stance: Vec<&Pose> = track.iter().filter(|p| phase(p.drive, k) < DUTY).collect();
        stance.sort_by(|a, b| phase(a.drive, k).total_cmp(&phase(b.drive, k)));
        for w in stance.windows(2) {
            // the slats jump by one mark at the end of the clip, and so does `drive`
            if w[1].drive < w[0].drive {
                continue;
            }
            let belt = sub(w[1].slats, w[0].slats);
            for (a, b) in w[0].soles[k].iter().zip(&w[1].soles[k]) {
                g.slip = g.slip.max(norm(sub(sub(*b, *a), belt)));
            }
        }
        let mut top: f64 = 0.0;
        for p in &track {
            let sole = &p.soles[k];
            let u = phase(p.drive, k);
            g.sink = g.sink.max(-low(sole));
            g.tilt = g.tilt.max((high(sole) - low(sole) - 0.024).abs());
            if u < DUTY {
                g.hover = g.hover.max(low(sole));
            } else {
                assert!(low(sole) > 0.0, "leg {k} drags at phase {u}");
                top = top.max(low(sole));
            }
        }
        g.clearance = g.clearance.min(top);
    }
    for p in &track {
        g.fewest = g
            .fewest
            .min((0..6).filter(|k| low(&p.soles[*k]) < 1e-6).count());
        g.ram_gap = g.ram_gap.max(p.ram_gap);
    }
    let z = |f: fn(f64, f64) -> f64, s: f64| track.iter().map(|p| p.chassis[2]).fold(s, f);
    g.bob = z(f64::max, f64::MIN) - z(f64::min, f64::MAX);
    g
}

fn assert_walks(label: &str, params: &[(&str, f64)], step: f64, poses: usize) {
    let g = walk(params, poses);
    println!("{label}: {g:?}");
    assert!(g.slip < 1e-6, "{label}: a planted foot slips: {g:?}");
    assert!(
        g.sink < 1e-6 && g.hover < 1e-6,
        "{label}: a planted foot leaves the ground: {g:?}"
    );
    assert!(g.tilt < 1e-6, "{label}: a sole tilts: {g:?}");
    assert!(
        g.clearance > 0.9 * step,
        "{label}: the swing is too low: {g:?}"
    );
    assert!(g.bob < 0.017, "{label}: the body moves too much: {g:?}");
    assert!(g.ram_gap < 1e-6, "{label}: a ram leaves its pin: {g:?}");
    assert!(
        g.fewest >= 3,
        "{label}: fewer than three feet are down: {g:?}"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_default_walks() {
    assert_walks("default", &[], 0.14, POSES);
}

/// The slats end the cycle a whole number of marks from their start, so the loop of
/// the clip has no jump: the row of slats at the end covers the row at the start.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_loop_has_no_jump() {
    let ends = parallel(&[0.0, TAU], |d| realize(&walker(&[("drive", *d)])));
    for (name, a) in &ends[0] {
        let b = &ends[1][name];
        if name == "ground__slats" || name == "ground__mark_slats" {
            // compare in the window between the covers
            let window = |m: &Vec<P3>| -> Vec<i64> {
                let mut y: Vec<i64> = m
                    .iter()
                    .filter(|p| p[1].abs() < 1.2)
                    .map(|p| (p[1] * 1e6).round() as i64)
                    .collect();
                y.sort_unstable();
                y.dedup_by(|a, b| (*a - *b).abs() <= 2);
                y
            };
            let (ya, yb) = (window(a), window(b));
            assert_eq!(ya.len(), yb.len(), "{name}");
            assert!(
                ya.iter().zip(&yb).all(|(p, q)| (p - q).abs() <= 2),
                "{name} jumps"
            );
        } else {
            let jump = a
                .iter()
                .zip(b)
                .map(|(p, q)| norm(sub(*p, *q)))
                .fold(0.0, f64::max);
            assert!(jump < 1e-9, "{name} jumps by {jump}");
        }
    }
}

const SIZES: [(&str, f64, f64); 8] = [
    ("body_length", 1.3, 1.7),
    ("body_width", 0.52, 0.68),
    ("femur_length", 0.56, 0.66),
    ("tibia_length", 0.78, 0.9),
    ("stance_width", 0.84, 1.0),
    ("ride_height", 0.6, 0.74),
    ("stride_length", 0.26, 0.46),
    ("step_height", 0.08, 0.2),
];

/// Setting `i`: a low-discrepancy point of the size box, or one of its ends.
fn setting(i: usize) -> Vec<(&'static str, f64)> {
    SIZES
        .iter()
        .enumerate()
        .map(|(n, &(name, lo, hi))| {
            let u = ((i + 1) as f64 * (n + 2) as f64 * 0.6180339887498949).fract();
            let u = if i & 1 == 0 { u.round() } else { u };
            (name, lo + (hi - lo) * u)
        })
        .collect()
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn every_size_walks() {
    for i in 0..6 {
        let s = setting(i);
        // 12 poses are enough: the gait has the same formula at each size
        assert_walks(&format!("{s:?}"), &s, s[7].1, 12);
    }
}

/// No part goes through another at any `drive`: the mechanism tier of the review.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn every_size_reviews_clean() {
    let all: Vec<usize> = (0..12).collect();
    let found = parallel(&all, |i| {
        let mut s = setting(*i);
        s.push(("payload", (i % 3) as f64));
        s.push(("head", (i / 3 % 2) as f64));
        let r = run(&["review", "--json", "--tier=mechanism"], &walker(&s));
        assert!(
            r["parts"].as_array().unwrap().len() > 140,
            "{s:?}: parts are missing"
        );
        let bad: Vec<String> = [
            ("advisories", json!([])),
            ("not_run", json!([])),
            ("part_errors", json!({})),
            ("finish_errors", json!({})),
        ]
        .iter()
        .filter(|(k, empty)| r[*k] != *empty)
        .map(|(k, _)| format!("{s:?} {k}: {}", r[*k]))
        .collect();
        bad
    });
    let found: Vec<String> = found.into_iter().flatten().collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}
