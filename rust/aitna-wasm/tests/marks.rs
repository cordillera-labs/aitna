//! `--decals baked|layers`: what a decal keeps in the file, and what the export says it lost.

use aitna_core::texture_sizes::TextureSizes;
use aitna_wasm::{realize_glb_decals, Decals};
use serde_json::Value;

struct Glb {
    doc: Value,
    bin: Vec<u8>,
    review: Value,
}

fn build(src: &str, target: &str, decals: Decals) -> Glb {
    let target = Some(target.to_string());
    let sizes = TextureSizes { max: Some(256), ..Default::default() };
    let out = realize_glb_decals(src, "sign.aitna", "", None, target, &sizes, None, Default::default(), decals);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].is_null(), "{review}");
    read(&out.glb(), review)
}

fn read(b: &[u8], review: Value) -> Glb {
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let bin = b[28 + n..].to_vec();
    // the chunk has up to 3 bytes more, and a clip adds keys at the end
    let long = doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize;
    assert!(long <= bin.len() && bin.len() < long + 4, "{long} of {}", bin.len());
    Glb { doc, bin, review }
}

impl Glb {
    /// The messages of one code.
    fn said(&self, code: &str) -> Vec<String> {
        let all = self.review["advisories"].as_array().cloned().unwrap_or_default();
        let of = all.iter().filter(|a| a["code"] == code);
        of.map(|a| a["message"].as_str().unwrap().to_string()).collect()
    }

    fn node(&self, name: &str) -> &Value {
        self.doc["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).unwrap()
    }

    /// The first primitive of a node, and its material.
    fn drawn(&self, name: &str) -> (&Value, &Value) {
        let mesh = self.node(name)["mesh"].as_u64().unwrap() as usize;
        let p = &self.doc["meshes"][mesh]["primitives"][0];
        (p, &self.doc["materials"][p["material"].as_u64().unwrap() as usize])
    }

    /// The numbers of an accessor, one row for each element.
    fn rows(&self, a: &Value) -> Vec<Vec<f64>> {
        let a = &self.doc["accessors"][a.as_u64().unwrap() as usize];
        assert_eq!(a["componentType"], 5126);
        let n = match a["type"].as_str().unwrap() {
            "SCALAR" => 1,
            t => t[3..].parse::<usize>().unwrap(),
        };
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let at = v["byteOffset"].as_u64().unwrap() as usize;
        let count = a["count"].as_u64().unwrap() as usize;
        let word = |i: usize| f64::from(f32::from_le_bytes(self.bin[at + 4 * i..at + 4 * i + 4].try_into().unwrap()));
        (0..count).map(|r| (0..n).map(|k| word(n * r + k)).collect()).collect()
    }
}

const SIGN: &str = "
sign = shape {
  param t: ratio in 0..1 = 0.3
  part board = box((-0.5, 0, 0), (0.5, 0.02, 0.4))
  surface front = planar(normal: (0, 1, 0)) on board
  surface glass = quad(0.2, 0.1) on front @ (30%, 50%)
  surface trace = quad(0.3, 0.05) on front @ (70%, 50%)
  finish board with: material(base_colour: (0.5, 0.5, 0.5))
  finish glass with: material(base_colour: (0.8, 0.9, 1), transmission: 0.9, ior: 1.3)
  finish trace with: material(base_colour: (0.1, 0.1, 0.1), emission: (0, 1, 1), emission_strength: 3, flow: t)
  animate t loop period: 2
}
";

/// A picture on the host has no place for the two values, and the export says so for each decal.
#[test]
fn a_baked_decal_names_the_values_that_it_loses() {
    let said = build(SIGN, "generic", Decals::Baked).said("W-FINISH-DROPPED");
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("`glass`") && said[0].contains("`transmission:`"), "{said:?}");
    assert!(said[1].contains("`trace`") && said[1].contains("`flow:`"), "{said:?}");
    // a decal with neither value has no row
    let plain = SIGN.replace(", transmission: 0.9, ior: 1.3", "").replace(", flow: t", "");
    let plain = plain.replace("  animate t loop period: 2\n", "");
    assert!(build(&plain, "generic", Decals::Baked).said("W-FINISH-DROPPED").is_empty());
}

