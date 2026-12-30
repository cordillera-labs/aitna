//! What a `param` of the entry shape changes in the picture, for each file given.
//!
//!     cargo run --release -p aitna-wasm --example param_classes -- FILE.aitna...
//!
//! It builds the design at the default and at other values of one param, and compares
//! the two snapshots of the direct viewport: the vertices in the rest pose, the
//! topology, the coordinates of the patterns, and the materials. The answer comes from
//! the pictures, not from the source. One line of JSON for each param.
//!
//! `small` is the class of a step of 1/50 of the domain (one count, or the next
//! choice), and `far` the class of a second value, far in the domain.

use std::collections::BTreeMap;

use aitna_wasm::BuildSession;
use serde_json::{json, Value};

type V3 = [f64; 3];

struct Part {
    pos: Vec<V3>,
    index: Vec<u8>,
    groups: String,
    /// the attributes that a rigid motion of the part does not change
    fixed: Vec<f32>,
    materials: String,
}

struct Picture {
    parts: BTreeMap<String, Part>,
    materials: Value,
    finishes: String,
    size: f64,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    a.map(|c| c / n)
}

fn picture(src: &str, path: &str, params: &Value) -> Result<(Picture, Value), String> {
    let mut s = BuildSession::new(src, path, &params.to_string(), "{}");
    let ir: Value = serde_json::from_str(&s.ir_wire().map_err(|_| "ir")?).map_err(|e| e.to_string())?;
    if let Some(e) = ir["error"].as_str() {
        return Err(e.into());
    }
    let ir = &ir["asset"];
    let snap = s.realize_three("rest", 0, "[]", true).map_err(|_| "the direct viewport refused")?;
    let m: Value = serde_json::from_str(&snap.manifest()).map_err(|e| e.to_string())?;
    if let Some(e) = m["review"]["error"].as_str() {
        return Err(e.into());
    }
    let data = snap.data();
    let f32s = |off: usize, n: usize| -> Vec<f32> {
        data[off..off + 4 * n].chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut parts = BTreeMap::new();
    for p in m["parts"].as_array().ok_or("no parts")? {
        let g = &p["geometry"];
        let n = g["vertices"].as_u64().unwrap() as usize;
        let rest: Vec<f64> = match p["rest"].as_array() {
            Some(r) => r.iter().map(|x| x.as_f64().unwrap()).collect(),
            None => (0..16).map(|i| if i % 5 == 0 { 1.0 } else { 0.0 }).collect(),
        };
        let mut part = Part {
            pos: Vec::new(),
            index: Vec::new(),
            groups: g["groups"].to_string(),
            fixed: Vec::new(),
            materials: p["materials"].to_string(),
        };
        for a in g["attributes"].as_array().unwrap() {
            let size = a["size"].as_u64().unwrap() as usize;
            let v = f32s(a["offset"].as_u64().unwrap() as usize, n * size);
            match a["name"].as_str().unwrap() {
                "position" => {
                    part.pos = (v.chunks(3))
                        .map(|c| {
                            [0, 1, 2].map(|r| {
                                (0..3).map(|k| rest[4 * k + r] * f64::from(c[k])).sum::<f64>() + rest[12 + r]
                            })
                        })
                        .collect();
                }
                "normal" | "tangent" => {}
                _ => part.fixed.extend(v),
            }
        }
        for q in &part.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let at = g["index"].as_u64().unwrap() as usize;
        part.index = data[at..at + 4 * g["indices"].as_u64().unwrap() as usize].to_vec();
        parts.insert(p["id"].as_str().unwrap().to_string(), part);
    }
    let size = dot(sub(hi, lo), sub(hi, lo)).sqrt();
    let finishes = strip(&ir["finishes"]).to_string();
    let mut params = ir["params"].clone();
    for c in ir["channels"].as_array().into_iter().flatten() {
        // the clock drives it, and its slider is in the pose panel
        params[c["name"].as_str().unwrap_or("")]["channel"] = json!(true);
    }
    Ok((Picture { parts, materials: m["materials"].clone(), finishes, size }, params))
}

/// The finishes with no source position.
fn strip(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            (o.iter().filter(|(k, _)| *k != "source_ref" && *k != "target")).map(|(k, v)| (k.clone(), strip(v))).collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
        v => v.clone(),
    }
}

