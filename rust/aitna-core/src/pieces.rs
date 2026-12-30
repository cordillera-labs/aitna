//! The pieces of a `break` (DECISIONS, "A finish fills a solid and covers a face").
//!
//! `break [a, b] with: fracture(…)` gives one set of cells, from the box of all its parts
//! together. A piece is all that lies in one cell, of all the parts: one rigid body. An old face
//! keeps its material. A face that the break makes shows the material that fills the part.
//!
//! The parts of a break have one owner in the rig, so their `geo` values are in one frame. The
//! cells come from that frame, and a pose does not change the cracks.

use std::collections::HashMap;
use std::path::Path;

use serde_json::json;

use crate::finish::{apply_finishes, PartIn, PartMaterials, Slot};
use crate::geo::Geo;
use crate::ir::AssetIR;
use crate::mass::{Body, NoMass};
use crate::mat4::Mat4;
use crate::realize::Mesh;
use crate::select::PROV_BAND;

/// What one cell holds of one part (of one copy, when the part is an array).
#[derive(Clone, Debug)]
pub struct Fragment {
    pub part: String,
    /// In the asset frame, at rest.
    pub mesh: Mesh,
    /// For each triangle, the triangle of the whole part that it is cut from. `None`: the break
    /// made it.
    pub source: Vec<Option<u32>>,
    /// For each triangle, an index into `slots`.
    pub slot: Vec<u32>,
    pub slots: Vec<Slot>,
    pub density: Option<f64>,
}

/// One rigid body.
#[derive(Clone, Debug)]
pub struct Piece {
    pub fragments: Vec<Fragment>,
    pub volume: f64,
    pub body: Result<Body, NoMass>,
}

#[derive(Clone, Debug)]
pub struct Broken {
    pub parts: Vec<String>,
    pub pieces: Result<Vec<Piece>, String>,
}

impl Broken {
    /// An entry of `breaks` of `aitna review --json`.
    pub fn to_json(&self) -> serde_json::Value {
        let pieces = match &self.pieces {
            Err(why) => return json!({ "parts": self.parts, "why": why }),
            Ok(p) => p,
        };
        let one = |p: &Piece| {
            let mut names: Vec<&str> = p.fragments.iter().map(|f| f.part.as_str()).collect();
            names.dedup();
            let mut v = json!({ "parts": names, "volume": p.volume });
            match &p.body {
                Ok(b) => {
                    v["mass"] = b.mass.into();
                    v["centre"] = json!(b.centre);
                    v["inertia"] = json!(b.inertia);
                }
                Err(_) => v["why"] = "the material that fills it has no `density:`".into(),
            }
            v
        };
        json!({ "parts": self.parts, "pieces": pieces.iter().map(one).collect::<Vec<_>>() })
    }
}

/// A closed solid that the kernel can cut: one copy of a part, or the whole part.
struct Whole {
    part: usize,
    /// The copy of the array, for the density and the material.
    copy: usize,
    mesh: Mesh,
    /// The triangle of the part behind each triangle of `mesh`.
    of: Vec<u32>,
}

/// Each `break` of the asset, in the order of the wire.
pub fn broken(ir: &AssetIR, base_dir: Option<&Path>) -> Vec<Broken> {
    if ir.breaks.is_empty() {
        return Vec::new();
    }
    let worlds = crate::review::rest_worlds(ir);
    ir.breaks
        .iter()
        .map(|b| Broken { parts: b.parts.clone(), pieces: pieces(ir, b, &worlds, base_dir) })
        .collect()
}

