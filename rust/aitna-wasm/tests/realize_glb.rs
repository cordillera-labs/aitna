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

/// These tests read the file at one known count. The default of an export follows
/// the length of the clip (`aitna-cli/tests/export_glb_cmd.rs`).
fn keys() -> Option<String> {
    Some(r#"{"count": 24}"#.into())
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
    let declared = doc["buffers"][0]["byteLength"].as_u64().expect("the length of the buffer") as usize;
    for view in doc["bufferViews"].as_array().expect("buffer views") {
        let end = view["byteOffset"].as_u64().unwrap_or(0) + view["byteLength"].as_u64().unwrap();
        assert!(end as usize <= declared, "a view ends at {end}, and the buffer has {declared} bytes");
    }
    assert!(declared <= bin.len(), "the buffer has {declared} bytes, and the chunk {}", bin.len());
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
        let short = idx["componentType"] == 5123;
        assert!(short || idx["componentType"] == 5125);
        let last = read_indices(g, prim).into_iter().max().unwrap();
        assert_eq!(short, last < 65535, "16 bits when each index fits, and 65535 is no index");
        assert_eq!(idx["type"], "SCALAR");
        // the views the accessors point at must fit the BIN chunk exactly.
        for (acc, elem) in [(pos, 12usize), (idx, if short { 2 } else { 4 })] {
            let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
            let off = view["byteOffset"].as_u64().unwrap() as usize;
            let len = view["byteLength"].as_u64().unwrap() as usize;
            assert!(off + len <= g.bin.len(), "view in range");
            assert_eq!(len, acc["count"].as_u64().unwrap() as usize * elem);
        }
        let idx_count = idx["count"].as_u64().unwrap() as usize;
        assert!(idx_count.is_multiple_of(3), "triangle indices come in triples");
        // A vertex is written once for each different NORMAL at it, so the file
        // holds more vertices than the mesh. The mesh vertices are the distinct
        // positions: the split may repeat a position and never move one.
        let view = &doc["bufferViews"][pos["bufferView"].as_u64().unwrap() as usize];
        let off = view["byteOffset"].as_u64().unwrap() as usize;
        let count = pos["count"].as_u64().unwrap() as usize;
        let nrm = &doc["accessors"][prim["attributes"]["NORMAL"].as_u64().unwrap() as usize];
        assert_eq!(nrm["count"], pos["count"], "one normal per vertex");
        let distinct: std::collections::HashSet<&[u8]> =
            g.bin[off..off + 12 * count].as_chunks::<12>().0.iter().map(|c| &c[..]).collect();
        out.push((
            n["name"].as_str().unwrap().to_string(),
            distinct.len(),
            idx_count / 3,
        ));
    }
    out
}

/// `(name, vertices, distinct f32 positions, triangles)` of each part that the core
/// realizes for the last shape of `src`.
fn core_parts(src: &str) -> Vec<(String, usize, usize, usize)> {
    use aitna_core::ast::StmtKind;
    let prog = aitna_core::parse(src).expect("parse");
    let (name, body) = prog
        .iter()
        .rev()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body, .. } => Some((name.clone(), body.clone())),
            _ => None,
        })
        .unwrap();
    let ir = aitna_core::compile::compile_static_in(
        &name,
        &body,
        src,
        None,
        &Default::default(),
        &prog,
        None,
    )
    .expect("compile");
    ir.parts
        .iter()
        .filter_map(|p| {
            let m = aitna_core::realize::realize_part(&p.geo, &p.curves).expect("realize")?;
            let distinct: std::collections::HashSet<[u32; 3]> =
                m.pos.iter().map(|p| p.map(|c| (c as f32 + 0.0).to_bits())).collect();
            Some((p.id.clone(), m.pos.len(), distinct.len(), m.tris.len()))
        })
        .collect()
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
    let out = aitna_wasm::realize_glb(&src, name, "", None, None, keys());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    (parse_glb(&out.glb()), review)
}

/// weld_probe: 9 parts, all realized — counts pinned from `realize --json`.
#[test]
fn weld_probe_parts_match_cli() {
    let (glb, review) = realize("eval__programs__weld_probe.aitna");
    assert_eq!(review["shape"], "weld_probe");
    let want: &[(&str, usize, usize)] = &[
        ("loose", 200, 396),
        ("grouped", 682, 1356),
        ("ring_fold", 384, 752),
        ("filleted", 5096, 10188),
        ("fillet_zero", 200, 396),
        ("fused", 490, 972),
        ("piped", 38140, 76272),
        ("mixed", 704, 1400),
        ("cut", 200, 396),
    ];
    // The pins count MESH vertices. `mixed` holds two parts that touch, so 96 of its
    // vertices have the position of another one, and the file alone cannot tell such a
    // pair from one vertex with two normals. So the pins check the mesh of the core,
    // and the file must hold the same positions and triangles.
    let mesh = core_parts(&corpus("eval__programs__weld_probe.aitna"));
    let got_ref: Vec<(&str, usize, usize)> =
        mesh.iter().map(|(n, v, _, t)| (n.as_str(), *v, *t)).collect();
    assert_eq!(got_ref, want);
    let of_mesh: Vec<(String, usize, usize)> =
        mesh.into_iter().map(|(n, _, d, t)| (n, d, t)).collect();
    assert_eq!(glb_parts(&glb), of_mesh);
    // every review row realized: `tris` present, no `error`.
    for p in review["parts"].as_array().unwrap() {
        assert!(p.get("error").is_none(), "unexpected error: {p}");
        assert!(p["tris"].as_u64().unwrap() > 0);
    }
}

/// smoothmin_probe: 4 SDF-blended parts and a union — counts pinned from `realize --json`.
#[test]
fn smoothmin_probe_parts_match_cli() {
    let (glb, _) = realize("eval__programs__smoothmin_probe.aitna");
    let want: &[(&str, usize, usize)] = &[
        ("blended", 5008, 10012),
        ("default_k", 12204, 24404),
        ("zero_k", 266, 528), // `k: 0` is the plain union
        ("piped", 24896, 49788),
        ("chained", 41142, 82280),
    ];
    let got = glb_parts(&glb);
    let got_ref: Vec<(&str, usize, usize)> =
        got.iter().map(|(n, v, t)| (n.as_str(), *v, *t)).collect();
    assert_eq!(got_ref, want);
}

/// A vertex is written once for each normal at it: a ball does not split, a
/// cylinder splits at its two rims, and a box splits at every edge. The mesh that
/// the review measures does not split at all.
#[test]
fn a_vertex_splits_only_at_a_sharp_edge() {
    let src = "s = shape {\n  part ball = sphere(0.2)\n  part can = cyl(0.1, 0.3) |> move((1, 0, 0))\n  part crate_ = cube(0.2) |> move((2, 0, 0))\n}\n";
    let out = aitna_wasm::realize_glb(src, "s.aitna", "", None, None, keys());
    let glb = parse_glb(&out.glb());
    let written: Vec<u64> = glb.doc["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let at = &m["primitives"][0]["attributes"];
            assert!(at["TANGENT"].is_null(), "no normal map, no tangent");
            glb.doc["accessors"][at["POSITION"].as_u64().unwrap() as usize]["count"]
                .as_u64()
                .unwrap()
        })
        .collect();
    let mesh: Vec<(String, usize, usize)> = glb_parts(&glb);
    let mesh: Vec<usize> = mesh.iter().map(|m| m.1).collect();
    assert_eq!(mesh, [482, 96, 8]);
    assert_eq!(written, [482, 192, 24]);
}

/// `NORMAL` lies in the frame of the mesh and the node carries the pose. So on a
/// posed joint the node's rotation takes it to the world normal of the ball. A
/// `scale` is in the mesh, and there the normal is the one of the ellipsoid.
#[test]
fn a_posed_and_a_scaled_part_have_the_right_world_normals() {
    let src = "s = shape {\n  param r: angle in 0..2 = 0.8\n  part ball = sphere(0.2) |> move((0.5, 0, 0))\n  part egg = sphere(0.2) |> scale((1, 2, 0.5)) |> move((2, 0, 0))\n  joint turn = hinge ball to:axis(segment((0, 0, 0), (0, 1, 0))) -> yaw = r\n}\n";
    let out = aitna_wasm::realize_glb(src, "s.aitna", "", None, None, keys());
    let g = parse_glb(&out.glb());
    let nodes = g.doc["nodes"].as_array().unwrap();
    let arr = |v: &Value, d: &[f32]| -> Vec<f32> {
        v.as_array().map_or(d.to_vec(), |a| a.iter().map(|x| x.as_f64().unwrap() as f32).collect())
    };
    let turn = |q: &[f32], p: [f32; 3]| -> [f32; 3] {
        let c = |a: [f32; 3], b: [f32; 3]| {
            [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
        };
        let u = [q[0], q[1], q[2]];
        let t = c(u, p).map(|x| 2.0 * x);
        let s = c(u, t);
        [0, 1, 2].map(|k| p[k] + q[3] * t[k] + s[k])
    };
    // node -> the chain of its parents, the root last
    let chain = |mut i: usize| {
        let mut out = vec![i];
        while let Some(p) = nodes.iter().position(|n| {
            n["children"].as_array().is_some_and(|c| c.iter().any(|x| x == i as u64))
        }) {
            out.push(p);
            i = p;
        }
        out
    };
    let mut turned = 0;
    for (i, n) in nodes.iter().enumerate() {
        let Some(mi) = n["mesh"].as_u64() else { continue };
        let at = &g.doc["meshes"][mi as usize]["primitives"][0]["attributes"];
        let (mut p, mut nn): (Vec<[f32; 3]>, Vec<[f32; 3]>) = {
            let v = |k: &str| {
                let a = read_f32(&g, at[k].as_u64().unwrap() as usize);
                a.as_chunks::<3>().0.to_vec()
            };
            (v("POSITION"), v("NORMAL"))
        };
        for j in chain(i) {
            let t = arr(&nodes[j]["translation"], &[0.0; 3]);
            let q = arr(&nodes[j]["rotation"], &[0.0, 0.0, 0.0, 1.0]);
            assert!(nodes[j]["scale"].is_null() && nodes[j]["matrix"].is_null());
            turned += usize::from(q[3].abs() < 0.99);
            p.iter_mut().for_each(|x| {
                let y = turn(&q, *x);
                *x = [0, 1, 2].map(|k| y[k] + t[k]);
            });
            nn.iter_mut().for_each(|x| *x = turn(&q, *x));
        }
        // Y-up: Aitna (x, y, z) is (x, z, -y)
        let egg = n["name"] == "egg";
        let c = if egg { [2.0, 0.0, 0.0] } else { [0.5 * 0.8f32.cos(), -0.5 * 0.8f32.sin(), 0.0] };
        let w = if egg { [1.0, 4.0, 0.25] } else { [1.0; 3] }; // 1 / axis² of (1, 0.5, 2)
        let (mut most, mut other) = (0.0f32, 0.0f32);
        for (p, n) in p.iter().zip(&nn) {
            let err = |c: [f32; 3]| {
                let d = [0, 1, 2].map(|k| (p[k] - c[k]) * w[k]);
                let l = d.iter().map(|x| x * x).sum::<f32>().sqrt();
                (0..3).map(|k| (d[k] / l - n[k]).abs()).fold(0.0, f32::max)
            };
            most = most.max(err(c));
            other = other.max(err([c[0], -c[1], c[2]]));
        }
        assert!(most.min(other) < 1e-4, "{}: {most} {other}", n["name"]);
    }
    assert!(turned > 0, "no node carries the pose");
}

/// cap_probe, a plain prim/cap asset: 14 parts of 8 verts / 12 tris each, and
/// the first part's positions are finite, non-empty and inside a sane bound
/// once mapped back to Z-up.
#[test]
fn cap_probe_parts_and_positions() {
    let (glb, review) = realize("eval__programs__cap_probe.aitna");
    let got = glb_parts(&glb);
    assert_eq!(got.len(), 14);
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
    assert_eq!(review["parts"].as_array().unwrap().len(), 14);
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
    let out = aitna_wasm::realize_glb("shape oops {", "oops.aitna", "", None, None, keys());
    assert!(out.glb().is_empty());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].as_str().unwrap().starts_with("parse:"));

    let out = aitna_wasm::realize_glb("fn f(x) = x\n", "lib.aitna", "", None, None, keys());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].as_str().unwrap().contains("no top-level shape"));
}

