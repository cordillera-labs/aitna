//! The motion of a part that no joint moves (AF-303). Each test plays the GLB as a player
//! does, at moments BETWEEN the keys, and compares it with the exact form: the still file
//! of the same source with the channel bound to the value it has at that moment.

use std::collections::BTreeMap;

use serde_json::Value;

type M4 = [[f64; 4]; 4];
type Points = Vec<([f64; 3], [f64; 3])>;

struct Glb {
    doc: Value,
    bin: Vec<u8>,
    review: Value,
}

fn export(src: &str, params: &str, clips: Option<&str>) -> Glb {
    export_for(src, params, clips, "generic")
}

fn export_for(src: &str, params: &str, clips: Option<&str>, target: &str) -> Glb {
    let out = aitna_wasm::realize_glb_with_overlays(
        src, "s.aitna", params, "{}", clips.map(String::from), Some(target.into()), None, None,
        None, None, None,
    );
    let review: Value = serde_json::from_str(&out.review()).expect("a review");
    let b = out.glb();
    assert!(b.len() > 20, "{review}");
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    Glb { doc: serde_json::from_slice(&b[20..20 + n]).unwrap(), bin: b[28 + n..].to_vec(), review }
}

impl Glb {
    fn floats(&self, i: &Value) -> Vec<Vec<f64>> {
        let a = &self.doc["accessors"][i.as_u64().unwrap() as usize];
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let n = match a["type"].as_str().unwrap() {
            "SCALAR" => 1,
            "VEC3" => 3,
            "VEC4" => 4,
            t => panic!("{t}"),
        };
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        (0..a["count"].as_u64().unwrap() as usize)
            .map(|k| {
                (0..n)
                    .map(|c| {
                        let at = off + 4 * (k * n + c);
                        f32::from_le_bytes(self.bin[at..at + 4].try_into().unwrap()) as f64
                    })
                    .collect()
            })
            .collect()
    }

    fn indices(&self, i: &Value) -> Vec<usize> {
        let a = &self.doc["accessors"][i.as_u64().unwrap() as usize];
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let off = v["byteOffset"].as_u64().unwrap() as usize;
        let n = a["count"].as_u64().unwrap() as usize;
        let size = if a["componentType"] == 5123 { 2 } else { 4 };
        let at = |k: usize| self.bin[off + size * k..off + size * (k + 1)].iter().rev();
        (0..n).map(|k| at(k).fold(0, |i, b| i << 8 | *b as usize)).collect()
    }

    /// The node properties at `t` of the clips named `names`, played together.
    fn values(&self, names: &[&str], t: f64) -> BTreeMap<(usize, String), Vec<f64>> {
        let mut out = BTreeMap::new();
        for a in self.doc["animations"].as_array().into_iter().flatten() {
            if !names.contains(&a["name"].as_str().unwrap()) {
                continue;
            }
            for c in a["channels"].as_array().unwrap() {
                let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
                let times: Vec<f64> = self.floats(&s["input"]).concat();
                let mut vals = self.floats(&s["output"]);
                // the weights of all targets at one key stand side by side
                if vals.len() > times.len() {
                    let n = vals.len() / times.len();
                    vals = vals.concat().chunks(n).map(<[f64]>::to_vec).collect();
                }
                let path = c["target"]["path"].as_str().unwrap().to_string();
                let k = times.partition_point(|x| *x <= t).max(1) - 1;
                let v = if k + 1 >= times.len() {
                    vals[times.len() - 1].clone()
                } else {
                    let u = (t - times[k]) / (times[k + 1] - times[k]);
                    mix(&vals[k], &vals[k + 1], u, path == "rotation")
                };
                let node = c["target"]["node"].as_u64().unwrap() as usize;
                assert!(out.insert((node, path), v).is_none(), "two tracks of one property");
            }
        }
        out
    }

    /// The triangles' corners of each mesh node in the world, with their normals.
    fn world(&self, names: &[&str], t: f64) -> BTreeMap<String, Points> {
        let mut out = BTreeMap::new();
        let vals = self.values(names, t);
        for r in self.doc["scenes"][0]["nodes"].as_array().unwrap() {
            self.walk(r.as_u64().unwrap() as usize, &EYE, &vals, &mut out);
        }
        out
    }

    fn walk(
        &self,
        i: usize,
        up: &M4,
        vals: &BTreeMap<(usize, String), Vec<f64>>,
        out: &mut BTreeMap<String, Points>,
    ) {
        let n = &self.doc["nodes"][i];
        let get = |path: &str, rest: &[f64]| -> Vec<f64> {
            vals.get(&(i, path.to_string())).cloned().unwrap_or_else(|| {
                n[path].as_array().map_or(rest.to_vec(), |a| a.iter().map(|x| x.as_f64().unwrap()).collect())
            })
        };
        let m = mul(up, &trs(&get("translation", &[0.0; 3]), &get("rotation", &[0.0, 0.0, 0.0, 1.0]), &get("scale", &[1.0; 3])));
        if let Some(mi) = n["mesh"].as_u64() {
            let mut pts = Points::new();
            for p in self.doc["meshes"][mi as usize]["primitives"].as_array().unwrap() {
                let mut pos = self.floats(&p["attributes"]["POSITION"]);
                let mut nrm = self.floats(&p["attributes"]["NORMAL"]);
                let still = self.doc["meshes"][mi as usize]["weights"].as_array().map_or(0, Vec::len);
                let weights = vals.get(&(i, "weights".into())).cloned().unwrap_or(vec![0.0; still]);
                let targets = p["targets"].as_array().cloned().unwrap_or_default();
                assert_eq!(weights.len(), targets.len());
                for (w, t) in weights.iter().zip(&targets) {
                    for (to, key) in [(&mut pos, "POSITION"), (&mut nrm, "NORMAL")] {
                        for (x, d) in to.iter_mut().zip(self.floats(&t[key])) {
                            x.iter_mut().zip(d).for_each(|(x, d)| *x += w * d);
                        }
                    }
                }
                let cof = cofactors(&m);
                // corner by corner: a vertex splits where two normals differ
                for (x, y) in self.indices(&p["indices"]).into_iter().map(|v| (&pos[v], &nrm[v])) {
                    let at = std::array::from_fn(|r| {
                        (0..3).map(|c| m[r][c] * x[c]).sum::<f64>() + m[r][3]
                    });
                    let v: [f64; 3] =
                        std::array::from_fn(|r| (0..3).map(|c| cof[r][c] * y[c]).sum::<f64>());
                    let l = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                    pts.push((at, v.map(|x| x / l)));
                }
            }
            out.insert(n["name"].as_str().unwrap().to_string(), pts);
        }
        for c in n["children"].as_array().into_iter().flatten() {
            self.walk(c.as_u64().unwrap() as usize, &m, vals, out);
        }
    }

    fn notes(&self, code: &str) -> Vec<String> {
        let rows = self.review["advisories"].as_array().cloned().unwrap_or_default();
        rows.iter()
            .filter(|r| r["code"] == code)
            .map(|r| format!("{}: {}", r["channel"].as_str().unwrap(), r["message"].as_str().unwrap()))
            .collect()
    }

    fn paths(&self) -> Vec<String> {
        let mut out: Vec<String> = self.doc["animations"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|a| a["channels"].as_array().unwrap())
            .map(|c| c["target"]["path"].as_str().unwrap().to_string())
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

const EYE: M4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}

fn trs(t: &[f64], q: &[f64], s: &[f64]) -> M4 {
    let [x, y, z, w] = [q[0], q[1], q[2], q[3]];
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)],
        [2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)],
        [2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)],
    ];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| match (i, j) {
            (3, 3) => 1.0,
            (3, _) => 0.0,
            (_, 3) => t[i],
            _ => r[i][j] * s[j],
        })
    })
}

