//! Host-target tests for the wasm `realize_glb` entry: the GLB container, the
//! review envelope, and the per-part SKIP propagation.
//!
//! The part/vertex/triangle counts asserted here are pinned from
//! `rust/target/release/aitna realize --json` over the same corpus files (the
//! CLI and this entry share the compile → rest-pose → `realize_value` path, so
//! a drift between them is a wrapper bug, not a realizer change).

use std::path::PathBuf;

use serde_json::Value;

fn corpus(name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../aitna-core/tests/corpus")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// A parsed GLB: the glTF JSON chunk plus the binary chunk.
struct Glb {
    doc: Value,
    bin: Vec<u8>,
}

/// Split a GLB container and validate its framing (header magic/version,
/// chunk types, total length).
fn parse_glb(bytes: &[u8]) -> Glb {
    assert!(bytes.len() >= 28, "too short for a GLB: {} bytes", bytes.len());
    assert_eq!(&bytes[0..4], b"glTF", "magic");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2, "version");
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(total, bytes.len(), "declared length");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON", "first chunk type");
    let json = &bytes[20..20 + json_len];
    let doc: Value = serde_json::from_slice(json).expect("JSON chunk parses");
    let bin_hdr = 20 + json_len;
    let bin_len = u32::from_le_bytes(bytes[bin_hdr..bin_hdr + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[bin_hdr + 4..bin_hdr + 8], b"BIN\0", "second chunk type");
    let bin = bytes[bin_hdr + 8..bin_hdr + 8 + bin_len].to_vec();
    assert_eq!(bin_hdr + 8 + bin_len, bytes.len(), "BIN chunk ends the file");
    Glb { doc, bin }
}

/// Per-part (name, vertex count, triangle count) rows read back OUT of a GLB
/// through its nodes → mesh → accessors chain, in node order. A node with NO
/// mesh is a JOINT node — the rig tree the writer emits so an animation channel
/// has something to drive — and is skipped here.
fn glb_parts(g: &Glb) -> Vec<(String, usize, usize)> {
    let doc = &g.doc;
    assert_eq!(
        doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize,
        g.bin.len(),
        "buffer 0 covers the BIN chunk"
    );
    let nodes = doc["nodes"].as_array().unwrap();
    let mut out = Vec::new();
    for n in nodes {
        let Some(mi) = n["mesh"].as_u64() else { continue };
        let mesh = &doc["meshes"][mi as usize];
        let prim = &mesh["primitives"][0];
        let pos = &doc["accessors"][prim["attributes"]["POSITION"].as_u64().unwrap() as usize];
        let idx = &doc["accessors"][prim["indices"].as_u64().unwrap() as usize];
        assert_eq!(pos["componentType"], 5126);
        assert_eq!(pos["type"], "VEC3");
        assert_eq!(idx["componentType"], 5125);
        assert_eq!(idx["type"], "SCALAR");
        // the views the accessors point at must fit the BIN chunk exactly.
        for (acc, elem) in [(pos, 12usize), (idx, 4usize)] {
            let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
            let off = view["byteOffset"].as_u64().unwrap() as usize;
            let len = view["byteLength"].as_u64().unwrap() as usize;
            assert!(off + len <= g.bin.len(), "view in range");
            assert_eq!(len, acc["count"].as_u64().unwrap() as usize * elem);
        }
        let idx_count = idx["count"].as_u64().unwrap() as usize;
        assert!(idx_count.is_multiple_of(3), "triangle indices come in triples");
        out.push((
            n["name"].as_str().unwrap().to_string(),
            pos["count"].as_u64().unwrap() as usize,
            idx_count / 3,
        ));
    }
    out
}

/// The first MESH's POSITION accessor's raw f32 triples, back in Z-up
/// ((x, y, z)_gltf → (x, −z, y)) so they compare against `realize --json`.
fn first_positions_zup(g: &Glb) -> Vec<[f32; 3]> {
    let doc = &g.doc;
    let prim = &doc["meshes"][0]["primitives"][0];
    let pos = &doc["accessors"][prim["attributes"]["POSITION"].as_u64().unwrap() as usize];
    let view = &doc["bufferViews"][pos["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    let count = pos["count"].as_u64().unwrap() as usize;
    (0..count)
        .map(|i| {
            let at = off + i * 12;
            let c = |k: usize| {
                f32::from_le_bytes(g.bin[at + 4 * k..at + 4 * k + 4].try_into().unwrap())
            };
            [c(0), -c(2), c(1)]
        })
        .collect()
}

fn realize(name: &str) -> (Glb, Value) {
    let src = corpus(name);
    let out = aitna_wasm::realize_glb(&src, name, "", None);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    (parse_glb(&out.glb()), review)
}

/// weld_probe: 9 parts, all realized — counts pinned from `realize --json`.
#[test]
fn weld_probe_parts_match_cli() {
    let (glb, review) = realize("eval__programs__weld_probe.aitna");
    assert_eq!(review["shape"], "weld_probe");
    let want: &[(&str, usize, usize)] = &[
        ("loose", 104, 200),
        ("grouped", 586, 1160),
        ("ring_fold", 384, 752),
        ("filleted", 5128, 10252),
        ("fillet_zero", 104, 200),
        ("fused", 490, 972),
        ("piped", 34374, 68740),
        ("mixed", 682, 1348),
        ("cut", 200, 396),
    ];
    let got = glb_parts(&glb);
    let got_ref: Vec<(&str, usize, usize)> =
        got.iter().map(|(n, v, t)| (n.as_str(), *v, *t)).collect();
    assert_eq!(got_ref, want);
    // every review row realized: `tris` present, no `error`.
    for p in review["parts"].as_array().unwrap() {
        assert!(p.get("error").is_none(), "unexpected error: {p}");
        assert!(p["tris"].as_u64().unwrap() > 0);
    }
}

/// smoothmin_probe: 5 SDF-blended parts — counts pinned from `realize --json`.
#[test]
fn smoothmin_probe_parts_match_cli() {
    let (glb, _) = realize("eval__programs__smoothmin_probe.aitna");
    let want: &[(&str, usize, usize)] = &[
        ("blended", 5000, 9996),
        ("default_k", 12208, 24412),
        ("zero_k", 12200, 24396),
        ("piped", 24812, 49620),
        ("chained", 47245, 94488),
    ];
    let got = glb_parts(&glb);
    let got_ref: Vec<(&str, usize, usize)> =
        got.iter().map(|(n, v, t)| (n.as_str(), *v, *t)).collect();
    assert_eq!(got_ref, want);
}

/// cap_probe, a plain prim/cap asset: 10 parts of 8 verts / 12 tris each, and
/// the first part's positions are finite, non-empty and inside a sane bound
/// once mapped back to Z-up.
#[test]
fn cap_probe_parts_and_positions() {
    let (glb, review) = realize("eval__programs__cap_probe.aitna");
    let got = glb_parts(&glb);
    assert_eq!(got.len(), 10);
    assert_eq!(got[0].0, "cyl_band__0__stud");
    for (name, verts, tris) in &got {
        assert_eq!((*verts, *tris), (8, 12), "{name}");
    }
    let pos = first_positions_zup(&glb);
    assert!(!pos.is_empty());
    for p in &pos {
        for c in p {
            assert!(c.is_finite() && c.abs() < 10.0, "coordinate {c}");
        }
    }
    assert_eq!(review["parts"].as_array().unwrap().len(), 10);
    // node extras carry both part keys the IDE's mesh walk reads. (The IR id
    // of an instance stamp is `cyl_band::0__stud` — stamping already joins the
    // inner path with `__` — so the flat name is `id.replace("::", "__")`.)
    let n0 = glb.doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["extras"]["aitna_part_flat"] == "cyl_band__0__stud")
        .expect("the first part's node");
    assert_eq!(n0["extras"]["aitna_part_flat"], "cyl_band__0__stud");
    assert_eq!(n0["extras"]["aitna_part_id"], "cyl_band::0__stud");
}

/// fracture_probe: since the voronoi/poisson port (3a6fb53) every part
/// realizes — the review carries NO error rows and all 8 parts ship.
#[test]
fn fracture_probe_carries_skip_reasons() {
    let (glb, review) = realize("eval__programs__fracture_probe.aitna");
    let rows = review["parts"].as_array().unwrap();
    let errors: Vec<&str> = rows
        .iter()
        .filter(|p| p.get("error").is_some())
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(errors, [] as [&str; 0]);
    let names: Vec<String> = glb_parts(&glb).into_iter().map(|(n, _, _)| n).collect();
    assert_eq!(
        names,
        ["bare", "diced", "shards", "shards_poisson", "tie_down", "tie_up", "floored", "fractional"]
    );
}

/// A whole-asset failure (parse reject / no shape) is a review with a top-level
/// `error` and an EMPTY glb — never an exception.
#[test]
fn whole_asset_failures_are_envelopes() {
    let out = aitna_wasm::realize_glb("shape oops {", "oops.aitna", "", None);
    assert!(out.glb().is_empty());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].as_str().unwrap().starts_with("parse:"));

    let out = aitna_wasm::realize_glb("fn f(x) = x\n", "lib.aitna", "", None);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].as_str().unwrap().contains("no top-level shape"));
}

