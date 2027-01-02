//! The merge of an export (`realize/draws.rs`) changes how the triangles are cut into draws, and
//! nothing that a viewer shows. Each law compares the file of the writer with the merged file.

use serde_json::Value;
use std::collections::BTreeMap;

use aitna_core::texture_sizes::TextureSizes;
use aitna_wasm::{realize_glb_decals, Decals, MergeLevel, MergedGlb, RealizeOut};

type M4 = [[f64; 4]; 4];

struct Glb {
    doc: Value,
    bin: Vec<u8>,
}

fn open(b: &[u8]) -> Glb {
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize, b.len());
    Glb { doc: serde_json::from_slice(&b[20..20 + n]).unwrap(), bin: b[28 + n..].to_vec() }
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn at(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

impl Glb {
    fn bytes(&self, view: &Value) -> &[u8] {
        let v = &self.doc["bufferViews"][at(view)];
        &self.bin[at(&v["byteOffset"])..at(&v["byteOffset"]) + at(&v["byteLength"])]
    }

    /// The rows of an accessor.
    fn rows(&self, a: &Value) -> Vec<Vec<f64>> {
        let a = &self.doc["accessors"][at(a)];
        let n = match a["type"].as_str().unwrap() {
            "SCALAR" => 1,
            t => t[3..].parse().unwrap(),
        };
        let b = self.bytes(&a["bufferView"]);
        let word: Box<dyn Fn(usize) -> f64> = match at(&a["componentType"]) {
            5126 => Box::new(|i| f64::from(f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()))),
            5125 => Box::new(|i| f64::from(u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()))),
            _ => Box::new(|i| f64::from(u16::from_le_bytes(b[2 * i..2 * i + 2].try_into().unwrap()))),
        };
        (0..at(&a["count"])).map(|r| (0..n).map(|k| word(n * r + k)).collect()).collect()
    }

    /// All that a viewer reads of a material, with the bytes of each picture.
    fn look(&self, m: &Value) -> String {
        let mut m = self.doc["materials"][at(m)].clone();
        for key in ["name", "extras"] {
            m.as_object_mut().unwrap().remove(key);
        }
        let mut pictures = String::new();
        let pbr = m["pbrMetallicRoughness"].clone();
        for (host, key) in [
            (&pbr, "baseColorTexture"),
            (&pbr, "metallicRoughnessTexture"),
            (&m, "normalTexture"),
            (&m, "emissiveTexture"),
        ] {
            let Some(i) = host[key]["index"].as_u64() else { continue };
            let t = &self.doc["textures"][i as usize];
            let image = self.bytes(&self.doc["images"][at(&t["source"])]["bufferView"]);
            let sum = image.iter().fold(7u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
            pictures += &format!("{key} {sum:x} {}; ", t["sampler"]);
        }
        // the numbers of the textures differ between the files
        for v in m.as_object_mut().unwrap().values_mut() {
            if v.get("index").is_some() {
                v["index"] = Value::Null;
            }
            for v in v.as_object_mut().into_iter().flat_map(|o| o.values_mut()) {
                if v.get("index").is_some() {
                    v["index"] = Value::Null;
                }
            }
        }
        format!("{m} {pictures}")
    }

    /// The world matrix of each node: at rest, or at key `key` of the clip `clip`.
    fn worlds(&self, pose: Option<(usize, usize)>) -> Vec<M4> {
        let mut nodes = list(&self.doc, "nodes").to_vec();
        if let Some((clip, key)) = pose {
            let clip = &self.doc["animations"][clip];
            for c in list(clip, "channels") {
                let Some(n) = c["target"]["node"].as_u64() else { continue };
                let rows = self.rows(&clip["samplers"][at(&c["sampler"])]["output"]);
                let row = rows[key.min(rows.len() - 1)].clone();
                nodes[n as usize][c["target"]["path"].as_str().unwrap()] = row.into();
            }
        }
        let mut out = vec![[[0.0; 4]; 4]; nodes.len()];
        let mut todo: Vec<(usize, M4)> = list(&self.doc["scenes"][0], "nodes")
            .iter()
            .map(|n| (at(n), std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))))))
            .collect();
        while let Some((i, up)) = todo.pop() {
            let nums = |key: &str, or: &[f64]| -> Vec<f64> {
                nodes[i][key].as_array().map_or(or.to_vec(), |a| a.iter().map(|x| x.as_f64().unwrap()).collect())
            };
            let (t, s) = (nums("translation", &[0.0; 3]), nums("scale", &[1.0; 3]));
            let q = nums("rotation", &[0.0, 0.0, 0.0, 1.0]);
            let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
            let r = [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
                [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
                [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
            ];
            let m: M4 = std::array::from_fn(|a| {
                std::array::from_fn(|b| match (a, b) {
                    (3, _) => f64::from(u8::from(b == 3)),
                    (_, 3) => t[a],
                    _ => r[a][b] * s[b],
                })
            });
            out[i] = std::array::from_fn(|a| {
                std::array::from_fn(|b| (0..4).map(|k| up[a][k] * m[k][b]).sum())
            });
            todo.extend(list(&nodes[i], "children").iter().map(|c| (at(c), out[i])));
        }
        out
    }

    /// Each triangle in the world, by the part and the look of its material: for each corner the
    /// position, the normal, the tangent and each UV set that the material reads.
    fn soup(&self, pose: Option<(usize, usize)>) -> BTreeMap<(String, String), Vec<Vec<f64>>> {
        let worlds = self.worlds(pose);
        let mut out: BTreeMap<(String, String), Vec<Vec<f64>>> = BTreeMap::new();
        for (n, w) in list(&self.doc, "nodes").iter().zip(&worlds) {
            let Some(mesh) = n["mesh"].as_u64() else { continue };
            for (k, p) in list(&self.doc["meshes"][mesh as usize], "primitives").iter().enumerate() {
                let material = &self.doc["materials"][at(&p["material"])];
                let look = self.look(&p["material"]);
                let bump = material.get("normalTexture").is_some();
                let a = &p["attributes"];
                let (pos, nrm) = (self.rows(&a["POSITION"]), self.rows(&a["NORMAL"]));
                let tan = if bump { self.rows(&a["TANGENT"]) } else { Vec::new() };
                let uvs: Vec<_> = (0..4)
                    .filter(|k| look.contains(&format!("\"texCoord\":{k}")) || *k == 0 && look.contains("Texture "))
                    .map(|k| self.rows(&a[format!("TEXCOORD_{k}")]))
                    .collect();
                let turn = |v: &[f64], end: f64| -> [f64; 3] {
                    std::array::from_fn(|r| (0..3).map(|c| w[r][c] * v[c]).sum::<f64>() + end * w[r][3])
                };
                let corner = |i: &Vec<f64>| -> Vec<f64> {
                    let i = i[0] as usize;
                    let mut c = turn(&pos[i], 1.0).to_vec();
                    c.extend(turn(&nrm[i], 0.0));
                    if bump {
                        c.extend(turn(&tan[i], 0.0));
                        c.push(tan[i][3]);
                    }
                    uvs.iter().for_each(|u| c.extend(&u[i]));
                    c
                };
                let tris: Vec<Vec<f64>> =
                    self.rows(&p["indices"]).chunks(3).map(|t| t.iter().flat_map(corner).collect()).collect();
                // a mark is a thing of its own on its host
                let mut put = |row: &Value, id: &str, mark: &str, host: &str, tris: &[Vec<f64>]| {
                    let part = match row[mark].as_str() {
                        Some(mark) => format!("{} {mark}", row[host].as_str().unwrap()),
                        None => row[id].as_str().unwrap().to_string(),
                    };
                    out.entry((part, look.clone())).or_default().extend_from_slice(tris);
                };
                let Some(parts) = n["extras"]["aitna_merged_parts"].as_array() else {
                    put(&n["extras"], "aitna_part_id", "aitna_mark", "aitna_host", &tris);
                    continue;
                };
                let mut next = 0;
                for part in parts {
                    for r in list(part, "triangles").iter().filter(|r| at(&r[0]) == k) {
                        assert_eq!(at(&r[1]), next, "the rows of a primitive have no gap and no overlap");
                        next += at(&r[2]);
                        put(part, "id", "mark", "host", &tris[at(&r[1])..next]);
                    }
                }
                assert_eq!(next, tris.len(), "each triangle belongs to a part");
            }
        }
        out
    }

    fn draws(&self) -> Vec<(usize, &Value)> {
        let nodes = list(&self.doc, "nodes").iter().enumerate();
        nodes
            .filter_map(|(i, n)| Some((i, n["mesh"].as_u64()? as usize)))
            .flat_map(|(i, m)| list(&self.doc["meshes"][m], "primitives").iter().map(move |p| (i, p)))
            .collect()
    }

    fn joints(&self) -> Vec<(Value, Value, Value, Value)> {
        let nodes = list(&self.doc, "nodes").iter();
        let joints = nodes.filter(|n| !n["extras"]["aitna_joint_id"].is_null());
        let key = |n: &Value, k: &str| n[k].clone();
        joints
            .map(|n| (key(n, "name"), key(n, "translation"), key(n, "rotation"), key(n, "extras")))
            .collect()
    }
}