/// `det(A)·A⁻ᵀ`: the map of a normal.
fn cofactors(m: &M4) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let (a, b, c, d) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
            m[a][c] * m[b][d] - m[a][d] * m[b][c]
        })
    })
}

fn mix(a: &[f64], b: &[f64], u: f64, arc: bool) -> Vec<f64> {
    let line = |x: f64, y: f64| a.iter().zip(b).map(|(p, q)| p * x + q * y).collect::<Vec<_>>();
    if !arc {
        return line(1.0 - u, u);
    }
    let d: f64 = a.iter().zip(b).map(|(p, q)| p * q).sum();
    let w = d.abs().min(1.0).acos();
    let sign = if d < 0.0 { -1.0 } else { 1.0 };
    let v = if w < 1e-6 {
        line(1.0 - u, u * sign)
    } else {
        line(((1.0 - u) * w).sin() / w.sin(), sign * (u * w).sin() / w.sin())
    };
    let l = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.iter().map(|x| x / l).collect()
}

/// The largest distance between the vertices of a part in two files, and between their
/// normals. Both files hold the same mesh, so vertex goes to vertex.
fn apart(a: &Points, b: &Points) -> (f64, f64) {
    assert_eq!(a.len(), b.len());
    let far = |x: &[f64; 3], y: &[f64; 3]| {
        x.iter().zip(y).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt()
    };
    a.iter().zip(b).fold((0.0, 0.0), |(p, n), (x, y)| {
        (p.max(far(&x.0, &y.0)), n.max(far(&x.1, &y.1)))
    })
}

/// The moments of a clip of 2 s that no key holds.
const MOMENTS: [f64; 6] = [0.0, 0.013, 0.471_3, 0.931, 1.377_7, 1.99];

/// Compare every part of the clip of `src` with the exact form. `at` gives the parameters
/// at a moment.
fn exact(src: &str, at: impl Fn(f64) -> String, tol: f64) -> Glb {
    let g = export(src, "", None);
    for t in MOMENTS {
        let (played, still) = (g.world(&["loop", "once"], t), export(src, &at(t), None));
        let still = still.world(&[], 0.0);
        assert_eq!(played.keys().collect::<Vec<_>>(), still.keys().collect::<Vec<_>>());
        for (name, pts) in &played {
            let (p, n) = apart(pts, &still[name]);
            assert!(p < tol && n < 1e-5, "{name} at {t}: {p} m, normal {n}\n{src}");
        }
    }
    g
}

/// `q` goes from 0 to 1 and back in 2 s.
fn fold(t: f64) -> f64 {
    1.0 - (t - 1.0).abs()
}

fn shape(body: &str) -> String {
    format!(
        "s = shape {{\n  param q: ratio in 0..1 = 0\n  {body}\n  animate q pingpong period: 2\n}}\n"
    )
}

fn by_q(t: f64) -> String {
    format!("{{\"q\": {}}}", fold(t))
}

#[test]
fn a_uniform_scale_keeps_its_pivot() {
    let g = exact(&shape("part p = cube((0.1, 0.2, 0.3)) |> scale(1 + q) |> move((0.4, 0, 0.1))"), by_q, 1e-7);
    // the pivot is the point that the `move` gives, so nothing but the size has a track
    assert_eq!(g.paths(), ["scale"]);
    assert!(g.notes("E-ANIM-TARGET").is_empty());
    assert_eq!(g.review["animation"]["parts"], serde_json::json!(["p"]));
}

#[test]
fn a_scale_along_the_axes_carries_the_normals() {
    let ball = "part p = sphere(0.1) |> scale((1, 1 + 0.6 * q, 1 - 0.5 * q))";
    assert_eq!(exact(&shape(ball), by_q, 1e-7).paths(), ["scale"]);
    // turned axes: the node stands along them, and the keys still hold a scale alone
    let turned = format!("{ball} |> rotx(0.4) |> rotz(0.7) |> move((0.1, 0.2, 0.3))");
    assert_eq!(exact(&shape(&turned), by_q, 1e-7).paths(), ["scale"]);
}

#[test]
fn a_param_that_drives_a_joint_and_a_size_moves_both() {
    let src = shape(
        "part arm = cyl(0.03, 0.2)\n  \
         part fore = sphere(0.05) |> scale((1 + 0.5 * q, 1, 1 - 0.3 * q)) |> rotz(0.4) |> move((0, 0, 0.2))\n  \
         joint elbow = hinge fore to:(axis(segment((0, -1, 0.1), (0, 1, 0.1)))) -> a = q * 1.5",
    );
    let g = exact(&src, by_q, 1e-6);
    assert_eq!(g.paths(), ["rotation", "scale"]);
    assert_eq!(g.review["animation"]["joints"], serde_json::json!(["elbow"]));
}

#[test]
fn a_param_that_paints_and_scales_still_scales() {
    let src = shape(
        "part p = cube(0.1) |> scale((1, 1, 1 + q))\n  \
         let lit: Material = material(base_colour: (0.1, 0.2, 0.3), emission: (1, 1, 1), emission_strength: 1 + q)\n  \
         finish p with: lit",
    );
    assert_eq!(exact(&src, by_q, 1e-7).paths(), ["scale"]);
    // through an instance too, where only the compiled finish shows it
    let src = format!(
        "bar = shape {{\n  param rise: ratio in 0..1 = 0\n  part stem = cube(0.1) |> scale((1, 1, 1 + rise))\n  \
         let lit: Material = material(base_colour: (0.1, 0.2, 0.3), emission: (1, 1, 1), emission_strength: 1 + rise)\n  \
         finish stem with: lit\n}}\n{}",
        shape("part bars = place(ring(count: 3, radius: 1)) of { i: index -> bar(rise: q) }")
    );
    let g = exact(&src, by_q, 1e-6);
    assert_eq!(g.paths(), ["scale"]);
    assert_eq!(g.notes("W-ANIM-MATERIAL").len(), 1);
    // the live view builds this one again, or the light would stand still
    let t: Value = serde_json::from_str(&aitna_wasm::channel_tracks(&src, "s.aitna", "", "{}", 5).unwrap()).unwrap();
    assert_eq!((&t["parts"], &t["rebuild"]), (&serde_json::json!({}), &serde_json::json!(["q"])));
}

#[test]
fn a_turn_and_a_move_with_no_joint_are_nodes_too() {
    let src = "s = shape {\n  param w: angle in 0..tau = 0\n  part p = cube((0.3, 0.1, 0.1)) |> rotz(w) |> move((0.5, 0, 0))\n  animate w loop period: 2\n}\n";
    let g = exact(src, |t| format!("{{\"w\": {}}}", t * std::f64::consts::PI), 1e-7);
    assert_eq!(g.paths(), ["rotation"]);
    let g = exact(&shape("part p = cube(0.1) |> move((q, 0, 0.2))"), by_q, 1e-7);
    assert_eq!(g.paths(), ["translation"]);
}

#[test]
fn the_mesh_does_not_change_with_the_motion() {
    let body = "part p = sphere(0.1) |> scale((1, 1 + q, 1)) |> rotx(0.3) |> move((0, 0, 0.2))";
    let moving = export(&shape(body), "", None);
    let still = export(&shape(body).replace("  animate q pingpong period: 2\n", ""), "", None);
    let pos = |g: &Glb| g.floats(&g.doc["meshes"][0]["primitives"][0]["attributes"]["POSITION"]);
    assert_eq!(pos(&moving), pos(&still));
    assert_eq!(still.doc["nodes"].as_array().unwrap().len(), 1);
}

#[test]
fn a_change_of_shape_and_a_shear_and_a_flat_part_are_reported() {
    for (body, why) in [
        ("part p = cube(0.2) ∖ (sphere(0.12) |> scale(1 + 0.3 * q))", "a boolean"),
        ("part p = cube(0.1) |> rotz(0.5 * q) |> scale((1, 1 + q, 1))", "shear"),
        ("part p = sphere(0.1) |> scale(q)", "zero at rest"),
    ] {
        // a still part beside it, because a part with no size has no mesh
        let g = export(&shape(&format!("part base = cube(0.1)\n  {body}")), "", None);
        let notes = g.notes("E-ANIM-TARGET");
        assert!(notes.len() == 1 && notes[0].contains(why) && notes[0].contains("`p`"), "{notes:?}");
        assert!(g.paths().is_empty(), "{body}");
    }
}