/// `params_json` binds geometry params like `/api/glb`'s `params`, and the
/// entry point follows the file stem (not just the last shape).
#[test]
fn params_bind_and_entry_follows_stem() {
    let src = "sized = shape {\n  param w: distance in 0.05..1 = 0.2\n  part body = cube((w, 0.1, 0.1))\n}\nother = shape {\n  part body = cube(0.05)\n}\n";
    // stem picks `sized` even though `other` is last.
    let out = aitna_wasm::realize_glb(src, "dir/sized.aitna", "{\"w\": 0.5}", None, None, keys());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert_eq!(review["shape"], "sized");
    let glb = parse_glb(&out.glb());
    let pos = first_positions_zup(&glb);
    let max_x = pos.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
    assert!((max_x - 0.25).abs() < 1e-6, "param w=0.5 → half-extent 0.25, got {max_x}");
    // bad params JSON is an envelope too — the entry never throws.
    let bad = aitna_wasm::realize_glb(src, "dir/sized.aitna", "not json", None, None, keys());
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
    let (glb, review) = realize("eval__programs__paint_probe.aitna");
    assert_eq!(review["shape"], "paint_probe");
    let doc = &glb.doc;
    let images = doc["images"].as_array().expect("images");
    let textures = doc["textures"].as_array().expect("textures");
    let samplers = doc["samplers"].as_array().expect("samplers");
    // five parts and four different pictures: the cap and the foot share the checker
    assert_eq!(images.len(), 4, "one image per distinct pattern");
    assert_eq!(textures.len(), 4);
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
    assert_eq!(textured, 2, "the drum, and one material for the checker");

    // a textured part has a TEXCOORD_0 as long as its positions, and equal corners are
    // one vertex.
    for n in doc["nodes"].as_array().unwrap() {
        let Some(mi) = n["mesh"].as_u64() else { continue };
        // the primitives of a part share its points
        let prims = doc["meshes"][mi as usize]["primitives"].as_array().unwrap();
        let prim = &prims[0];
        let pos = &doc["accessors"][prim["attributes"]["POSITION"].as_u64().unwrap() as usize];
        let uv_i = prim["attributes"]["TEXCOORD_0"]
            .as_u64()
            .expect("a textured part carries a UV set");
        let uv = &doc["accessors"][uv_i as usize];
        assert_eq!(uv["type"], "VEC2");
        assert_eq!(uv["count"], pos["count"], "one UV per position");
        let corners: Vec<usize> = prims.iter().flat_map(|p| read_indices(&glb, p)).collect();
        let used: std::collections::HashSet<usize> = corners.iter().copied().collect();
        assert_eq!(used.len() as u64, pos["count"].as_u64().unwrap(), "each vertex is used");
        assert!(used.len() < corners.len(), "equal corners merge");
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
    let out = aitna_wasm::realize_glb(&src, name, "", Some(serde_json::json!(spec).to_string()), None, keys());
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

/// The angle of `vane` comes from `atan2`, so it jumps by a whole turn between two keys. The two quaternions show the
/// same place and have opposite signs, and a player would turn the long way round between them. Blender's rig parity
/// suite holds the same for its curves.
#[test]
fn rotation_keys_stay_in_one_quaternion_hemisphere() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../aitna/eval/programs/mechanism_probe.aitna");
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let out = aitna_wasm::realize_glb(&src, "mechanism_probe.aitna", "", None, None, keys());
    let glb = parse_glb(&out.glb());
    let animation = &glb.doc["animations"][0];
    let mut rotation_tracks = 0;
    let mut worst = 1.0f32;
    for channel in animation["channels"].as_array().unwrap() {
        if channel["target"]["path"] != "rotation" {
            continue;
        }
        rotation_tracks += 1;
        let node = channel["target"]["node"].as_u64().unwrap() as usize;
        let rest = glb.doc["nodes"][node]["rotation"].as_array().unwrap();
        let mut previous = [
            rest[0].as_f64().unwrap() as f32,
            rest[1].as_f64().unwrap() as f32,
            rest[2].as_f64().unwrap() as f32,
            rest[3].as_f64().unwrap() as f32,
        ];
        let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
        let values = read_f32(&glb, sampler["output"].as_u64().unwrap() as usize);
        for key in values.as_chunks::<4>().0 {
            let dot = (0..4).map(|i| previous[i] * key[i]).sum::<f32>();
            worst = worst.min(dot);
            previous.copy_from_slice(key);
        }
    }
    // two legs of two hinges, the vane and the flag. The ram slides, so it turns no node.
    assert_eq!(rotation_tracks, 6);
    assert!(worst >= -1e-6, "opposite quaternion keys remain (min dot {worst})");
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

// --------------------------------------------------------------------------- //
//  TARGET CONSUMER PROFILES (`--target`) and the pointer lowering              //
// --------------------------------------------------------------------------- //

/// Realize one corpus asset for one target profile.
fn realize_for(name: &str, target: &str) -> (Glb, Value) {
    let src = corpus(name);
    let out = aitna_wasm::realize_glb(&src, name, "", None, Some(target.to_string()), keys());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    (parse_glb(&out.glb()), review)
}

/// Realize a test-local source for one target profile.
fn realize_src(src: &str, name: &str, target: Option<&str>) -> (Glb, Value) {
    let out = aitna_wasm::realize_glb(src, name, "", None, target.map(str::to_string), keys());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    (parse_glb(&out.glb()), review)
}

/// Every glTF extension NAME the document mentions anywhere — every
/// `extensions` object at any depth.
///
/// This is the conformance LINT of the plan's Part 3, as a test helper: a walk
/// over the emitted JSON, exact, no tolerance. A file may not carry an
/// extension its target does not read, and it may not use one it never
/// declared.
fn extensions_in(doc: &Value) -> std::collections::BTreeSet<String> {
    fn walk(v: &Value, out: &mut std::collections::BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                for (k, sub) in m {
                    if k == "extensions" {
                        for name in sub.as_object().into_iter().flatten().map(|(n, _)| n) {
                            out.insert(name.clone());
                        }
                    }
                    walk(sub, out);
                }
            }
            Value::Array(a) => {
                for x in a {
                    walk(x, out);
                }
            }
            _ => {}
        }
    }
    let mut out = std::collections::BTreeSet::new();
    walk(doc, &mut out);
    out
}

/// The lint: an extension the document USES, its profile must allow, and the
/// document must also DECLARE — and one it declares it must use.
fn assert_profile_conformant(doc: &Value, target: &str) {
    let p = aitna_core::profile::by_name(target).expect("a valid profile");
    let used = extensions_in(doc);
    let declared: std::collections::BTreeSet<String> = doc["extensionsUsed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str().map(str::to_string))
        .collect();
    for e in &used {
        let allowed = match e.as_str() {
            "KHR_animation_pointer" => p.animation_pointer,
            "KHR_texture_transform" => p.texture_transform,
            "KHR_materials_emissive_strength" => p.emissive_strength,
            _ => false,
        };
        assert!(allowed, "{target}: uses {e}, which the profile does not allow");
        assert!(declared.contains(e), "{target}: uses {e} without declaring it");
    }
    for d in &declared {
        assert!(used.contains(d), "{target}: declares {d} and never uses it");
    }
}

/// FNV-1a 64 over the GLB bytes, with the length.
fn digest(bytes: &[u8]) -> (usize, u64) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    (bytes.len(), h)
}

/// The REGRESSION GUARD for the profile work: `generic` is the DEFAULT, and its
/// bytes are the bytes this writer produced before target profiles existed. The
/// pins below were measured against a release build of the previous commit,
/// asset for asset — structure is not enough, so this compares bytes.
///
/// Two calls must produce them: no profile argument at all (every call site
/// written before the parameter existed, the IDE smoke test included) and an
/// explicit `generic`.
///
/// Re-pinned once, deliberately: the texture-bake export work (PR #7) declares
/// `magFilter: LINEAR` and `minFilter: LINEAR_MIPMAP_LINEAR` on every sampler.
/// For the two textured assets below that adds 68 bytes of sampler JSON and
/// nothing else — the binary chunk is byte-identical to the previous pin.
/// `weld_probe` has no texture and kept its pin then.
///
/// Re-pinned a second time, deliberately, at the IR 6.0 release (`W-ZFIGHT`
/// Part 2): `weld_probe`'s geometry carries the LOWERING of exact values, and
/// 9 of its values round once where the 5.x path rounded at each step (at most
/// 1.8e-16; the plan's §J.6). The byte length is unchanged; the two textured
/// assets keep their pins.
///
/// Re-pinned a third time, deliberately, for the shared split of a non-planar
/// quad (DECISIONS, "A non-planar quad splits at the first corner of its
/// loop"): `hologram_conduit_cube` sweeps a `disc`, and its wall quads now split
/// on the diagonal that Blender takes. The JSON chunk and the byte length are
/// unchanged; only POSITION and TEXCOORD_0 values move, with their triangles.
///
/// Re-pinned a fourth time, deliberately, for the shading normals (DECISIONS, "The
/// shading normal is the normal of the denoted surface"). Each primitive gains a
/// NORMAL accessor. `weld_probe` has an indexed layout, so it also writes a vertex
/// again at a sharp edge: 44 656 vertices for 42 052. The two textured assets
/// already wrote one vertex per triangle corner. Read through the indices, every
/// triangle corner has the POSITION and the TEXCOORD_0 bytes of the previous pin.
///
/// Re-pinned a fifth time, deliberately, for the own frame of a part (DECISIONS, "A part
/// is realized in its own frame"): `weld_probe` moves the boolean `cut` to its place after
/// the cut. The JSON chunk, the byte length and the set of positions are unchanged; ten
/// vertices of `cut` stand in another order, with its index list. The other parts and the
/// two textured assets keep their bytes.
///
/// Re-pinned a sixth time, deliberately, for the one field of the soft operators
/// (DECISIONS, "A tree of soft operators is one function"): the two parts of
/// `weld_probe` with a fillet have another mesh. The other two assets do not move.
///
/// Re-pinned a seventh time, deliberately, for the copies (DECISIONS, "Copies of a part share
/// their vertices in the GLB"): two parts of `weld_probe` are one shape, so the file has 8
/// meshes for 9, and 24 accessors for 27. Through the nodes, each corner of each part has
/// its previous position within 3e-8 of the size, and its normal.
///
/// Re-pinned an eighth time, deliberately, for the vertices and the indices (DECISIONS,
/// "Equal corners of a textured part are one vertex"): the two textured assets write fewer
/// vertices, and all three write 16-bit indices. Read through the indices, each corner has
/// the same bits in each attribute as before.
///
/// Re-pinned a ninth time, deliberately, for the plain `weld` (DECISIONS, "`weld` makes one
/// solid"): four parts of `weld_probe` have no walls inside. The other two assets do not move.
///
/// Re-pinned a tenth time, deliberately, for the names of the materials (DECISIONS, "An exported
/// material has the name that the program gives it"): only the JSON chunk of the two textured
/// assets moves.
///
/// Re-pinned an eleventh time, deliberately, for the frame law (DECISIONS, "The first direction of a
/// swept profile"): each tube of `hologram_conduit_cube` starts its ring of points at another
/// corner of the same circle. The surface, its area and the byte length are unchanged.
///
/// Re-pinned a twelfth time, deliberately, for the miter (DECISIONS, "A sharp corner of a `sweep` is
/// a miter"): the tubes of `hologram_conduit_cube` have their full width at each corner. The other
/// two assets do not move.
#[test]
fn the_generic_output_is_byte_identical_to_the_output_before_profiles() {
    // (asset, byte length, FNV-1a 64 of the whole GLB)
    let want: &[(&str, usize, u64)] = &[
        ("eval__programs__weld_probe.aitna", 1_714_624, 0xffd9_5b5a_1a1d_472e),
        ("eval__programs__hologram_conduit_cube.aitna", 64_584, 0x41c6_b991_e183_bbc1),
        ("eval__programs__tex_flow_probe.aitna", 5_344, 0x98ae_11a1_1b50_05d0),
    ];
    for (asset, len, hash) in want {
        let src = corpus(asset);
        let none = aitna_wasm::realize_glb(&src, asset, "", None, None, keys()).glb();
        let generic =
            aitna_wasm::realize_glb(&src, asset, "", None, Some("generic".into()), keys()).glb();
        assert_eq!(digest(&none), digest(&generic), "{asset}: no target == generic");
        assert_eq!(digest(&none), (*len, *hash), "{asset}: the generic bytes moved");
    }
}

