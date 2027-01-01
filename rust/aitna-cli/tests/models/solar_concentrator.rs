//! The solar concentrator is an optical machine: each mirror must send the sun to the
//! receiver, whatever the hour and whatever the sizes. The corpus gates hold the shape of
//! the default. This test reads the exported GLB, so it grades what a viewer shows:
//!
//! - it reflects the sun on each facet and asks that the ray enters the open window of
//!   the receiver;
//! - it asks for a clean review at the mechanism tier at both ends of the domains.
//!
//! RELEASE ONLY, like the mesh gate: one setting takes a few seconds in release.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

type V3 = [f64; 3];
type M4 = [[f64; 4]; 4];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/eval/programs/solar_concentrator.aitna")
}

/// The local matrix of a glTF node, row major.
fn local(node: &Value) -> M4 {
    let num = |k: &str, i: usize, or: f64| node[k][i].as_f64().unwrap_or(or);
    let mut m = [[0.0; 4]; 4];
    if node["matrix"].is_array() {
        for (r, row) in m.iter_mut().enumerate() {
            for (c, x) in row.iter_mut().enumerate() {
                *x = num("matrix", 4 * c + r, 0.0);
            }
        }
        return m;
    }
    let [x, y, z, w] = [
        num("rotation", 0, 0.0),
        num("rotation", 1, 0.0),
        num("rotation", 2, 0.0),
        num("rotation", 3, 1.0),
    ];
    let q = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    for r in 0..3 {
        for c in 0..3 {
            m[r][c] = q[r][c] * num("scale", c, 1.0);
        }
        m[r][3] = num("translation", r, 0.0);
    }
    m[3][3] = 1.0;
    m
}

fn mul(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, x) in row.iter_mut().enumerate() {
            *x = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    m
}

/// `(part name, material index, its triangles in the Z-up world)` of each primitive.
type Prims = Vec<(String, Option<u64>, Vec<[V3; 3]>)>;

struct Glb {
    doc: Value,
    bin: Vec<u8>,
}

impl Glb {
    fn prims(&self) -> Prims {
        let identity = local(&json!({}));
        let mut out = Vec::new();
        for root in self.doc["scenes"][0]["nodes"].as_array().unwrap() {
            self.walk(root.as_u64().unwrap() as usize, &identity, &mut out);
        }
        out
    }

