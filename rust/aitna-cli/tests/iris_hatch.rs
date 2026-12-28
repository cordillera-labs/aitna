//! The iris hatch claims that its mechanism is right at EVERY setting of its params.
//! Two kinds of test hold the claim.
//!
//! MEASURED. `aitna realize` gives the meshes at an aperture. The test cuts them with
//! horizontal planes and measures, without the review: the disc is sealed at 0, the hole
//! is free at 1, two blades never come closer than the clearance, each drive pin stays in
//! the middle of its slot, and the pin of the ring stays in the eye of the ram.
//!
//! REVIEWED. Random settings must review clean at the mechanism tier. The gate takes 24
//! of them; `AITNA_IRIS_SETTINGS=200` takes 200, in the same four parallel parts.
//!
//! RELEASE ONLY, like the mesh gate: one review takes 3 s to 20 s in release, because
//! the exact `W-ZFIGHT` test runs on each pair of blades.
use std::path::{Path, PathBuf};
use std::process::Command;

type P2 = [f64; 2];
type Seg = [P2; 2];

fn programs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/eval/programs")
}

/// The source with each `param NAME: … = DEFAULT` of the hatch replaced, in a file of
/// its own. The `# comment` after a default goes away with the default.
fn write_with(label: &str, params: &[(&str, String)]) -> PathBuf {
    let lib = programs().join("../../assets/lib").canonicalize().unwrap();
    let source = std::fs::read_to_string(programs().join("iris_hatch.aitna")).unwrap();
    let source = source.replace("\"../../assets/lib/", &format!("\"{}/", lib.display()));
    let (head, main) = source
        .split_once("\niris_hatch = shape {")
        .expect("main shape");
    let mut left: Vec<&str> = params.iter().map(|p| p.0).collect();
    let mut body = String::new();
    for line in main.lines() {
        let name = line
            .strip_prefix("  param ")
            .and_then(|l| l.split(':').next());
        match params.iter().find(|p| Some(p.0) == name) {
            Some((n, v)) => {
                let (decl, _) = line.split_once(" = ").expect("a param default");
                body.push_str(&format!("{decl} = {v}\n"));
                left.retain(|l| l != n);
            }
            None => body.push_str(&format!("{line}\n")),
        }
    }
    assert!(left.is_empty(), "no such param: {left:?}");
    let shape = format!("iris_{label}_{}", std::process::id());
    let path = std::env::temp_dir().join(format!("{shape}.aitna"));
    std::fs::write(&path, format!("{head}\n{shape} = shape {{{body}")).unwrap();
    path
}

fn aitna(args: &[&str], path: &Path) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(args)
        .arg(path)
        .output()
        .expect("launch aitna");
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{path:?}: {e}: {}", String::from_utf8_lossy(&out.stderr)))
}

// ---------------------------------------------------------------- measured --

struct Mesh {
    name: String,
    tris: Vec<[[f64; 3]; 3]>,
}

fn realize(label: &str, params: &[(&str, String)]) -> Vec<Mesh> {
    let path = write_with(label, params);
    let v = aitna(&["realize", "--json"], &path);
    std::fs::remove_file(&path).unwrap();
    v["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|p| {
            assert!(
                p["error"].is_null(),
                "{label}: {}: {}",
                p["name"],
                p["error"]
            );
            let pos: Vec<f64> = p["positions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect();
            let at = |i: &serde_json::Value| {
                let k = 3 * i.as_u64().unwrap() as usize;
                [pos[k], pos[k + 1], pos[k + 2]]
            };
            let idx = p["triangles"].as_array().unwrap();
            Mesh {
                name: p["name"].as_str().unwrap().to_string(),
                tris: idx
                    .chunks(3)
                    .map(|t| [at(&t[0]), at(&t[1]), at(&t[2])])
                    .collect(),
            }
        })
        .collect()
}

/// The outline of the mesh in the plane at the height `z`.
fn cut(m: &Mesh, z: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    for t in &m.tris {
        let mut hit: Vec<P2> = Vec::new();
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if (a[2] - z) * (b[2] - z) < 0.0 {
                let s = (z - a[2]) / (b[2] - a[2]);
                hit.push([a[0] + s * (b[0] - a[0]), a[1] + s * (b[1] - a[1])]);
            }
        }
        if let [p, q] = hit[..] {
            out.push([p, q]);
        }
    }
    out
}