/// `generic` carries NO pointer extension, whatever the asset animates. The
/// flow band still ships as the baked snapshot plus `extras.aitna_flow` — the
/// semantic record is never replaced by a lowering of it.
#[test]
fn generic_declares_no_pointer_extension() {
    let (glb, review) = realize_for("eval__programs__hologram_conduit_cube.aitna", "generic");
    assert_profile_conformant(&glb.doc, "generic");
    let used = extensions_in(&glb.doc);
    assert!(!used.contains("KHR_animation_pointer"), "{used:?}");
    assert!(!used.contains("KHR_texture_transform"), "{used:?}");
    assert!(glb.doc["animations"].is_null(), "no animation: the rig itself does not move");
    assert_eq!(review["target"]["profile"], "generic");
    assert_eq!(review["target"]["pointer_channels"], 0);
    let mats = glb.doc["materials"].as_array().unwrap();
    let mi = mats
        .iter()
        .position(|m| !m["extras"]["aitna_texture"]["aitna_flow"].is_null())
        .expect("the flow record ships");
    assert!(mats[mi]["emissiveTexture"]["index"].is_u64(), "the baked snapshot ships");
    // CLAMP_TO_EDGE (sampler 1) — a static snapshot must not restart mid-part.
    let t = mats[mi]["emissiveTexture"]["index"].as_u64().unwrap() as usize;
    assert_eq!(glb.doc["textures"][t]["sampler"], 1);
    // The advisory that the motion is not carried stands for this target.
    let notes = review["advisories"].as_array().cloned().unwrap_or_default();
    assert!(
        notes.iter().any(|a| a["code"] == "W-ANIM-MATERIAL"),
        "generic must still report the motion it cannot carry: {notes:?}"
    );
}

/// The `MaterialClip` `aitna_core::anim` bakes for one source — the curve the
/// GLB sampler must reproduce. The assertions read THESE values; they never
/// re-derive the channel math.
fn material_clip(src: &str, path: &str) -> aitna_core::anim::MaterialClip {
    use aitna_core::ast::StmtKind;
    let prog = aitna_core::parse(src).expect("the fixture parses");
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = std::path::Path::new(path).file_stem().unwrap().to_string_lossy().to_string();
    let (name, body) = shapes
        .iter()
        .find(|(n, _)| *n == stem)
        .or_else(|| shapes.last())
        .copied()
        .expect("a shape to realize");
    let resolver = aitna_core::modules::Resolver::default();
    let params = aitna_core::compile::Params::new();
    let ir = aitna_core::compile::compile_static_with_params(
        name, body, src, Some(path), &params, &prog, None, &resolver,
    )
    .expect("the fixture compiles");
    aitna_core::anim::bake_material_clips(
        name,
        body,
        src,
        Some(path),
        &params,
        &prog,
        None,
        &resolver,
        &ir,
        aitna_core::anim::PREVIEW_KEYS,
    )
    .expect("the material bake succeeds")
    .pop()
    .expect("the fixture animates a material")
}

/// One animation's channels as `(pointer, key values)`, read back through the
/// sampler → accessor → bufferView chain.
fn pointer_channels(g: &Glb, anim: &str) -> Vec<(String, Vec<f32>)> {
    let doc = &g.doc;
    let a = doc["animations"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["name"] == anim)
        .unwrap_or_else(|| panic!("no animation named {anim}"));
    a["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            assert_eq!(c["target"]["path"], "pointer");
            assert!(c["target"]["node"].is_null(), "a pointer channel names no node");
            let ptr = c["target"]["extensions"]["KHR_animation_pointer"]["pointer"]
                .as_str()
                .expect("the pointer string")
                .to_string();
            let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
            assert_eq!(s["interpolation"], "LINEAR");
            (ptr, read_f32(g, s["output"].as_u64().unwrap() as usize))
        })
        .collect()
}

/// Every f32 of one accessor, in order.
fn read_f32(g: &Glb, acc: usize) -> Vec<f32> {
    let a = &g.doc["accessors"][acc];
    let n = match a["type"].as_str().unwrap() {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        t => panic!("unexpected accessor type {t}"),
    };
    let view = &g.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    let count = a["count"].as_u64().unwrap() as usize * n;
    (0..count)
        .map(|i| f32::from_le_bytes(g.bin[off + 4 * i..off + 4 * i + 4].try_into().unwrap()))
        .collect()
}

/// Babylon reads `KHR_animation_pointer` natively, UV transforms included, so
/// the travelling `flow:` band lowers to an ANIMATED texture-transform offset.
///
/// The offsets are `f₀ − f(t)`, unwrapped (`realize.rs::unwrapped_offsets`):
/// the band's sampled position comes from `aitna_core::anim`, and the sign puts
/// the band's peak at `f(t)`.
#[test]
fn babylon_lowers_the_flow_band_to_an_animated_texture_transform() {
    let asset = "eval__programs__hologram_conduit_cube.aitna";
    let (glb, review) = realize_for(asset, "babylon");
    assert_profile_conformant(&glb.doc, "babylon");
    let used = extensions_in(&glb.doc);
    assert!(used.contains("KHR_animation_pointer"), "{used:?}");
    assert!(used.contains("KHR_texture_transform"), "{used:?}");

    let chans = pointer_channels(&glb, "material");
    assert_eq!(chans.len(), 1, "one channel: the band moves, nothing else does");
    let (ptr, vals) = &chans[0];
    let mi = glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .position(|m| !m["extras"]["aitna_texture"]["aitna_flow"].is_null())
        .expect("the flow material");
    assert_eq!(
        ptr,
        &format!("/materials/{mi}/emissiveTexture/extensions/KHR_texture_transform/offset")
    );
    // The property the pointer addresses EXISTS at its rest value — a JSON
    // pointer resolves against the file, not against a default a reader might
    // invent.
    assert_eq!(
        glb.doc["materials"][mi]["emissiveTexture"]["extensions"]["KHR_texture_transform"]
            ["offset"],
        serde_json::json!([0.0, 0.0])
    );
    // REPEAT (sampler 0): the band leaves one edge and re-enters the other.
    let t = glb.doc["materials"][mi]["emissiveTexture"]["index"].as_u64().unwrap() as usize;
    assert_eq!(glb.doc["textures"][t]["sampler"], 0);

    // The sampler data IS the channel math's, not a re-derivation of it.
    let mc = material_clip(&corpus(asset), asset);
    let mid = mc.mats.keys().next().expect("one material").clone();
    let flow: Vec<f64> =
        mc.samples(&mid).iter().map(|s| s.flow.expect("a flow value")).collect();
    assert_eq!(vals.len(), 2 * flow.len(), "one VEC2 per key");
    let mut acc = 0.0f64;
    for i in 0..flow.len() {
        if i > 0 {
            let mut d = flow[i] - flow[i - 1];
            if d > 0.5 {
                d -= 1.0;
            } else if d < -0.5 {
                d += 1.0;
            }
            acc += d;
        }
        assert!(
            (vals[2 * i] as f64 + acc).abs() < 1e-6,
            "key {i}: {} vs {}",
            vals[2 * i],
            -acc
        );
        assert_eq!(vals[2 * i + 1], 0.0, "the band travels along u only");
    }
    assert!(acc.abs() > 0.99, "one full cycle of travel over the loop: {acc}");

    // The time axis is the APPEARANCE clip's own loop.
    let a = glb.doc["animations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "material")
        .unwrap();
    let input = a["samplers"][0]["input"].as_u64().unwrap() as usize;
    let times = read_f32(&glb, input);
    assert_eq!(times.len(), mc.times.len());
    for (got, want) in times.iter().zip(&mc.times) {
        assert!((*got as f64 - want).abs() < 1e-6);
    }
    assert_eq!(review["target"]["pointer_channels"], 1);
    assert_eq!(review["target"]["materials_animated"], serde_json::json!(["neon_trace"]));
    // The report states the appearance clip's OWN loop — a consumer plays it
    // alongside the node clip, whose duration is a different number.
    assert_eq!(review["target"]["material_clip"]["channels"], serde_json::json!(["phase"]));
    assert_eq!(review["target"]["material_clip"]["duration"], mc.duration);
    assert_eq!(review["target"]["material_clip"]["keys"], mc.times.len());
    // The "not exported" advisory must NOT fire: this target carries the motion.
    let notes = review["advisories"].as_array().cloned().unwrap_or_default();
    assert!(notes.iter().all(|a| a["code"] != "W-ANIM-MATERIAL"), "{notes:?}");
}

/// The `once` channels of a material are in their own clip, which says so (AF-174).
#[test]
fn a_once_material_channel_gets_a_clip_that_says_so() {
    let src = |modes: [&str; 2]| {
        format!(
            "s = shape {{
  param warm: ratio in 0..1 = 0
  param pulse: ratio in 0..1 = 0
  part a = cube(0.2)
  part b = cube(0.2) |> move((1, 0, 0))
  finish a with:material(emission: (1, 0.3, 0.1), emission_strength: 1 + 4 * warm)
  finish b with:material(emission: (0.1, 0.3, 1), emission_strength: 1 + 4 * pulse)
  animate warm {} period: 3
  animate pulse {} period: 2
}}
",
            modes[0], modes[1]
        )
    };
    let run = |modes| realize_src(&src(modes), "s.aitna", Some("babylon"));
    let (glb, review) = run(["once", "pingpong"]);
    let clips: Vec<(&str, bool)> = glb.doc["animations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["name"].as_str().unwrap(), a["extras"]["aitna_playback"] == "once"))
        .collect();
    assert_eq!(clips, [("material", false), ("material_once", true)]);
    assert_profile_conformant(&glb.doc, "babylon");
    let one = pointer_channels(&glb, "material_once");
    assert_eq!(one.len(), 1, "the lamp that repeats is not in this clip");
    assert_eq!((one[0].1[0], *one[0].1.last().unwrap()), (1.0, 5.0));
    assert_eq!(review["target"]["material_once_clip"]["duration"], 3.0);
    assert_eq!(review["target"]["material_clip"]["duration"], 2.0);
    let marked = |r: &serde_json::Value| {
        r["advisories"].as_array().into_iter().flatten().any(|a| a["code"] == "I-ANIM-ONCE")
    };
    assert!(marked(&review), "{review}");
    let (glb, review) = run(["loop", "pingpong"]);
    assert_eq!(glb.doc["animations"].as_array().unwrap().len(), 1);
    assert!(!marked(&review));
}

/// Godot 4.4 imports pointer channels but fails to resolve a UV-offset one
/// (issue #104728), so the flow band takes NO channel there. The profile says
/// `pointer_uv: false`; the writer obeys it and falls back to what `generic`
/// ships.
#[test]
fn godot_refuses_the_uv_pointer_track_it_cannot_import() {
    let asset = "eval__programs__hologram_conduit_cube.aitna";
    let (glb, review) = realize_for(asset, "godot");
    assert_profile_conformant(&glb.doc, "godot");
    assert!(!extensions_in(&glb.doc).contains("KHR_animation_pointer"));
    assert_eq!(review["target"]["pointer_channels"], 0);
    // …down to the BYTES: a pass that mints no channel must leave no orphan
    // time axis in the BIN chunk either.
    let src = corpus(asset);
    let g = aitna_wasm::realize_glb(&src, asset, "", None, Some("godot".into()), keys()).glb();
    let gen = aitna_wasm::realize_glb(&src, asset, "", None, Some("generic".into()), keys()).glb();
    assert_eq!(
        digest(&g),
        digest(&gen),
        "godot falls back to the generic BYTES for a flow-only asset"
    );
}

/// The emissive PULSE — a param feeding `emission_strength`, animated. This is
/// the cheatsheet's own `beacon` example (`spec/aitna_cheatsheet.md`, the
/// param → channel model), so the spelling is the one an author reads there.
const BEACON: &str = "\
beacon = shape {
  param blink: ratio in 0..1 = 0
  part dome = sphere(0.4)
  let lamp: Material = material(emission:(1,0.14,0.05), emission_strength:(0.5 + 8*blink))
  finish dome with:lamp
  animate blink loop period:1.2
}
";

