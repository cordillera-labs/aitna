//! The pieces of a `break` (DECISIONS, "A finish fills a solid and covers a face").
//!
//! `break [a, b] with: fracture(…)` gives one set of cells, from the box of all its parts
//! together. A piece is all that lies in one cell, of all the parts: one rigid body. An old face
//! keeps its material. A face that the break makes shows the material that fills the part.
//!
//! The parts of a break have one owner in the rig, so their `geo` values are in one frame. The
//! cells come from that frame, and a pose does not change the cracks.

use std::path::Path;

use serde_json::json;

use crate::finish::{apply_finishes, PartIn, PartMaterials};
use crate::geo::Geo;
use crate::ir::{AssetIR, PartNode};
use crate::mass::{Body, NoMass};
use crate::mat4::{Mat4, Vec3};
use crate::realize::{Mesh, PROV_UNSET};
use crate::select::PROV_BAND;

/// What one cell holds of one part (of one copy, when the part is an array).
#[derive(Clone, Debug)]
pub struct Fragment {
    pub part: String,
    /// In the frame of the part, before a joint moves it.
    pub mesh: Mesh,
    /// For each triangle, the triangle of the whole part that it is cut from. `None`: the break
    /// made it.
    pub source: Vec<Option<u32>>,
    /// The look, as that of a part.
    pub mats: PartMaterials,
}

/// One rigid body.
#[derive(Clone, Debug)]
pub struct Piece {
    pub fragments: Vec<Fragment>,
    /// The place of the frame of the parts in the asset, at rest.
    pub place: Mat4,
    /// The volume and its centre, in the frame of the parts.
    pub volume: f64,
    pub centre: Vec3,
    /// In the frame of the parts.
    pub body: Result<Body, NoMass>,
}

impl Piece {
    /// The mass properties in the frame of the asset, at rest.
    pub fn at_rest(&self) -> Result<Body, NoMass> {
        if self.place == Mat4::IDENT {
            return self.body;
        }
        let moved = self.fragments.iter().map(|f| {
            let mut mesh = f.mesh.clone();
            mesh.transform(&self.place);
            Ok(crate::mass::solid(&mesh).map_err(NoMass::NoVolume)?.body(f.density().ok_or(NoMass::NoDensity)?))
        });
        crate::mass::together(&moved.collect::<Result<Vec<_>, _>>()?).ok_or(NoMass::NoDensity)
    }
}

impl Fragment {
    pub fn density(&self) -> Option<f64> {
        self.mats.density.first().copied().flatten()
    }
}

#[derive(Clone, Debug)]
pub struct Broken {
    pub parts: Vec<String>,
    pub pieces: Result<Vec<Piece>, String>,
}

impl Broken {
    /// An entry of `breaks` of `aitna review --json`.
    pub fn to_json(&self) -> serde_json::Value {
        // the names of the mesh, as in the rest of the review
        let names = |ids: &[String]| ids.iter().map(|p| p.replace("::", "__")).collect::<Vec<_>>();
        let pieces = match &self.pieces {
            Err(why) => return json!({ "parts": names(&self.parts), "why": why }),
            Ok(p) => p,
        };
        let one = |p: &Piece| {
            let mut parts: Vec<String> = p.fragments.iter().map(|f| f.part.clone()).collect();
            parts.dedup();
            let mut v = json!({ "parts": names(&parts), "volume": p.volume });
            match &p.at_rest() {
                Ok(b) => {
                    v["mass"] = b.mass.into();
                    v["centre"] = json!(b.centre);
                    v["inertia"] = json!(b.inertia);
                }
                Err(_) => v["why"] = "the material that fills it has no `density:`".into(),
            }
            v
        };
        json!({ "parts": names(&self.parts), "pieces": pieces.iter().map(one).collect::<Vec<_>>() })
    }
}