#[test]
fn a_jump_of_a_loop_does_not_slide_back() {
    let src = "s = shape {\n  param q: ratio in 0..1 = 0\n  part p = cube(0.1) |> scale(1 + q)\n  animate q loop period: 1\n  part r = cube(0.1) |> move((1, 0, 0))\n  joint j = spin r to:(axis((0, 0, 1)))\n  animate j loop period: 2\n}\n";
    let g = export(src, "", None);
    for t in [0.2, 0.97, 0.999, 1.02, 1.6] {
        let p = &g.world(&["loop"], t)["p"];
        let half = p.iter().map(|x| x.0[0]).fold(0.0, f64::max);
        assert!((half - 0.05 * (1.0 + t.fract())).abs() < 1e-6, "{t}: {half}");
    }
}

#[test]
fn a_named_clip_holds_the_parts_that_it_does_not_move() {
    let src = "s = shape {\n  param q: ratio in 0..1 = 0\n  param w: ratio in 0..1 = 0\n  \
        part a = cube(0.1) |> scale(1 + q)\n  part b = cube(0.1) |> scale((1, 1 + w, 1)) |> move((1, 0, 0))\n  \
        animate q pingpong period: 2\n  animate w pingpong period: 3\n}\n";
    let g = export(src, "", Some(r#"[{"name":"grow","channels":["q"]},{"name":"tall","channels":["w"]}]"#));
    let size = |clip: &str, part: &str, axis: usize| {
        let p = &g.world(&[clip], 1.0)[part];
        let (lo, hi) = p.iter().fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x.0[axis]), h.max(x.0[axis])));
        hi - lo
    };
    assert!((size("grow", "a", 0) - 0.2).abs() < 1e-6 && (size("grow", "b", 2) - 0.1).abs() < 1e-6);
    assert!((size("tall", "a", 0) - 0.1).abs() < 1e-6);
    // each clip names each node, so a player can fade from one to the other
    for a in g.doc["animations"].as_array().unwrap() {
        let nodes: std::collections::BTreeSet<u64> =
            a["channels"].as_array().unwrap().iter().map(|c| c["target"]["node"].as_u64().unwrap()).collect();
        assert_eq!(nodes.len(), 2, "{a}");
    }
}

/// The tables of the live view hold the same motion as the clip.
#[test]
fn the_session_has_a_table_for_each_part_that_moves() {
    let src = shape("part p = cube(0.1) |> scale((1, 1 + q, 1)) |> move((0.3, 0, 0))\n  part c = cube(0.2) ∖ (sphere(0.12) |> move((0, 0, 0.1 * q)))");
    let table = |v: &str| -> Value { serde_json::from_str(v).unwrap() };
    let both = table(&aitna_wasm::channel_tracks(&src, "s.aitna", "", "{}", 5).unwrap());
    // `c` needs a new mesh for each value, so the whole channel does
    assert_eq!(both["parts"], serde_json::json!({}));
    assert_eq!(both["rebuild"], serde_json::json!(["q"]));
    let src = shape("part p = cube(0.1) |> scale((1, 1 + q, 1)) |> move((0.3, 0, 0))");
    let mut s = aitna_wasm::BuildSession::new(&src, "s.aitna", "", "{}");
    let mut steps = 0;
    while !s.motion_step().is_empty() {
        steps += 1;
    }
    // three looks at the domain, the samples of the table, one look between each two of
    // them, and the keys of the clip
    assert!((24..=80).contains(&steps), "{steps}");
    let t = table(&s.channel_tracks(24).unwrap());
    let p = &t["parts"]["q"]["parts"]["p"];
    assert_eq!(t["rebuild"], serde_json::json!([]));
    assert_eq!(p["s"][23], serde_json::json!([1.0, 2.0, 1.0]));
    // nothing scales along x, so the node stays at the origin of the file
    assert_eq!(p["frame"][0], serde_json::json!([0.0, 0.0, 0.0]));
}

/// A `travel` that a param drives has another place on its rail at each value. That is the
/// motion of the joint, and the file has it.
#[test]
fn a_coupled_travel_is_no_loss() {
    let body = "part base = cube(0.05)\n  part car = cube(0.1)\n  \
        let rail: Path = rect(1, 0.6)\n  joint ride = travel car to:rail -> u = q";
    let g = export(&shape(body), "", None);
    assert!(g.notes("E-ANIM-TARGET").is_empty(), "{:?}", g.notes("E-ANIM-TARGET"));
    assert_eq!(g.paths(), ["rotation", "translation"]);
}

/// A copy that rolls about its own straight rail keeps the curve of the rail and changes its
/// turn (`rail_turn`), so the joint is not the same.
#[test]
fn a_copy_that_rolls_about_its_rail_is_reported() {
    let wagon = "wagon = shape {\n  param t: ratio in 0..1 = 0\n  part car = box((-0.05, -0.03, 0), (0.05, 0.03, 0.06))\n  joint ride = travel car to:(polyline([(0, 0, 0), (0, 0, 1)])) -> s = t\n}\n";
    let src = format!("{wagon}{}", shape("  part w = wagon(t: q) |> rotz(q * tau)\n"));
    let notes = export(&src, "", None).notes("E-ANIM-TARGET");
    assert!(notes.iter().any(|n| n.contains("the rail of a joint changes")), "{notes:?}");
}

/// A phase of a sequence: the lid moves for 0.4 of the way only, and it is still at both
/// ends and at the middle of the search.
#[test]
fn a_short_motion_is_found() {
    let lid = "part lid = cube(0.1) |> move((0, 0, max(0, 1 - abs(q - 0.7) / 0.2)))";
    for beside in ["", "part a = cube(0.1) |> move((1, 0, q))\n  "] {
        let g = export(&shape(&format!("{beside}{lid}")), "", None);
        assert!(g.notes("W-ANIM-GEOM").is_empty(), "{:?}", g.notes("W-ANIM-GEOM"));
        // at a key: a kink between two keys is as wrong as the keys are apart
        let top = |t: f64| g.world(&["loop"], t)["lid"].iter().map(|p| p.0[1]).fold(f64::MIN, f64::max);
        assert!((top(0.708_333_333) - 1.008_333).abs() < 1e-4, "{}", top(0.708_333_333));
        assert!((top(0.25) - 0.05).abs() < 1e-7);
    }
}

#[test]
fn two_channels_that_act_only_together_move_the_part() {
    let src = "s = shape {\n  param q: ratio in 0..1 = 0\n  param w: ratio in 0..1 = 0\n  \
        part p = cube(0.1) |> move((q * w, 0, 0))\n  part a = cube(0.1) |> move((1, 0, q))\n  \
        part b = cube(0.1) |> move((2, 0, w))\n  \
        animate q pingpong period: 2\n  animate w pingpong period: 3\n}\n";
    let g = export(src, "", None);
    let tri = |t: f64, p: f64| 1.0 - (2.0 * (t / p).fract() - 1.0).abs();
    for t in [0.5, 1.25, 2.75, 4.5] {
        let x = g.world(&["loop"], t)["p"].iter().map(|p| p.0[0]).fold(f64::MIN, f64::max);
        assert!((x - 0.05 - tri(t, 2.0) * tri(t, 3.0)).abs() < 2e-3, "{t}: {x}");
    }
    // a table holds one channel, so the live view builds this one again
    let t: Value = serde_json::from_str(&aitna_wasm::channel_tracks(src, "s.aitna", "", "{}", 5).unwrap()).unwrap();
    assert_eq!(t["rebuild"], serde_json::json!(["q", "w"]));
}