fn point_seg(p: P2, s: &Seg) -> f64 {
    let d = [s[1][0] - s[0][0], s[1][1] - s[0][1]];
    let l = d[0] * d[0] + d[1] * d[1];
    let t = if l > 0.0 {
        (((p[0] - s[0][0]) * d[0] + (p[1] - s[0][1]) * d[1]) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - s[0][0] - t * d[0]).hypot(p[1] - s[0][1] - t * d[1])
}

fn crosses(a: &Seg, b: &Seg) -> bool {
    let side = |s: &Seg, p: P2| {
        (s[1][0] - s[0][0]) * (p[1] - s[0][1]) - (s[1][1] - s[0][1]) * (p[0] - s[0][0])
    };
    side(a, b[0]) * side(a, b[1]) < 0.0 && side(b, a[0]) * side(b, a[1]) < 0.0
}

/// The least distance between two outlines; 0 if they cross.
fn gap(a: &[Seg], b: &[Seg]) -> f64 {
    let mut best = f64::INFINITY;
    for x in a {
        for y in b {
            if crosses(x, y) {
                return 0.0;
            }
            for d in [
                point_seg(x[0], y),
                point_seg(x[1], y),
                point_seg(y[0], x),
                point_seg(y[1], x),
            ] {
                best = best.min(d);
            }
        }
    }
    best
}

fn inside(p: P2, outline: &[Seg]) -> bool {
    outline
        .iter()
        .filter(|s| {
            (s[0][1] > p[1]) != (s[1][1] > p[1])
                && p[0] < s[0][0] + (p[1] - s[0][1]) / (s[1][1] - s[0][1]) * (s[1][0] - s[0][0])
        })
        .count()
        % 2
        == 1
}

/// The share of the points of the disc of radius `r` that no blade covers from above.
fn open_share(leaves: &[&Mesh], r: f64, step: f64) -> f64 {
    let n = (r / step).ceil() as i64;
    let w = (2 * n + 1) as usize;
    let mut hit = vec![false; w * w];
    for t in leaves.iter().flat_map(|m| &m.tris) {
        let e = |a: [f64; 3], b: [f64; 3], x: f64, y: f64| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = e(t[0], t[1], t[2][0], t[2][1]);
        if area.abs() < 1e-14 {
            continue;
        }
        let span = |k: usize| {
            let (lo, hi) = t
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[k]), h.max(p[k])));
            (
                ((lo / step).ceil() as i64).max(-n),
                ((hi / step).floor() as i64).min(n),
            )
        };
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        for iy in y0..=y1 {
            for ix in x0..=x1 {
                let (x, y) = (ix as f64 * step, iy as f64 * step);
                if (0..3).all(|k| e(t[k], t[(k + 1) % 3], x, y) * area.signum() >= -1e-12) {
                    hit[(iy + n) as usize * w + (ix + n) as usize] = true;
                }
            }
        }
    }
    let (mut all, mut open) = (0u64, 0u64);
    for iy in -n..=n {
        for ix in -n..=n {
            if ((ix * ix + iy * iy) as f64).sqrt() * step <= r {
                all += 1;
                open += u64::from(!hit[(iy + n) as usize * w + (ix + n) as usize]);
            }
        }
    }
    open as f64 / all as f64
}