/// A closed solid that the kernel can cut: one copy of a part, or the whole part.
struct Whole {
    shells: Vec<Shell>,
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
    // All the parts that break get their look together, because the names of the slots are
    // unique in one call.
    let breaks = |id: &String| ir.breaks.iter().any(|b| b.parts.contains(id));
    let meshes: Vec<(&PartNode, Result<Mesh, String>)> =
        ir.parts.iter().filter(|p| breaks(&p.id)).map(|p| (p, solid_mesh(&p.geo))).collect();
    let solids: Vec<(&PartNode, String, &Mesh)> = meshes
        .iter()
        .filter_map(|(p, m)| Some((*p, p.id.replace("::", "__"), m.as_ref().ok()?)))
        .collect();
    let ins: Vec<PartIn<'_>> = solids.iter().map(|(p, name, mesh)| PartIn { name, geo: &p.geo, mesh }).collect();
    let looks = apply_finishes(&ins, &ir.finishes, base_dir);
    let solids: Vec<Solid<'_>> = (solids.iter().zip(&looks))
        .map(|((p, _, mesh), look)| Solid { id: &p.id, mesh, look })
        .collect();
    ir.breaks
        .iter()
        .map(|b| {
            let failed = meshes.iter().find_map(|(p, m)| {
                let why = m.as_ref().err().filter(|_| b.parts.contains(&p.id))?;
                Some(format!("part `{}` does not break: {why}", p.id))
            });
            let mine: Vec<&Solid<'_>> = solids.iter().filter(|s| b.parts.contains(s.id)).collect();
            let place = b.parts.first().and_then(|p| worlds.get(p)).cloned().unwrap_or(Mat4::IDENT);
            Broken { parts: b.parts.clone(), pieces: failed.map_or_else(|| pieces(&mine, &b.with, &place), Err) }
        })
        .collect()
}

/// A part that breaks.
struct Solid<'a> {
    id: &'a String,
    mesh: &'a Mesh,
    look: &'a PartMaterials,
}

fn pieces(parts: &[&Solid<'_>], cracks: &serde_json::Value, place: &Mat4) -> Result<Vec<Piece>, String> {
    let cracks: Geo = serde_json::from_value(cracks.clone()).map_err(|e| e.to_string())?;
    let wholes: Vec<Whole> = parts.iter().enumerate().flat_map(|(i, p)| copies(i, p.mesh)).collect();
    let boxes = parts.iter().filter_map(|p| crate::realize::mesh_bbox(p.mesh));
    let Some((lo, hi)) = boxes.reduce(|(a, b), (c, d)| {
        (std::array::from_fn(|k| a[k].min(c[k])), std::array::from_fn(|k| b[k].max(d[k])))
    }) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for cell in crate::realize::fracture_cells(lo, hi, &cracks)? {
        let mut fragments = Vec::new();
        let faces = planes(&cell);
        for w in &wholes {
            // The kernel gets the shells that a crack can cut, or that lie in the cell. Most lie on
            // one side of each crack, and then no cut is necessary.
            let near: Vec<(&Shell, Side)> = w.shells.iter().map(|s| (s, side(&faces, &s.points)))
                .filter(|(_, side)| *side != Side::Out)
                .collect();
            let cut = if near.is_empty() {
                None
            } else {
                let of: Vec<u32> = near.iter().flat_map(|(s, _)| s.tris.iter().copied()).collect();
                let solid = part_of(&w.mesh, &of);
                if near.iter().all(|(_, side)| *side == Side::In) {
                    Some(solid)
                } else {
                    crate::csg::boolean(&solid, &cell, "intersect")
                        .map_err(|why| format!("part `{}` does not break: {why}", parts[w.part].id))?
                }
            };
            if let Some(mesh) = cut {
                fragments.push(fragment(parts[w.part], w, mesh));
            }
        }
        if !fragments.is_empty() {
            out.push(one_body(fragments, place)?);
        }
    }
    Ok(out)
}

/// A part of a solid that touches no other part of it: its triangles, and their corners.
struct Shell {
    tris: Vec<u32>,
    points: Vec<[f64; 3]>,
}

/// The shells of `mesh`. Two shells whose boxes meet are one here, because one can be a hollow
/// in the other.
fn shells(mesh: &Mesh) -> Vec<Shell> {
    let mut at = std::collections::HashMap::<[u64; 3], usize>::new();
    let mut up: Vec<usize> = Vec::new();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let corner = |t: &[u32; 3]| t.map(|i| mesh.pos[i as usize]);
    let mut first = Vec::with_capacity(mesh.tris.len());
    for t in &mesh.tris {
        let ids = corner(t).map(|p| {
            *at.entry(p.map(|x| (x + 0.0).to_bits())).or_insert_with(|| {
                up.push(up.len());
                up.len() - 1
            })
        });
        let [a, b, c] = ids.map(|i| root(&mut up, i));
        up[b] = a;
        let c = root(&mut up, c);
        up[c] = root(&mut up, a);
        first.push(ids[0]);
    }
    let mut by_root = std::collections::BTreeMap::<usize, Vec<u32>>::new();
    for (t, i) in first.iter().enumerate() {
        by_root.entry(root(&mut up, *i)).or_default().push(t as u32);
    }
    type Boxed = ([f64; 3], [f64; 3], Vec<u32>);
    let mut out: Vec<Boxed> = Vec::new();
    for tris in by_root.into_values() {
        let mut new: Boxed = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], tris);
        for p in new.2.iter().flat_map(|&t| corner(&mesh.tris[t as usize])) {
            new.0 = std::array::from_fn(|k| new.0[k].min(p[k]));
            new.1 = std::array::from_fn(|k| new.1[k].max(p[k]));
        }
        // a larger box can meet a box that the smaller one did not
        while let Some(i) = out.iter().position(|b| (0..3).all(|k| b.0[k] <= new.1[k] && new.0[k] <= b.1[k])) {
            let old = out.swap_remove(i);
            new.0 = std::array::from_fn(|k| new.0[k].min(old.0[k]));
            new.1 = std::array::from_fn(|k| new.1[k].max(old.1[k]));
            new.2.extend(old.2);
        }
        out.push(new);
    }
    out.into_iter()
        .map(|(_, _, tris)| {
            let points = tris.iter().flat_map(|&t| corner(&mesh.tris[t as usize])).collect();
            Shell { tris, points }
        })
        .collect()
}