#[test]
fn a_quick_turn_gets_more_keys() {
    for turns in [10, 20, 48] {
        let body = format!("part p = cube((0.3, 0.1, 0.1)) |> move((0.2, 0, 0)) |> rotz(q * tau * {turns})");
        let g = exact(&shape(&body), by_q, 1e-5);
        assert_eq!(g.paths(), ["rotation"]);
        // the table of the live view has the same turn between two of its poses
        let t: Value = serde_json::from_str(&aitna_wasm::channel_tracks(&shape(&body), "s.aitna", "", "{}", 24).unwrap()).unwrap();
        let n = t["parts"]["q"]["values"].as_array().map_or(usize::MAX, Vec::len);
        assert!(n > 2 * turns, "{turns}: {n} poses");
    }
}

#[test]
fn a_step_of_the_geometry_stays_a_step() {
    let body = "part p = cube(0.1) |> move((floor(q * 4) / 4, 0, 0))";
    let g = exact(&shape(body), by_q, 1e-6);
    assert_eq!(g.paths(), ["translation"]);
    let t: Value = serde_json::from_str(&aitna_wasm::channel_tracks(&shape(body), "s.aitna", "", "{}", 24).unwrap()).unwrap();
    assert_eq!(t["rebuild"], serde_json::json!(["q"]));
}

/// A quick phase with an end: `q` goes from 0.31 to 0.35 between two even keys. A key stands
/// at each corner of the motion, and the clip does not get more keys everywhere (AF-471).
#[test]
fn a_corner_of_the_motion_gets_a_key() {
    let ramp = "min(1, max(0, (q - 0.31) / 0.04))";
    for (form, keys) in [
        (format!("cube(0.1) |> move(({ramp}, 0, 0))"), 53),
        (format!("cube((0.3, 0.1, 0.1)) |> move((0, 0.2, 0.2 * {ramp}))"), 53),
        // a curve beside the corners: the even keys are enough for it
        (format!("cube(0.1) |> move(({ramp}, q * q, 0))"), 53),
    ] {
        let g = exact(&shape(&format!("part p = {form}")), by_q, 1e-3);
        let s = &g.doc["animations"][0]["samplers"][0];
        assert_eq!(g.floats(&s["input"]).len(), keys, "{form}");
    }
}

/// At a corner a player is farthest from the motion, so the limit of 2 % holds there. The
/// corners stand at many places between the even keys, some of them beside one (AF-471).
#[test]
fn the_limit_holds_at_each_corner() {
    // the start of each phase, and its length, in shares of `q`; 1/24 of it is one key
    let phases: Vec<(f64, f64)> = (0..14)
        .map(|i| (0.1 + (i as f64 * 0.618_034).fract() * 0.6, 0.02 + (i as f64 * 0.414_214).fract() * 0.2))
        .chain([(5.03 / 24.0, 0.05), (6.97 / 24.0, 0.045), (10.0 / 24.0, 0.05)])
        .collect();
    let ramp = |q: f64, (a, w): (f64, f64)| ((q - a) / w).clamp(0.0, 1.0);
    let body: Vec<String> = phases
        .iter()
        .enumerate()
        .map(|(i, (a, w))| format!("part p{i} = cube(0.1) |> move((min(1, max(0, (q - {a:.9}) / {w:.9})), {i}, 0))"))
        .collect();
    let g = export(&shape(&body.join("\n  ")), "", None);
    let x = |t: f64, i: usize| g.world(&["loop"], t)[&format!("p{i}")][0].0[0];
    let mut far: f64 = 0.0;
    for (i, p) in phases.iter().enumerate() {
        for q in [p.0, p.0 + p.1 / 2.0, p.0 + p.1] {
            for t in [q, 2.0 - q] {
                far = far.max((x(t, i) - x(0.0, i) - ramp(q, *p)).abs());
            }
        }
    }
    assert!(far <= 0.02, "{far} of the way");
    let s = &g.doc["animations"][0]["samplers"][0];
    let n = g.floats(&s["input"]).len();
    assert!(n <= 49 + 4 * phases.len(), "{n} keys");
}

/// In a clip of many loops a key is far from the next one, and a span is a small share of the
/// clip. A turn is a curve there too, and no key stands at its bends (AF-471).
#[test]
fn a_curve_in_a_long_clip_has_no_corner() {
    let src = "s = shape {
  param q: angle in 0..tau = 0
  part base = cube(0.1)
  part arm = cube((0.4, 0.1, 0.1)) |> roty(q) |> move((1, 0, 0))
  part lid = cube(0.1) |> move((2, 0, 0))
  joint j = hinge lid to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> a: angle in -1..1 rest: 0
  animate q loop period: 1.21 ease: sine.inOut
  animate j loop period: 2.72 ease: sine.inOut
}
";
    let g = export(src, "", None);
    for s in g.doc["animations"][0]["samplers"].as_array().unwrap() {
        let n = g.floats(&s["input"]).len();
        assert!(n <= 2401 + 2 * 400, "{n} keys");
    }
}

/// The size of a part can change with a corner. Its weights get keys there alone (AF-471).
#[test]
fn a_corner_in_the_change_of_a_size_is_in_the_clip() {
    let body = "part p = cube(0.1 + 0.1 * min(1, max(0, (q - 0.31) * 3)) - 0.05 * max(0, q - 0.8))";
    within_the_limit(&shape(body), "generic");
    let g = export(&shape(body), "", None);
    let s = &g.doc["animations"][0]["samplers"][0];
    let n = g.floats(&s["input"]).len();
    assert!(n < 49 + 6 * 12, "{n} keys for six corners");
}

/// The region of a finish moves with its part, so no colour changes.
#[test]
fn a_region_that_moves_with_its_part_is_no_paint() {
    let red = "with: material(base_colour: (1, 0, 0))";
    let on = |at: &str, part: &str| {
        shape(&format!("part p = cube(0.1){part}\n  finish (planar(normal: (0, 0, 1){at}) on p) {red}"))
    };
    for part in [" |> move((0, 0, q))", " |> rotx(q * tau / 9) |> move((0, 0, 0.3))"] {
        let g = export(&on("", part), "", None);
        assert!(g.notes("W-ANIM-MATERIAL").is_empty(), "{part}: {:?}", g.notes("W-ANIM-MATERIAL"));
    }
}

/// Equal shapes at other places come from ONE realize. Each keeps a motion of its own, and
/// the one that stands still keeps none.
#[test]
fn equal_parts_that_share_a_realize_move_on_their_own() {
    let one = "cube((0.1, 0.2, 0.3)) |> round(0.02)";
    let body = format!(
        "let brick: Solid = {one}\n  part still = brick |> rotz(0.4) |> move((-1, 0, 0))\n  \
         part grows = brick |> rotz(0.4) |> scale(1 + q)\n  \
         part goes = brick |> rotz(0.4) |> move((1, 0, q))\n  \
         part turns = brick |> rotz(0.4 + q * tau / 4) |> move((2, 0, 0))\n  \
         part twin = brick |> rotz(0.4 + q * tau / 4) |> move((3, 0, 0))"
    );
    let g = exact(&shape(&body), by_q, 1e-6);
    assert_eq!(g.paths(), ["rotation", "scale", "translation"]);
    assert_eq!(g.review["animation"]["parts"], serde_json::json!(["goes", "grows", "turns", "twin"]));
    let nodes = g.doc["nodes"].as_array().unwrap();
    assert!(!nodes.iter().any(|n| n["name"] == "still__motion"));
    // one mesh in the file, and each node holds a place
    let mesh = |name: &str| nodes.iter().find(|n| n["name"] == name).unwrap()["mesh"].clone();
    for name in ["grows", "goes", "turns", "twin"] {
        assert_eq!(mesh(name), mesh("still"), "{name}");
    }
}

