//! The file of the pieces of each `break`: `crate.pieces.glb` beside `crate.glb`.
//!
//! Measured 2026-12-30: Godot 4.5 drops a second scene with no message, and shows nodes that
//! `KHR_node_visibility` hides. So the pieces are in a file of their own, and this module is
//! the one place that knows it. The pieces are at their places, so the file shows the whole
//! model too.
//!
//! Each piece is a node at its centre of mass, with the mass in `extras.mass` and as the
//! dynamic body of `OMI_physics_body`, which Godot reads as a `RigidBody3D`. Its collision
//! shape is the convex hull of the piece.

use super::*;
use aitna_core::pieces::{broken, Piece};
use serde_json::{json, Value};

/// The GLB of the pieces of `src`, or `None` when no part breaks.
#[cfg(not(target_arch = "wasm32"))]
pub fn pieces_glb_native(
    src: &str,
    path: &str,
    params_json: &str,
    profile: Option<&str>,
    texture_size: impl Into<aitna_core::texbake::TexRes>,
    decals: Decals,
) -> Result<Option<Vec<u8>>, String> {
    let base = Path::new(path).parent();
    let base = base.map(|p| {
        if p.as_os_str().is_empty() {
            Path::new(".")
        } else {
            p
        }
    });
    let size = texture_size.into();
    from_source(
        src,
        path,
        params_json,
        base,
        &Default::default(),
        profile,
        size,
        decals,
    )
}

/// The same file in the browser, with the imports of the workspace (`overlays_json`, as for
/// [`realize_glb_with_overlays`]). It is empty when no part breaks. `ide/shared/explosion.js`
/// and the export of the IDE read it.
#[wasm_bindgen]
pub fn pieces_glb_with_overlays(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
    profile: Option<String>,
    texture_size: Option<u32>,
) -> Result<Vec<u8>, JsError> {
    let (base, resolver) = workspace(path, overlays_json).map_err(|e| JsError::new(&e))?;
    let size = texture_size.into();
    from_source(
        src,
        path,
        params_json,
        Some(&base),
        &resolver,
        profile.as_deref(),
        size,
        Decals::Baked,
    )
    .map(Option::unwrap_or_default)
    .map_err(|e| JsError::new(&e))
}

#[allow(clippy::too_many_arguments)]
fn from_source(
    src: &str,
    path: &str,
    params_json: &str,
    base: Option<&Path>,
    resolver: &aitna_core::modules::Resolver,
    profile: Option<&str>,
    texture_size: aitna_core::texbake::TexRes,
    decals: Decals,
) -> Result<Option<Vec<u8>>, String> {
    let said = |e: RealizeOut| {
        let review: Value = serde_json::from_str(&e.review).unwrap_or_default();
        review["error"]
            .as_str()
            .unwrap_or("the build failed")
            .to_string()
    };
    if let Some(e) = bad_texture_size(texture_size) {
        return Err(said(e));
    }
    let prof = parse_profile(profile).map_err(said)?;
    let build = aitna_core::picks::open(src, path, None, params_json, base, resolver)
        .map_err(|e| e.to_string())?;
    let prog = build.program;
    let (name, body) = shape_at(&prog, entry_index(&prog, path).ok_or(NO_ENTRY)?);
    let ir = compile_entry(
        name,
        body,
        src,
        path,
        &build.params,
        &prog,
        base,
        &build.resolver,
    )?;
    pieces_glb(&ir, base, prof, texture_size, decals)
}