#[test]
fn a_decal_as_a_layer_keeps_the_light_through_it_and_its_band_of_light() {
    for target in ["generic", "babylon"] {
        let g = build(SIGN, target, Decals::Layers);
        assert!(g.said("W-FINISH-DROPPED").is_empty());
        let glass = &g.drawn("board__glass").1["extensions"];
        assert_eq!(glass["KHR_materials_transmission"]["transmissionFactor"], 0.9);
        assert_eq!(glass["KHR_materials_ior"]["ior"], 1.3);
        let used = g.doc["extensionsUsed"].to_string();
        assert!(used.contains("transmission") && used.contains("ior"), "{used}");

        let (p, trace) = g.drawn("board__trace");
        assert_eq!(trace["emissiveFactor"], serde_json::json!([0.0, 1.0, 1.0]));
        assert_eq!(trace["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"], 3.0);
        assert_eq!(trace["extras"]["aitna_texture"]["aitna_flow"]["flow"], 0.3);
        assert!(trace["emissiveTexture"]["index"].is_u64());
        // the band runs across the mark
        let u = g.rows(&p["attributes"]["TEXCOORD_0"]).into_iter().map(|r| r[0]);
        assert_eq!(u.clone().fold((1.0, 0.0), |b: (f64, f64), u| (b.0.min(u), b.1.max(u))), (0.0, 1.0));
        // a target that moves a texture gets the motion of the band
        let moves = g.doc["animations"].to_string().contains("emissiveTexture");
        assert_eq!(moves, target == "babylon");
    }
}

/// A pattern reads the picture of the mark, and the band has a UV set of its own.
#[test]
fn a_band_of_light_on_a_pattern_has_its_own_coordinate() {
    let src = SIGN.replace(
        "material(base_colour: (0.1, 0.1, 0.1), emission",
        "material(base_colour: texture(pattern: checker, pitch: 0.02), emission",
    );
    let g = build(&src, "generic", Decals::Layers);
    let (p, m) = g.drawn("board__trace");
    assert!(m["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"].is_null());
    assert_eq!(m["emissiveTexture"]["texCoord"], 1);
    assert_eq!(m["extras"]["aitna_texture"]["aitna_flow"]["axis"], "TEXCOORD_1.u");
    assert!(p["attributes"]["TEXCOORD_1"].is_u64());
}

const GROWS: &str = "
rig = shape {
  param g: ratio in 0..1 = 0
  part body = HOST
  surface face = FACE on body
  surface badge = quad(0.06, 0.06) on face @ (75%, 50%)
  finish body with: material(base_colour: (0.5, 0.5, 0.5))
  finish badge with: material(base_colour: (0.8, 0.02, 0.02))
  animate g pingpong period: 2
}
";

fn grows(host: &str, face: &str, decals: Decals) -> Glb {
    build(&GROWS.replace("HOST", host).replace("FACE", face), "generic", decals)
}

impl Glb {
    /// The positions of a node as a player shows them `t` seconds into the clip.
    fn shown(&self, name: &str, t: f64) -> Vec<Vec<f64>> {
        let at = self.doc["nodes"].as_array().unwrap().iter().position(|n| n["name"] == name);
        let (p, _) = self.drawn(name);
        let mut pos = self.rows(&p["attributes"]["POSITION"]);
        let anim = &self.doc["animations"][0];
        let of = |c: &&Value| c["target"]["path"] == "weights" && c["target"]["node"] == at.unwrap();
        let c = anim["channels"].as_array().unwrap().iter().find(of).expect("the node has weights");
        let s = &anim["samplers"][c["sampler"].as_u64().unwrap() as usize];
        let (times, w) = (self.rows(&s["input"]), self.rows(&s["output"]));
        let targets = p["targets"].as_array().unwrap();
        let i = times.iter().rposition(|k| k[0] <= t + 1e-6).unwrap().min(times.len() - 2);
        let k = (t - times[i][0]) / (times[i + 1][0] - times[i][0]);
        for (j, target) in targets.iter().enumerate() {
            let key = |i: usize| w[i * targets.len() + j][0];
            let weight = key(i) + (key(i + 1) - key(i)) * k;
            for (p, by) in pos.iter_mut().zip(self.rows(&target["POSITION"])) {
                (0..3).for_each(|c| p[c] += weight * by[c]);
            }
        }
        pos
    }
}

fn span(pos: &[Vec<f64>], axis: usize) -> (f64, f64) {
    let of = pos.iter().map(|p| p[axis]);
    of.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// A layer on a face that keeps its plane goes to its new place and keeps its size.
#[test]
fn a_layer_moves_with_a_face_that_grows_and_keeps_its_size() {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-4, "{a} is not {b}");
    let cube = grows("box((0, 0, 0), (0.4 + 0.4 * g, 0.1, 0.3))", "planar(normal: (0, 1, 0))", Decals::Layers);
    let loft = "loft([disc(0.1), disc(0.1 + 0.05 * g) |> move((0, 0, 0.15)), \
                disc(0.1 + 0.1 * g) |> move((0, 0, 0.3 + 0.1 * g))])";
    let loft = grows(loft, "cap(at: end)", Decals::Layers);
    for t in [0.0, 0.5, 1.0] {
        let x = span(&cube.shown("body__badge", t), 0);
        let mid = 0.75 * (0.4 + 0.4 * t);
        near(x.0, mid - 0.03);
        near(x.1, mid + 0.03);
        let pos = loft.shown("body__badge", t);
        // the end of the loft goes up, and the mark stays in front of it
        let (lo, hi) = span(&pos, 1);
        let up = hi - (0.3 + 0.1 * t);
        assert!(hi - lo < 1e-6 && up > 1e-6 && up < 1e-3, "{lo} {hi}");
        let x = span(&pos, 0);
        near(x.1 - x.0, 0.06);
    }
    for g in [&cube, &loft] {
        assert!(g.said("W-ANIM-GEOM").is_empty() && g.said("W-ANIM-MATERIAL").is_empty(), "{}", g.review);
    }
}