fn same_soup(a: &Glb, b: &Glb, pose: Option<(usize, usize)>, what: &str) {
    let (a, b) = (a.soup(pose), b.soup(pose));
    assert!(a.keys().eq(b.keys()), "{what}: the parts and their materials");
    for (key, tris) in &a {
        let other = &b[key];
        assert_eq!(tris.len(), other.len(), "{what}: the triangles of {}", key.0);
        // a merge keeps the order of the triangles of a part, so this is more than equal multisets
        for (x, y) in tris.iter().flatten().zip(other.iter().flatten()) {
            assert!((x - y).abs() < 2e-6 * x.abs().max(1.0), "{what}: {}: {x} is not {y}", key.0);
        }
    }
}

/// Two draws that move together, have one look and, at `parts`, one name are the copies of a
/// large mesh, or they are transparent. A mesh with morph targets stays alone. The marks of an
/// opaque part merge when they blend also.
fn nothing_left(g: &Glb, level: MergeLevel, shared: usize, what: &str) {
    let mut parent: Vec<Option<usize>> = vec![None; list(&g.doc, "nodes").len()];
    for (i, n) in list(&g.doc, "nodes").iter().enumerate() {
        list(n, "children").iter().for_each(|c| parent[at(c)] = Some(i));
    }
    let mut groups: BTreeMap<_, Vec<String>> = BTreeMap::new();
    for (i, p) in g.draws() {
        let look = g.look(&p["material"]);
        let node = &g.doc["nodes"][i];
        let mark = !node["extras"]["aitna_mark"].is_null();
        if look.contains("BLEND") && !mark || look.contains("transmission") || !p["targets"].is_null() {
            continue;
        }
        // no name of these programs is a number
        let name = node["name"].as_str().unwrap();
        let name: Vec<&str> = name.split("__").filter(|w| w.parse::<u32>().is_err()).collect();
        let name = if level == MergeLevel::All { String::new() } else { name.join("/") };
        let mesh = format!("{} {}", p["attributes"]["POSITION"], p["indices"]);
        groups.entry((parent[i], name, look)).or_default().push(mesh);
    }
    let mut large = 0;
    for (key, meshes) in groups.iter().filter(|(_, m)| m.len() > 1) {
        let twins = |m: &String| meshes.iter().filter(|x| *x == m).count();
        let alone = meshes.iter().filter(|m| twins(m) == 1).count();
        assert!(alone <= 1, "{what}: {} of {:?} can merge", key.1, key.0);
        large += meshes.len() - alone;
    }
    assert_eq!(large, shared, "{what}: the large copies");
}