fn pieces_glb(
    ir: &aitna_core::ir::AssetIR,
    base_dir: Option<&Path>,
    prof: &'static Profile,
    texture_size: aitna_core::texbake::TexRes,
    decals: Decals,
) -> Result<Option<Vec<u8>>, String> {
    let mut parts = Vec::new();
    let mut nodes = Vec::new();
    for (at, b) in broken(ir, base_dir).into_iter().enumerate() {
        let of = b
            .parts
            .first()
            .map(|p| p.replace("::", "__"))
            .unwrap_or_default();
        for (i, piece) in b.pieces?.into_iter().enumerate() {
            let name = format!("{of}_piece_{i}");
            let mut kids = Vec::new();
            for (k, f) in piece.fragments.iter().enumerate() {
                if let Some(why) = &f.mats.error {
                    return Err(format!("part `{}` does not break: {why}", f.part));
                }
                kids.push(format!("{name}__{k}"));
                let mut mats = f.mats.clone();
                let marks = match decals {
                    Decals::Layers => mats.lift_decals(),
                    Decals::Baked => Vec::new(),
                };
                parts.push(PartOut {
                    name: format!("{name}__{k}"),
                    part_id: f.part.clone(),
                    owner: None,
                    normals: aitna_core::shade::corner_normals(&f.mesh),
                    mesh: Some(f.mesh.clone()),
                    shape: None,
                    first: None,
                    mats: Some(mats),
                    marks,
                    error: None,
                });
            }
            nodes.push((name, piece, kids, at));
        }
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let (glb, _) = build_glb(&parts, &[], &[], base_dir, prof, &[], texture_size, None);
    let (mut doc, mut bin) = open(&glb)?;
    let at: HashMap<String, usize> = doc["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, n)| Some((n["name"].as_str()?.to_string(), i)))
        .collect();
    let mut roots = Vec::new();
    let mut shapes = Vec::new();
    for (name, piece, kids, at_break) in &nodes {
        let kids: Vec<usize> = kids.iter().filter_map(|k| at.get(k).copied()).collect();
        if kids.len() != piece.fragments.len() {
            return Err(format!("piece `{name}` lost a part of its model"));
        }
        let origin = piece.body.map_or(piece.centre, |b| b.centre);
        for (k, f) in kids.iter().zip(&piece.fragments) {
            doc["nodes"][*k]["translation"] = json!(yup(origin.map(|x| -x)));
            // the material that fills it: each copy of an array can have its own
            if let Some(s) = f.mats.body.first() {
                doc["nodes"][*k]["extras"]["aitna_inside"] = json!(s.name);
            }
        }
        shapes.push(json!({ "type": "convex", "convex": { "mesh": hull(&mut doc, &mut bin, name, piece, origin) } }));
        roots.push(doc["nodes"].as_array().map_or(0, Vec::len));
        let mut node = piece_node(name, piece, origin, &kids, shapes.len() - 1);
        // the number of its `break` in the source
        node["extras"]["aitna_break"] = json!(at_break);
        if let Some(n) = doc["nodes"].as_array_mut() {
            n.push(node);
        }
    }
    doc["scenes"] = json!([{ "nodes": roots }]);
    doc["extensions"]["OMI_physics_shape"] = json!({ "shapes": shapes });
    let mut used: Vec<Value> = doc["extensionsUsed"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    used.extend([json!("OMI_physics_body"), json!("OMI_physics_shape")]);
    doc["extensionsUsed"] = json!(used);
    doc["buffers"][0]["byteLength"] = bin.len().into();
    if let Some(place) = no_number(&doc, &bin) {
        return Err(no_number_text(&place));
    }
    Ok(Some(container(&doc, bin)))
}

fn piece_node(name: &str, piece: &Piece, origin: [f64; 3], kids: &[usize], shape: usize) -> Value {
    let mut parts: Vec<&str> = piece.fragments.iter().map(|f| f.part.as_str()).collect();
    parts.dedup();
    let mut motion = json!({ "type": "dynamic" });
    let mut extras = json!({ "volume": piece.volume, "aitna_parts": parts });
    if let Ok(b) = &piece.body {
        let (diagonal, turn) = principal(b.inertia);
        motion["mass"] = b.mass.into();
        motion["inertiaDiagonal"] = json!(diagonal);
        motion["inertiaOrientation"] = json!(gltf_quat(yup_quat(turn)));
        extras["mass"] = b.mass.into();
    }
    let turn = aitna_core::rigmath::mat4_to_quat(&piece.place);
    json!({
        "name": name,
        "children": kids,
        "translation": yup(piece.place.xform_point(origin)),
        "rotation": gltf_quat(yup_quat(turn)),
        "extras": extras,
        "extensions": { "OMI_physics_body": { "motion": motion, "collider": { "shape": shape } } },
    })
}

/// The mesh of the convex hull of a piece, about `origin`: its index in the document.
fn hull(doc: &mut Value, bin: &mut Vec<u8>, name: &str, piece: &Piece, origin: [f64; 3]) -> usize {
    let points: Vec<[f64; 3]> = piece
        .fragments
        .iter()
        .flat_map(|f| f.mesh.pos.iter().copied())
        .collect();
    let h = aitna_core::hull::convex_hull(&points);
    let pos: Vec<[f32; 3]> = h
        .verts
        .iter()
        .map(|p| yup(std::array::from_fn(|k| p[k] - origin[k])).map(|x| x as f32))
        .collect();
    let list = |doc: &Value, key: &str| doc[key].as_array().map_or(0, Vec::len);
    let mut add = |bytes: &[u8], target: u32, mut accessor: Value| {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        accessor["bufferView"] = list(doc, "bufferViews").into();
        let view = json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len(), "target": target });
        bin.extend_from_slice(bytes);
        for (key, v) in [("bufferViews", view), ("accessors", accessor)] {
            if let Some(a) = doc[key].as_array_mut() {
                a.push(v);
            }
        }
        list(doc, "accessors") - 1
    };
    let bound = |pick: fn(f32, f32) -> f32| -> [f32; 3] {
        std::array::from_fn(|k| pos.iter().map(|p| p[k]).reduce(pick).unwrap_or(0.0))
    };
    let bytes: Vec<u8> = pos.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
    let p = add(
        &bytes,
        34962,
        json!({ "componentType": 5126, "type": "VEC3", "count": pos.len(), "min": bound(f32::min), "max": bound(f32::max) }),
    );
    let bytes: Vec<u8> = h
        .faces
        .iter()
        .flatten()
        .flat_map(|i| (*i as u32).to_le_bytes())
        .collect();
    let i = add(
        &bytes,
        34963,
        json!({ "componentType": 5125, "type": "SCALAR", "count": h.faces.len() * 3 }),
    );
    if let Some(m) = doc["meshes"].as_array_mut() {
        m.push(json!({ "name": format!("{name}_hull"), "primitives": [{ "attributes": { "POSITION": p }, "indices": i }] }));
    }
    list(doc, "meshes") - 1
}

/// The principal moments of the inertia `[xx, yy, zz, xy, yz, zx]`, for the axes of glTF, and the
/// turn from the principal axes to the axes of the piece (Jacobi rotations).
fn principal(i: [f64; 6]) -> ([f64; 3], [f64; 4]) {
    let mut a = [[i[0], i[3], i[5]], [i[3], i[1], i[4]], [i[5], i[4], i[2]]];
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mul = |x: [[f64; 3]; 3], y: [[f64; 3]; 3]| -> [[f64; 3]; 3] {
        std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| x[r][k] * y[k][c]).sum()))
    };
    let flip = |x: [[f64; 3]; 3]| -> [[f64; 3]; 3] {
        std::array::from_fn(|r| std::array::from_fn(|c| x[c][r]))
    };
    for step in 0..30 {
        let (p, q) = [(0, 1), (1, 2), (0, 2)][step % 3];
        if a[p][q] == 0.0 {
            continue;
        }
        let half = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
        let (s, c) = half.sin_cos();
        let mut r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        (r[p][p], r[p][q], r[q][p], r[q][q]) = (c, s, -s, c);
        a = mul(flip(r), mul(a, r));
        v = mul(v, r);
    }
    let mut m = aitna_core::mat4::Mat4::IDENT;
    for (r, row) in v.iter().enumerate() {
        for (c, x) in row.iter().enumerate() {
            m.m[4 * r + c] = *x;
        }
    }
    // glTF has z up as y: the moments about x, z and y
    (
        [a[0][0], a[2][2], a[1][1]],
        aitna_core::rigmath::mat4_to_quat(&m),
    )
}