/// `params_json` binds geometry params like `/api/glb`'s `params`, and the
/// entry point follows the file stem (not just the last shape).
#[test]
fn params_bind_and_entry_follows_stem() {
    let src = "sized = shape {\n  param w: distance in 0.05..1 = 0.2\n  part body = cube((w, 0.1, 0.1))\n}\nother = shape {\n  part body = cube(0.05)\n}\n";
    // stem picks `sized` even though `other` is last.
    let out = aitna_wasm::realize_glb(src, "dir/sized.aitna", "{\"w\": 0.5}", None);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert_eq!(review["shape"], "sized");
    let glb = parse_glb(&out.glb());
    let pos = first_positions_zup(&glb);
    let max_x = pos.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
    assert!((max_x - 0.25).abs() < 1e-6, "param w=0.5 → half-extent 0.25, got {max_x}");
    // bad params JSON is an envelope too — the entry never throws.
    let bad = aitna_wasm::realize_glb(src, "dir/sized.aitna", "not json", None);
    assert!(bad.glb().is_empty());
    let review: Value = serde_json::from_str(&bad.review()).unwrap();
    assert!(review["error"].as_str().unwrap().starts_with("params:"));
}

/// A textured asset carries its patterns as EMBEDDED images, sampled through a
/// UV set the writer generates. This grades the whole chain the GLB depends on:
/// the image bufferViews sit inside the BIN chunk, every texture points at a
/// real image and sampler, and the material references a real texture.
#[test]
fn a_textured_asset_embeds_its_rasters_and_a_uv_set() {
    let (glb, review) = realize("eval__programs__tex_patterns_probe.aitna");
    assert_eq!(review["shape"], "tex_patterns_probe");
    let doc = &glb.doc;
    let images = doc["images"].as_array().expect("images");
    let textures = doc["textures"].as_array().expect("textures");
    let samplers = doc["samplers"].as_array().expect("samplers");
    // seven parts, seven distinct patterns, so seven distinct rasters.
    assert_eq!(images.len(), 7, "one image per distinct pattern");
    assert_eq!(textures.len(), 7);
    assert_eq!(samplers.len(), 2, "REPEAT and CLAMP_TO_EDGE");

    for img in images {
        let view = &doc["bufferViews"][img["bufferView"].as_u64().unwrap() as usize];
        let off = view["byteOffset"].as_u64().unwrap() as usize;
        let len = view["byteLength"].as_u64().unwrap() as usize;
        assert!(off + len <= glb.bin.len(), "the image sits inside the BIN chunk");
        assert_eq!(&glb.bin[off..off + 4], &[0x89, b'P', b'N', b'G'], "a real PNG");
        assert_eq!(img["mimeType"], "image/png");
        assert!(off.is_multiple_of(4), "every bufferView offset stays 4-byte aligned");
    }
    for t in textures {
        assert!((t["source"].as_u64().unwrap() as usize) < images.len());
        assert!((t["sampler"].as_u64().unwrap() as usize) < samplers.len());
    }

    // every material that names a texture must resolve, and its factor must not
    // tint the raster.
    let mats = doc["materials"].as_array().unwrap();
    let mut textured = 0;
    for m in mats {
        let Some(bt) = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() else {
            continue;
        };
        textured += 1;
        assert!((bt as usize) < textures.len());
        assert_eq!(
            m["pbrMetallicRoughness"]["baseColorFactor"],
            serde_json::json!([1.0, 1.0, 1.0, 1.0]),
            "the raster IS the colour"
        );
        assert!(
            m["extras"]["aitna_texture"]["base_color"].is_object(),
            "the analytic record still rides along"
        );
    }
    assert_eq!(textured, 7);

    // a textured part is UN-INDEXED: one position per triangle corner, and a
    // TEXCOORD_0 of the same length.
    for n in doc["nodes"].as_array().unwrap() {
        let Some(mi) = n["mesh"].as_u64() else { continue };
        let prim = &doc["meshes"][mi as usize]["primitives"][0];
        let pos = &doc["accessors"][prim["attributes"]["POSITION"].as_u64().unwrap() as usize];
        let uv_i = prim["attributes"]["TEXCOORD_0"]
            .as_u64()
            .expect("a textured part carries a UV set");
        let uv = &doc["accessors"][uv_i as usize];
        assert_eq!(uv["type"], "VEC2");
        assert_eq!(uv["count"], pos["count"], "one UV per position");
        let idx = &doc["accessors"][prim["indices"].as_u64().unwrap() as usize];
        assert_eq!(idx["count"], pos["count"], "un-indexed: one corner per index");
    }
}