fn build(src: &str, path: &str, target: Option<&str>) -> RealizeOut {
    build_with(src, path, target, Decals::Baked)
}

fn build_with(src: &str, path: &str, target: Option<&str>, decals: Decals) -> RealizeOut {
    let target = target.map(str::to_string);
    let sizes = TextureSizes { max: Some(256), ..Default::default() };
    let out = realize_glb_decals(src, path, "", None, target, &sizes, None, Default::default(), decals);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].is_null(), "{}", review["error"]);
    let lost = list(&review, "parts").iter().filter(|p| !p["error"].is_null()).count();
    assert_eq!(lost, 0, "{review}");
    out
}

/// Each law, on one program. It gives the results at `parts` and at `all`.
fn laws(src: &str, path: &str, target: Option<&str>) -> (Glb, [MergedGlb; 2]) {
    laws_of(&build(src, path, target), path)
}

fn laws_of(out: &RealizeOut, path: &str) -> (Glb, [MergedGlb; 2]) {
    let plain = open(&out.glb());
    let merged = [MergeLevel::Parts, MergeLevel::All].map(|level| {
        let what = format!("{path} {level:?}");
        let run = || out.merged(level).unwrap();
        let m = run();
        assert!(m.glb == run().glb, "{what}: two runs give one file");
        let g = open(&m.glb);
        assert_eq!([plain.draws().len(), g.draws().len()], m.draws, "{what}");
        for (key, v) in g.doc.as_object().unwrap() {
            assert!(v.as_array().is_none_or(|v| !v.is_empty()), "{what}: glTF forbids an empty `{key}`");
            assert!(!v.is_null(), "{what}: `{key}`");
        }
        same_soup(&plain, &g, None, &what);
        for clip in 0..list(&plain.doc, "animations").len() {
            for key in [1, 7, 16] {
                same_soup(&plain, &g, Some((clip, key)), &format!("{what}, clip {clip}, key {key}"));
            }
        }
        assert_eq!(plain.joints(), g.joints(), "{what}: the rig");
        let mut names: Vec<&str> = list(&g.doc, "nodes").iter().map(|n| n["name"].as_str().unwrap()).collect();
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all, "{what}: a name is there one time");
        nothing_left(&g, level, m.shared, &what);
        m
    });
    (plain, merged)
}

