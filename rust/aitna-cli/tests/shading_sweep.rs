//! The corpus sweep of the exported shading normals.
//!
//! It exports each corpus asset to a GLB with the binary that cargo built, and
//! checks every triangle corner of the file:
//!
//! * `NORMAL` is finite and has unit length;
//! * `NORMAL` does not point away from the geometric side of its triangle;
//! * `TANGENT`, where a primitive has one, is a unit vector normal to `NORMAL`,
//!   and its `w` is 1 or −1; every primitive with a normal map has one.
//!
//! RUN IT IN RELEASE, like `mesh_equiv_gate`: `cargo test -p aitna-cli --release
//! --test shading_sweep`. The corpus realize is about 15 minutes in debug, so a
//! debug run ignores it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::Value;

struct Glb {
    doc: Value,
    bin: Vec<u8>,
}

fn load(path: &Path) -> Glb {
    let b = std::fs::read(path).unwrap();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    Glb { doc: serde_json::from_slice(&b[20..20 + n]).unwrap(), bin: b[28 + n..].to_vec() }
}

impl Glb {
    fn read<const N: usize>(&self, acc: &Value) -> Vec<[f64; N]> {
        let a = &self.doc["accessors"][acc.as_u64().unwrap() as usize];
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let n = a["count"].as_u64().unwrap() as usize;
        let size = if a["componentType"] == 5123 { 2 } else { 4 };
        (0..n)
            .map(|i| {
                std::array::from_fn(|k| {
                    let o = off + size * (N * i + k);
                    let b = &self.bin[o..o + size];
                    match a["componentType"].as_u64().unwrap() {
                        5123 => u16::from_le_bytes(b.try_into().unwrap()) as f64,
                        5125 => u32::from_le_bytes(b.try_into().unwrap()) as f64,
                        _ => f32::from_le_bytes(b.try_into().unwrap()) as f64,
                    }
                })
            })
            .collect()
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The problems of one file, and how many of its corners are smooth.
fn grade(g: &Glb) -> (Vec<String>, usize) {
    let (mut bad, mut smooth) = (Vec::new(), 0);
    for (mi, mesh) in g.doc["meshes"].as_array().unwrap().iter().enumerate() {
        for prim in mesh["primitives"].as_array().unwrap() {
            let at = &prim["attributes"];
            let (p, n) = (g.read::<3>(&at["POSITION"]), g.read::<3>(&at["NORMAL"]));
            let idx: Vec<usize> =
                g.read::<1>(&prim["indices"]).iter().map(|i| i[0] as usize).collect();
            let scale = idx.iter().flat_map(|&i| p[i]).fold(0.0f64, |m, c| m.max(c.abs()));
            for t in idx.as_chunks::<3>().0 {
                let [a, b, c] = [p[t[0]], p[t[1]], p[t[2]]];
                let e = |x: [f64; 3], y: [f64; 3]| [y[0] - x[0], y[1] - x[1], y[2] - x[2]];
                let (u, v, w) = (e(a, b), e(a, c), e(b, c));
                let f = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let area2 = dot(&f, &f).sqrt();
                let long = dot(&u, &u).max(dot(&v, &v)).max(dot(&w, &w)).sqrt();
                // float32 rounds a coordinate by 6e-8 of its size, so the side of a
                // triangle that is thinner than a few roundings is not known
                let thin = area2 <= long * 1e-6 * scale;
                for &i in t {
                    let l = dot(&n[i], &n[i]).sqrt();
                    if (l - 1.0).abs() > 1e-6 || !l.is_finite() {
                        bad.push(format!("mesh {mi}: NORMAL {:?}", n[i]));
                    }
                    if !thin {
                        let d = dot(&f, &n[i]) / area2;
                        smooth += usize::from(d < 1.0 - 1e-5);
                        if d <= 0.0 {
                            bad.push(format!("mesh {mi}: NORMAL points away at {:?}: {d}", p[i]));
                        }
                    }
                }
            }
            let mapped = prim["material"].as_u64().is_some_and(|m| {
                !g.doc["materials"][m as usize]["normalTexture"].is_null()
            });
            if mapped != !at["TANGENT"].is_null() {
                bad.push(format!("mesh {mi}: a normal map and TANGENT go together"));
            } else if mapped {
                let t = g.read::<4>(&at["TANGENT"]);
                for &i in &idx {
                    let ok = (dot(&t[i], &t[i]).sqrt() - 1.0).abs() < 1e-6
                        && dot(&t[i], &n[i]).abs() < 1e-6
                        && t[i][3].abs() == 1.0;
                    if !ok {
                        bad.push(format!("mesh {mi}: TANGENT {:?} at NORMAL {:?}", t[i], n[i]));
                    }
                }
            }
        }
    }
    (bad, smooth)
}

#[test]
#[cfg_attr(debug_assertions, ignore = "the corpus sweep needs --release")]
fn every_exported_normal_is_a_unit_vector_on_the_side_of_its_face() {
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../aitna-core/tests/corpus");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&corpus)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "aitna"))
        .collect();
    files.sort();
    let dir = std::env::temp_dir().join(format!("aitna-shading-sweep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (next, seen, smooth) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let bad = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| {
                while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let stem = f.file_stem().unwrap().to_string_lossy().to_string();
                    let glb = dir.join(format!("{stem}.glb"));
                    let ran = Command::new(env!("CARGO_BIN_EXE_aitna"))
                        .args(["export", "glb", "--merge", "none"])
                        .arg(f)
                        .arg("-o")
                        .arg(&glb)
                        .current_dir(&corpus)
                        .output()
                        .unwrap();
                    // a corpus file that is only imported, or that a backend
                    // refuses, writes no file
                    if !ran.status.success() || !glb.exists() {
                        continue;
                    }
                    let (b, n) = grade(&load(&glb));
                    let _ = std::fs::remove_file(&glb);
                    seen.fetch_add(1, Ordering::Relaxed);
                    smooth.fetch_add(n, Ordering::Relaxed);
                    if let Some(first) = b.first() {
                        bad.lock().unwrap().push(format!("{stem}: {} problems: {first}", b.len()));
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    let (seen, smooth) = (seen.into_inner(), smooth.into_inner());
    assert!(seen >= 300, "the sweep exported only {seen} assets");
    assert!(smooth > 1_000_000, "only {smooth} smooth corners in {seen} assets");
}