/// A `flow:` material has no glTF form — glTF core carries no material
/// animation. The writer takes the SNAPSHOT: the trace's profile as an emissive
/// texture, plus the extras a runtime needs to scroll it.
#[test]
fn a_flow_material_bakes_the_trace_snapshot() {
    let (glb, _) = realize("eval__programs__tex_flow_probe.aitna");
    let doc = &glb.doc;
    let m = doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["emissiveTexture"].is_object())
        .expect("the flow material carries an emissive raster");
    assert_eq!(m["extras"]["aitna_texture"]["emission_strength"], "flow");
    let fl = &m["extras"]["aitna_texture"]["aitna_flow"];
    assert_eq!(fl["flow"], 0.7);
    assert_eq!(fl["flow_width"], 0.12);
    assert_eq!(fl["axis"], "TEXCOORD_0.u");
    // the peak strength rides the emissive-strength extension, not the factor.
    assert_eq!(
        m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"],
        4.0
    );
    // the trace CLAMPS: a repeating sampler would restart the band mid-part.
    let t = m["emissiveTexture"]["index"].as_u64().unwrap() as usize;
    let s = doc["textures"][t]["sampler"].as_u64().unwrap() as usize;
    assert_eq!(doc["samplers"][s]["wrapS"], 33071);
}