    fn walk(&self, index: usize, parent: &M4, out: &mut Prims) {
        let node = &self.doc["nodes"][index];
        let m = mul(parent, &local(node));
        if let Some(mesh) = node["mesh"].as_u64() {
            for p in self.doc["meshes"][mesh as usize]["primitives"]
                .as_array()
                .unwrap()
            {
                // the file is Y-up: (x, y, z) goes back to (x, -z, y)
                let points: Vec<V3> = self
                    .view(&p["attributes"]["POSITION"], 12)
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .map(|b| {
                        let f = |i: usize| {
                            f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()) as f64
                        };
                        let w =
                            |r: usize| m[r][0] * f(0) + m[r][1] * f(1) + m[r][2] * f(2) + m[r][3];
                        [w(0), -w(2), w(1)]
                    })
                    .collect();
                let wide = self.doc["accessors"][p["indices"].as_u64().unwrap() as usize]
                    ["componentType"]
                    == 5125;
                let ids: Vec<usize> = if wide {
                    self.view(&p["indices"], 4)
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| u32::from_le_bytes(*b) as usize)
                        .collect()
                } else {
                    self.view(&p["indices"], 2)
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_le_bytes(*b) as usize)
                        .collect()
                };
                let tris = ids
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| [points[t[0]], points[t[1]], points[t[2]]])
                    .collect();
                out.push((
                    node["name"].as_str().unwrap_or("").to_string(),
                    p["material"].as_u64(),
                    tris,
                ));
            }
        }
        for c in node["children"].as_array().into_iter().flatten() {
            self.walk(c.as_u64().unwrap() as usize, &m, out);
        }
    }

    fn view(&self, accessor: &Value, item: usize) -> &[u8] {
        let a = &self.doc["accessors"][accessor.as_u64().unwrap() as usize];
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        assert!(v["byteStride"].is_null(), "an interleaved view");
        let at = (v["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0))
            as usize;
        &self.bin[at..at + a["count"].as_u64().unwrap() as usize * item]
    }
}

fn export(label: &str, params: &Value) -> Glb {
    let out = std::env::temp_dir().join(format!("solar_{label}_{}.glb", std::process::id()));
    let run = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
        .arg(source())
        .arg("-o")
        .arg(&out)
        .args(["--max-texture-size", "256", "--params", &params.to_string()])
        .output()
        .expect("launch aitna");
    assert!(
        run.status.success(),
        "{label}: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = std::fs::read(&out).unwrap();
    std::fs::remove_file(&out).unwrap();
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    Glb {
        doc: serde_json::from_slice(&bytes[20..20 + n]).unwrap(),
        bin: bytes[28 + n..].to_vec(),
    }
}

/// The sizes that the assertions need, at their defaults.
fn setting(over: Value) -> Value {
    let mut p = json!({
        "drive": -0.82, "row_count": 3, "mirrors_per_row": 10, "row_growth": 2, "mirror_width": 0.92,
        "mirror_height": 0.68, "facet_columns": 4, "facet_rows": 2, "tower_height": 5.6, "latitude": 0.6,
    });
    for (k, v) in over.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

/// Reflect the sun at the centre of each facet. Every ray must pass the tube wall inside the window that
/// the cover leaves open.
fn each_facet_hits(label: &str, over: Value) {
    let p = setting(over);
    let n = |k: &str| p[k].as_f64().unwrap();
    let prims = export(label, &p).prims();
    let (h, lat) = (n("drive"), n("latitude"));
    let sun = [lat.sin() * h.cos(), h.sin(), lat.cos() * h.cos()];
    let height = |part: &str, high: bool| {
        let zs = prims
            .iter()
            .filter(|x| x.0 == part)
            .flat_map(|x| x.2.iter().flatten())
            .map(|v| v[2]);
        if high {
            zs.fold(f64::MIN, f64::max)
        } else {
            zs.fold(f64::MAX, f64::min)
        }
    };
    let (sill, lintel) = (
        height("cover", true).max(height("receiver_tubes", false)),
        height("receiver_tubes", true),
    );
    assert!(lintel - sill > 0.7, "{label}: the window");
    // a facet is a gap of 0.008 smaller than its share of the mirror
    let half = 0.5
        * (n("mirror_width") / n("facet_columns") - 0.008)
        * (n("mirror_height") / n("facet_rows") - 0.008);
    let mut rays = 0;
    for (part, _, tris) in prims.iter().filter(|x| x.0.ends_with("reflector")) {
        for t in tris {
            let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let size = dot(normal, normal).sqrt();
            let normal = normal.map(|x| x / size);
            // the two sides of a facet have one size: the sun is in front of the glass
            if (size / 2.0 - half).abs() > 1e-5 || dot(normal, sun) <= 0.0 {
                continue;
            }
            // the middle of the long edge is the centre of the facet
            let long = |i: usize| dot(sub(t[i], t[(i + 1) % 3]), sub(t[i], t[(i + 1) % 3]));
            let k = (0..3).max_by(|&i, &j| long(i).total_cmp(&long(j))).unwrap();
            let from: V3 = std::array::from_fn(|i| (t[k][i] + t[(k + 1) % 3][i]) / 2.0);
            let to: V3 = std::array::from_fn(|i| 2.0 * dot(normal, sun) * normal[i] - sun[i]);
            // where the ray enters the cylinder of the tubes
            let r = 0.3875;
            let a = to[0] * to[0] + to[1] * to[1];
            let b = from[0] * to[0] + from[1] * to[1];
            let d = b * b - a * (from[0] * from[0] + from[1] * from[1] - r * r);
            assert!(d > 0.0, "{label}: {part} sends a ray beside the receiver");
            let z = from[2] + to[2] * (-b - d.sqrt()) / a;
            assert!(
                sill < z && z < lintel,
                "{label}: {part} hits z = {z:.3}, the window is {sill:.3}..{lintel:.3}"
            );
            rays += 1;
        }
    }
    let mirrors: f64 = (0..n("row_count") as i32)
        .map(|k| n("mirrors_per_row") + n("row_growth") * k as f64)
        .sum();
    assert_eq!(
        rays,
        (2.0 * mirrors * n("facet_columns") * n("facet_rows")) as usize,
        "{label}: two triangles per facet"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn each_facet_sends_the_sun_into_the_receiver_at_each_hour() {
    for (label, drive) in [
        ("dawn", -1.05),
        ("morning", -0.82),
        ("forenoon", -0.31),
        ("noon", 0.0),
        ("dusk", 1.05),
    ] {
        each_facet_hits(label, json!({ "drive": drive }));
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_optics_hold_at_the_ends_of_the_domains() {
    // the steepest rays: the largest mirror close to the tallest tower, with a low sun
    each_facet_hits(
        "steep",
        json!({ "drive": 1.05, "tower_height": 7, "mirrors_per_row": 8, "row_growth": 0,
        "mirror_height": 0.85, "latitude": 0.8, "facet_rows": 3 }),
    );
    // the longest rays: five rows of the widest mirror round the lowest tower
    each_facet_hits(
        "far",
        json!({ "drive": -1.05, "tower_height": 4.6, "row_count": 5, "mirrors_per_row": 16,
        "row_growth": 6, "mirror_width": 1.1, "latitude": 0.35, "facet_columns": 6 }),
    );
}

/// A clean review at the mechanism tier: no part passes through another at any `drive`.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn both_ends_of_the_domains_review_clean() {
    let low = [
        ("row_count", "2"),
        ("mirrors_per_row", "8"),
        ("row_growth", "0"),
        ("mirror_width", "0.7"),
        ("mirror_height", "0.55"),
        ("tower_height", "4.6"),
        ("storage", "0"),
        ("latitude", "0.35"),
    ];
    // the ring law and not the tower sets the first radius here
    let dense = [
        ("row_count", "2"),
        ("mirrors_per_row", "16"),
        ("row_growth", "6"),
        ("mirror_width", "1.1"),
        ("mirror_height", "0.85"),
        ("tower_height", "7"),
        ("storage", "1"),
        ("latitude", "0.8"),
    ];
    for (label, params) in [("low", low), ("dense", dense)] {
        let lib = source()
            .parent()
            .unwrap()
            .join("../../assets/lib")
            .canonicalize()
            .unwrap();
        let mut text = std::fs::read_to_string(source())
            .unwrap()
            .replace("\"../../assets/lib/", &format!("\"{}/", lib.display()));
        let shape = format!("solar_{label}_{}", std::process::id());
        let at = text
            .find("\nsolar_concentrator = shape {")
            .expect("the main shape");
        let mut main = text.split_off(at).replacen("solar_concentrator", &shape, 1);
        for (name, value) in params {
            let from = main
                .find(&format!("  param {name}: "))
                .unwrap_or_else(|| panic!("no param {name}"));
            let end = from + main[from..].find('\n').unwrap();
            let decl = main[from..end]
                .rsplit_once(" = ")
                .expect("a default")
                .0
                .to_string();
            main.replace_range(from..end, &format!("{decl} = {value}"));
        }
        let path = std::env::temp_dir().join(format!("{shape}.aitna"));
        std::fs::write(&path, text + &main).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["review", "--json", "--tier=mechanism"])
            .arg(&path)
            .output()
            .expect("launch aitna");
        std::fs::remove_file(&path).unwrap();
        let review: Value = serde_json::from_slice(&out.stdout).expect("review JSON");
        assert!(
            review["parts"].as_array().unwrap().len() > 60,
            "{label}: parts are missing"
        );
        for (key, empty) in [
            ("advisories", json!([])),
            ("not_run", json!([])),
            ("part_errors", json!({})),
            ("finish_errors", json!({})),
        ] {
            assert_eq!(review[key], empty, "{label}: {key}");
        }
    }
}