/// Two legs with a hinge each, four bolts in each foot, and a panel of the same steel as the base.
/// `glow` pulses, `pane` is glass, and `knurl` has a bump.
const MACHINE: &str = "
let steel: Material = material(base_colour: (0.4, 0.4, 0.42), metallic: 1, roughness: 0.4)
let twin: Material = material(name: \"Twin\", base_colour: (0.4, 0.4, 0.42), metallic: 1, roughness: 0.4)
let knurl: Material = material(roughness: 0.5, normal: 0.0004 * pattern(checker, pitch: 0.02))
let glass: Material = material(base_colour: (0.1, 0.2, 0.3), roughness: 0.1, transmission: 0.9)

bolt = shape {
  part head = cyl(0.01, 0.01)
  part shank = cyl(0.005, 0.03) |> move((0, 0, -0.02))
  finish head with: knurl
  finish shank with: steel
}
leg = shape {
  param swing: angle in -0.5..0.5 = 0.2
  part post = box((-0.02, -0.02, 0), (0.02, 0.02, 0.4))
  part bolts = place(ring(count: 4, radius: 0.05)) of { bolt() }
  part foot = cyl(0.08, 0.02)
  joint hip = hinge post to: (axis(segment((0, 0, 0.4), (0.1, 0, 0.4)))) -> a = swing
  finish post with: steel
  finish foot with: twin
}
machine = shape {
  param sway: angle in -0.5..0.5 = 0.2
  part base = box((-0.5, -0.5, 0.45), (0.5, 0.5, 0.5))
  part panel = box((-0.3, -0.3, 0.5), (0.3, 0.3, 0.52))
  part panes = linear(count: 3, offset: (0.2, 0, 0)) of { cube(0.1) } |> move((0, 0, 1))
  part legs = place(ring(count: 2, radius: 0.4)) of { leg(swing: sway) }
  part studs = mirror(axis: x) of { bolt() |> move((0.3, 0.1, 0.55)) }
  finish base with: steel
  finish panel with: twin
  finish panes with: glass
  animate sway pingpong period: 2
}
";

fn node<'a>(g: &'a Glb, name: &str) -> &'a Value {
    let mut all = list(&g.doc, "nodes").iter();
    all.find(|n| n["name"] == name).unwrap_or_else(|| {
        let names: Vec<_> = list(&g.doc, "nodes").iter().map(|n| n["name"].to_string()).collect();
        panic!("no node {name} in {names:?}")
    })
}

#[test]
fn a_machine_with_copies_joints_glass_and_a_bump() {
    let (_, [parts, all]) = laws(MACHINE, "machine.aitna", None);
    assert!(parts.draws[1] < parts.draws[0] && all.draws[1] < parts.draws[1], "{:?} {:?}", parts.draws, all.draws);
    assert!(parts.materials[1] < parts.materials[0]);

    let g = open(&parts.glb);
    // two named parts of one steel are two nodes, and the copies of one name are one
    assert!(node(&g, "base")["mesh"].is_u64() && node(&g, "panel")["mesh"].is_u64());
    let studs = node(&g, "studs__shank");
    assert_eq!(studs["extras"]["aitna_name_path"], "studs/shank");
    let ids: Vec<&Value> = list(&studs["extras"], "aitna_merged_parts").iter().map(|p| &p["id"]).collect();
    assert_eq!(ids, ["studs::0__shank", "studs::1__shank"]);
    // the name of a material that went is in the one that stays
    let gone = list(&g.doc, "materials").iter().flat_map(|m| list(&m["extras"], "aitna_merged_materials"));
    assert_eq!(gone.count(), parts.materials[0] - parts.materials[1]);

    let g = open(&all.glb);
    let body = node(&g, "merged");
    let ids: Vec<&Value> = list(&body["extras"], "aitna_merged_parts").iter().map(|p| &p["id"]).collect();
    assert!(ids.contains(&&"base".into()) && ids.contains(&&"panel".into()), "{ids:?}");
}