/// `gallery/decal_placard` stacks FIVE marks (`band`, `hot`, `ring_o`,
/// `ring_i`, `plate`) on ONE named "face" — a flush decal is zero-geometry,
/// so `resolve` has no finer mesh region to select than the whole surface,
/// and every decal ends up on the SAME surviving composite slot (confirmed
/// here: exactly ONE decal-textured material, not five — an EMPTY slot
/// registers no material, `P-tex-report.md` §7). TECH_DEBT.md's "A STACKED
/// flush decal keeps only the top layer's raster" is the bug that surviving
/// slot carried before this fix: `Slot::decal` held only the LAST layer, so
/// the four marks under it were gone, and the raster was framed to only the
/// last layer's own small margin, cropping every other anchor out of `[0,1]`
/// even had they survived. This is the end-to-end plumbing check — the exact
/// compositing and framing math is proven pixel-for-pixel in
/// `texbake::tests::a_stacked_decal_shows_the_layer_below_it_not_the_host`
/// and `texbake::tests::a_multi_anchor_stack_frames_every_layer_not_just_the_last`.
#[test]
fn a_stacked_decal_reaches_the_glb_with_its_own_raster() {
    let (glb, review) = realize("gallery__decal_placard.aitna");
    assert_eq!(review["shape"], "decal_placard");
    let doc = &glb.doc;
    let mats = doc["materials"].as_array().expect("materials");
    let textured: Vec<&Value> = mats
        .iter()
        .filter(|m| m["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_u64())
        .collect();
    assert_eq!(
        textured.len(),
        1,
        "every one of the five stacked decals survives on the SAME slot: {mats:#?}"
    );
    let m = textured[0];
    assert_eq!(
        m["pbrMetallicRoughness"]["baseColorFactor"],
        serde_json::json!([1.0, 1.0, 1.0, 1.0]),
        "the raster IS the colour"
    );
    let t = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().unwrap() as usize;
    let img = &doc["images"][doc["textures"][t]["source"].as_u64().unwrap() as usize];
    let view = &doc["bufferViews"][img["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    assert_eq!(&glb.bin[off..off + 4], &[0x89, b'P', b'N', b'G'], "a real PNG");
    // Every mesh corner this material claims must carry a TEXCOORD_0 — a
    // vertex with no UV set would sample nothing.
    let mi = mats.iter().position(|x| std::ptr::eq(x, m)).unwrap() as u64;
    let prim = doc["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|mesh| {
            mesh["primitives"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["material"].as_u64() == Some(mi))
        })
        .expect("a primitive claims the decal material");
    assert!(
        prim["attributes"]["TEXCOORD_0"].is_u64(),
        "the decal primitive carries a UV set"
    );
}

/// An asset with NO texture keeps the indexed layout the writer has always
/// emitted: no images, no UV set, positions shared between primitives.
#[test]
fn an_untextured_asset_keeps_the_indexed_layout() {
    let (glb, _) = realize("eval__programs__weld_probe.aitna");
    assert!(glb.doc["images"].is_null(), "no image array at all");
    assert!(glb.doc["samplers"].is_null());
    let prim = &glb.doc["meshes"][0]["primitives"][0];
    assert!(prim["attributes"]["TEXCOORD_0"].is_null(), "no UV set");
}

// --------------------------------------------------------------------------- //
//  named clips (`--clip NAME=chan,chan`)                                       //
// --------------------------------------------------------------------------- //

/// Realize with a clip list, in the JSON shape the `emit_glb` example builds.
fn realize_clips(name: &str, clips: &[(&str, &[&str])]) -> (Glb, Value) {
    let src = corpus(name);
    let spec: Vec<Value> = clips
        .iter()
        .map(|(n, cs)| serde_json::json!({ "name": n, "channels": cs }))
        .collect();
    let out = aitna_wasm::realize_glb(&src, name, "", Some(serde_json::json!(spec).to_string()));
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    (parse_glb(&out.glb()), review)
}

/// One glTF animation channel, read back: the node it targets, the property it
/// drives, and how many keys it carries.
type AnimRow = (String, String, usize);

/// `(animation name, its channels)`, sorted inside each animation so an
/// assertion does not pin the sampler order.
fn glb_animations(g: &Glb) -> Vec<(String, Vec<AnimRow>)> {
    let doc = &g.doc;
    let nodes = doc["nodes"].as_array().unwrap();
    doc["animations"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|a| {
            let mut rows: Vec<AnimRow> = a["channels"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    let n = c["target"]["node"].as_u64().unwrap() as usize;
                    let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
                    let acc = &doc["accessors"][s["output"].as_u64().unwrap() as usize];
                    (
                        nodes[n]["name"].as_str().unwrap().to_string(),
                        c["target"]["path"].as_str().unwrap().to_string(),
                        acc["count"].as_u64().unwrap() as usize,
                    )
                })
                .collect();
            rows.sort();
            (a["name"].as_str().unwrap().to_string(), rows)
        })
        .collect()
}

/// With no clip list the writer emits the ONE whole-asset loop it always has:
/// named `loop`, every key set full, no rest-hold track.
#[test]
fn no_clip_list_still_emits_the_one_named_loop() {
    let (glb, review) = realize("eval__programs__radar_sentry.aitna");
    let anims = glb_animations(&glb);
    assert_eq!(anims.len(), 1);
    assert_eq!(anims[0].0, "loop");
    assert!(
        anims[0].1.iter().all(|(_, _, keys)| *keys == 25),
        "no one-key rest-hold track in the single-loop mode: {:?}",
        anims[0].1
    );
    assert!(review["animation"]["clips"].is_null(), "no clip list, no clip report");
}

/// Each `--clip` becomes one glTF animation of that NAME. Its member channels
/// carry the full key set; every other joint carries a ONE-key rest-hold on both
/// properties, which is what a cross-fade to this clip returns those joints to.
#[test]
fn each_named_clip_is_one_animation_of_that_name() {
    let (glb, review) = realize_clips(
        "eval__programs__radar_sentry.aitna",
        &[("scan", &["yaw"]), ("nod", &["tilt"]), ("both", &["yaw", "tilt"])],
    );
    let anims = glb_animations(&glb);
    let names: Vec<&str> = anims.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["scan", "nod", "both"], "declaration order, exact names");

    assert_eq!(
        anims[0].1,
        vec![
            ("tilt".to_string(), "rotation".to_string(), 1),
            ("tilt".to_string(), "translation".to_string(), 1),
            ("yaw".to_string(), "rotation".to_string(), 25),
        ],
        "scan drives yaw and rest-holds tilt"
    );
    assert_eq!(
        anims[2].1,
        vec![
            ("tilt".to_string(), "rotation".to_string(), 25),
            ("yaw".to_string(), "rotation".to_string(), 25),
        ],
        "a clip that drives every joint holds nothing"
    );
    let clips = review["animation"]["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 3);
    assert_eq!(clips[0]["name"], "scan");
    assert_eq!(clips[0]["rest_hold"], serde_json::json!(["tilt"]));
}

/// A repeated `--clip NAME` merges into ONE animation carrying the union of the
/// channels — Blender's exporter merges same-named NLA tracks into one
/// animation, and a consumer selects a clip by that one name.
#[test]
fn a_repeated_clip_name_merges_into_one_animation() {
    let (glb, _) = realize_clips(
        "eval__programs__radar_sentry.aitna",
        &[("spin", &["yaw"]), ("spin", &["tilt"])],
    );
    let anims = glb_animations(&glb);
    assert_eq!(anims.len(), 1);
    assert_eq!(anims[0].0, "spin");
    assert_eq!(
        anims[0].1,
        vec![
            ("tilt".to_string(), "rotation".to_string(), 25),
            ("yaw".to_string(), "rotation".to_string(), 25),
        ],
    );
}

/// The three `--clip` notes reach the review in `export.py`'s wording: a channel
/// the rig does not have, a clip left with no rig channel, and a rig channel no
/// clip names.
#[test]
fn clip_notes_quote_the_blender_export_path() {
    let (_, review) = realize_clips(
        "eval__programs__radar_sentry.aitna",
        &[("scan", &["yaw"]), ("nothing", &["nosuch"])],
    );
    let notes: Vec<&str> = review["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["code"] == "W-ANIM-CLIP")
        .map(|a| a["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        notes,
        [
            "note: rig channel(s) ['tilt'] appear in no --clip — not exported",
            "note: clip 'nothing': channel(s) ['nosuch'] not found among the rig \
             channels — skipped in this clip",
            "note: clip 'nothing' has no rig channels — skipped",
        ]
    );
}

/// A clip loops over the lcm of ONLY its members' periods, so a member subset
/// can never loop longer than the whole rig does.
#[test]
fn a_clip_loops_over_its_own_members_timebase() {
    let (_, review) = realize_clips(
        "eval__programs__gantry_arm.aitna",
        &[
            ("travel", &["rail"]),
            ("reach", &["shoulder", "elbow"]),
            ("all", &["rail", "shoulder", "elbow"]),
        ],
    );
    let clips = review["animation"]["clips"].as_array().unwrap();
    let by = |n: &str| clips.iter().find(|c| c["name"] == n).expect("the clip").clone();
    let all = by("all")["duration"].as_f64().unwrap();
    for n in ["travel", "reach"] {
        let d = by(n)["duration"].as_f64().unwrap();
        assert!(d <= all, "{n}: a member subset cannot loop longer than the whole rig");
    }
}