#[test]
fn babylon_lowers_an_emissive_pulse_to_a_strength_channel() {
    let (glb, review) = realize_src(BEACON, "beacon.aitna", Some("babylon"));
    assert_profile_conformant(&glb.doc, "babylon");
    let chans = pointer_channels(&glb, "material");
    assert_eq!(chans.len(), 1, "the colour holds; only the strength pulses");
    let (ptr, vals) = &chans[0];
    assert!(
        ptr.ends_with("/extensions/KHR_materials_emissive_strength/emissiveStrength"),
        "{ptr}"
    );
    let mc = material_clip(BEACON, "beacon.aitna");
    let mid = mc.mats.keys().next().expect("one material").clone();
    let want: Vec<f64> =
        mc.samples(&mid).iter().map(|s| s.strength.expect("a strength")).collect();
    assert_eq!(vals.len(), want.len());
    for (got, w) in vals.iter().zip(&want) {
        assert!((*got as f64 - w).abs() < 1e-4, "{got} vs {w}");
    }
    assert!(
        want.iter().cloned().fold(f64::INFINITY, f64::min) < 1.0,
        "the pulse reaches its floor: {want:?}"
    );
    assert_eq!(review["target"]["pointer_channels"], 1);
}

/// The same asset on `generic`: one static material, no animation, and the
/// advisory that says so.
#[test]
fn generic_leaves_an_emissive_pulse_static_and_says_so() {
    let (glb, review) = realize_src(BEACON, "beacon.aitna", None);
    assert!(glb.doc["animations"].is_null());
    let notes = review["advisories"].as_array().cloned().unwrap_or_default();
    assert!(notes.iter().any(|a| a["code"] == "W-ANIM-MATERIAL"), "{notes:?}");
}

/// An unknown `--target` is refused LOUDLY, with the valid list — never a
/// silent fall back to `generic`, which would ship a weaker file than the
/// caller asked for and say nothing.
#[test]
fn an_unknown_profile_is_refused_with_the_list() {
    let out = aitna_wasm::realize_glb(BEACON, "beacon.aitna", "", None, Some("threejs".into()), keys());
    assert!(out.glb().is_empty());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    let msg = review["error"].as_str().expect("a top-level error");
    assert!(msg.contains("threejs"), "{msg}");
    for p in aitna_core::profile::names() {
        assert!(msg.contains(p), "the refusal lists {p}: {msg}");
    }
}

/// Every profile realizes the same asset, and none of them uses an extension
/// its own capability row does not allow.
#[test]
fn every_profile_stays_inside_its_own_capability_row() {
    for p in aitna_core::profile::names() {
        let (glb, review) = realize_for("eval__programs__hologram_conduit_cube.aitna", p);
        assert_profile_conformant(&glb.doc, p);
        assert_eq!(review["target"]["profile"], p);
        // The semantic record ALWAYS ships, on every profile.
        assert!(
            glb.doc["materials"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| !m["extras"]["aitna_texture"]["aitna_flow"].is_null()),
            "{p}: the flow record must ship on every target"
        );
    }
}

// --------------------------------------------------------------------------- //
//  `uv:generated` and `uv:triplanar` (TECH_DEBT: "have no realizer")           //
// --------------------------------------------------------------------------- //

/// A 2×2 PNG as a data URI, so an image leaf loads without a file on disk.
const PX: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0k\
                  AAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC";

fn uv_modes_src(texture: &str) -> String {
    format!(
        "uvm = shape {{\n  \
         let paint: Material = material(base_colour: {texture})\n  \
         part a = box((0, 0, 0), (0.1, 0.1, 0.1))\n  \
         part b = box((0.2, 0, 0), (0.3, 0.1, 0.1))\n  \
         part c = box((0.4, 0, 0), (0.5, 0.1, 0.1))\n  \
         finish a with:paint uv:box\n  \
         finish b with:paint uv:generated\n  \
         finish c with:paint uv:triplanar\n}}\n"
    )
}

/// An IMAGE material splits by projection: box, generated and triplanar are
/// three slots, and the triplanar one reports the blend it loses.
#[test]
fn an_image_material_splits_by_projection_and_reports_the_lost_blend() {
    let (glb, review) = realize_src(&uv_modes_src(&format!("texture(image: \"{PX}\")")), "uvm", None);
    let names: Vec<&str> = glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .filter(|n| *n != "aitna_default")
        .collect();
    assert_eq!(names.len(), 3, "one slot per projection: {names:?}");
    let notes = review["advisories"].as_array().cloned().unwrap_or_default();
    assert!(notes.iter().any(|a| a["code"] == "W-UV-TRIPLANAR"), "{notes:?}");
}

/// A PROCEDURAL material samples one 3-D field in every mode, so the three
/// finishes share one slot and nothing is lost.
#[test]
fn a_procedural_material_keeps_one_slot_in_every_projection() {
    let (glb, review) =
        realize_src(&uv_modes_src("texture(pattern: checker, scale: 4)"), "uvm", None);
    let names: Vec<&str> = glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .filter(|n| *n != "aitna_default")
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    let notes = review["advisories"].as_array().cloned().unwrap_or_default();
    assert!(notes.iter().all(|a| a["code"] != "W-UV-TRIPLANAR"), "{notes:?}");
}

// --------------------------------------------------------------------------- //
//  `pitch:` is METRIC in the GLB (TECH_DEBT: "`pitch:` on a box projection")    //
// --------------------------------------------------------------------------- //

/// A 1 m and a 2 m part share one `pitch:` material. The SOLID bake reads
/// metres (composed-surface-appearance plan §5.4), so on BOTH parts each texel
/// holds the field one cell every 0.1 m: the texel under each triangle's centroid
/// is the field at that centroid, on any part size.
#[test]
fn a_pitch_grain_repeats_per_metre_on_parts_of_any_size() {
    let src = "pm = shape {\n  \
               let grain: Material = material(roughness: texture(pattern: checker, pitch: 0.1))\n  \
               part small = box((0, 0, 0), (1, 1, 1))\n  \
               part large = box((3, 0, 0), (5, 2, 2))\n  \
               finish small with:grain\n  \
               finish large with:grain\n}\n";
    let (glb, _) = realize_src(src, "pm", None);
    let mat = glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| !m["pbrMetallicRoughness"]["metallicRoughnessTexture"].is_null())
        .expect("a textured material")
        .clone();
    let pbr = &mat["pbrMetallicRoughness"];
    assert!(pbr["metallicRoughnessTexture"]["texCoord"].is_null(), "one atlas, TEXCOORD_0");
    let t = pbr["metallicRoughnessTexture"]["index"].as_u64().unwrap() as usize;
    let tree = serde_json::json!({"$": "TextureDef", "pattern": "checker", "pitch": 0.1,
                                  "colours": []});
    for part in ["small", "large"] {
        let mut hits = 0;
        for (p, uv) in centroids(&glb, part) {
            // a centroid within 4 mm of a cell edge is a mixed texel
            let near_edge = p.iter().any(|c| {
                let f = (c / 0.1 + 0.5).rem_euclid(1.0);
                !(0.04..=0.96).contains(&f)
            });
            if near_edge {
                continue;
            }
            let want = (aitna_core::texbake::luminance(solid_value(&tree, p, [0.0; 3], [1.0; 3]))
                * 255.0
                + 0.5) as u8;
            let got = texel(&glb, t, uv)[1];
            assert!((want as i32 - got as i32).abs() <= 2, "{part} at {p:?}: {got} vs {want}");
            hits += 1;
        }
        assert!(hits > 0, "{part}: no centroid away from a cell edge");
    }
}

// --------------------------------------------------------------------------- //
//  The image leaf's `filter:` and `decode:` (texture-sort plan §2.6, R6, R15)   //
// --------------------------------------------------------------------------- //

fn image_leaf_src(channel: &str, keys: &str) -> String {
    format!(
        "il = shape {{\n  \
         part a = box((0, 0, 0), (0.1, 0.1, 0.1))\n  \
         finish a with:material({channel}: texture(image: \"{PX}\"{keys}))\n}}\n"
    )
}

fn sampler_of(glb: &Glb, texture: usize) -> Value {
    let s = glb.doc["textures"][texture]["sampler"].as_u64().unwrap() as usize;
    glb.doc["samplers"][s].clone()
}

fn advisory_codes(review: &Value) -> Vec<String> {
    review["advisories"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|a| a["code"].as_str().map(str::to_string))
        .collect()
}

/// `filter: nearest` writes a NEAREST magnification sampler; the default leaf
/// keeps the two LINEAR samplers and nothing else, so existing bytes hold.
#[test]
fn a_nearest_image_leaf_writes_a_nearest_sampler() {
    let (glb, _) = realize_src(&image_leaf_src("base_colour", ", filter: nearest"), "il", None);
    assert_eq!(glb.doc["samplers"].as_array().unwrap().len(), 4);
    assert_eq!(sampler_of(&glb, 0)["magFilter"], 9728);
    // Blender's importer blends the texels when the minification filter does (AF-386)
    assert_eq!(sampler_of(&glb, 0)["minFilter"], 9986);
    let (glb, _) = realize_src(&image_leaf_src("base_colour", ""), "il", None);
    assert_eq!(glb.doc["samplers"].as_array().unwrap().len(), 2);
    assert_eq!(sampler_of(&glb, 0)["magFilter"], 9729);
}

/// The packed metallic-roughness texture and the normal map take the leaf's
/// filter too.
#[test]
fn a_nearest_filter_reaches_the_packed_and_normal_textures() {
    let (glb, _) = realize_src(&image_leaf_src("roughness", ", filter: nearest"), "il", None);
    let t = glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|m| m["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].as_u64())
        .expect("a packed texture") as usize;
    assert_eq!(sampler_of(&glb, t)["magFilter"], 9728);
    let (glb, _) = realize_src(&image_leaf_src("normal", ", filter: nearest"), "il", None);
    let t = glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|m| m["normalTexture"]["index"].as_u64())
        .expect("a normal texture") as usize;
    assert_eq!(sampler_of(&glb, t)["magFilter"], 9728);
}

/// A decode that differs from the slot's glTF reading is reported; the bytes
/// stay. A decode that agrees reports nothing.
#[test]
fn a_decode_off_the_gltf_slot_reports_w_tex_decode() {
    let (_, review) = realize_src(&image_leaf_src("roughness", ", decode: srgb"), "il", None);
    assert!(advisory_codes(&review).contains(&"W-TEX-DECODE".to_string()), "{review}");
    let (_, review) = realize_src(&image_leaf_src("base_colour", ", decode: linear"), "il", None);
    assert!(advisory_codes(&review).contains(&"W-TEX-DECODE".to_string()), "{review}");
    for (chan, keys) in [("roughness", ""), ("base_colour", ""), ("base_colour", ", decode: srgb")] {
        let (_, review) = realize_src(&image_leaf_src(chan, keys), "il", None);
        assert!(
            !advisory_codes(&review).contains(&"W-TEX-DECODE".to_string()),
            "{chan} {keys}: {review}"
        );
    }
}

// --------------------------------------------------------------------------- //
//  Composed textures: `mix` (texture-sort plan step 1, §8.1)                    //
// --------------------------------------------------------------------------- //

/// The decoded RGB pixels of one `textures[]` entry: `(width, height, rgb)`.
fn texture_pixels(glb: &Glb, texture: usize) -> (u32, u32, Vec<u8>) {
    let img = glb.doc["textures"][texture]["source"].as_u64().unwrap() as usize;
    let view = glb.doc["images"][img]["bufferView"].as_u64().unwrap() as usize;
    let v = &glb.doc["bufferViews"][view];
    let off = v["byteOffset"].as_u64().unwrap() as usize;
    let len = v["byteLength"].as_u64().unwrap() as usize;
    let d = aitna_core::png::decode_rgb8(&glb.bin[off..off + len]).expect("a PNG");
    (d.w, d.h, d.rgb)
}

/// The one material that is not the neutral default.
fn the_material(glb: &Glb) -> Value {
    glb.doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] != "aitna_default")
        .expect("an authored material")
        .clone()
}