/// The names of the materials in the file, in order.
fn materials(m: &MergedGlb) -> Vec<String> {
    let g = open(&m.glb);
    list(&g.doc, "materials").iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
}

/// A game finds a material by its name, so a name that the program gives does not go at `parts`.
#[test]
fn a_given_name_of_a_material_stays_at_parts() {
    let src = "
let steel: Material = material(base_colour: (0.4, 0.4, 0.42))
let paint: Material = material(name: \"Twin\", base_colour: (0.4, 0.4, 0.42))
fn grey(r: ratio): Material = material(base_colour: (0.4, 0.4, 0.42), roughness: r)
s = shape {
  part a = cube(0.1)
  part b = cube(0.1) |> move((1, 0, 0))
  part c = cube(0.1) |> move((2, 0, 0))
  part d = cube(0.1) |> move((3, 0, 0))
  part e = cube(0.1) |> move((4, 0, 0))
  part f = cube(0.1) |> move((5, 0, 0))
  part g = cube(0.1) |> move((6, 0, 0))
  finish a with: material(base_colour: (0.4, 0.4, 0.42))
  finish b with: steel
  finish c with: paint
  finish d with: material(base_colour: (0.4, 0.4, 0.42))
  finish e with: grey(0.9)
  finish f with: grey(0.9)
  finish g with: material(base_colour: (0.9, 0, 0))
}
";
    let (plain, [parts, all]) = laws(src, "s.aitna", None);
    let before: Vec<&Value> = list(&plain.doc, "materials").iter().map(|m| &m["name"]).collect();
    assert_eq!(before, ["aitna_default", "a_finish", "steel", "Twin", "d_finish", "grey", "grey.001", "g_finish"]);
    // the made names `a_finish` and `d_finish` go into the first given name with their value
    assert_eq!(materials(&parts), ["aitna_default", "steel", "Twin", "grey", "g_finish"]);
    assert_eq!(materials(&all), ["aitna_default", "steel", "grey", "g_finish"]);
    let gone = |m: &MergedGlb| -> Vec<String> {
        let rows = open(&m.glb).doc["materials"][1]["extras"]["aitna_merged_materials"].clone();
        rows.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(gone(&parts), ["a_finish", "d_finish"]);
    assert_eq!(gone(&all), ["a_finish", "Twin", "d_finish"]);
}

/// The neutral material of a part with no finish does not take the place of a given name.
#[test]
fn the_neutral_material_does_not_win() {
    let src = "
let plain: Material = material(base_colour: (0.800000011920929, 0.800000011920929, 0.800000011920929), roughness: 0.5)
s = shape {
  part a = cube(0.1)
  part b = cube(0.1) |> move((1, 0, 0))
  finish b with: plain
}
";
    let (plain, [parts, all]) = laws(src, "s.aitna", None);
    assert_eq!(list(&plain.doc, "materials").len(), 3);
    assert_eq!([materials(&parts), materials(&all)], [["aitna_default", "plain"], ["aitna_default", "plain"]]);
}

/// A mesh with morph targets has weights of its own, so it stays a draw of its own.
#[test]
fn a_part_whose_size_moves_merges_with_nothing() {
    let src = "
let skin: Material = material(base_colour: (0.7, 0.4, 0.3))
s = shape {
  param flex: ratio in 0..1 = 0
  part belly = cyl(0.03 + 0.01 * flex, 0.2)
  part pegs = linear(count: 3, offset: (0.2, 0, 0)) of { cube(0.05) } |> move((0, 1, 0))
  part plate = cube(0.1) |> move((0, 2, 0))
  finish belly with: skin
  finish pegs with: skin
  finish plate with: skin
  animate flex pingpong period: 2
}
";
    let (plain, [parts, all]) = laws(src, "s.aitna", None);
    type Rows = Vec<Vec<f64>>;
    // the name of the node, its weights at rest, the offsets of each target, and the keys
    let morphs = |g: &Glb| -> Vec<(Value, Value, Vec<Rows>, Rows)> {
        let clips = list(&g.doc, "animations").iter();
        let channels = clips.flat_map(|a| list(a, "channels").iter().map(move |c| (a, c)));
        channels
            .filter(|(_, c)| c["target"]["path"] == "weights")
            .map(|(a, c)| {
                let n = &g.doc["nodes"][at(&c["target"]["node"])];
                let mesh = &g.doc["meshes"][at(&n["mesh"])];
                let targets = list(&mesh["primitives"][0], "targets").iter();
                let targets = targets.map(|t| g.rows(&t["POSITION"])).collect();
                let keys = g.rows(&a["samplers"][at(&c["sampler"])]["output"]);
                (n["name"].clone(), mesh["weights"].clone(), targets, keys)
            })
            .collect()
    };
    let had = morphs(&plain);
    assert!(had.len() == 1 && had[0].0 == "belly" && !had[0].2.is_empty(), "{had:?}");
    for m in [&parts, &all] {
        assert_eq!(had, morphs(&open(&m.glb)));
    }
    assert_eq!(all.draws[1], 2, "`belly`, and one mesh of the others");
}

/// The text of an id cannot say if `2` is the number of a copy or a part of the name.
#[test]
fn the_names_come_from_the_compiler() {
    let src = "s = shape {\n  part arm__1 = cube(0.1)\n  part arm__2 = cube(0.1) |> move((1, 0, 0))\n}\n";
    let out = build(src, "s.aitna", None);
    let [parts, all] = [MergeLevel::Parts, MergeLevel::All]
        .map(|level| out.merged(level).unwrap());
    assert_eq!((parts.draws, all.draws), ([2, 2], [2, 1]), "two names are two parts");
}

/// A target that reads material channels: the clip drives the material that stays.
#[test]
fn a_material_that_moves_keeps_its_channel() {
    let src = "
let red: Material = material(base_colour: (1, 0, 0))
lamp = shape {
  param t: ratio in 0..1 = 0
  part a = cube(0.1)
  part b = cube(0.1) |> move((1, 0, 0))
  part c = cube(0.1) |> move((2, 0, 0))
  part d = cube(0.1) |> move((3, 0, 0))
  finish a with: red
  finish b with: material(base_colour: (1, 0, 0))
  finish c with: material(emission: (0, 1, 1), emission_strength: 1 + 3 * t)
  finish d with: material(emission: (0, 1, 1), emission_strength: 1)
  animate t loop period: 1
}
";
    let (plain, [parts, all]) = laws(src, "lamp.aitna", Some("babylon"));
    for m in [&parts, &all] {
        let g = open(&m.glb);
        let strength = |g: &Glb| -> Vec<(Value, Vec<Vec<f64>>)> {
            let clips = list(&g.doc, "animations").iter();
            clips
                .flat_map(|a| list(a, "channels").iter().map(move |c| (a, c)))
                .filter_map(|(a, c)| {
                    let p = c["target"]["extensions"]["KHR_animation_pointer"]["pointer"].as_str()?;
                    let i: usize = p.split('/').nth(2)?.parse().ok()?;
                    let keys = g.rows(&a["samplers"][at(&c["sampler"])]["output"]);
                    Some((g.doc["materials"][i]["name"].clone(), keys))
                })
                .collect()
        };
        assert!(!strength(&g).is_empty());
        assert_eq!(strength(&plain), strength(&g));
    }
    // `a` and `b` become one draw. `c` pulses and `d` does not, so they stay apart
    assert_eq!(all.draws, [4, 3]);
}

/// Two copies of a leg with a hinge on a hinge, bolts that are copies of a shape, and a picture on the deck.
#[test]
fn a_machine_of_copies_moves_the_same_way() {
    let path = format!("{}/../../aitna/eval/programs/mechanism_probe.aitna", env!("CARGO_MANIFEST_DIR"));
    let (_, [parts, all]) = laws(&std::fs::read_to_string(&path).unwrap(), &path, None);
    assert_eq!((parts.draws, all.draws), ([14, 9], [14, 9]));
}

/// The same laws on two large programs, for the daily run.
#[test]
#[ignore = "two large models: the daily run takes them"]
fn large_programs_move_the_same_way() {
    for (file, draws) in [("hexapod", [[160, 155], [160, 128]]), ("iris_hatch", [[76, 76], [76, 62]])] {
        let path = format!("{}/../../aitna/eval/programs/{file}.aitna", env!("CARGO_MANIFEST_DIR"));
        let (_, [parts, all]) = laws(&std::fs::read_to_string(&path).unwrap(), &path, None);
        assert_eq!([parts.draws, all.draws], draws, "{file}");
    }
}

/// The editor and the command line give one file for one level.
#[test]
fn the_editor_merges_as_the_command_does() {
    let editor = |merge: Option<&str>| {
        let (size, merge) = (Some(r#"{"max": 256}"#.to_string()), merge.map(str::to_string));
        aitna_wasm::realize_glb_with_overlays(MACHINE, "machine.aitna", "", "{}", None, None, None, size, None, None, merge)
    };
    let plain = editor(None);
    let review = |out: &RealizeOut| serde_json::from_str::<Value>(&out.review()).unwrap();
    assert!(review(&plain)["merge"].is_null());
    for (word, level) in [("parts", MergeLevel::Parts), ("all", MergeLevel::All)] {
        let (out, want) = (editor(Some(word)), plain.merged(level).unwrap());
        assert!(out.glb() == want.glb, "{word}");
        assert_eq!(review(&out)["merge"], want.review(level));
        assert!(want.draws[1] < want.draws[0]);
    }
    let none = editor(Some("none"));
    assert!(none.glb() == plain.glb());
    let n = open(&none.glb()).draws().len();
    assert_eq!(review(&none)["merge"], serde_json::json!({ "level": "none", "draws": [n, n] }));
    assert!(review(&editor(Some("some")))["error"].as_str().unwrap().contains("parts, all, or none"));
}

/// Six posts with two marks each, a flag with a hinge, and a pane of glass. `high` lies on `low`.
const SIGNS: &str = "
let grey: Material = material(name: \"Grey\", base_colour: (0.4, 0.4, 0.42))
let red: Material = material(name: \"Red\", base_colour: (0.8, 0.02, 0.02), metallic: 1, roughness: 0.2)

post = shape {
  part body = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  surface front = planar(normal: (0, 1, 0)) on body
  surface low = (quad(0.08, 0.2) ∖ disc(0.01)) on front @ (50%, 50%)
  surface high = (quad(0.04, 0.1) ∖ disc(0.01)) on front @ (50%, 50%)
  surface edge = quad(0.08, 0.02) on front @ (50%, 90%)
  finish body with: grey
  finish low with: red
  finish high with: material(base_colour: (0.9, 0.9, 0.9), alpha: 1)
  finish edge with: red
}
signs = shape {
  param sway: angle in -0.5..0.5 = 0.2
  part posts = place(ring(count: 6, radius: 0.5)) of { post() }
  part flag = box((0, 0, 0.5), (0.3, 0.01, 0.7))
  part pane = box((2, 0, 0), (2.6, 0.01, 0.6))
  surface cloth = planar(normal: (0, -1, 0)) on flag
  surface sheet = planar(normal: (0, -1, 0)) on pane
  surface emblem = disc(0.05) on cloth @ center
  surface dots = linear(count: 3, gap: 0.1) on sheet of { quad(0.05, 0.05) ∖ disc(0.01) }
  joint pole = hinge flag to: (axis(segment((0, 0, 0.5), (0, 0, 0.7)))) -> a = sway
  finish flag with: grey
  finish emblem with: red
  finish pane with: material(base_colour: (0.8, 0.9, 1), transmission: 0.9)
  finish dots with: red
  animate sway pingpong period: 2
}
";

#[test]
fn a_mark_is_a_mesh_and_a_material_with_its_own_name() {
    let baked = build(SIGNS, "signs.aitna", None);
    let layers = build_with(SIGNS, "signs.aitna", None, Decals::Layers);
    let (plain, [parts, all]) = laws_of(&layers, "signs.aitna");
    let baked = open(&baked.glb());
    // the host has the triangles that it has with no mark, and one material
    let body = |g: &Glb| -> usize {
        let mesh = at(&node(g, "posts__0__body")["mesh"]);
        list(&g.doc["meshes"][mesh], "primitives").len()
    };
    assert_eq!((body(&baked), body(&plain)), (2, 1));

    let g = open(&parts.glb);
    let look = |name: &str| {
        let n = node(&g, name);
        let p = &g.doc["meshes"][at(&n["mesh"])]["primitives"][0];
        (n.clone(), g.doc["materials"][at(&p["material"])].clone())
    };
    for (name, mark, mode) in [
        ("posts__body__low", "low", "MASK"),
        ("posts__body__high", "high", "BLEND"),
        ("posts__body__edge", "edge", ""),
        ("flag__emblem", "emblem", ""),
        ("pane__dots", "dots", "BLEND"),
    ] {
        let (n, m) = look(name);
        assert_eq!((&n["extras"]["aitna_mark"], &m["extras"]["aitna_mark"]), (&mark.into(), &mark.into()));
        assert!(m["name"].as_str().unwrap().starts_with(mark), "{m}");
        assert_eq!(m["alphaMode"].as_str().unwrap_or(""), mode, "{name}");
        // the outline of a rectangle and of a disc is in the mesh, so they need no picture
        assert_eq!(m["pbrMetallicRoughness"]["baseColorTexture"].is_null(), mode.is_empty(), "{name}");
        let pbr = &m["pbrMetallicRoughness"];
        if mark != "high" {
            assert_eq!(pbr["baseColorFactor"], serde_json::json!([0.8, 0.02, 0.02, 1.0]));
            assert_eq!((pbr["metallicFactor"].as_f64(), pbr["roughnessFactor"].as_f64()), (Some(1.0), Some(0.2)));
        }
    }
    let (posts, _) = look("posts__body__high");
    assert_eq!(posts["extras"]["aitna_name_path"], "posts/body/high");
    assert_eq!(list(&posts["extras"], "aitna_merged_parts").len(), 6);
    assert_eq!(posts["extras"]["aitna_merged_parts"][0]["host"], "posts::0__body");
    // four draws for the posts, two for the flag and two for the pane
    assert_eq!((parts.draws, all.draws), ([28, 8], [28, 8]));
    // the mark on the flag moves with the joint (the law above plays the clip)
    let pole = list(node(&g, "pole"), "children");
    assert!(pole.iter().any(|c| list(&g.doc["nodes"][at(c)], "children").len() == 1));
}

/// A viewer hides a mark behind an opaque part. It shows one behind glass, so there the order of
/// the draws matters.
#[test]
fn marks_that_blend_merge_on_opaque_parts_only() {
    let draws = |extra: &str| {
        let src = format!(
            "let ink: Material = material(base_colour: (0.1, 0.1, 0.1))
tile = shape {{
  part body = cube(0.1)
  surface top = planar(normal: (0, 0, 1)) on body
  surface mark = (quad(0.05, 0.05) ∖ disc(0.01)) on top @ center
  finish body with: material(base_colour: (0.5, 0.5, 0.5){extra})
  finish mark with: ink
}}
row = shape {{ part tiles = linear(count: 4, offset: (0.2, 0, 0)) of {{ tile() }} }}
"
        );
        let m = build_with(&src, "row.aitna", None, Decals::Layers).merged(MergeLevel::Parts).unwrap();
        let g = open(&m.glb);
        assert_eq!(list(&g.doc, "nodes").iter().filter(|n| !n["extras"]["aitna_mark"].is_null()).count(), m.draws[1] / 2);
        m.draws
    };
    assert_eq!(draws(""), [8, 2]);
    assert_eq!(draws(", transmission: 0.9"), [8, 8]);
}

/// A clip that changes the light of the material changes the mark.
#[test]
fn a_mark_that_blinks_has_a_channel() {
    let src = "
lamp = shape {
  param t: ratio in 0..1 = 0
  part body = cube(0.1)
  surface top = planar(normal: (0, 0, 1)) on body
  surface light = disc(0.02) on top @ center
  finish body with: material(base_colour: (0.5, 0.5, 0.5))
  finish light with: material(emission: (0, 1, 1), emission_strength: 1 + 3 * t)
  animate t loop period: 1
}
";
    let g = open(&build_with(src, "lamp.aitna", Some("babylon"), Decals::Layers).glb());
    let light = list(&g.doc, "materials").iter().position(|m| m["name"] == "light").unwrap();
    let to = list(&g.doc["animations"][0], "channels")[0]["target"].to_string();
    assert!(to.contains(&format!("/materials/{light}/")), "{to}");
}