fn pieces(
    ir: &AssetIR,
    rec: &crate::ir::BreakRec,
    worlds: &HashMap<String, Mat4>,
    base_dir: Option<&Path>,
) -> Result<Vec<Piece>, String> {
    let cracks: Geo = serde_json::from_value(rec.with.clone()).map_err(|e| e.to_string())?;
    let mut parts: Vec<(&str, &serde_json::Value, Mesh)> = Vec::new();
    for p in ir.parts.iter().filter(|p| rec.parts.contains(&p.id)) {
        let mesh = solid_mesh(&p.geo).map_err(|why| format!("part `{}` does not break: {why}", p.id))?;
        parts.push((&p.id, &p.geo, mesh));
    }
    let names: Vec<String> = parts.iter().map(|(id, ..)| id.replace("::", "__")).collect();
    let ins: Vec<PartIn<'_>> =
        parts.iter().zip(&names).map(|((_, geo, mesh), name)| PartIn { name, geo, mesh }).collect();
    let looks = apply_finishes(&ins, &ir.finishes, base_dir);
    let mut wholes = Vec::new();
    for (i, (_, _, mesh)) in parts.iter().enumerate() {
        wholes.extend(copies(i, mesh));
    }
    let boxes = parts.iter().filter_map(|(_, _, m)| crate::realize::mesh_bbox(m));
    let Some((lo, hi)) = boxes.reduce(|(a, b), (c, d)| {
        (std::array::from_fn(|k| a[k].min(c[k])), std::array::from_fn(|k| b[k].max(d[k])))
    }) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for cell in crate::realize::fracture_cells(lo, hi, &cracks)? {
        let mut fragments = Vec::new();
        for w in &wholes {
            let Some(mut mesh) = crate::csg::boolean(&w.mesh, &cell, "intersect")? else { continue };
            // `Whole::mesh` has the number of a triangle as its provenance
            let source: Vec<Option<u32>> = (0..mesh.tris.len())
                .map(|t| mesh.prov_of(t).checked_sub(PROV_BAND).and_then(|i| w.of.get(i as usize)).copied())
                .collect();
            let (slot, slots) = look(&looks[w.part], w.copy, &source);
            let id = parts[w.part].0;
            if let Some(m) = worlds.get(id) {
                mesh.transform(m);
            }
            let all = &looks[w.part].density;
            let density = all.get(w.copy % all.len().max(1)).copied().flatten();
            fragments.push(Fragment { part: id.to_string(), mesh, source, slot, slots, density });
        }
        if !fragments.is_empty() {
            out.push(one_body(fragments)?);
        }
    }
    Ok(out)
}

/// The mesh of a part that the kernel can cut. A part can be solids that only lie in one mesh and
/// cross each other (a `weld` with no `fillet:`), and a cut needs the one solid that they make.
fn solid_mesh(geo: &serde_json::Value) -> Result<Mesh, String> {
    let mesh = crate::realize::realize_value(geo)?.ok_or("it is empty")?;
    if copies(0, &mesh).iter().all(|w| crate::csg::operand_passes_gate(&w.mesh)) {
        return Ok(mesh);
    }
    let geo: Geo = serde_json::from_value(geo.clone()).map_err(|e| e.to_string())?;
    crate::realize::realize_boolean_operand(&geo, &Mat4::IDENT)?.ok_or_else(|| "it is empty".into())
}

/// Each copy of an array by itself, because a copy can have its own material.
fn copies(part: usize, mesh: &Mesh) -> Vec<Whole> {
    let one = |copy: usize, of: Vec<u32>| {
        let tris = of.iter().map(|&t| mesh.tris[t as usize]).collect();
        let mut m = Mesh { pos: mesh.pos.clone(), tris, field: mesh.field.clone(), ..Mesh::default() };
        m.set_prov((0..of.len() as u32).map(|i| PROV_BAND + i).collect());
        Whole { part, copy, mesh: m, of }
    };
    let all = 0..mesh.tris.len() as u32;
    let Some(of_triangle) = mesh.copy_of_triangles() else { return vec![one(0, all.collect())] };
    let mut by_copy = std::collections::BTreeMap::<u32, Vec<u32>>::new();
    for (t, c) in all.zip(of_triangle) {
        by_copy.entry(c).or_default().push(t);
    }
    by_copy.into_iter().map(|(c, of)| one(c as usize, of)).collect()
}

/// The material of each triangle of a fragment: that of its source, or of the inside.
fn look(part: &PartMaterials, copy: usize, source: &[Option<u32>]) -> (Vec<u32>, Vec<Slot>) {
    let mut slots: Vec<Slot> = Vec::new();
    let inside = part.body.get(copy % part.body.len().max(1));
    let slot = source
        .iter()
        .map(|s| {
            let old = s.and_then(|t| part.slots.get(*part.tri_slot.get(t as usize)? as usize));
            let Some(want) = old.or(inside) else { return 0 };
            slots.iter().position(|s| s == want).unwrap_or_else(|| {
                slots.push(want.clone());
                slots.len() - 1
            }) as u32
        })
        .collect();
    (slot, slots)
}

fn one_body(fragments: Vec<Fragment>) -> Result<Piece, String> {
    let mut volume = 0.0;
    let mut bodies: Result<Vec<Body>, NoMass> = Ok(Vec::new());
    for f in &fragments {
        let s = crate::mass::solid(&f.mesh).map_err(|e| format!("a piece of `{}` has no volume: {e:?}", f.part))?;
        volume += s.volume;
        match (&mut bodies, f.density) {
            (Ok(all), Some(rho)) => all.push(s.body(rho)),
            _ => bodies = Err(NoMass::NoDensity),
        }
    }
    let body = bodies.and_then(|all| crate::mass::together(&all).ok_or(NoMass::NoDensity));
    Ok(Piece { fragments, volume, body })
}
