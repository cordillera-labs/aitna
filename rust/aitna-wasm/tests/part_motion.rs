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
    let out = aitna_wasm::realize_glb_with_overlays(
        src, "s.aitna", params, "{}", clips.map(String::from), None, None,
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
                let vals = self.floats(&s["output"]);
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
                let pos = self.floats(&p["attributes"]["POSITION"]);
                let nrm = self.floats(&p["attributes"]["NORMAL"]);
                let cof = cofactors(&m);
                for (x, y) in pos.iter().zip(&nrm) {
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
    assert!(g.notes("W-ANIM-GEOM").is_empty());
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
        ("part p = cube(0.2) ∖ (sphere(0.12) |> scale(1 + 0.3 * q))", "its shape changes"),
        ("part p = cube(0.1) |> rotz(0.5 * q) |> scale((1, 1 + q, 1))", "shear"),
        ("part p = sphere(0.1) |> scale(q)", "zero at rest"),
    ] {
        // a still part beside it, because a part with no size has no mesh
        let g = export(&shape(&format!("part base = cube(0.1)\n  {body}")), "", None);
        let notes = g.notes("W-ANIM-GEOM");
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
    assert!(g.notes("W-ANIM-GEOM").is_empty(), "{:?}", g.notes("W-ANIM-GEOM"));
    assert_eq!(g.paths(), ["rotation", "translation"]);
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