/// A fresh directory under the system temp dir, for a path image leaf.
fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("aitna_tree_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Realize a source that reads files: the native entry resolves a path image
/// against the directory of `path`.
fn realize_native(src: &str, path: &std::path::Path) -> (Glb, Value) {
    let out = aitna_wasm::realize_glb_native(src, path.to_str().unwrap(), "", None, None, &Default::default(), None, Default::default());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    (parse_glb(&out.glb()), review)
}

const WORN: &str = "mx = shape {\n  \
    let wear: Texture = pattern(wave, scale: 4)\n  \
    let worn: Material = material(\
      base_colour: mix((0.55, 0.57, 0.6), (0.45, 0.2, 0.1), mask: wear),\n    \
      roughness: mix(0.2, 0.8, mask: wear), metallic: mix(1.0, 0.0, mask: wear))\n  \
    part a = box((0, 0, 0), (1, 1, 1))\n  \
    finish a with:worn\n}\n";

/// A `mix` on `base_colour:` writes a baseColorTexture whose pixels are the
/// tree sampler's bake of the recorded tree, with a white factor.
#[test]
fn a_mix_on_base_color_bakes_through_the_tree_sampler() {
    let (glb, _) = realize_src(WORN, "mx", None);
    let mat = the_material(&glb);
    assert_eq!(
        mat["pbrMetallicRoughness"]["baseColorFactor"],
        serde_json::json!([1.0, 1.0, 1.0, 1.0])
    );
    let tree = &mat["extras"]["aitna_texture"]["base_color"];
    assert_eq!(tree["$"], "TexOp", "the record is the tree: {tree}");
    assert_eq!(tree["op"], "mix");
    let t = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        .as_u64()
        .unwrap() as usize;
    // a SOLID bake: the texel under each triangle's centroid holds the tree
    // at that centroid (the unit box is its own texture-space bbox).
    for (p, uv) in centroids(&glb, "a") {
        let c = solid_value(tree, p, [0.0; 3], [1.0; 3]);
        let want = c.map(aitna_core::texbake::srgb);
        close_u8(texel(&glb, t, uv), want, 3, "the base colour at a centroid");
    }
}

/// One mask on `roughness:` and `metallic:` gives G and B transitions at the
/// same texels: both channels read back the same mask value at every texel.
#[test]
fn one_mask_on_roughness_and_metallic_lines_up_in_g_and_b() {
    let (glb, _) = realize_src(WORN, "mx", None);
    let mat = the_material(&glb);
    let pbr = &mat["pbrMetallicRoughness"];
    assert_eq!(pbr["roughnessFactor"], 1.0);
    assert_eq!(pbr["metallicFactor"], 1.0);
    let t = pbr["metallicRoughnessTexture"]["index"].as_u64().unwrap() as usize;
    let (_, _, rgb) = texture_pixels(&glb, t);
    let mut spread = (f64::MAX, f64::MIN);
    for px in rgb.chunks(3) {
        // G = 0.2 + 0.6·m and B = 1 − m, each rounded to a code value.
        let m_g = (px[1] as f64 / 255.0 - 0.2) / 0.6;
        let m_b = 1.0 - px[2] as f64 / 255.0;
        assert!(
            (m_g - m_b).abs() < 2.0 / 255.0 / 0.6,
            "G {} B {}",
            px[1],
            px[2]
        );
        spread = (spread.0.min(m_b), spread.1.max(m_b));
    }
    assert!(spread.1 - spread.0 > 0.5, "the mask varies: {spread:?}");
}

/// A tree with no leaf is the same everywhere, so it writes a factor and no
/// texture: the colour on base colour, the luminance on a scalar channel.
#[test]
fn a_constant_tree_writes_a_factor() {
    let src = "cst = shape {\n  \
               part a = box((0, 0, 0), (1, 1, 1))\n  \
               finish a with:material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: 0.5), \
               roughness: mix(0.2, 0.8, mask: 0.5))\n}\n";
    let (glb, _) = realize_src(src, "cst", None);
    let pbr = the_material(&glb)["pbrMetallicRoughness"].clone();
    assert_eq!(
        pbr["baseColorFactor"],
        serde_json::json!([0.5, 0.0, 0.5, 1.0])
    );
    assert!(pbr["baseColorTexture"].is_null(), "{pbr}");
    assert!(
        (pbr["roughnessFactor"].as_f64().unwrap() - 0.5).abs() < 1e-12,
        "{pbr}"
    );
    assert!(pbr["metallicRoughnessTexture"].is_null(), "{pbr}");
}

/// An inline PNG image leaf inside a tree bakes through the sampler.
#[test]
fn a_png_image_leaf_in_a_tree_bakes() {
    let src = format!(
        "im = shape {{\n  \
         part a = box((0, 0, 0), (1, 1, 1))\n  \
         finish a with:material(base_colour: mix((1, 0, 0), (0, 0, 1), \
         mask: texture(image: \"{PX}\", decode: linear)))\n}}\n"
    );
    let (glb, review) = realize_src(&src, "im", None);
    assert!(
        !advisory_codes(&review).contains(&"W-TEX-TREE".to_string()),
        "{review}"
    );
    let mat = the_material(&glb);
    let tree = &mat["extras"]["aitna_texture"]["base_color"];
    assert!(
        tree["args"][2]["digest"].is_null(),
        "a data URI needs no digest: {tree}"
    );
    let t = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        .as_u64()
        .unwrap() as usize;
    let (w, _, rgb) = texture_pixels(&glb, t);
    let node = aitna_core::texbake::node_from_value(tree, None).unwrap();
    assert_eq!(rgb, aitna_core::texbake::bake_node(&node, w, true).rgb);
}

/// The JPEG of a 4 × 4 image of one grey, from the `image` crate.
fn grey_jpeg(v: u8) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(4, 4, image::Rgb([v, v, v]));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 100)
        .encode_image(&img)
        .unwrap();
    out
}

/// The wasm realizer injects its JPEG decoder, so a JPEG leaf inside a tree
/// bakes as a PNG leaf does and reports nothing.
#[test]
fn a_jpeg_image_leaf_in_a_tree_bakes() {
    let dir = temp_dir("jpeg");
    std::fs::write(dir.join("grey.jpg"), grey_jpeg(255)).unwrap();
    let src = "jp = shape {\n  \
               part a = box((0, 0, 0), (1, 1, 1))\n  \
               finish a with:material(roughness: mix(0.2, 0.8, \
               mask: texture(image: \"grey.jpg\", decode: linear)))\n}\n";
    let (glb, review) = realize_native(src, &dir.join("jp.aitna"));
    assert!(
        !advisory_codes(&review).contains(&"W-TEX-TREE".to_string()),
        "{review}"
    );
    let pbr = the_material(&glb)["pbrMetallicRoughness"].clone();
    let t = pbr["metallicRoughnessTexture"]["index"].as_u64().unwrap() as usize;
    let (_, _, rgb) = texture_pixels(&glb, t);
    // A white mask: roughness 0.8 everywhere, within the JPEG error.
    assert!(
        rgb.chunks(3).all(|p| (p[1] as i32 - 204).abs() <= 2),
        "{:?}",
        &rgb[..6]
    );
}

/// A path image that does not load is `W-TEX-TREE`, and the channel shows the
/// loud missing-texture marker, never a flat colour.
#[test]
fn a_missing_image_in_a_tree_reports_w_tex_tree_and_shows_the_marker() {
    let dir = temp_dir("missing");
    let src = "ms = shape {\n  \
               part a = box((0, 0, 0), (1, 1, 1))\n  \
               finish a with:material(base_colour: mix((1, 1, 1), (0, 0, 0), \
               mask: texture(image: \"no_such.png\")))\n}\n";
    let (glb, review) = realize_native(src, &dir.join("ms.aitna"));
    let notes = review["advisories"].as_array().cloned().unwrap_or_default();
    let note = notes
        .iter()
        .find(|a| a["code"] == "W-TEX-TREE")
        .unwrap_or_else(|| panic!("W-TEX-TREE: {review}"));
    assert!(
        note["message"].as_str().unwrap().contains("no_such.png"),
        "{note}"
    );
    let mat = the_material(&glb);
    let t = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        .as_u64()
        .unwrap() as usize;
    let (_, _, rgb) = texture_pixels(&glb, t);
    // The marker's checker reaches the raster through the mask's luminance.
    let first = &rgb[0..3];
    assert!(rgb.chunks(3).any(|p| p != first), "the marker is not flat");
}

/// `alpha:` is the fourth number of `baseColorFactor`, and `transmission:` rides
/// `KHR_materials_transmission`, for every target (AF-121). Glass was opaque: the
/// fourth number was 1 and the transmission had no effect.
#[test]
fn glass_reaches_the_glb_for_every_target() {
    let dir = temp_dir("glass");
    let export = |material: &str, target: &str| {
        let src = format!(
            "g = shape {{\n  param t: ratio in 0..1 = 0\n  part pane = cube(1)\n  \
             finish pane with: material(base_colour: (0.7, 0.8, 0.9), {material})\n  \
             animate t loop period: 2\n}}\n"
        );
        let path = dir.join("g.aitna");
        let target = Some(target.to_string());
        let out = aitna_wasm::realize_glb_native(&src, path.to_str().unwrap(), "", None, target, &Default::default(), None, Default::default());
        parse_glb(&out.glb())
    };
    for target in aitna_core::profile::names() {
        let pane = the_material(&export("alpha: 0.2", target));
        assert_eq!(pane["alphaMode"], "BLEND", "{target}");
        let factor = &pane["pbrMetallicRoughness"]["baseColorFactor"];
        assert_eq!(factor, &serde_json::json!([0.7, 0.8, 0.9, 0.2]), "{target}");
        assert!(pane["extensions"].is_null(), "{target}: {pane}");

        // a driven emission strength keeps the glass extensions beside its own
        let glb = export(
            "transmission: 0.9, ior: 1.45, emission: (1, 0, 0), emission_strength: 1 + t",
            target,
        );
        let gem = the_material(&glb);
        assert!(gem["alphaMode"].is_null(), "{target}: transmission is not coverage");
        let ext = &gem["extensions"];
        assert_eq!(ext["KHR_materials_transmission"]["transmissionFactor"], 0.9, "{target}");
        assert_eq!(ext["KHR_materials_ior"]["ior"], 1.45, "{target}");
        let used = glb.doc["extensionsUsed"].to_string();
        assert!(used.contains("KHR_materials_transmission"), "{target}: {used}");
        assert!(used.contains("KHR_materials_ior"), "{target}: {used}");
    }
    let plain = export("roughness: 0.5", "generic");
    assert!(plain.doc["extensionsUsed"].is_null());
    assert_eq!(the_material(&plain)["pbrMetallicRoughness"]["baseColorFactor"][3], 1.0);
}

/// A plain image that is missing, is not an image, or is damaged is
/// `W-TEX-IMAGE` with the path in the message, and the channel shows the
/// marker. The export was silent, and it wrote a flat colour or the damaged
/// bytes.
#[test]
fn a_plain_image_that_does_not_load_reports_w_tex_image() {
    let dir = temp_dir("plain_image");
    std::fs::write(dir.join("text.png"), "not an image").unwrap();
    std::fs::write(dir.join("cut.png"), b"\x89PNG\r\n\x1a\ncut").unwrap();
    for (file, why) in [
        ("no_such.png", "does not exist"),
        ("text.png", "is not a PNG or a JPEG"),
        ("cut.png", "is damaged"),
    ] {
        for channel in ["base_colour", "roughness", "normal"] {
            let src = format!(
                "ms = shape {{\n  part a = box((0, 0, 0), (1, 1, 1))\n  \
                 finish a with:material({channel}: texture(image: \"{file}\"))\n}}\n"
            );
            let (glb, review) = realize_native(&src, &dir.join("ms.aitna"));
            let notes = review["advisories"].as_array().cloned().unwrap_or_default();
            let note = notes
                .iter()
                .find(|a| a["code"] == "W-TEX-IMAGE")
                .unwrap_or_else(|| panic!("{file} on {channel}: {review}"));
            let msg = note["message"].as_str().unwrap();
            assert!(msg.contains(file) && msg.contains(why), "{note}");
            if channel == "base_colour" {
                let mat = the_material(&glb);
                let t = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"]
                    .as_u64()
                    .unwrap() as usize;
                let (_, _, rgb) = texture_pixels(&glb, t);
                assert!(rgb.chunks(3).any(|p| p == [255, 0, 255]), "{file}: magenta");
            }
        }
    }
}