/// The JSON and the binary chunk of a GLB that [`build_glb`] wrote.
pub(super) fn open(glb: &[u8]) -> Result<(Value, Vec<u8>), String> {
    let bad = || "the writer gave a malformed GLB".to_string();
    let len = glb
        .get(12..16)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(bad)? as usize;
    let doc = serde_json::from_slice(glb.get(20..20 + len).ok_or_else(bad)?)
        .map_err(|e| e.to_string())?;
    Ok((doc, glb.get(28 + len..).ok_or_else(bad)?.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `V · diag · Vᵀ` gives the tensor back, in the axes of glTF.
    #[test]
    fn the_principal_axes_give_the_tensor_back() {
        let i = [3.0, 2.0, 1.5, 0.4, -0.3, 0.2];
        let (d, q) = principal(i);
        let turn = aitna_core::rigmath::quat_to_mat4(yup_quat(q));
        // the tensor in the axes (x, z, -y)
        let want = [
            [i[0], i[5], -i[3]],
            [i[5], i[2], -i[4]],
            [-i[3], -i[4], i[1]],
        ];
        for (r, row) in want.iter().enumerate() {
            for (c, want) in row.iter().enumerate() {
                let got: f64 = (0..3)
                    .map(|k| turn.m[4 * r + k] * d[k] * turn.m[4 * c + k])
                    .sum();
                assert!((got - want).abs() < 1e-12, "{r},{c}: {got} is not {}", want);
            }
        }
    }
}