/// The triangles `of` of a mesh, in the order of the mesh, with no other corner.
fn part_of(mesh: &Mesh, of: &[u32]) -> Mesh {
    let mut of = of.to_vec();
    of.sort_unstable();
    let mut new = vec![u32::MAX; mesh.pos.len()];
    let mut out = Mesh { field: mesh.field.clone(), ..Mesh::default() };
    for &t in &of {
        out.tris.push(mesh.tris[t as usize].map(|i| {
            let at = &mut new[i as usize];
            if *at == u32::MAX {
                *at = out.pos.len() as u32;
                out.pos.push(mesh.pos[i as usize]);
            }
            *at
        }));
    }
    out.set_prov(of.iter().map(|&t| mesh.prov_of(t as usize)).collect());
    if mesh.is_kernel_output() {
        out.mark_kernel_output(); // the kernel takes its own output back (`csg::to_kernel`)
    }
    out
}

/// Where a solid lies, against a convex cell.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    In,
    Out,
    Across,
}

/// The planes of a convex cell: the outward unit normal, and the distance from the origin.
fn planes(cell: &Mesh) -> Vec<([f64; 3], f64)> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut out: Vec<([f64; 3], f64)> = Vec::new();
    for t in &cell.tris {
        let [a, b, c] = t.map(|i| cell.pos[i as usize]);
        let (u, v): ([f64; 3], [f64; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = dot(n, n).sqrt();
        if len > 0.0 {
            let n = n.map(|x| x / len);
            if !out.iter().any(|(m, _)| dot(*m, n) > 1.0 - 1e-12) {
                out.push((n, dot(n, a)));
            }
        }
    }
    out
}

/// `points` against the cell with these planes. A solid that is nearer to a plane than the noise
/// of a coordinate counts as `Across`, so the kernel decides it.
fn side(planes: &[([f64; 3], f64)], points: &[[f64; 3]]) -> Side {
    let mut all_in = true;
    for (n, d) in planes {
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in points {
            let x = n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d;
            (low, high) = (low.min(x), high.max(x));
        }
        let noise = 1e-9 * (1.0 + d.abs());
        if low > noise {
            return Side::Out;
        }
        all_in &= high < -noise;
    }
    if all_in { Side::In } else { Side::Across }
}

/// What the cut `mesh` of `w` takes from the part: the look and the texture space.
fn fragment(part: &Solid<'_>, w: &Whole, mut mesh: Mesh) -> Fragment {
    // `Whole::mesh` has the number of a triangle as its provenance
    let source: Vec<Option<u32>> = (0..mesh.tris.len())
        .map(|t| mesh.prov_of(t).checked_sub(PROV_BAND).and_then(|i| w.of.get(i as usize)).copied())
        .collect();
    mesh.set_prov(source.iter().map(|s| s.map_or(PROV_UNSET, |t| part.mesh.prov_of(t as usize))).collect());
    if !part.mesh.tex.is_empty() {
        // a new face is in the texture space of the copy that it cuts
        let inside = source.iter().copied().flatten().next().unwrap_or(w.of[0]);
        let maps: Vec<Mat4> = source.iter().map(|s| part.mesh.tex_of(s.unwrap_or(inside) as usize)).collect();
        mesh.set_tex_maps(&maps);
    }
    let look = part.look;
    let of_copy = |n: usize| w.copy % n.max(1);
    let inside = look.body.get(of_copy(look.body.len()));
    let mut mats = PartMaterials {
        density: vec![look.density.get(of_copy(look.density.len())).copied().flatten()],
        body: inside.cloned().into_iter().collect(),
        error: look.error.clone(),
        ..PartMaterials::default()
    };
    // the slot of the part behind each slot of the fragment; `None` is the inside
    let mut behind: Vec<Option<usize>> = Vec::new();
    for s in &source {
        let old = s.and_then(|t| look.tri_slot.get(t as usize)).map(|k| *k as usize).filter(|k| *k < look.slots.len());
        let want = old.map(|k| &look.slots[k]).or(inside);
        let at = mats.slots.iter().position(|have| Some(have) == want).unwrap_or_else(|| {
            mats.slots.extend(want.cloned());
            behind.push(old);
            mats.slots.len().saturating_sub(1)
        });
        mats.tri_slot.push(at as u32);
    }
    let corners = |uv: &[[f64; 2]]| cut_uv(part.mesh, &mesh, &source, uv);
    if !look.uv.is_empty() {
        mats.uv = corners(&look.uv);
    }
    for (k, old) in behind.iter().enumerate() {
        if let Some(uv) = old.and_then(|k| look.slot_uv.get(&k)) {
            mats.slot_uv.insert(k, corners(uv));
        }
    }
    Fragment { part: part.id.clone(), mesh, source, mats }
}

/// The coordinates of a chart at the corners of a cut: those of the source triangle at that point.
fn cut_uv(whole: &Mesh, cut: &Mesh, source: &[Option<u32>], uv: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(cut.tris.len() * 3);
    for (t, s) in cut.tris.iter().zip(source) {
        let Some(s) = s.map(|s| s as usize) else {
            out.extend([[0.0; 2]; 3]);
            continue;
        };
        let [a, b, c] = whole.tris[s].map(|v| whole.pos[v as usize]);
        let sub = |p: Vec3, q: Vec3| -> Vec3 { std::array::from_fn(|k| p[k] - q[k]) };
        let dot = |p: Vec3, q: Vec3| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let (e, f) = (sub(b, a), sub(c, a));
        let (ee, ef, ff) = (dot(e, e), dot(e, f), dot(f, f));
        let det = ee * ff - ef * ef;
        for v in t {
            let d = sub(cut.pos[*v as usize], a);
            let (de, df) = (dot(d, e), dot(d, f));
            let (u, w) = if det > 0.0 { ((ff * de - ef * df) / det, (ee * df - ef * de) / det) } else { (0.0, 0.0) };
            let at = |k: usize| (1.0 - u - w) * uv[3 * s][k] + u * uv[3 * s + 1][k] + w * uv[3 * s + 2][k];
            out.push([at(0), at(1)]);
        }
    }
    out
}

/// The mesh of a part that the kernel can cut. A part can be solids that only lie in one mesh and
/// cross each other (a `weld` with no `fillet:`), and a cut needs the one solid that they make.
fn solid_mesh(geo: &serde_json::Value) -> Result<Mesh, String> {
    let mesh = crate::realize::realize_value(geo)?.ok_or("it is empty")?;
    if mesh.is_kernel_output() || copies(0, &mesh).iter().all(|w| crate::csg::operand_passes_gate(&w.mesh)) {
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
        if mesh.is_kernel_output() {
            m.mark_kernel_output(); // the kernel takes its own output back (`csg::to_kernel`)
        }
        Whole { part, copy, shells: shells(&m), mesh: m, of }
    };
    let all = 0..mesh.tris.len() as u32;
    let Some(of_triangle) = mesh.copy_of_triangles() else { return vec![one(0, all.collect())] };
    let mut by_copy = std::collections::BTreeMap::<u32, Vec<u32>>::new();
    for (t, c) in all.zip(of_triangle) {
        by_copy.entry(c).or_default().push(t);
    }
    by_copy.into_iter().map(|(c, of)| one(c as usize, of)).collect()
}

fn one_body(fragments: Vec<Fragment>, place: &Mat4) -> Result<Piece, String> {
    let (mut volume, mut first) = (0.0, [0.0; 3]);
    let mut bodies: Result<Vec<Body>, NoMass> = Ok(Vec::new());
    for f in &fragments {
        let s = crate::mass::solid(&f.mesh).map_err(|e| format!("a piece of `{}` has no volume: {e:?}", f.part))?;
        volume += s.volume;
        first = std::array::from_fn(|k| first[k] + s.volume * s.centre[k]);
        match (&mut bodies, f.density()) {
            (Ok(all), Some(rho)) => all.push(s.body(rho)),
            _ => bodies = Err(NoMass::NoDensity),
        }
    }
    let body = bodies.and_then(|all| crate::mass::together(&all).ok_or(NoMass::NoDensity));
    Ok(Piece { fragments, place: place.clone(), volume, centre: first.map(|x| x / volume), body })
}