/// A palette PNG of 1 bit is an image as each other is (AF-222): the file goes into the
/// GLB as it is, and a composed texture reads its texels. So does an image over the
/// limit of the core's decoder, which only a composed texture needs.
#[test]
fn a_plain_image_goes_into_the_glb_as_it_is() {
    let dir = temp_dir("as_it_is");
    let packed = include_bytes!("../../aitna-core/tests/png_fixtures/palette1.png").to_vec();
    let wide = aitna_core::png::encode_rgb8(4097, 1, &[9; 4097 * 3]);
    let export = |bytes: &[u8], value: &str| {
        std::fs::write(dir.join("im.png"), bytes).unwrap();
        let src = format!(
            "im = shape {{\n  part a = quad(4, 4)\n  finish a with:material(base_colour: {value})\n}}\n"
        );
        let (glb, review) = realize_native(&src, &dir.join("im.aitna"));
        let t = the_material(&glb)["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64();
        (glb, review["advisories"].to_string(), t.unwrap() as usize)
    };
    for bytes in [&packed, &wide] {
        let (glb, notes, t) = export(bytes, "texture(image: \"im.png\", pitch: 1)");
        assert!(!notes.contains("W-TEX"), "{notes}");
        let i = glb.doc["textures"][t]["source"].as_u64().unwrap() as usize;
        let v = glb.doc["images"][i]["bufferView"].as_u64().unwrap() as usize;
        let at = glb.doc["bufferViews"][v]["byteOffset"].as_u64().unwrap_or(0) as usize;
        assert!(glb.bin[at..].starts_with(bytes), "the file itself");
    }
    let tree = "mix((1, 1, 1), texture(image: \"im.png\"), mask: 1)";
    let (glb, notes, t) = export(&packed, tree);
    assert!(!notes.contains("W-TEX"), "{notes}");
    let (_, _, rgb) = texture_pixels(&glb, t);
    assert!(!rgb.chunks(3).any(|p| p == [255, 0, 255]), "the marker");
    let (_, notes, _) = export(&wide, tree);
    assert!(notes.contains("W-TEX-TREE") && notes.contains("over the 4096x4096 limit"), "{notes}");
}

/// An image that does not load speaks in every slot, for each format (AF-222).
#[test]
fn a_broken_image_speaks_beside_a_pattern_and_in_a_tree() {
    let dir = temp_dir("speaks");
    std::fs::write(dir.join("cut.png"), b"\x89PNG\r\n\x1a\ncut").unwrap();
    std::fs::write(dir.join("cut.jpg"), b"\xff\xd8\xff\xe0cut").unwrap();
    std::fs::write(dir.join("pic.webp"), b"RIFF\0\0\0\0WEBPVP8 ").unwrap();
    for file in ["cut.png", "cut.jpg", "pic.webp", "no_such.png"] {
        let image = format!("texture(image: \"{file}\")");
        for channels in [
            format!("base_colour: {image}"),
            format!("base_colour: {image}, roughness: texture(pattern: noise, scale: 4)"),
            format!("base_colour: mix((1, 1, 1), {image}, mask: 0.5)"),
            format!("base_colour: mix((1, 1, 1), {image}, mask: texture(pattern: noise, scale: 4))"),
        ] {
            let src = format!(
                "sp = shape {{\n  part a = box((0, 0, 0), (1, 1, 1))\n  \
                 finish a with:material({channels})\n}}\n"
            );
            let (_, review) = realize_native(&src, &dir.join("sp.aitna"));
            let notes = review["advisories"].as_array().cloned().unwrap_or_default();
            assert!(
                notes.iter().any(|n| n["code"].as_str().unwrap().starts_with("W-TEX-")
                    && n["message"].as_str().unwrap().contains(file)),
                "{channels}: {review}"
            );
        }
    }
}

/// The extras record of a tree holds the tree, and a path leaf carries the
/// content digest of the bytes the bake read (plan §8.1).
#[test]
fn the_extras_record_holds_the_tree_and_a_digest_for_a_path_leaf() {
    let dir = temp_dir("digest");
    let png = aitna_core::png::encode_rgb8(
        2,
        2,
        &[0, 0, 0, 255, 255, 255, 255, 255, 255, 0, 0, 0],
    );
    std::fs::write(dir.join("mask.png"), &png).unwrap();
    let src = "dg = shape {\n  \
               part a = box((0, 0, 0), (1, 1, 1))\n  \
               finish a with:material(base_colour: mix((1, 0, 0), (0, 0, 1), \
               mask: texture(image: \"mask.png\", decode: linear)))\n}\n";
    let (glb, review) = realize_native(src, &dir.join("dg.aitna"));
    assert!(advisory_codes(&review).is_empty(), "{review}");
    let tree = the_material(&glb)["extras"]["aitna_texture"]["base_color"].clone();
    assert_eq!(tree["$"], "TexOp");
    let leaf = &tree["args"][2];
    assert_eq!(leaf["image"], "mask.png");
    let hex: String = aitna_core::hash::sha256(&png)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(leaf["digest"], format!("sha256:{hex}"));
}

/// A `pitch:` leaf inside a tree under `uv:box` bakes per metre on the SOLID
/// atlas, so the review does not report `W-TEX-UNITS`; a leaf alone does not
/// either.
#[test]
fn a_pitch_leaf_in_a_solid_tree_is_metric_and_not_reported() {
    for src in [
        "pt = shape {\n  \
         part a = box((0, 0, 0), (1, 1, 1))\n  \
         finish a with:material(roughness: mix(0.2, 0.8, \
         mask: pattern(checker, pitch: 0.1)))\n}\n",
        "pt = shape {\n  \
         part a = box((0, 0, 0), (1, 1, 1))\n  \
         finish a with:material(roughness: texture(pattern: checker, pitch: 0.1))\n}\n",
    ] {
        let (_, review) = realize_src(src, "pt", None);
        assert!(
            !advisory_codes(&review).contains(&"W-TEX-UNITS".to_string()),
            "{review}"
        );
        assert!(review["texture_bake"]["atlases"].is_array(), "{review}");
    }
}

/// The parts, faces, sub-parts, arrays and instances that a `finish` list can hold (AF-396).
const FINISH_LISTS: &str = r#"
let ma = material(base_colour: (0.8,0.05,0.05))
let mb = material(base_colour: (0.05,0.7,0.1))
let mc = material(base_colour: (0.05,0.1,0.8))
key = shape {
  part body = cube(0.05)
  part cap = cyl(0.015, 0.02) |> move((0,0,0.035))
  finish [cap, body] with: [ma, mc]
}
m = shape {
  let c = cube(0.05)
  part p0 = c
  part p1 = c |> move((0.08,0,0))
  part p2 = c |> move((0.16,0,0))
  part p3 = c |> move((0.24,0,0))
  part p4 = c |> move((0.32,0,0))
  part p5 = c |> move((0.40,0,0))
  part bank = linear(count: 3, offset: (0.08,0,0)) of { cube(0.05) } |> move((0,0.1,0))
  part one = cube(0.05) |> move((0.32,0.1,0))
  part ka = key() |> move((0,0.2,0))
  part kb = key() |> move((0.08,0.2,0))
  part keys = linear(count: 3, offset: (0.08,0,0)) of { key() } |> move((0.2,0.2,0))
  part f0 = cube(0.05) |> move((0,0.3,0))
  part f1 = cube(0.05) |> move((0.08,0.3,0))
  part solo = linear(count: 3, offset: (0.08,0,0)) of { cube(0.05) } |> move((0.2,0.3,0))
  let pair = [f0, f1]
  finish [p0, p1, p2, p3, p4, p5] with: [ma, mb, mc]
  finish [bank, one] with: [mb, ma, mc]
  finish pair with: mc
  finish [(planar(normal: (0,0,1)) on f0), (planar(normal: (0,-1,0)) on f1), keys.cap] with: [ma, mb]
  finish [solo] with: [mb, mc]
}
"#;

/// `finish [a, b, …] with:` finishes EACH entry, and a list of materials cycles over the
/// entries: 6 parts with 3 materials give A B C A B C. The test reads the colours of each mesh
/// in the GLB. `test_geo.py::test_finish_lists` reads the same program in Blender.
#[test]
fn a_finish_list_paints_each_entry() {
    let (glb, _) = realize_src(FINISH_LISTS, "m", None);
    let of = |part: &str| -> String {
        let nodes = glb.doc["nodes"].as_array().unwrap();
        let node = nodes.iter().find(|n| n["name"] == part && n["mesh"].is_u64()).unwrap_or_else(|| panic!("no {part}"));
        let prims = glb.doc["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"].as_array().unwrap();
        let letter = |p: &Value| {
            let m = &glb.doc["materials"][p["material"].as_u64().unwrap() as usize];
            let c = m["pbrMetallicRoughness"]["baseColorFactor"].as_array().unwrap();
            let c: Vec<f64> = c.iter().map(|v| v.as_f64().unwrap()).collect();
            // a is red, b is green, c is blue, and `-` is the clay of no finish
            if c[0] == c[1] { '-' } else { ['a', 'b', 'c'][(0..3).max_by(|i, j| c[*i].total_cmp(&c[*j])).unwrap()] }
        };
        prims.iter().map(letter).collect()
    };
    let row = |parts: &[&str]| parts.iter().map(|p| of(p)).collect::<Vec<_>>().join(" ");
    assert_eq!(row(&["p0", "p1", "p2", "p3", "p4", "p5"]), "a b c a b c", "6 parts, 3 materials");
    assert_eq!(row(&["bank", "one"]), "b a", "an array is ONE entry, and the third material is unused");
    assert_eq!(row(&["solo"]), "b", "a list of one array counts its entry");
    // `pair` names a list with one material, and then two faces take their own
    assert_eq!(row(&["f0", "f1"]), "ca cb");
    // a list in a shape that is instanced two times, and in an array of it
    assert_eq!(row(&["ka__cap", "ka__body", "kb__cap", "kb__body"]), "a c a c");
    assert_eq!(row(&["keys__0__cap", "keys__1__cap", "keys__2__cap", "keys__2__body"]), "a a a c");
}

/// AF-362: an option that is off costs no texture, and the colour and the roughness are factors.
#[test]
fn a_pattern_times_zero_costs_no_texture() {
    let src = |aged: f64| {
        format!(
            "probe = shape {{\n  let chips: Texture = {aged} * smoothstep(pattern(noise, pitch: 0.11), 0.56, 0.58)\n  \
             part a = cube((2, 6, 1.5))\n  finish a with: material(base_colour: mix((0.7, 0.66, 0.56), \
             (0.2, 0.2, 0.2), mask: chips), roughness: 0.5 + 0.2 * chips)\n}}\n"
        )
    };
    let (glb, review) = realize_src(&src(0.0), "probe", None);
    assert!(glb.doc.get("images").is_none(), "{:?}", glb.doc["images"]);
    assert!(!review.to_string().contains("W-TEX"), "{review}");
    let pbr = &the_material(&glb)["pbrMetallicRoughness"];
    assert_eq!(pbr["baseColorFactor"], serde_json::json!([0.7, 0.66, 0.56, 1.0]));
    assert_eq!(pbr["roughnessFactor"], 0.5);
    let (glb, _) = realize_src(&src(1.0), "probe", None);
    assert!(!glb.doc["images"].as_array().unwrap().is_empty(), "the option is on");
}

/// `uv:chart` on a part with no chart of its own repeats a `pitch:` pattern in metres:
/// a tile and a metric UV set, and no atlas. The default stays the solid reading.
#[test]
fn uv_chart_on_a_surface_with_no_chart_is_a_tile_in_metres() {
    let road = "loft(polyline([(0, 0, 0), (1000, 0, 0)]), polyline([(0, 10, 0), (1000, 10, 0)]))";
    let run = |geo: &str, target: &str, tex: &str, uv: &str| {
        let src = format!(
            "r = shape {{\n  let g = {geo}\n  part lane = g\n  \
             finish {target} with:material(base_colour: {tex}) {uv}\n}}\n"
        );
        realize_src(&src, "r", None)
    };
    let noise = "texture(pattern: noise, pitch: 0.1)";
    let (glb, review) = run(road, "lane", noise, "uv:chart");
    assert!(review["texture_bake"]["atlases"].as_array().is_none_or(Vec::is_empty), "{review}");
    let info = the_material(&glb)["pbrMetallicRoughness"]["baseColorTexture"].clone();
    assert_eq!(info["texCoord"], 1, "{info}");
    let u: Vec<f32> = part_attr(&glb, "lane", "TEXCOORD_1").iter().step_by(2).copied().collect();
    let span = u.iter().fold(0f32, |a, b| a.max(*b)) - u.iter().fold(0f32, |a, b| a.min(*b));
    // 8 cells of 0.1 m in a tile, so 1000 m is 1250 tiles
    assert!((span - 1250.0).abs() < 1e-3, "{span}");

    let tiled = |geo: &str, target: &str, tex: &str, uv: &str| {
        let (glb, _) = run(geo, target, tex, uv);
        glb.doc["materials"].as_array().unwrap().iter().any(|m| {
            m["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"] == 1
        })
    };
    let pipe = "sweep(disc(0.1)) along segment((0, 0, 0), (3, 0, 0))";
    let bowl = "revolve(polyline([(0.2, 0, 0), (0.4, 0, 0.5)]))";
    for geo in [road, pipe, bowl] {
        assert!(tiled(geo, "lane", noise, "uv:chart"), "{geo}");
        assert!(tiled(geo, "all", noise, "uv:chart"), "{geo}");
    }
    assert!(!tiled(pipe, "lane", noise, ""), "the default is solid");
    let cut = "(sweep(disc(0.1)) along segment((0, 0, 0), (3, 0, 0))) ∖ cube((0.1, 0.1, 0.1))";
    assert!(tiled(cut, "lane", noise, "uv:chart"), "a cut keeps the tile");
    assert!(tiled("cube((1, 1, 1))", "lane", noise, "uv:chart"), "a box has no chart of its own");
    assert!(tiled("cube((1, 1, 1))", "(faces(lane))", noise, "uv:chart"));
    // a pitch that has no tile keeps the solid reading
    assert!(!tiled(road, "lane", "texture(pattern: gradient, pitch: 0.1)", "uv:chart"));
    assert!(!tiled(road, "lane", "mix((1, 0, 0), (0, 0, 1), mask: pattern(noise, pitch: 0.1))", "uv:chart"));
}

// --------------------------------------------------------------------------- //
//  The texture-space position (texture-sort plan §2.4, §12.1, R13, R18)        //
// --------------------------------------------------------------------------- //

/// One part's accessor `attr` (`TEXCOORD_0`, `POSITION`, …) at each CORNER of each
/// triangle, read through the indices. The part is found by its node's name. An instance part carries a namespaced name, so the match also
/// takes the name's first segment.
fn part_attr(glb: &Glb, part: &str, attr: &str) -> Vec<f32> {
    let node = glb.doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| {
            n["mesh"].is_u64()
                && n["name"].as_str().is_some_and(|s| {
                    s == part
                        || s.starts_with(&format!("{part}::"))
                        || s.starts_with(&format!("{part}__"))
                })
        })
        .unwrap_or_else(|| panic!("no part node {part}: {}", glb.doc["nodes"]));
    let mesh = &glb.doc["meshes"][node["mesh"].as_u64().unwrap() as usize];
    let prim = &mesh["primitives"][0];
    let acc = prim["attributes"][attr]
        .as_u64()
        .unwrap_or_else(|| panic!("{part}: no {attr}")) as usize;
    let values = read_f32(glb, acc);
    let n = if attr.starts_with("TEXCOORD") { 2 } else { 3 };
    read_indices(glb, prim)
        .into_iter()
        .flat_map(|v| values[n * v..n * v + n].to_vec())
        .collect()
}