/// One size of the iris, over the whole sweep.
fn measure(label: &str, blades: usize, outer: f64, bore: f64, thickness: f64, clearance: f64) {
    let steps = 8;
    // the levels, as the asset derives them
    let plate_top = -0.022 - 2.0 * clearance - 0.005;
    let lip_top = plate_top - thickness - clearance;
    let ring_top = lip_top - thickness - clearance - 0.002 - 0.010 - clearance;
    let (mut free, mut open) = (0.0, 1.0);
    let (mut least, mut pin_lo, mut pin_hi) = (f64::INFINITY, f64::INFINITY, 0.0f64);
    for k in 0..=steps {
        let a = k as f64 / steps as f64;
        let meshes = realize(
            &format!("{label}_{k}"),
            &[
                ("blades", blades.to_string()),
                ("outer_radius", outer.to_string()),
                ("aperture_radius", bore.to_string()),
                ("blade_thickness", thickness.to_string()),
                ("clearance", clearance.to_string()),
                ("aperture", a.to_string()),
            ],
        );
        let leaves: Vec<&Mesh> = meshes
            .iter()
            .filter(|m| m.name.starts_with("iris__"))
            .collect();
        assert_eq!(leaves.len(), blades, "{label}: one mesh for each blade");
        // blade to blade: plate by plate, lip by lip
        for z in [plate_top - 0.6 * thickness, lip_top - 0.4 * thickness] {
            let cuts: Vec<Vec<Seg>> = leaves.iter().map(|m| cut(m, z)).collect();
            for i in 0..blades {
                for j in 1..=(blades / 2).min(3) {
                    least = least.min(gap(&cuts[i], &cuts[(i + j) % blades]));
                }
            }
        }
        // the cap of blade 0 sweeps over the others: they end one clearance below it
        for m in &leaves[1..] {
            assert!(
                cut(m, plate_top + 0.0012).is_empty(),
                "{label}: a blade stands in the way of the cap"
            );
        }
        assert!(
            cut(leaves[0], plate_top + clearance + 0.0008).len()
                < cut(leaves[0], plate_top + clearance + 0.0012).len(),
            "{label}: the cap is lower than one clearance above the blades"
        );
        // no plate reaches down into the layer of the lips, and no lip up into the plates
        let between = lip_top + 0.5 * clearance;
        for (i, m) in leaves.iter().enumerate() {
            let weld = cut(m, between);
            for (j, other) in leaves.iter().enumerate().filter(|(j, _)| *j != i) {
                assert!(
                    gap(&weld, &cut(other, between)) > clearance * 0.5,
                    "{label}: welds {i} and {j} at {a}"
                );
            }
        }
        // the drive pins in their slots, half way down the ring
        let ring = meshes
            .iter()
            .find(|m| m.name == "drive_ring")
            .expect("the ring");
        let slots = cut(ring, ring_top - 0.006);
        for m in &leaves {
            let pin = cut(m, ring_top - 0.006);
            assert!(
                !pin.is_empty(),
                "{label}: no drive pin at the level of the ring"
            );
            let mid = pin
                .iter()
                .fold([0.0, 0.0], |s, p| [s[0] + p[0][0], s[1] + p[0][1]]);
            let mid = [mid[0] / pin.len() as f64, mid[1] / pin.len() as f64];
            assert!(
                !inside(mid, &slots),
                "{label}: a pin is in the steel of the ring at {a}"
            );
            let d = gap(&pin, &slots);
            pin_lo = pin_lo.min(d);
            pin_hi = pin_hi.max(d);
        }
        // the pin under the lug of the ring, in the eye of the ram (bore 8 mm, pin 6.5 mm)
        let eye_level = ring_top - 0.012 - 0.026 + 0.0011;
        let eye = cut(
            meshes
                .iter()
                .find(|m| m.name == "ram__piston")
                .expect("the ram"),
            eye_level,
        );
        let pin = cut(ring, eye_level);
        assert!(
            !pin.is_empty() && !eye.is_empty(),
            "{label}: no pin or no eye at the level of the ram"
        );
        let play = gap(&pin, &eye);
        assert!(
            (0.0010..=0.0017).contains(&play),
            "{label}: the pin of the ring is {play} from the eye at {a}"
        );
        if k == 0 {
            // from the hole's rim to the centre, on a grid of 1 mm and of 0.2 mm at the tips
            open = open_share(&leaves, bore, 0.001).max(open_share(&leaves, 0.05, 0.0002));
        }
        if k == steps {
            let origin = [[0.0, 0.0]; 2];
            free = leaves
                .iter()
                .flat_map(|m| &m.tris)
                .flat_map(|t| {
                    (0..3).map(move |k| {
                        let (p, q) = (t[k], t[(k + 1) % 3]);
                        point_seg(origin[0], &[[p[0], p[1]], [q[0], q[1]]])
                    })
                })
                .fold(f64::INFINITY, f64::min);
        }
    }
    eprintln!(
        "{label}: open at 0: {open:.6}; free radius at 1: {free:.4} for a hole of {bore}; \
        blade to blade: {:.3} mm for a clearance of {:.1} mm; pin to slot: {:.3} to {:.3} mm",
        least * 1e3,
        clearance * 1e3,
        pin_lo * 1e3,
        pin_hi * 1e3
    );
    assert_eq!(open, 0.0, "{label}: the closed iris has a hole");
    assert!(
        free >= bore,
        "{label}: a blade stays in the hole: {free} < {bore}"
    );
    assert!(
        least >= 0.97 * clearance,
        "{label}: two blades come to {least}"
    );
    // the slot is half a clearance wider than the pin on each side
    assert!(
        pin_lo >= 0.45 * clearance,
        "{label}: a pin touches its slot: {pin_lo}"
    );
    assert!(
        pin_hi <= 0.5 * clearance + 0.0002,
        "{label}: a pin leaves the middle of its slot: {pin_hi}"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_default_iris_seals_opens_and_runs_clear() {
    measure("default", 8, 0.95, 0.4, 0.008, 0.003);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn six_wide_blades_in_the_smallest_housing_run_clear() {
    measure("six", 6, 0.9, 0.4, 0.012, 0.005);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn sixteen_blades_in_the_smallest_housing_run_clear() {
    measure("sixteen", 16, 0.9, 0.4, 0.006, 0.005);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn eleven_blades_round_a_small_hole_run_clear() {
    measure("eleven", 11, 1.1, 0.3, 0.012, 0.002);
}

// ---------------------------------------------------------------- reviewed --

/// SplitMix64: the same settings on each machine.
struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as f64 / u64::MAX as f64
    }
    /// One value in three is an end of the domain: the ends are where a size fails.
    fn size(&mut self, lo: f64, hi: f64) -> String {
        let t = (self.unit() * 1.5 - 0.25).clamp(0.0, 1.0);
        format!("{:.4}", lo + (hi - lo) * t)
    }
    fn pick(&mut self, lo: u32, hi: u32) -> String {
        (lo + (self.unit() * f64::from(hi - lo + 1)) as u32)
            .min(hi)
            .to_string()
    }
}

fn setting(n: usize) -> Vec<(&'static str, String)> {
    let mut d = Dice(0x1215 + 7919 * n as u64);
    vec![
        ("blades", d.pick(6, 16)),
        ("outer_radius", d.size(0.9, 1.1)),
        ("aperture_radius", d.size(0.3, 0.4)),
        ("blade_thickness", d.size(0.006, 0.012)),
        ("clearance", d.size(0.002, 0.005)),
        ("housing_depth", d.size(0.2, 0.32)),
        ("shaft_depth", d.size(1.0, 2.6)),
        ("actuator", d.pick(0, 1)),
        ("cover", d.pick(0, 2)),
        ("paint_hue", d.size(0.0, 1.0)),
        ("paint_value", d.size(0.2, 0.9)),
        ("wear", d.size(0.0, 1.0)),
        ("lamp_power", d.size(0.0, 1.0)),
        ("aperture", d.size(0.0, 1.0)),
    ]
}

/// Every fourth setting, from `part`.
fn review_part(part: usize) {
    let total: usize = std::env::var("AITNA_IRIS_SETTINGS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(24);
    let mut failed = Vec::new();
    for n in (part..total).step_by(4) {
        let params = setting(n);
        let path = write_with(&format!("r{n}"), &params);
        let review = aitna(&["review", "--json", "--tier=mechanism"], &path);
        std::fs::remove_file(&path).unwrap();
        let parts = review["parts"].as_array().map_or(0, Vec::len);
        let clean = parts >= 30 + params[0].1.parse::<usize>().unwrap()
            && review["advisories"] == serde_json::json!([])
            && review["not_run"] == serde_json::json!([])
            && review["part_errors"] == serde_json::json!({})
            && review["finish_errors"] == serde_json::json!({});
        if !clean {
            failed.push(format!(
                "setting {n} {params:?}: {parts} parts, error {}, part_errors {}, advisories {}",
                review["error"], review["part_errors"], review["advisories"]
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} settings failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn random_settings_review_clean_part_0() {
    review_part(0);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn random_settings_review_clean_part_1() {
    review_part(1);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn random_settings_review_clean_part_2() {
    review_part(2);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn random_settings_review_clean_part_3() {
    review_part(3);
}
