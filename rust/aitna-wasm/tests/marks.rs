//! `--decals baked|layers`: what a decal keeps in the file, and what the export says it lost.

use aitna_wasm::{realize_glb_decals, Decals};
use serde_json::Value;

struct Glb {
    doc: Value,
    bin: Vec<u8>,
    review: Value,
}

fn build(src: &str, target: &str, decals: Decals) -> Glb {
    let target = Some(target.to_string());
    let out = realize_glb_decals(src, "sign.aitna", "", None, target, Some(256), None, decals);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].is_null(), "{review}");
    let b = out.glb();
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    Glb { doc: serde_json::from_slice(&b[20..20 + n]).unwrap(), bin: b[28 + n..].to_vec(), review }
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