/// The indices of a primitive.
fn read_indices(g: &Glb, prim: &Value) -> Vec<usize> {
    let acc = &g.doc["accessors"][prim["indices"].as_u64().unwrap() as usize];
    let view = &g.doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let off = view["byteOffset"].as_u64().unwrap() as usize;
    let short = acc["componentType"] == 5123;
    (0..acc["count"].as_u64().unwrap() as usize)
        .map(|i| match short {
            true => u16::from_le_bytes(g.bin[off + 2 * i..off + 2 * i + 2].try_into().unwrap()) as usize,
            false => u32::from_le_bytes(g.bin[off + 4 * i..off + 4 * i + 4].try_into().unwrap()) as usize,
        })
        .collect()
}

/// The span of every `stride`-th value from `offset`.
fn span(v: &[f32], stride: usize, offset: usize) -> f32 {
    let it = || v.iter().skip(offset).step_by(stride).copied();
    it().fold(f32::MIN, f32::max) - it().fold(f32::MAX, f32::min)
}


/// One triangle of a part as the GLB writes it: the centroid in Aitna's Z-up
/// object space and the centroid of its `TEXCOORD_0`.
fn centroids(glb: &Glb, part: &str) -> Vec<([f64; 3], [f64; 2])> {
    let pos = part_attr(glb, part, "POSITION");
    let uv = part_attr(glb, part, "TEXCOORD_0");
    (0..pos.len() / 9)
        .map(|t| {
            let mut p = [0.0f64; 3];
            let mut u = [0.0f64; 2];
            for k in 0..3 {
                let c = 3 * t + k;
                // glTF Y-up back to Z-up: (x, y, z) -> (x, -z, y)
                let (x, y, z) = (pos[3 * c] as f64, pos[3 * c + 1] as f64, pos[3 * c + 2] as f64);
                p[0] += x / 3.0;
                p[1] += -z / 3.0;
                p[2] += y / 3.0;
                u[0] += uv[2 * c] as f64 / 3.0;
                u[1] += uv[2 * c + 1] as f64 / 3.0;
            }
            (p, u)
        })
        .collect()
}

/// The texel of texture `t` under the glTF coordinate `uv` (nearest).
fn texel(glb: &Glb, t: usize, uv: [f64; 2]) -> [u8; 3] {
    let (w, h, rgb) = texture_pixels(glb, t);
    let i = ((uv[0] * w as f64) as usize).min(w as usize - 1);
    let j = ((uv[1] * h as f64) as usize).min(h as usize - 1);
    let o = (j * w as usize + i) * 3;
    [rgb[o], rgb[o + 1], rgb[o + 2]]
}

/// The SOLID field of `tree` at the point `p` of a part whose texture-space
/// bounding box is `lo` + `span`, as the bake reads it.
fn solid_value(tree: &Value, p: [f64; 3], lo: [f64; 3], span: [f64; 3]) -> [f64; 3] {
    let node = aitna_core::texbake::node_from_value(tree, None).unwrap();
    aitna_core::texbake::sample_node_at(
        &node,
        &aitna_core::texbake::Sample {
            uv: [0.0; 2],
            puv: [0.0; 2],
            solid: Some(aitna_core::texbake::SolidAt { p, lo, span, n: [0.0; 3], mark: false }),
        },
    )
}

fn close_u8(a: [u8; 3], b: [u8; 3], tol: i32, what: &str) {
    for k in 0..3 {
        assert!(
            (a[k] as i32 - b[k] as i32).abs() <= tol,
            "{what}: {a:?} vs {b:?}"
        );
    }
}

/// The packed metallic-roughness texture of the one authored material.
fn mr_texture(glb: &Glb) -> usize {
    the_material(glb)["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"]
        .as_u64()
        .expect("a packed texture") as usize
}

/// One sub-shape instanced at scale 1 and at scale 2. The instance pose is a
/// placement, so both copies read the same texture-space positions (R13): the
/// texel under each triangle's centroid holds the same value on both copies,
/// and on the scale-2 copy that value covers twice the surface.
#[test]
fn a_scale_two_instance_shows_twice_the_grain() {
    let src = "blk = shape {\n  \
               part body = box((0, 0, 0), (1, 1, 1))\n}\n\n\
               sc = shape {\n  \
               let grain: Material = material(roughness: texture(pattern: noise, pitch: 0.3))\n  \
               part one = blk()\n  \
               part two = blk() |> scale(2) |> move((3, 0, 0))\n  \
               finish one with:grain\n  \
               finish two with:grain\n}\n";
    let (glb, _) = realize_src(src, "sc", None);
    let t = mr_texture(&glb);
    let (a, b) = (centroids(&glb, "one"), centroids(&glb, "two"));
    assert_eq!(a.len(), b.len());
    for ((pa, ua), (pb, ub)) in a.iter().zip(&b) {
        for k in 0..3 {
            let want = 2.0 * pa[k] + if k == 0 { 3.0 } else { 0.0 };
            assert!((pb[k] - want).abs() < 1e-5, "the copy is placed at scale 2");
        }
        close_u8(texel(&glb, t, *ua), texel(&glb, t, *ub), 3, "the same grain point");
    }
    let p2 = part_attr(&glb, "two", "POSITION");
    assert!((span(&p2, 3, 0) - 2.0).abs() < 1e-5, "the copy is placed at scale 2");
}

/// A MODELLING scale inside the part's definition makes new geometry in the
/// same frame: the field keeps its metric size along the longer face (R13), so
/// each texel holds the `pitch:` field at its own point.
#[test]
fn a_modelling_scale_keeps_the_grain_size() {
    let src = "ms = shape {\n  \
               let grain: Material = material(roughness: texture(pattern: checker, pitch: 0.1))\n  \
               part long = cube(1) |> scale((2, 1, 1))\n  \
               finish long with:grain\n}\n";
    let (glb, _) = realize_src(src, "ms", None);
    let t = mr_texture(&glb);
    let tree = serde_json::json!({"$": "TextureDef", "pattern": "checker", "pitch": 0.1,
                                  "colours": []});
    let mut hits = 0;
    for (p, uv) in centroids(&glb, "long") {
        let near_edge = p.iter().any(|c| {
            let f = (c / 0.1 + 0.5).rem_euclid(1.0);
            !(0.04..=0.96).contains(&f)
        });
        if near_edge {
            continue;
        }
        let want = (aitna_core::texbake::luminance(solid_value(&tree, p, [0.0; 3], [1.0; 3]))
            * 255.0
            + 0.5) as u8;
        let got = texel(&glb, t, uv)[1];
        assert!((want as i32 - got as i32).abs() <= 2, "{p:?}: {got} vs {want}");
        hits += 1;
    }
    assert!(hits > 0);
}

/// A stamped `linear` row is one mesh, but each copy reads its own texture
/// space, so all three copies show the same grain: the texel under each
/// triangle's centroid is the same on every copy.
#[test]
fn every_copy_of_a_stamped_row_gets_the_same_grain() {
    let src = "rw = shape {\n  \
               let grain: Material = material(roughness: texture(pattern: noise, scale: 4))\n  \
               part row = linear(count:3, offset:(2, 0, 0)) of { box((0, 0, 0), (1, 0.5, 0.25)) }\n  \
               finish row with:grain\n}\n";
    let (glb, _) = realize_src(src, "rw", None);
    let t = mr_texture(&glb);
    let c = centroids(&glb, "row");
    assert_eq!(c.len() % 3, 0);
    let n = c.len() / 3;
    for i in 0..n {
        let v0 = texel(&glb, t, c[i].1);
        close_u8(v0, texel(&glb, t, c[n + i].1), 3, "copy 0 vs copy 1");
        close_u8(v0, texel(&glb, t, c[2 * n + i].1), 3, "copy 0 vs copy 2");
    }
    // the grain varies over a copy, so equal texels are not a flat raster.
    let vals: Vec<u8> = (0..n).map(|i| texel(&glb, t, c[i].1)[1]).collect();
    assert!(vals.iter().max() > vals.iter().min(), "{vals:?}");
}

/// A `mirror` copy shows the mirror image of the original's grain: the texel
/// under a reflected triangle's centroid equals the original's.
#[test]
fn a_mirror_copy_shows_the_mirror_image_grain() {
    let src = "mr = shape {\n  \
               let grain: Material = material(roughness: texture(pattern: noise, scale: 4))\n  \
               part pair = mirror(axis:x) of { box((0.5, 0, 0), (1.5, 0.3, 0.2)) }\n  \
               finish pair with:grain\n}\n";
    let (glb, _) = realize_src(src, "mr", None);
    let t = mr_texture(&glb);
    let c = centroids(&glb, "pair");
    let mut mirrored = 0;
    for (p, uv) in &c {
        if p[0] > 0.0 {
            continue;
        }
        let want = [-p[0], p[1], p[2]];
        let (_, ou) = c
            .iter()
            .find(|(q, _)| (0..3).all(|k| (q[k] - want[k]).abs() < 1e-5))
            .expect("every mirrored triangle has an original");
        close_u8(texel(&glb, t, *uv), texel(&glb, t, *ou), 3, "a reflected centroid");
        mirrored += 1;
    }
    assert_eq!(mirrored, 12, "the reflected box has 12 triangles");
}