/// Two equal parts share their vertices: a param scales one, and the other stands still.
#[test]
fn one_of_two_equal_parts_grows() {
    for joint in ["", "joint j = hinge grows to:(axis(segment((1, 0, 0), (1, 1, 0)))) -> a = q\n  "] {
        let g = exact(
            &shape(&format!(
                "let brick: Solid = cyl(0.1, 0.3) |> rotx(0.7)\n  part still = brick |> move((-1, 0, 0))\n  \
                 part grows = brick |> scale(1 + q) |> move((1, 0.2, 0.3))\n  {joint}"
            )),
            by_q,
            1e-6,
        );
        assert!(g.paths().contains(&"scale".to_string()));
        assert_eq!(g.review["animation"]["parts"], serde_json::json!(["grows"]));
        assert_eq!(g.doc["meshes"].as_array().unwrap().len(), 1);
    }
}

/// A `fn` of the shape reads the param, and the part names the `fn` only. A joint next to it
/// moves with the same param, so nothing else shows that the part stands still.
#[test]
fn a_part_that_moves_through_a_fn_moves_in_the_clip() {
    let joint = "part arm = cube(0.1) |> move((-1, 0, 0))\n  \
        joint turn = hinge arm to:(axis(segment((-1, 0, 0), (-1, 0, 1)))) -> a = q\n  ";
    for body in [
        "let up: length = 0.3 * q\n  fn at(x: length): Vec3 = (x, 0, up)\n  part p = cube(0.1) |> move(at(0.4))",
        "fn up(x: length): length = x * q\n  fn at(x: length): Vec3 = (x, 0, up(x))\n  \
         part p = cube(0.1) |> rotz(up(1)) |> move(at(0.4))",
        "fn up(x: length): length = x * q\n  let to: Vec3 = (0.4, 0, up(0.3))\n  part p = cube(0.1) |> move(to)",
        "fn at(x: length): Vec3 = (x, 0, q)\n  part host = cube(0.1)\n  part p = cyl(0.02, 0.1)\n  attach p to:(frame(origin: at(0.4), normal: (0, 0, 1), up: (1, 0, 0)))",
    ] {
        let g = exact(&shape(&format!("{joint}{body}")), by_q, 1e-6);
        assert!(g.review["animation"]["parts"].to_string().contains("p"), "{}\n{body}", g.review["animation"]);
    }
}

/// Most keys compile only what the channels reach. Each way to reach a part is here, next
/// to a part that nothing moves.
#[test]
fn a_part_that_moves_through_another_one_is_in_the_short_compile() {
    let still = "part still = cube(0.2) |> round(0.02) |> move((-2, 0, 0))\n  ";
    for body in [
        // a rider, and a rider of the rider
        "part host = cube(0.1) |> move((0, 0, q))\n  part rider = cyl(0.02, 0.1)\n  part top = cube(0.03)\n  \
         attach rider to:(host @ center)\n  attach top to:(rider @ center)",
        // an anchor on a part that moves
        "part host = cube(0.1) |> rotz(q)\n  anchor seat = (planar(normal: (1, 0, 0)) on host) @ center\n  \
         part rider = cyl(0.02, 0.1)\n  attach rider to:seat",
        // a `let` and a `fn`
        "let up: length = 0.3 * q\n  fn at(x: length): Vec3 = (x, 0, up)\n  part p = cube(0.1) |> move(at(0.4))",
        // a joint that seats a part on one that moves
        "part host = cube(0.1) |> move((0, 0, q))\n  part arm = cyl(0.02, 0.3)\n  \
         joint turn = hinge arm to:(axis(segment((0, 0, 0), (0, 1, 0)))) -> a = 0.5 * q",
    ] {
        let g = exact(&shape(&format!("{still}{body}")), by_q, 1e-6);
        let moved = g.review["animation"]["parts"].to_string();
        assert!(!moved.contains("still") && moved.len() > 4, "{moved}: {body}");
    }
    // An engraved part is a boolean whose tool moves too, and that is reported. The short
    // compile keeps the relief, or the part would seem to move as one body.
    let host = "part host = cube(0.2) |> move((0, 0, q))\n  surface face = planar(normal: (0, 0, 1)) on host\n  \
        surface mark = (disc(0.04) on face) @ (50%, 50%)\n  engrave mark depth:0.01";
    let notes = export(&shape(&format!("{still}{host}")), "", None).notes("E-ANIM-TARGET");
    assert!(notes.len() == 1 && notes[0].contains("host"), "{notes:?}");
}

/// A random way from the param `q` to a value: through `let`s, `fn`s that read it or take
/// it, blocks, closures and the params of sub-shapes, and then to the place of a part.
struct Way {
    seed: u64,
    file: String,
    names: usize,
}

impl Way {
    fn pick(&mut self, n: u64) -> u64 {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.seed >> 33) % n
    }

    fn name(&mut self) -> String {
        self.names += 1;
        format!("n{}", self.names)
    }

    /// Statements of a shape that carry the length `e` some steps on, and what reads it there.
    fn carry(&mut self, mut e: String) -> (String, String) {
        let mut out = String::new();
        for _ in 0..self.pick(4) {
            let (n, m) = (self.name(), self.name());
            let (text, next) = match self.pick(6) {
                0 => (format!("let {n}: length = 0.9 * {e}"), n),
                1 => (format!("fn {n}(x: length): length = x + {e}"), format!("{n}(0.05)")),
                2 => (format!("fn {n}(x: length): length = {{ let {m} = x + {e}  result {m} }}"), format!("{n}(0.02)")),
                3 => (format!("fn {n}(x: length): length = 0.8 * x"), format!("{n}({e})")),
                4 => {
                    self.file += &format!("fn {n}(x: length): length = 1.1 * x\n");
                    (String::new(), format!("{n}(x: {e})"))
                }
                _ => (format!("param {n}: length = 1.05 * {e}"), n),
            };
            out += &format!("  {text}\n");
            e = next;
        }
        (out, e)
    }

    /// A part `p` that the length `e` moves, with the statements before it.
    fn part(&mut self, e: String, deep: u64) -> String {
        let (mut out, e) = self.carry(e);
        let n = self.name();
        out += &match self.pick(if deep > 1 { 7 } else { 9 }) {
            0 => format!("  part p = cube(0.1) |> move((0.2, 0, {e}))"),
            1 => format!("  part p = cube((0.1, 0.2, 0.1)) |> rotz(2 * ({e}))"),
            2 => format!("  part p = cube(0.1) |> scale(1 + ({e}))"),
            3 => format!("  fn {n}(x: length): Vec3 = (x, 0, {e})\n  part p = cube(0.1) |> move({n}(0.2))"),
            4 => format!("  fn {n}(x: length): Solid = cube(0.1) |> move((x, 0, {e}))\n  part p = {n}(0.2)"),
            5 => format!("  part h = cube(0.1) |> move((0, 0, {e}))\n  part p = cube(0.05)\n  attach p to:(h @ center)"),
            6 => format!(
                "  anchor {n} = frame(origin: (0, 0.1, {e}), normal: (0, 0, 1), up: (1, 0, 0))\n  \
                 part p = cube(0.05)\n  attach p to:{n}"
            ),
            k => {
                let inner = self.part("u".into(), deep + 1);
                self.file += &format!("w{n} = shape {{\n  param u: length = 0\n{inner}\n}}\n");
                match k {
                    7 => format!("  part p = w{n}(u: {e})"),
                    _ => format!("  part p = map(count: 2) of {{ i: index -> w{n}(u: {e}) |> move((i * 0.4, 0, 0)) }}"),
                }
            }
        };
        out
    }
}