/// How far `b` is from a rigid motion of `a`.
fn rigid_error(a: &[V3], b: &[V3]) -> f64 {
    let far = |f: &dyn Fn(V3) -> f64| {
        (0..a.len()).max_by(|i, j| f(a[*i]).total_cmp(&f(a[*j]))).unwrap()
    };
    let i = far(&|q| dot(sub(q, a[0]), sub(q, a[0])));
    let j = far(&|q| dot(sub(q, a[i]), sub(q, a[i])));
    let e = unit(sub(a[j], a[i]));
    let k = far(&|q| {
        let c = cross(e, sub(q, a[i]));
        dot(c, c)
    });
    let frame = |p: &[V3]| {
        let x = unit(sub(p[j], p[i]));
        let z = unit(cross(x, sub(p[k], p[i])));
        [x, cross(z, x), z]
    };
    let (fa, fb) = (frame(a), frame(b));
    (a.iter().zip(b))
        .map(|(p, q)| {
            let l = fa.map(|x| dot(x, sub(*p, a[i])));
            let r = [0, 1, 2].map(|c| (0..3).map(|k| fb[k][c] * l[k]).sum::<f64>() + b[i][c]);
            dot(sub(r, *q), sub(r, *q)).sqrt()
        })
        .fold(0.0, |m, d| if d > m || d.is_nan() { d } else { m })
}

/// Whether two records differ in numbers only.
fn same_shape(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_shape(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same_shape(v, w)),
        (Value::Number(_), Value::Number(_)) => true,
        _ => a == b,
    }
}

/// The class of the change, and the number of parts of each kind.
fn compare(a: &Picture, b: &Picture) -> (String, Value) {
    let mut n = BTreeMap::from([("moved", 0), ("slid", 0), ("bent", 0), ("other", 0)]);
    let tol = 2e-6 * a.size.max(b.size);
    let mut list = a.parts.len() != b.parts.len();
    for (id, p) in &a.parts {
        let Some(q) = b.parts.get(id) else {
            list = true;
            continue;
        };
        let same_topology = p.index == q.index && p.groups == q.groups && p.pos.len() == q.pos.len();
        if p.materials != q.materials {
            list = true;
        }
        if !same_topology || p.fixed.len() != q.fixed.len() {
            *n.get_mut("other").unwrap() += 1;
            continue;
        }
        let near = p.pos.iter().zip(&q.pos).all(|(x, y)| dot(sub(*x, *y), sub(*x, *y)).sqrt() <= tol);
        let kept = p.fixed.iter().zip(&q.fixed).all(|(x, y)| (x - y).abs() <= 1e-5 * x.abs().max(1.0));
        if near && kept {
            continue;
        }
        let rigid = near || rigid_error(&p.pos, &q.pos) <= tol;
        // `slid`: a rigid motion that also moves the pattern on the part
        *n.get_mut(if !rigid { "bent" } else if kept { "moved" } else { "slid" }).unwrap() += 1;
    }
    let paint = a.materials != b.materials;
    let baked = !paint && a.finishes != b.finishes;
    let text = paint && !same_shape(&a.materials, &b.materials);
    let class = if list || n["other"] > 0 {
        "e"
    } else if n["bent"] > 0 || n["slid"] > 0 {
        "d"
    } else if n["moved"] > 0 && (paint || baked) {
        "c"
    } else if n["moved"] > 0 {
        "b"
    } else if paint || baked {
        "a"
    } else {
        "f"
    };
    let v = json!({"parts": n, "list": list, "paint": paint, "baked_only": baked, "new_shader": text});
    (class.into(), v)
}

fn main() {
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}

fn run() {
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).expect("a readable file");
        let name = path.rsplit('/').next().unwrap();
        let (base, params) = match picture(&src, name, &json!({})) {
            Ok(x) => x,
            Err(e) => {
                println!("{}", json!({"file": path, "error": e}));
                continue;
            }
        };
        let Some(params) = params.as_object() else { continue };
        for (k, meta) in params {
            let at = meta["default"].as_f64().unwrap_or(0.0);
            let dom: Option<Vec<f64>> =
                meta["domain"].as_array().map(|d| d.iter().filter_map(Value::as_f64).collect());
            let choice = meta["choice_labels"].is_array() || dom.as_ref().is_some_and(|d| d.len() != 2);
            let whole = meta["kind"] == "count";
            let (small, far) = match &dom {
                Some(d) if choice => {
                    let i = d.iter().position(|x| *x == at).unwrap_or(0);
                    (d[(i + 1) % d.len()], d[(i + d.len() - 1) % d.len()])
                }
                Some(d) => {
                    let step = if whole { 1.0 } else { (d[1] - d[0]) / 50.0 };
                    let small = if at + step <= d[1] { at + step } else { at - step };
                    let far = if at - d[0] > d[1] - at { d[0] + (at - d[0]) * 0.217 } else { d[1] - (d[1] - at) * 0.217 };
                    (small, if whole { far.round() } else { far })
                }
                None => (at + 0.01, at + 0.37),
            };
            let mut row = json!({"file": path, "param": k, "kind": meta["kind"], "choice": choice, "channel": meta["channel"] == true, "domain": dom.is_some()});
            for (label, v) in [("small", small), ("far", far)] {
                row[label] = match picture(&src, name, &json!({k: v})) {
                    Ok((p, _)) => {
                        let (class, detail) = compare(&base, &p);
                        json!({"at": v, "class": class, "detail": detail})
                    }
                    Err(e) => json!({"at": v, "class": "x", "error": e}),
                };
            }
            println!("{row}");
        }
    }
}