/// The stage record (`RealizeOut::timings`) is a measurement beside the output:
/// two builds give the same GLB bytes and the same review text, and the record
/// names every stage in pipeline order. `weld_probe` has a filleted weld, so
/// the SDF mesher runs inside a realize.
#[test]
fn timings_ride_beside_the_output_and_change_none_of_it() {
    let src = corpus("eval__programs__weld_probe.aitna");
    let a = aitna_wasm::realize_glb(&src, "weld_probe.aitna", "", None, None, keys());
    let b = aitna_wasm::realize_glb(&src, "weld_probe.aitna", "", None, None, keys());
    assert_eq!(a.glb(), b.glb());
    assert_eq!(a.review(), b.review());
    assert!(
        !a.review().contains("timings"),
        "the review carries no timing"
    );
    let t: Value = serde_json::from_str(&a.timings()).unwrap();
    assert_eq!(t["aitna_timings"], 1);
    let stages = t["stages"].as_array().unwrap();
    let names: Vec<&str> = stages
        .iter()
        .map(|s| s["stage"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "parse",
            "check",
            "evaluate",
            "realize",
            "sdf",
            "finish",
            "bake",
            "animate",
            "glb_write",
            "review"
        ]
    );
    let calls = |name: &str| {
        stages.iter().find(|s| s["stage"] == name).unwrap()["calls"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(calls("parse"), 1);
    assert_eq!(calls("check"), 0, "the GLB export does not run the checker");
    assert!(calls("realize") >= 9, "one realize per part");
    assert!(
        calls("sdf") >= 1,
        "the filleted weld meshes through the SDF path"
    );
    assert_eq!(calls("glb_write"), 1);
    // A refused build still carries a record.
    let bad = aitna_wasm::realize_glb("shape oops {", "oops.aitna", "", None, None, keys());
    let t: Value = serde_json::from_str(&bad.timings()).unwrap();
    assert_eq!(t["aitna_timings"], 1);
}

/// Copies of one shape: turned, moved, on a joint, with another material, with a texture.
const COPIES: &str = "x = shape {
  let s: Solid = cube((0.4, 0.2, 0.1)) ∖ (cyl(0.05, 1) |> move((0.1, 0, 0)))
  let red = material(base_colour: (1, 0, 0))
  let blue = material(base_colour: (0, 0, 1))
  part a = s
  part b = s |> move((1, 0, 0.3))
  part c = s |> rotz(0.7) |> move((0, 1, 0))
  part d = s |> scale((1, 2, 1))
  part e = s |> move((3, 0, 0))
  joint spin = hinge c to:pivot((0, 1, 0), about: (0, 0, 1)) -> turn: angle in 0..tau
  finish a with:red
  finish b with:red
  finish c with:blue
  finish d with:red
  finish e with:red
}
";

/// Copies point to the vertices of the first copy, and only a node holds the place. An
/// uneven scale is another shape. Each part keeps its node, and the material of a copy is
/// its own.
#[test]
fn copies_of_a_part_share_their_vertices() {
    let out = aitna_wasm::realize_glb(COPIES, "x.aitna", "", None, None, None);
    let g = parse_glb(&out.glb());
    let nodes = g.doc["nodes"].as_array().unwrap();
    let node = |name: &str| nodes.iter().find(|n| n["name"] == name).unwrap();
    let prim = |name: &str| {
        let m = node(name)["mesh"].as_u64().unwrap() as usize;
        g.doc["meshes"][m]["primitives"][0].clone()
    };
    for copy in ["b", "c", "e"] {
        assert_eq!(prim(copy)["attributes"], prim("a")["attributes"], "{copy}");
        assert_eq!(prim(copy)["indices"], prim("a")["indices"], "{copy}");
    }
    assert_eq!(node("b")["mesh"], node("e")["mesh"], "equal materials: one mesh entry");
    assert_ne!(node("c")["mesh"], node("a")["mesh"], "another material");
    assert_ne!(prim("d")["attributes"], prim("a")["attributes"], "an uneven scale");
    let xyz = |v: &Value| serde_json::from_value::<Vec<f64>>(v.clone()).unwrap();
    assert_eq!(xyz(&node("a")["translation"]), [0.0; 3]);
    assert_eq!(xyz(&node("b")["translation"]), [1.0, 0.3, 0.0]);
    assert!(node("b")["rotation"].is_null() && node("c")["rotation"].is_array());
    // A mirrored copy is another shape: no node has a scale.
    assert!(nodes.iter().all(|n| n["scale"].is_null() && n["matrix"].is_null()));

    // Through the nodes, the part on the joint is where a file with that part alone has it.
    // Alone it has no equal, so its vertices are in place.
    let alone: String = COPIES
        .lines()
        .filter(|l| !["  part a", "  part b", "  part d", "  part e", "  finish a", "  finish b",
            "  finish d", "  finish e"].iter().any(|p| l.starts_with(p)))
        .map(|l| format!("{l}\n"))
        .collect();
    let one = parse_glb(&aitna_wasm::realize_glb(&alone, "x.aitna", "", None, None, None).glb());
    let (shared, placed) = (world_corners(&g, "c"), world_corners(&one, "c"));
    assert_eq!(shared.len(), placed.len());
    for (p, q) in shared.iter().zip(&placed) {
        assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1e-6), "{p:?} {q:?}");
    }
}

/// A copy shares a UV set only when its own set is equal, so the `uv:` of its finish counts.
#[test]
fn a_copy_with_another_projection_has_its_own_uvs() {
    let src = "unit = shape { part p = box((0, 0, 0), (1, 0.5, 0.3)) ∖ cyl(0.1, 2) }
x = shape {
  let skin: Material = material(base_colour: texture(image: \"IMG\"))
  part a = unit()
  part b = unit() |> move((3, 0, 0))
  part c = unit() |> move((6, 0, 0))
  finish a with:skin uv:generated
  finish b with:skin uv:box
  finish c with:skin uv:generated
}
"
    .replace("IMG", PX);
    let out = aitna_wasm::realize_glb(&src, "x.aitna", "", None, None, None);
    let g = parse_glb(&out.glb());
    let attr = |name: &str, key: &str| {
        let nodes = g.doc["nodes"].as_array().unwrap();
        let of = |n: &&Value| n["name"].as_str().is_some_and(|s| s.starts_with(name));
        let m = nodes.iter().find(of).unwrap()["mesh"].as_u64().unwrap() as usize;
        g.doc["meshes"][m]["primitives"][0]["attributes"][key].as_u64().unwrap() as usize
    };
    // the vertices of `a` do not fit the UVs of `b`, so `b` writes its own
    assert_eq!(attr("c", "POSITION"), attr("a", "POSITION"));
    assert_eq!(attr("c", "TEXCOORD_0"), attr("a", "TEXCOORD_0"));
    let (own, first) = (attr("b", "TEXCOORD_0"), attr("a", "TEXCOORD_0"));
    assert_ne!(own, first);
    assert_ne!(read_f32(&g, own), read_f32(&g, first));
}

/// The corner positions of a part, through its node and the nodes above it.
fn world_corners(g: &Glb, name: &str) -> Vec<[f64; 3]> {
    let nodes = g.doc["nodes"].as_array().unwrap();
    let mut at = nodes.iter().position(|n| n["name"] == name);
    let prim = &g.doc["meshes"][nodes[at.unwrap()]["mesh"].as_u64().unwrap() as usize]
        ["primitives"][0];
    let pos = read_f32(g, prim["attributes"]["POSITION"].as_u64().unwrap() as usize);
    let mut out: Vec<[f64; 3]> = read_indices(g, prim)
        .into_iter()
        .map(|v| [0, 1, 2].map(|k| f64::from(pos[3 * v + k])))
        .collect();
    while let Some(i) = at {
        let arr = |k: &str| serde_json::from_value::<Vec<f64>>(nodes[i][k].clone()).ok();
        let t = arr("translation").unwrap_or(vec![0.0; 3]);
        let q = arr("rotation").unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
        let m = aitna_core::rigmath::quat_to_mat4([q[3], q[0], q[1], q[2]]);
        for p in &mut out {
            let r = m.xform_point(*p);
            *p = [0, 1, 2].map(|k| r[k] + t[k]);
        }
        at = nodes.iter().position(|n| {
            n["children"].as_array().is_some_and(|c| c.iter().any(|x| x.as_u64() == Some(i as u64)))
        });
    }
    out
}

/// Two turned copies on two joints, at each key of the clip: each corner is where a file
/// with that part alone has it. Alone, a part has no equal, so its vertices are in place.
#[test]
fn a_moving_copy_is_where_the_part_alone_is() {
    let source = |keep: &str| {
        let row = |part: &str, text: &str| if keep.contains(part) { text.to_string() } else { String::new() };
        format!(
            "x = shape {{\n  let s: Solid = cube((0.4, 0.2, 0.1)) ∖ (cyl(0.05, 1) |> move((0.1, 0, 0)))\n{}{}}}\n",
            row("a", "  part a = s |> rotx(0.4) |> move((1, 0, 0.3))
  joint spin = hinge a to:axis(segment((1, 0.5, 0), (1, 0.5, 1))) -> turn: angle in 0..tau
  animate spin loop
"),
            row("b", "  part b = s |> rotz(0.7) |> move((0, 1, 0))
  joint lift = slide b to:segment((0, 1, 0), (0.5, 1, 0)) -> up: ratio in 0..1
  animate lift over 0..1 pingpong
"),
        )
    };
    let build = |keep: &str| {
        let out = aitna_wasm::realize_glb(&source(keep), "x.aitna", "", None, None, keys());
        parse_glb(&out.glb())
    };
    let both = build("ab");
    assert_eq!(both.doc["meshes"].as_array().unwrap().len(), 1, "the parts are copies");
    for part in ["a", "b"] {
        let alone = build(part);
        let rest = world_corners(&both, part);
        let mut moved: f64 = 0.0;
        for k in 0..=8 {
            let (p, q) = [&both, &alone].map(|g| world_corners(&posed(g, k as f64 / 8.0), part)).into();
            assert_eq!(p.len(), q.len());
            for ((p, q), r) in p.iter().zip(&q).zip(&rest) {
                assert!((0..3).all(|i| (p[i] - q[i]).abs() < 1e-6), "{part} {k}: {p:?} {q:?}");
                moved = moved.max((0..3).map(|i| (p[i] - r[i]).abs()).fold(0.0, f64::max));
            }
        }
        assert!(moved > 0.2, "{part} moves: {moved}");
    }
}

/// The file with its nodes at one key of each channel, at the fraction `at` of the keys.
fn posed(g: &Glb, at: f64) -> Glb {
    let mut out = Glb { doc: g.doc.clone(), bin: g.bin.clone() };
    for a in g.doc["animations"].as_array().unwrap() {
        for c in a["channels"].as_array().unwrap() {
            let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
            let vals = read_f32(g, s["output"].as_u64().unwrap() as usize);
            let path = c["target"]["path"].as_str().unwrap();
            let width = if path == "rotation" { 4 } else { 3 };
            let k = ((vals.len() / width - 1) as f64 * at).round() as usize;
            let node = c["target"]["node"].as_u64().unwrap() as usize;
            out.doc["nodes"][node][path] = serde_json::json!(vals[width * k..width * (k + 1)]);
        }
    }
    out
}

/// A textured box has 36 corners and 24 vertices: three at each point, one for each face.
#[test]
fn equal_corners_of_a_textured_part_are_one_vertex() {
    let src = "x = shape {\n  \
               let grain = material(roughness: texture(pattern: noise, scale: 4))\n  \
               part a = cube(1)\n  finish a with:grain\n}\n";
    let (glb, _) = realize_src(src, "x", None);
    let prim = |i: usize| glb.doc["meshes"][i]["primitives"][0].clone();
    let at = |a: &str| glb.doc["accessors"][prim(0)["attributes"][a].as_u64().unwrap() as usize].clone();
    assert_eq!(read_indices(&glb, &prim(0)).len(), 36);
    for a in ["POSITION", "NORMAL", "TEXCOORD_0"] {
        assert_eq!(at(a)["count"], 24, "{a}");
    }
}

/// A part that the COMPILE drops never becomes a part of the IR, and the review names it as
/// lost, one time. `aitna export glb` refuses this program before the build, because the
/// checker reports E-CALL. A caller that does not run the checker still sees the loss.
#[test]
fn a_part_that_the_compile_drops_is_in_the_review() {
    let src = corpus("eval__programs__parts_drawer.aitna");
    let out = aitna_wasm::realize_glb_native(&src, "parts_drawer.aitna", "", None, None, &Default::default(), None, Default::default());
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    let lost: Vec<&str> = review["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p.get("error").is_some())
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(lost.len(), 1, "{review}");
    assert!(lost[0].contains("carcass"), "{lost:?}");
}