/// Where a mark can not keep its size, it follows its face, and the export names it.
#[test]
fn a_mark_that_stretches_with_its_part_is_named() {
    let bar = "box((0, 0, 0), (0.4 + 0.4 * g, 0.1, 0.3))";
    let said = grows(bar, "planar(normal: (0, 1, 0))", Decals::Baked).said("W-ANIM-GEOM");
    // half of the width of the mark
    assert!(said.len() == 1 && said[0].contains("`badge`") && said[0].contains("30.000 mm"), "{said:?}");
    let wall = "cylindrical(axis: (0, 0, 1))";
    for decals in [Decals::Baked, Decals::Layers] {
        let g = grows("cyl(0.1 + 0.05 * g, 0.3)", wall, decals);
        assert_eq!(g.said("W-ANIM-GEOM").len(), 1);
        assert!(g.said("W-ANIM-MATERIAL").is_empty());
        if decals == Decals::Layers {
            for t in [0.0, 0.5, 1.0] {
                for p in g.shown("body__badge", t) {
                    let r = p[0].hypot(p[2]);
                    assert!((r - (0.1 + 0.05 * t)).abs() < 1e-3, "{r} at {t} s");
                }
            }
        }
    }
    // a size that changes nothing of the face needs no message
    let still = grows("box((0, -0.1 * g, 0), (0.4, 0.1, 0.3))", "planar(normal: (0, 1, 0))", Decals::Baked);
    assert!(still.said("W-ANIM-GEOM").is_empty(), "{}", still.review);
}

/// A constant pattern is a number on the host with a mark, and on the one with no mark.
#[test]
fn a_layer_does_not_split_the_material_of_its_host() {
    let src = SIGN.replace(
        "material(base_colour: (0.5, 0.5, 0.5))",
        "material(base_colour: mix((0.2, 0.4, 0.2), (1, 0, 0), mask: 0 * pattern(noise, pitch: 0.01)))",
    );
    let g = build(&src, "generic", Decals::Layers);
    let hosts = |m: &&Value| m["extras"]["aitna_mark"].is_null();
    let n = g.doc["materials"].as_array().unwrap().iter().filter(hosts).count();
    assert_eq!(n, 2, "the default and one host: {}", g.doc["materials"]);
}

/// A mark that wears with the paint below it has the wear in the alpha of its picture, and
/// `--texture-size NAME=PX` takes the name of the mark.
#[test]
fn a_worn_mark_on_a_ball_has_its_wear_in_its_picture() {
    let src = "
let wear: Texture = smoothstep(pattern(noise, pitch: 0.05, frame: frame(normal: (0, 0, 1))), 0.4, 0.6)
ball = shape {
  param g: ratio in 0..1 = 0
  part body = sphere(0.2 + 0.05 * g)
  surface skin = spherical on body
  surface badge = quad(0.08, 0.04) on skin @ (40%, 50%)
  finish body with: material(base_colour: mix((0.5, 0.5, 0.5), (0.2, 0.1, 0.05), mask: wear))
  finish badge with: material(base_colour: (0.8, 0.02, 0.02), alpha: 1 - wear)
  animate g pingpong period: 2
}
";
    let asked = |name: &str| TextureSizes { own: [(name.to_string(), 512)].into(), ..Default::default() };
    let run = |sizes: &TextureSizes| {
        realize_glb_decals(src, "ball.aitna", "", None, None, sizes, None, Default::default(), Decals::Layers)
    };
    let out = run(&asked("badge"));
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].is_null(), "{review}");
    let g = read(&out.glb(), review);
    let (p, m) = g.drawn("body__badge");
    assert!(p["targets"].is_array() && !g.said("W-ANIM-GEOM").is_empty(), "{}", g.review);
    assert_eq!(m["alphaMode"], "BLEND");
    let image = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().unwrap() as usize;
    let image = g.doc["textures"][image]["source"].as_u64().unwrap() as usize;
    let view = g.doc["images"][image]["bufferView"].as_u64().unwrap() as usize;
    let at = g.doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
    let side = |k: usize| u32::from_be_bytes(g.bin[at + k..at + k + 4].try_into().unwrap());
    assert_eq!((side(16), side(20)), (512, 256));
    // a name that is no mark and no material is an error
    let why: Value = serde_json::from_str(&run(&asked("bodge")).review()).unwrap();
    assert!(why["error"].to_string().contains("badge"), "{why}");
}