/// The export skips the work that it can prove away, from a static read of the program. So
/// each clip must be the one of a full build at each moment, whatever way the param takes.
/// The joint moves with the same param: a part that stands still gives no other sign.
#[test]
fn each_way_from_the_param_to_a_part_is_in_the_clip() {
    let mut moved = 0;
    // `AITNA_WAYS=600` with `--release` looks at more of them, by hand
    let count: u64 = std::env::var("AITNA_WAYS").map_or(40, |n| n.parse().expect("a number"));
    for seed in 0..count {
        let mut way = Way { seed: seed * 7919 + 1, file: String::new(), names: 0 };
        way.pick(2);
        let body = way.part("0.3 * q".into(), 0);
        let src = format!(
            "{}s = shape {{\n  param q: ratio in 0..1 = 0\n  part still = cube(0.1) |> move((-2, 0, 0))\n  \
             part arm = cube(0.1) |> move((-1, 0, 0))\n  \
             joint turn = hinge arm to:(axis(segment((-1, 0, 0), (-1, 0, 1)))) -> a = q\n{body}\n  \
             animate q pingpong period: 2\n}}\n",
            way.file
        );
        let g = exact(&src, by_q, 1e-5);
        assert!(g.notes("W-ANIM-GEOM").is_empty(), "{seed}: {:?}\n{src}", g.notes("W-ANIM-GEOM"));
        moved += u64::from(g.paths() != ["rotation"] || g.review["animation"]["parts"].is_array());
    }
    assert!(moved > count * 3 / 4, "{moved} of {count} programs move a part");
}

#[test]
fn an_array_moves_as_its_parts_do() {
    let one = "((cube((0.2, 0.1, 0.1)) ∖ cyl(0.02, 1)) |> bevel(0.004))";
    let row = format!("group([{one} |> move((-0.5, 0, 0)), {one} |> rotz(0.4) |> move((0.5, 0, 0.1)), {one} |> move((0, 0.6, 0))])");
    for (i, body) in [
        format!("part p = {row} |> scale(1 + q) |> move((0.4, 0, 0.1))"),
        format!("part p = {row} |> scale((1, 1 + q, 1)) |> rotx(0.3)"),
        format!("part p = {row} |> scale(q + 0.001)"),
        format!("part p = {row} |> scale(1 + q)\n  part r = {row} |> move((2, 0, 0))"),
        format!("part p = {row} |> scale(1 + q)\n  part r = {row} |> scale(2 - q) |> move((3, 0, 0))\n  let red: Material = material(base_colour: (1, 0, 0))\n  finish p with: red"),
        format!("part p = map(count: 4) of {{ k: index -> {one} |> move((k * 0.4, 0, 0)) }} |> scale(1 + q)\n  joint j = hinge p to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> a = q"),
    ].iter().enumerate() {
        let g = exact(&shape(body), by_q, 1e-5);
        assert!(!g.paths().is_empty(), "case {i} has no motion");
    }
}

/// `animate` takes the name of a joint, a param or a DOF, and a joint and a param come
/// before the DOF (AF-304).
#[test]
fn animate_with_the_name_of_a_dof_moves_its_joint() {
    let hub = |rest: &str| {
        format!(
            "s = shape {{\n  part hub = cube(0.1)\n  part vane = cube(0.1) |> move((1, 0, 0))\n  \
             {rest}\n}}\n"
        )
    };
    let z = "to:axis(segment((0, 0, 0), (0, 0, 1)))";
    let moved = |src: &str| {
        let g = export(src, "", None);
        assert!(g.notes("W-ANIM-GEOM").is_empty(), "{src}");
        let (a, b) = (g.world(&["loop"], 0.0), g.world(&["loop"], 0.7));
        a.keys().filter(|k| apart(&a[*k], &b[*k]).0 > 1e-3).cloned().collect::<Vec<_>>()
    };
    let one = |name: &str| {
        hub(&format!("joint turn = hinge hub {z} -> q: angle in 0..1 rest: 0\n  animate {name} pingpong period: 2"))
    };
    assert_eq!(moved(&one("q")), ["hub"]);
    assert_eq!(export(&one("q"), "", None).bin, export(&one("turn"), "", None).bin);
    // the loop of a spin is the loop of its joint, whatever the name of the DOF
    let spins = format!("joint a = spin hub {z} -> q: angle in 0..tau\n  joint b = spin vane {z} -> q: angle in 0..tau");
    assert_eq!(moved(&hub(&spins)), ["hub", "vane"]);
    // `--clip` takes the name of the joint or of the DOF, and not one that two joints have
    let clip = |src: &str, name: &str| {
        let spec = format!(r#"[{{"name":"idle","channels":["{name}"]}}]"#);
        export(src, "", Some(&spec))
    };
    let own = hub(&format!("joint turn = spin hub {z} -> q: angle in 0..tau"));
    for src in [own.as_str(), &one("q"), &one("turn")] {
        for name in ["q", "turn"] {
            assert_eq!(clip(src, name).doc["animations"][0]["name"], "idle", "{name}: {src}");
        }
    }
    let two = clip(&hub(&spins), "q");
    assert!(two.doc["animations"].is_null() && two.review.to_string().contains("['a', 'b']"), "{}", two.review);
    // a param comes first
    let both = format!(
        "param q: angle in 0..1 = 0\n  part arm = cube(0.1) |> move((2, 0, 0)) |> rotz(q, about: origin)\n  \
         joint turn = hinge hub {z} -> q: angle in 0..1 rest: 0\n  animate q pingpong period: 2"
    );
    assert_eq!(moved(&hub(&both)), ["arm"]);
    // a joint in an instance
    let nested = format!("{}s = shape {{\n  part c = u\n}}\n", one("q").replacen("s =", "u =", 1));
    assert_eq!(moved(&nested), ["c__hub"]);
}

// ---- a SIZE that moves: morph targets ----

/// Compare the clip of `src` with the exact form to the tolerance that the review states,
/// and give the review's row of its one shape.
fn within_the_limit(src: &str, target: &str) -> Value {
    let g = export_for(src, "", None, target);
    assert!(g.notes("E-ANIM-TARGET").is_empty(), "{:?}\n{src}", g.notes("E-ANIM-TARGET"));
    let shape = g.review["animation"]["shapes"][0].clone();
    let limit = shape["limit"].as_f64().unwrap_or_else(|| panic!("{}\n{src}", g.review));
    for t in MOMENTS {
        let (played, still) = (g.world(&["loop"], t), export(src, &by_q(t), None));
        for (name, pts) in still.world(&[], 0.0) {
            let (p, n) = apart(&played[&name], &pts);
            // the measure looks at the middle between the keys, and a moment can be elsewhere
            // The targets are chosen for the points, so a normal can be 1.4° away.
            assert!(p < 1.05 * limit && n < 2.5e-2, "{name} at {t}: {p} m, {limit}, normal {n}\n{src}");
        }
    }
    shape
}

/// Each head of `vocab.RESIZES`, and the corner of a flat region.
#[test]
fn each_size_that_the_checker_permits_is_in_the_clip() {
    for (form, targets) in [
        ("cube(0.1 + 0.1 * q)", 1),
        ("box((0, 0, 0), (0.1, 0.1 + 0.1 * q, 0.2))", 1),
        ("cyl(0.1 + 0.05 * q, 0.2 + 0.2 * q)", 1),
        ("cone(0.1, 0.2 + 0.1 * q, 0.02 + 0.03 * q)", 1),
        ("prism(5, 0.1 + 0.1 * q, 0.2)", 1),
        ("sphere(0.1 + 0.1 * q)", 1),
        ("disc(0.1 + 0.1 * q) |> extrude(0.1)", 1),
        ("quad(0.1 + 0.1 * q, 0.2) |> extrude(0.1 + 0.1 * q)", 1),
        ("square(0.1 + 0.1 * q) |> extrude(0.1)", 1),
        ("ngon(6, 0.1 + 0.1 * q) |> extrude(0.1)", 1),
        ("polygon([(0, 0), (0.2, 0), (0.1, 0.1 + 0.1 * q)]) |> extrude(0.1)", 1),
        ("annulus(0.05, 0.1 + 0.05 * q) |> extrude(0.1)", 1),
        ("sector(0.1 + 0.1 * q, 0, 1) |> extrude(0.1)", 1),
        ("quad(0.2 + 0.1 * q, 0.2) |> round(0.02 + 0.03 * q) |> extrude(0.1)", 1),
        ("loft([disc(0.1), disc(0.05 + 0.05 * q) |> move((0, 0, 0.2))])", 1),
        ("loft([disc(0.03), disc(0.05 + 0.03 * q) |> move((0, 0, 0.1 / (1 + q))), disc(0.02) |> move((0, 0, 0.2))])", 4),
    ] {
        let s = within_the_limit(&shape(&format!("part p = {form}")), "generic");
        assert!(s["targets"].as_u64().unwrap() <= targets, "{form}: {s}");
    }
}

/// The part that grows has targets for its own vertices, and its equals still share theirs.
#[test]
fn one_of_three_equal_parts_changes_its_shape() {
    for first in [true, false] {
        let grows = "part grows = cyl(0.1 + 0.05 * q, 0.3) |> rotx(0.7) |> move((1, 0.2, 0.3))\n  ";
        let still = "part a = cyl(0.1, 0.3) |> rotx(0.7) |> move((-1, 0, 0))\n  \
            part b = cyl(0.1, 0.3) |> rotx(0.2) |> move((0, 0, 0))\n  ";
        let body = if first { format!("{grows}{still}") } else { format!("{still}{grows}") };
        within_the_limit(&shape(&body), "generic");
        let g = export(&shape(&body), "", None);
        let mesh = |name: &str| {
            let nodes = g.doc["nodes"].as_array().unwrap();
            nodes.iter().find(|n| n["name"] == name).unwrap()["mesh"].clone()
        };
        assert!(mesh("a") == mesh("b") && mesh("a") != mesh("grows"));
    }
}

/// Equal corners of a textured part are one vertex, and the targets have the same vertices.
#[test]
fn a_textured_part_changes_its_shape() {
    let steel = "with: material(base_colour: pattern(checker, pitch: 0.05), roughness: 0.4)";
    for form in ["cyl(0.1 + 0.05 * q, 0.2)", "loft([disc(0.03), disc(0.05 + 0.03 * q) |> move((0, 0, 0.2))])"] {
        let src = shape(&format!("part p = {form}\n  finish p {steel}"));
        within_the_limit(&src, "generic");
        let g = export(&src, "", None);
        let prim = &g.doc["meshes"][0]["primitives"][0];
        let count = |i: &Value| g.doc["accessors"][i.as_u64().unwrap() as usize]["count"].as_u64().unwrap();
        let n = count(&prim["attributes"]["POSITION"]);
        assert!(prim["attributes"]["TEXCOORD_0"].is_u64() && n < count(&prim["indices"]), "{n} vertices");
        assert_eq!(count(&prim["targets"][0]["POSITION"]), n);
        assert_eq!(count(&prim["targets"][0]["NORMAL"]), n);
    }
}

/// A size that grows for a short time only, and one that two channels grow together.
#[test]
fn a_size_that_one_look_at_a_channel_does_not_show_is_in_the_clip() {
    let short = "part p = cyl(0.1 + 0.05 * max(0, 1 - abs(q - 0.7) / 0.2), 0.2)";
    let g = export(&shape(short), "", None);
    assert_eq!(g.paths(), ["weights"], "{}", g.review);
    let wide = |g: &Glb, t: f64| g.world(&["loop"], t)["p"].iter().map(|p| p.0[0]).fold(f64::MIN, f64::max);
    assert!((wide(&g, 0.7) - 0.15).abs() < 1e-3 && (wide(&g, 0.25) - 0.1).abs() < 1e-7);
    let both = "s = shape {\n  param q: ratio in 0..1 = 0\n  param w: ratio in 0..1 = 0\n  \
        part p = cyl(0.1 + 0.05 * q * w, 0.2)\n  \
        animate q pingpong period: 2\n  animate w pingpong period: 2\n}\n";
    let g = export(both, "", None);
    assert_eq!(g.paths(), ["weights"], "{}", g.review);
    assert!((wide(&g, 0.5) - 0.1125).abs() < 1e-3 && (wide(&g, 1.0) - 0.15).abs() < 1e-6);
}

#[test]
fn a_size_a_turn_and_a_joint_compose() {
    let body = "part arm = cyl(0.03, 0.2)\n  \
        part fore = loft([disc(0.03 + 0.02 * q), disc(0.02) |> move((0, 0, 0.2))]) |> rotz(0.4) |> move((0, 0, 0.2))\n  \
        part ball = cube(0.05 + 0.02 * q) |> scale((1, 1 + q, 1)) |> move((0.3, 0.1 * q, 0))\n  \
        joint elbow = hinge fore to:(axis(segment((0, -1, 0.2), (0, 1, 0.2)))) -> a = q";
    let g = export(&shape(body), "", None);
    assert_eq!(g.paths(), ["rotation", "scale", "weights"]);
    assert_eq!(g.review["animation"]["shapes"].as_array().unwrap().len(), 2);
    for t in MOMENTS {
        let still = export(&shape(body), &by_q(t), None).world(&[], 0.0);
        for (name, pts) in g.world(&["loop"], t) {
            let (p, n) = apart(&pts, &still[&name]);
            assert!(p < 2e-5 && n < 2e-3, "{name} at {t}: {p}, {n}");
        }
    }
}

/// A bend of five radians: four straight offsets do not hold it, and more of them do. The error
/// has the number that a player of the file finds.
#[test]
fn a_large_bend_is_refused_for_the_target_that_cannot_show_it() {
    let cut = |s: f64| {
        format!(
            "(quad(0.03, 0.03) |> roty((0.3 + 5 * q) * {s}) |> move(((1 - cos((0.3 + 5 * q) * {s})) / (0.3 + 5 * q) * 0.4, \
             0, sin((0.3 + 5 * q) * {s}) / (0.3 + 5 * q) * 0.4)))"
        )
    };
    let cuts: Vec<String> = (0..7).map(|k| cut(k as f64 / 6.0)).collect();
    let src = shape(&format!("part p = loft([{}])", cuts.join(", ")));
    let g = export(&src, "", None);
    let row = &g.review["animation"]["shapes"][0];
    assert!(row.is_object(), "{}", g.review);
    let (error, limit) = (row["error"].as_f64().unwrap(), row["limit"].as_f64().unwrap());
    let notes = g.notes("E-ANIM-TARGET");
    assert!(error > limit && notes.len() == 1 && notes[0].contains("4 morph targets"), "{row} {notes:?}");
    let at = row["at"]["time"].as_f64().unwrap();
    let still = export(&src, &by_q(at), None).world(&[], 0.0);
    let (seen, _) = apart(&g.world(&["loop"], at)["p"], &still["p"]);
    assert!((seen / error - 1.0).abs() < 0.01, "the review says {error}, and the file has {seen}");
    let s = within_the_limit(&src, "three");
    assert!(s["targets"].as_u64().unwrap() > 4, "{s}");
}

#[test]
fn a_named_clip_takes_the_shape_of_another_clip_back_to_rest() {
    let src = "s = shape {\n  param q: ratio in 0..1 = 0\n  param w: ratio in 0..1 = 0\n  \
        part a = cyl(0.1 + 0.1 * q, 0.1)\n  part b = cube(0.1) |> scale(1 + w) |> move((1, 0, 0))\n  \
        animate q pingpong period: 2\n  animate w pingpong period: 3\n}\n";
    let g = export(src, "", Some(r#"[{"name":"grow","channels":["q"]},{"name":"tall","channels":["w"]}]"#));
    let wide = |clip: &str| g.world(&[clip], 1.0)["a"].iter().map(|x| x.0[0]).fold(0.0, f64::max);
    assert!((wide("grow") - 0.2).abs() < 1e-5 && (wide("tall") - 0.1).abs() < 1e-7);
    let paths = |k: usize| g.doc["animations"][k]["channels"].as_array().unwrap().iter()
        .filter(|c| c["target"]["path"] == "weights").count();
    assert_eq!([paths(0), paths(1)], [1, 1], "the second clip holds the rest shape");
}

/// Two params of one joint, and each moves on its own clock (AF-496). `q` goes up and back in
/// 2 s, and `w` goes from 0.2 to 1 in 1 s and starts again.
fn by_two(body: &str) -> String {
    format!(
        "limb = shape {{\n  param a: ratio in 0..1 = 0\n  param b: ratio in 0..1 = 0\n  part base = cube(0.1)\n  \
         part tip = cube(0.1) |> move((0.3, 0, 0))\n  joint j = slide tip to: (segment((0.3, 0, 0), (0.3, 0, 1))) -> s = a * b\n}}\n\
         s = shape {{\n  param q: ratio in 0..1 = 0\n  param w: ratio in 0..1 = 0.2\n  part a = cube(0.1)\n  \
         part b = cube(0.1) |> move((0.3, 0, 0))\n  {body}\n  animate q pingpong period: 2\n  \
         animate w over 0.2..1 loop period: 1\n}}\n"
    )
}

const RAIL: &str = "joint j = slide b to: (segment((0.3, 0, 0), (0.3, 0, 1)))";

#[test]
fn two_params_of_one_joint_move_it_together() {
    let at = |t: f64| format!("{{\"q\": {}, \"w\": {}}}", fold(t), 0.2 + 0.8 * t.fract());
    for body in [
        format!("{RAIL} -> s = q * w"),
        // a slide that turns too, a second joint of `q` alone, and a joint below the first one
        format!(
            "{RAIL} -> s = q * w\n  part c = cube(0.05) |> move((0.3, 0.1, 0))\n  \
             joint k = hinge c on j to: (axis(segment((0.3, 0, 0), (0.3, 0.1, 0)))) -> r = q\n  \
             part d = cube(0.05) |> move((0.3, 0.2, 0))\n  \
             joint m = hinge d on j to: (axis(segment((0.3, 0, 0), (0.3, 0.2, 0)))) -> r = w - q"
        ),
        // the chain q – j – w – m has no joint with all of them
        format!(
            "param v: ratio in 0..1 = 0\n  {RAIL} -> s = q * w\n  part d = cube(0.05) |> move((0.6, 0, 0))\n  \
             joint m = slide d to: (segment((0.6, 0, 0), (0.6, 0, 1))) -> s = w * (1 - v)"
        ),
        // through an instance
        "part l = limb(a: q, b: w)".to_string(),
        // `q` also shapes a part, so one compile cannot serve all the keys
        format!("{RAIL} -> s = q * w\n  part c = cube(0.1) |> scale(1 + q) |> move((0.8, 0, 0))"),
    ] {
        exact(&by_two(&body), at, 2e-3);
    }
}

/// The two jump at their own moments: `w` starts again each second, and the step of `q` is a jump
/// of the joint where `w` is anything but 0.
#[test]
fn a_joint_of_two_params_jumps_where_each_of_them_does() {
    let g = export(&by_two(&format!("{RAIL} -> s = w * floor(2 * q + 0.25) / 2")), "", None);
    let z = |t: f64| g.world(&["loop"], t)["b"].iter().map(|p| p.0[1]).fold(f64::MIN, f64::max) - 0.05;
    let want = |t: f64| (0.2 + 0.8 * t.fract()) * (2.0 * fold(t) + 0.25).floor() / 2.0;
    for t in [0.3, 0.374, 0.376, 0.874, 0.876, 0.999, 1.001, 1.124, 1.126, 1.624, 1.626, 1.9] {
        assert!((z(t) - want(t)).abs() < 1e-3, "{t}: {} for {}", z(t), want(t));
    }
}

/// One node plays one clip, and one line at a time. The file cannot hold these, and says so.
#[test]
fn a_joint_with_two_clips_or_two_lines_is_reported() {
    let rig = |lines: &str| {
        format!(
            "s = shape {{\n  param q: ratio in 0..1 = 0\n  param w: ratio in 0..1 = 0.5\n  part a = cube(0.1)\n  \
             part b = cube(0.1) |> move((0.3, 0, 0))\n  {RAIL} -> s = q * w\n{lines}\n}}\n"
        )
    };
    for (lines, want) in [
        ("  animate q loop period: 2\n  animate w once period: 2", Some("one node plays one clip")),
        ("  animate q loop period: 2\n  clip go = { animate w loop period: 2 }", Some("one node plays one clip")),
        ("  animate q loop period: 2\n  animate j over 0..0.5 loop period: 2", Some("Animate the param or the joint")),
        ("  animate j over 0..0.5 loop period: 2\n  animate q loop period: 2", Some("Animate the param or the joint")),
        // a player shows one of these, and never both
        ("  clip go = { animate q loop period: 2 }\n  clip up = { animate w loop period: 2 }", None),
    ] {
        let notes = export(&rig(lines), "", None).notes("E-ANIM-TARGET");
        match want {
            Some(w) => assert!(notes.iter().any(|n| n.contains(w)), "{lines}: {notes:?}"),
            None => assert!(notes.is_empty(), "{lines}: {notes:?}"),
        }
    }
}

/// The live view takes the exact function of the two params. A joint that has none gets a new
/// build for each value: a table holds one param.
#[test]
fn the_live_view_moves_a_joint_of_two_params() {
    let tables = |dof: &str| -> Value {
        let mut s = aitna_wasm::BuildSession::new(&by_two(&format!("{RAIL} -> s = {dof}")), "s.aitna", "", "{}");
        while !s.motion_step().is_empty() {}
        serde_json::from_str(&s.channel_tracks(24).unwrap()).unwrap()
    };
    let exact = tables("q * w");
    assert_eq!(exact["curves"]["joints"], serde_json::json!(["j"]));
    assert_eq!(exact["rebuild"], serde_json::json!([]));
    let table = tables("w * hash(floor(9 * q), 3)");
    assert!(table["curves"].is_null(), "{}", table["curves"]);
    assert_eq!(table["channels"], serde_json::json!({}));
    assert_eq!(table["rebuild"], serde_json::json!(["q", "w"]));
}

/// Two clocks that meet only after a long time make a clip with hundreds of corners (AF-507).
/// Each corner once cost a pass over all keys, and this export did not end.
#[test]
fn a_clip_with_many_corners_ends() {
    let src = |p: f64, q: f64| {
        format!(
            "s = shape {{\n  param t: ratio in 0..1 = 0\n  part arm = cube(0.5)\n  \
             joint j = slide arm to: (segment((0, 0, 0), (1, 0, 0))) -> slip: ratio in 0..1 rest: 0\n  \
             part b = cube(0.5) |> scale((1, 1, 1 + t)) |> move((3, 0, 0))\n  \
             animate slip pingpong period: {p}\n  animate t pingpong period: {q}\n}}\n"
        )
    };
    let start = std::time::Instant::now();
    let g = export(&src(2.38, 1.51), "", None);
    assert!(g.notes("E-ANIM-TARGET").is_empty());
    let long = g.notes("W-ANIM-KEYS");
    assert!(long[0].contains("2.38 s and 1.51 s meet again only after 359.38 s"), "{long:?}");
    assert!(long[0].contains("2.4 s and 1.5 s meet after 12 s"), "{long:?}");
    // 4,700 turns are more than a clip has keys, so no work goes into them
    let g = export(&src(2.381, 1.513), "", None);
    let quick = g.notes("E-ANIM-TARGET");
    assert!(quick[0].contains("quicker than the most keys"), "{quick:?}");
    assert!(quick[0].contains("2.381 s and 1.513 s meet again only after 3602.453 s"), "{quick:?}");
    // half a second each on one core; without the repair, minutes
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
