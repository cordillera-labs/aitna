//! `Geo::Edges` — a solid's edges as PATH geometry.
//!
//! The reference assembles these in `realize.py` (`_raw_segments`,
//! `_assemble_polylines`, `_edges_paths`) by walking `bm.edges` — the edge list
//! of Blender's OWN faces. A cylinder cap is one n-gon there, so its rim is 48
//! edges and its interior carries none. This module reads the same list off
//! `region::merge`, which recovers exactly those faces from the triangle soup
//! (RESEARCH, "Sweep-along-`edges` and `bridge` cannot be closed by a triangle
//! soup port").
//!
//! Three consumers read it: a sweep rail, a `map` target, and a selective
//! bevel's edge selector.
//!
//! # The traversal order is NOT reproducible, and does not need to be
//!
//! `_assemble_polylines` picks `cands[0]` out of a Python `set` and iterates
//! `for ek in edges` over another one, so which maximal polyline a segment
//! lands in depends on CPython's set order. This module walks the same
//! adjacency in SORTED order instead. The assembled SET of segments is
//! identical either way; only the split into polylines and each polyline's
//! direction can differ, and every corpus consumer sweeps a `disc` profile,
//! whose tube is invariant under both.

use crate::chart::{geo_path_pieces, peel_xf, surface_chart};
use crate::curve;
use crate::geo::{Geo, Piece};
use crate::geom::{as_mat4, geom_param};
use crate::mat4::{DirLaw, Mat4, Vec3};
use crate::mesh::Mesh;
use crate::pathmath::neumaier_sum;
use crate::region::{self, Regions};
use crate::vecnorm::dist3;
use serde_json::Value;
use crate::select::CurvedFaces;
use std::collections::{HashMap, HashSet};

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(v: Vec3) -> f64 {
    crate::vecnorm::vector_norm(&mut [v[0], v[1], v[2]])
}

fn unit(v: Vec3) -> Vec3 {
    let n = norm(v);
    if n > 0.0 {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        v
    }
}

/// The reference's assembly key: a coordinate rounded to 5 decimals
/// (`realize.py::_seg_key`).
fn seg_key(p: Vec3) -> [i64; 3] {
    let r = |x: f64| libm::round(x * 1.0e5) as i64;
    [r(p[0]), r(p[1]), r(p[2])]
}

/// `realize.py::_face_host` — the solid under a face selector.
fn face_host(g: &Geo) -> Option<&Geo> {
    match g {
        Geo::SurfaceSel { host, .. } => host.as_deref(),
        Geo::Faces { child, .. } => child.as_deref(),
        other => Some(other),
    }
}

/// The `normal:` filter vector of a face selector, if it carries one.
fn sel_normal(g: &Geo) -> (Option<Vec3>, Option<i64>) {
    fn v3(v: &serde_json::Value) -> Option<Vec3> {
        let a = v.as_array()?;
        if a.len() != 3 {
            return None;
        }
        Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
    }
    match g {
        Geo::SurfaceSel { params, .. } => (params.get("normal").and_then(v3), None),
        Geo::Faces { normal, index, .. } => (v3(normal), index.as_i64()),
        _ => (None, None),
    }
}

/// The mean of a region's boundary vertices — Blender's
/// `BMFace.calc_center_median` on the n-gon the region recovers.
fn region_centre(r: &Regions, rid: usize) -> Vec3 {
    let mut c = [0.0, 0.0, 0.0];
    let mut n = 0.0;
    for lp in &r.regions[rid].loops {
        for &v in lp {
            let p = r.pos[v as usize];
            c = [c[0] + p[0], c[1] + p[1], c[2] + p[2]];
            n += 1.0;
        }
    }
    if n > 0.0 {
        [c[0] / n, c[1] / n, c[2] / n]
    } else {
        c
    }
}

/// `realize.py::_outer_face` — the ONE flat face that `planar(normal: N) on s` names, as
/// the chart of the selector does: the outermost plane along N, in the own frame of the
/// solid. The wall of a bore has facets that face the same way, and they lie further in
/// (AF-214).
fn outer_face(host: &Geo, nrm: Vec3, r: &Regions, mat: &Mat4) -> Vec<usize> {
    let pose = mat.matmul(&crate::chart::peel_xf(host).1);
    let n = pose.xform_dir(nrm, DirLaw::Covector);
    if norm(n) < 1e-9 {
        return Vec::new();
    }
    let n = unit(n);
    let along = |i: usize| dot(r.regions[i].normal, n);
    let best = (0..r.regions.len()).map(along).fold(0.0, f64::max);
    if best <= 0.966 {
        return Vec::new();
    }
    let flat: Vec<usize> = (0..r.regions.len()).filter(|&i| along(i) > best - 1e-5).collect();
    let at = |i: usize| dot(r.pos[r.regions[i].loops[0][0] as usize], n);
    let top = flat.iter().map(|&i| at(i)).fold(f64::NEG_INFINITY, f64::max);
    let size = (0..3)
        .map(|k| {
            let (lo, hi) = r.pos.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |b, p| {
                (b.0.min(p[k]), b.1.max(p[k]))
            });
            hi - lo
        })
        .fold(0.0, f64::max);
    flat.into_iter().filter(|&i| at(i) > top - 1e-5 * size).collect()
}

/// `realize.py::NO_FACE`.
const NO_FACE: &str = "E-ARG: `faces(…, normal: n)` names no face of this solid. It takes each \
     flat face whose normal is within 15° of `n`, and each curved face, as the wall of a \
     cylinder, that looks that way somewhere";

/// `realize.py::NO_EDGE`.
const NO_EDGE: &str = "E-ARG: `edges(s)` names no edge: this solid is smooth all round, as a sphere is. The \
     lines between the facets of its mesh are not edges of the shape. For a wire frame, \
     sweep along a curve that you write, for example `circle(1)`";

/// The faces of the SHAPE that a selector names, over the triangles of a [`Regions`].
struct Picked {
    /// The face of each triangle. A flat face is a region, and a curved face is one face with
    /// all its facets.
    of_tri: Vec<u32>,
    /// The faces that the selector names, in their order.
    faces: Vec<u32>,
}

/// `realize.py::_selected_faces` — the faces that a `SurfaceSel(planar)` or a `Faces` selector
/// names, on the solid `m` that `mat` poses. A `Faces` selector takes a FAMILY, in the
/// reference's canonical order ([`face_key`]). The filter takes a face of the SHAPE: a flat one
/// within 15° of the normal, and a curved one whole when it looks that way somewhere (AF-311).
fn selected_faces(sel: &Geo, m: &Mesh, r: &Regions, mat: &Mat4) -> Result<Picked, String> {
    let (nrm, index) = sel_normal(sel);
    let mut of_tri = r.of_tri.clone();
    if let (Geo::SurfaceSel { host: Some(host), .. }, Some(n)) = (sel, nrm) {
        let faces = outer_face(host, n, r, mat).into_iter().map(|i| i as u32).collect();
        return Ok(Picked { of_tri, faces });
    }
    let flat = r.regions.len() as u32;
    let curved = CurvedFaces::of(m, None);
    let on = |i: usize| curved.face_of(r.src[i] as usize).map(|c| flat + c as u32);
    // a region that holds one curved facet is a facet
    let mut facet = vec![None; r.regions.len()];
    for (i, &g) in r.of_tri.iter().enumerate() {
        facet[g as usize] = facet[g as usize].or(on(i));
    }
    for (i, f) in of_tri.iter_mut().enumerate() {
        *f = on(i).or(facet[*f as usize]).unwrap_or(*f);
    }
    let mut faces = of_tri.clone();
    let along = nrm.map(|n| mat.xform_dir(n, DirLaw::Covector)).filter(|n| norm(*n) > 1e-9);
    if let Some(n) = along.map(unit) {
        let all: Vec<usize> = (0..m.tris.len()).collect();
        let near = curved.toward(m, &all, n, libm::acos(0.966).to_degrees());
        let near: HashSet<Option<usize>> = near.into_iter().map(|i| curved.face_of(i)).collect();
        faces.retain(|&f| match r.regions.get(f as usize) {
            Some(g) => dot(g.normal, n) > 0.966,
            None => near.contains(&Some((f - flat) as usize)),
        });
        if faces.is_empty() {
            return Err(NO_FACE.into());
        }
    }
    faces.sort_unstable();
    faces.dedup();
    faces.sort_by_cached_key(|&f| face_key(r, &of_tri, f));
    if let (Some(k), false) = (index, faces.is_empty()) {
        faces = vec![faces[k.rem_euclid(faces.len() as i64) as usize]];
    }
    Ok(Picked { of_tri, faces })
}

/// The place of a face in the canonical order, to 3 decimals: the normal, the centre, and for a
/// curved face, which has no single normal, the distance from the centre to its farthest point.
/// The two walls of a tube have one centre.
fn face_key(r: &Regions, of_tri: &[u32], f: u32) -> [i64; 7] {
    let (n, c, far) = match r.regions.get(f as usize) {
        Some(g) => (g.normal, region_centre(r, f as usize), 0.0),
        None => {
            let own = r.tris.iter().zip(of_tri).filter(|(_, of)| **of == f);
            let at: std::collections::BTreeSet<u32> = own.flat_map(|(t, _)| *t).collect();
            let at: Vec<Vec3> = at.into_iter().map(|v| r.pos[v as usize]).collect();
            let c = [0, 1, 2].map(|k| at.iter().map(|p| p[k]).sum::<f64>() / at.len() as f64);
            ([0.0; 3], c, at.iter().map(|p| dist3(*p, c)).fold(0.0, f64::max))
        }
    };
    [n[0], n[1], n[2], c[0], c[1], c[2], far].map(|x| libm::round(x * 1.0e3) as i64)
}

/// The solid of the selector `sel` in the pose `mat`, as a part of its own: what made a facet
/// says which curved face it is on, and that must not depend on the part round the selector.
fn host_mesh(sel: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let Some(h) = face_host(sel) else { return Ok(None) };
    crate::select::with_part_ids(h, || crate::realize::realize_in(h, mat))
}

/// The faces that `sel` (a `Faces` node) names, as one open surface
/// (`realize.py`, the `Faces` arm). The field of the solid comes with it: a round rim of the
/// face is a smooth outline, so a slab on the face has a smooth side.
pub fn faces_mesh(sel: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let Some(m) = host_mesh(sel, mat)? else { return Ok(None) };
    let r = region::merge(&m);
    let Picked { of_tri, faces } = selected_faces(sel, &m, &r, mat)?;
    let mut out = Mesh::new();
    for &id in &faces {
        let mut own: HashMap<u32, u32> = HashMap::new();
        for (t, _) in r.tris.iter().zip(&of_tri).filter(|(_, of)| **of == id) {
            let t = t.map(|v| *own.entry(v).or_insert_with(|| out.vert(r.pos[v as usize])));
            out.face(&t);
        }
    }
    if !m.field.patches.is_empty() {
        let at = edge_normals(&m, &r);
        for (k, on) in all_face_edges(&r, &of_tri) {
            let (a, b) = (r.pos[k.0 as usize], r.pos[k.1 as usize]);
            if let Some([ta, tb]) = tangents(&at[&k], unit(sub(b, a))).filter(|_| on.iter().any(|f| faces.contains(f))) {
                out.field.push_rim(a, b, (ta, tb));
            }
        }
    }
    if faces.iter().any(|&f| f as usize >= r.regions.len()) {
        out.field.patches = m.field.patches;
    }
    Ok((!out.tris.is_empty()).then_some(out))
}

/// How many faces `sel` names: the length of `map(faces(…))`.
pub fn face_count(sel: &Geo) -> Result<usize, String> {
    let Some(m) = host_mesh(sel, &Mat4::IDENT)? else { return Ok(0) };
    Ok(selected_faces(sel, &m, &region::merge(&m), &Mat4::IDENT)?.faces.len())
}

/// `realize.py::_edge_passes`.
fn edge_passes(r: &Regions, a: u32, b: u32, regs: &[u32], by: &str, vec: Option<Vec3>) -> bool {
    let v = match vec {
        Some(v) if norm(v) > 1e-9 => unit(v),
        _ => return true,
    };
    match by {
        "direction" => {
            let d = sub(r.pos[b as usize], r.pos[a as usize]);
            norm(d) > 1e-9 && dot(unit(d), v).abs() > 0.966
        }
        "normal" => regs
            .iter()
            .any(|&g| dot(r.regions[g as usize].normal, v) > 0.966),
        _ => true,
    }
}

/// Every edge of the reference's face list: a manifold edge between two
/// DIFFERENT regions, plus an open surface's boundary edges. An edge inside one
/// region is a triangulation seam the reference does not have.
fn all_face_edges(r: &Regions, of_tri: &[u32]) -> Vec<((u32, u32), Vec<u32>)> {
    let mut by_edge: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (i, t) in r.tris.iter().enumerate() {
        let g = of_tri[i];
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let k = if a < b { (a, b) } else { (b, a) };
            by_edge.entry(k).or_default().push(g);
        }
    }
    let mut out: Vec<((u32, u32), Vec<u32>)> = by_edge
        .into_iter()
        .filter(|(_, g)| g.len() == 1 || g.iter().any(|x| *x != g[0]))
        .collect();
    for (_, g) in out.iter_mut() {
        g.sort_unstable();
        g.dedup();
    }
    out.sort_by_key(|(k, _)| *k);
    out
}

/// World-space edge segments an `Edges` node selects, before assembly — the
/// port of `realize.py::_raw_segments`.
fn raw_segments(g: &Geo, mat: &Mat4) -> Result<Vec<(Vec3, Vec3)>, String> {
    let Geo::Edges { child, by, vec, .. } = g else {
        return Err("an edge set is needed here, for example `edges(s)` or `∂ face`".into());
    };
    let child = child.as_deref();
    // the filter names a direction of the solid, and `mat` poses the solid
    let law = if by == "direction" { DirLaw::Vector } else { DirLaw::Covector };
    let vecv = vec.map(|v| mat.xform_dir(v, law));
    if by == "boundary" {
        let Some(sel) = child else { return Ok(Vec::new()) };
        let Some(m) = host_mesh(sel, mat)? else { return Ok(Vec::new()) };
        let r = region::merge(&m);
        let Picked { of_tri, faces } = selected_faces(sel, &m, &r, mat)?;
        let inset: HashSet<u32> = faces.into_iter().collect();
        // The topological boundary of the SELECTED face set: an edge with
        // exactly ONE selected face on it.
        let mut out = Vec::new();
        for (k, on) in all_face_edges(&r, &of_tri) {
            let hits = on.iter().filter(|g| inset.contains(g)).count();
            if hits == 1 {
                out.push((r.pos[k.0 as usize], r.pos[k.1 as usize]));
            }
        }
        return Ok(out);
    }
    let Some(child) = child else {
        return Ok(Vec::new());
    };
    let Some(m) = crate::realize::realize_in(child, mat)? else {
        return Ok(Vec::new());
    };
    // a needle on a seam would break the seam into parts
    let m = if m.field.patches.is_empty() { m } else { crate::bevel::flip_needles(&m).unwrap_or(m) };
    let r = region::merge(&m);
    let all = all_face_edges(&r, &r.of_tri);
    let mut pass: Vec<bool> =
        all.iter().map(|(k, regs)| edge_passes(&r, k.0, k.1, regs, by, vecv)).collect();
    if whole_edges(&m, &r, &all, &mut pass) == 0 && !all.is_empty() {
        return Err(NO_EDGE.into());
    }
    let kept = all.iter().zip(pass).filter(|(_, p)| *p);
    Ok(kept.map(|((k, _), _)| (r.pos[k.0 as usize], r.pos[k.1 as usize])).collect())
}

/// Edge → the exact normals of each of its faces, at the two ends of the edge.
type EdgeNormals = HashMap<(u32, u32), Vec<[Vec3; 2]>>;

fn edge_normals(m: &Mesh, r: &Regions) -> EdgeNormals {
    let normals = crate::shade::corner_normals(m);
    let mut out = EdgeNormals::new();
    for (t, &src) in r.tris.iter().zip(&r.src) {
        let n = normals[src as usize];
        for i in 0..3 {
            let (j, a, b) = ((i + 1) % 3, t[i], t[(i + 1) % 3]);
            let (k, ends) = if a < b { ((a, b), [n[i], n[j]]) } else { ((b, a), [n[j], n[i]]) };
            out.entry(k).or_default().push(ends);
        }
    }
    out
}

/// The exact tangents at the two ends of an edge with the direction `chord`: at each end the
/// cross product of the exact normals of the two `faces` (`realize.py::_tangents`). `None` for
/// the rim of an open surface.
fn tangents(faces: &[[Vec3; 2]], chord: Vec3) -> Option<[Vec3; 2]> {
    let [f, g] = faces[..] else { return None };
    Some([0, 1].map(|e| {
        let t = crate::shade::cross(f[e], g[e]);
        let t = if norm(t) < crate::shade::SMOOTH_SIN { chord } else { unit(t) };
        if dot(t, chord) < 0.0 { t.map(|c| -c) } else { t }
    }))
}

/// Take away each line between two facets of one smooth surface: it is no edge of the shape
/// (AF-490). Return the number of the edges that are left, before the filter.
///
/// A filter takes an edge of the SHAPE whole or not at all (AF-393). A round rim is one edge,
/// and the mesh holds it as many short segments. A few of them run along any direction in the
/// plane of the rim, and that says nothing about the rim. So a segment passes when each
/// segment of its edge passes.
///
/// Two segments that meet are one edge when the exact tangent goes on through the point: the
/// tangent is the cross product of the exact normals of the two faces ([`crate::shade`]). A
/// solid with no curved surface has no recorded normal, and each of its segments is an edge.
/// The Python twin is `realize.py::_whole_edges`.
fn whole_edges(m: &Mesh, r: &Regions, all: &[((u32, u32), Vec<u32>)], pass: &mut [bool]) -> usize {
    if m.field.patches.is_empty() {
        return all.len();
    }
    let exact = crate::shade::Reader::new(&m.field, crate::shade::scale_of(&m.pos));
    let outline: Vec<Vec<Vec3>> =
        r.regions.iter().map(|g| g.loops.iter().flatten().map(|v| r.pos[*v as usize]).collect()).collect();
    let mut left = all.len();
    let faces = edge_normals(m, r);
    // vertex -> its segments, each with the tangent that points away from the vertex
    let mut at: HashMap<u32, Vec<(usize, Vec3)>> = HashMap::new();
    for (i, (k, regs)) in all.iter().enumerate() {
        if let [a, b] = regs[..] {
            let face = |g: u32| (r.regions[g as usize].normal, &outline[g as usize][..]);
            let turn = dot(face(a).0, face(b).0);
            if turn >= libm::cos(crate::bevel::ANGLE_LIMIT)
                && exact.one_wall([k.0, k.1].map(|v| r.pos[v as usize]), face(a), face(b))
            {
                pass[i] = false;
                left -= 1;
                continue;
            }
        }
        let chord = unit(sub(r.pos[k.1 as usize], r.pos[k.0 as usize]));
        let Some([t0, t1]) = tangents(&faces[k], chord) else { continue }; // the rim of an open surface
        at.entry(k.0).or_default().push((i, t0));
        at.entry(k.1).or_default().push((i, t1.map(|c| -c)));
    }
    let mut edge: Vec<usize> = (0..all.len()).collect();
    fn root(edge: &mut [usize], mut i: usize) -> usize {
        while edge[i] != i {
            edge[i] = edge[edge[i]];
            i = edge[i];
        }
        i
    }
    for segs in at.values() {
        for (n, (i, a)) in segs.iter().enumerate() {
            for (j, b) in &segs[n + 1..] {
                if crate::shade::smooth_join(*a, b.map(|c| -c)) {
                    let (x, y) = (root(&mut edge, *i), root(&mut edge, *j));
                    edge[x.max(y)] = x.min(y);
                }
            }
        }
    }
    let mut whole = pass.to_vec();
    for (i, p) in pass.iter().enumerate() {
        whole[root(&mut edge, i)] &= *p;
    }
    for (i, p) in pass.iter_mut().enumerate() {
        *p = whole[root(&mut edge, i)];
    }
    left
}

/// Join segments that share an endpoint into maximal polylines and loops — the
/// port of `realize.py::_assemble_polylines`, walking in SORTED order (see the
/// module docs on traversal order).
fn assemble(segs: &[(Vec3, Vec3)]) -> Vec<Vec<Vec3>> {
    let mut coords: HashMap<[i64; 3], Vec3> = HashMap::new();
    let mut adj: HashMap<[i64; 3], Vec<[i64; 3]>> = HashMap::new();
    let mut edges: Vec<([i64; 3], [i64; 3])> = Vec::new();
    for (a, b) in segs {
        let (ka, kb) = (seg_key(*a), seg_key(*b));
        if ka == kb {
            continue;
        }
        coords.insert(ka, *a);
        coords.insert(kb, *b);
        let e = if ka <= kb { (ka, kb) } else { (kb, ka) };
        if !edges.contains(&e) {
            edges.push(e);
            adj.entry(ka).or_default().push(kb);
            adj.entry(kb).or_default().push(ka);
        }
    }
    for v in adj.values_mut() {
        v.sort_unstable();
    }
    edges.sort_unstable();
    let mut used: std::collections::HashSet<([i64; 3], [i64; 3])> = Default::default();
    let ord = |a: [i64; 3], b: [i64; 3]| if a <= b { (a, b) } else { (b, a) };
    let mut paths: Vec<Vec<Vec3>> = Vec::new();
    let trace = |start: [i64; 3],
                     next: [i64; 3],
                     used: &mut std::collections::HashSet<([i64; 3], [i64; 3])>|
     -> Vec<[i64; 3]> {
        let mut chain = vec![start, next];
        used.insert(ord(start, next));
        let mut cur = next;
        loop {
            let cand = adj
                .get(&cur)
                .and_then(|v| v.iter().find(|&&k| !used.contains(&ord(cur, k))).copied());
            let Some(nk) = cand else { break };
            used.insert(ord(cur, nk));
            chain.push(nk);
            cur = nk;
            if cur == start {
                break;
            }
        }
        chain
    };
    // open chains from the degree-1 ends first, then the loops and leftovers
    let mut ends: Vec<[i64; 3]> = adj
        .iter()
        .filter(|(_, v)| v.len() == 1)
        .map(|(k, _)| *k)
        .collect();
    ends.sort_unstable();
    for k in ends {
        let nbs: Vec<[i64; 3]> = adj[&k].clone();
        for nb in nbs {
            if used.contains(&ord(k, nb)) {
                continue;
            }
            let ch = trace(k, nb, &mut used);
            paths.push(ch.iter().map(|c| coords[c]).collect());
        }
    }
    for (a, b) in edges.iter().copied() {
        if used.contains(&(a, b)) {
            continue;
        }
        let ch = trace(a, b, &mut used);
        paths.push(ch.iter().map(|c| coords[c]).collect());
    }
    paths
}

/// The public assembler: an `Edges` node to world-space polylines. Handles
/// `by:"shared"` (the segments in BOTH sets) and `index` (the k-th path).
pub fn edges_paths(g: &Geo, mat: &Mat4) -> Result<Vec<Vec<Vec3>>, String> {
    if let Geo::Group { items, .. } = g {
        let each: Result<Vec<_>, _> = items.iter().map(|i| edges_paths(i, mat)).collect();
        return Ok(each?.concat());
    }
    if let Geo::Edges { span: Some(span), .. } = g {
        // the ends of an edge are named in the frame of its solid, not in a later pose
        let mut whole = g.clone();
        if let Geo::Edges { span, .. } = &mut whole {
            *span = None;
        }
        return edges_paths(&whole, &Mat4::IDENT)?
            .into_iter()
            .map(|p| Ok(part_of(p, *span)?.into_iter().map(|q| mat.xform_point(q)).collect()))
            .collect();
    }
    let Geo::Edges {
        by,
        child,
        other,
        index,
        ..
    } = g
    else {
        return Err("an edge set is needed here, for example `edges(s)` or `∂ face`".to_string());
    };
    let segs: Vec<(Vec3, Vec3)> = if by == "shared" {
        // `(∂A) ∩ (∂B)` — the reference reads `child` and `other` as edge SETS
        // in their own right, never `g` itself (`realize.py::_edges_paths`).
        let a = match child.as_deref() {
            Some(c) => raw_segments(c, mat)?,
            None => Vec::new(),
        };
        let b = match other.as_deref() {
            Some(o) => raw_segments(o, mat)?,
            None => Vec::new(),
        };
        let bset: std::collections::HashSet<([i64; 3], [i64; 3])> = b
            .iter()
            .map(|(p, q)| {
                let (kp, kq) = (seg_key(*p), seg_key(*q));
                if kp <= kq {
                    (kp, kq)
                } else {
                    (kq, kp)
                }
            })
            .collect();
        a.into_iter()
            .filter(|(p, q)| {
                let (kp, kq) = (seg_key(*p), seg_key(*q));
                bset.contains(&if kp <= kq { (kp, kq) } else { (kq, kp) })
            })
            .collect()
    } else {
        raw_segments(g, mat)?
    };
    let mut paths = assemble(&segs);
    if let Some(k) = index {
        if !paths.is_empty() {
            let n = paths.len() as i64;
            let k = ((k % n) + n) % n;
            paths = vec![paths.remove(k as usize)];
        }
    }
    Ok(paths)
}

/// The part of an open polyline between two fractions of its length. Fraction 0 is the
/// end that is first in x, then in y, then in z.
fn part_of(mut path: Vec<Vec3>, [lo, hi]: [f64; 2]) -> Result<Vec<Vec3>, String> {
    let ends = (seg_key(path[0]), seg_key(path[path.len() - 1]));
    if ends.0 == ends.1 {
        return Err("`edge @ lo..hi`: a closed rim has no start, so a range has no meaning \
                    on it. Select one open edge, `(∂ a) ∩ (∂ b)`".into());
    }
    if ends.1 < ends.0 {
        path.reverse();
    }
    let dist = |a: Vec3, b: Vec3| (0..3).map(|k| (b[k] - a[k]).powi(2)).sum::<f64>().sqrt();
    let mut at = vec![0.0];
    for k in 1..path.len() {
        at.push(at[k - 1] + dist(path[k - 1], path[k]));
    }
    let total = at[at.len() - 1];
    let (lo, hi, near) = (lo * total, hi * total, 1e-6 * total);
    let point = |s: f64| {
        let k = (1..at.len()).find(|&k| s <= at[k]).unwrap_or(at.len() - 1);
        let t = (s - at[k - 1]) / (at[k] - at[k - 1]);
        [0, 1, 2].map(|i| path[k - 1][i] + (path[k][i] - path[k - 1][i]) * t)
    };
    let mut out = vec![point(lo)];
    out.extend((0..path.len()).filter(|&k| lo + near < at[k] && at[k] < hi - near).map(|k| path[k]));
    out.push(point(hi));
    Ok(out)
}

/// Put the members of the selector `g` of a `bevel` or a `round` into `out`: edges of a
/// solid, or a `group` of them. False for another value. Ranges of one edge that overlap or
/// touch are one range, because a cut does not stop where the next one starts.
pub(crate) fn edge_set(g: &Geo, out: &mut Vec<Geo>) -> bool {
    if let Geo::Group { items, .. } = g {
        return items.iter().all(|i| edge_set(i, out));
    }
    let split = |g: &Geo| {
        let mut g = g.clone();
        let part = match &mut g {
            Geo::Edges { span, .. } => span.take(),
            _ => return None,
        };
        Some((g, part.unwrap_or([0.0, 1.0])))
    };
    let Some((mut edge, [mut lo, mut hi])) = split(g) else { return false };
    let mut whole = matches!(g, Geo::Edges { span: None, .. });
    out.retain(|e| {
        let same = split(e).filter(|(b, [a, z])| *b == edge && *a <= hi + 1e-9 && lo <= *z + 1e-9);
        let Some((_, [a, z])) = same else { return true };
        (lo, hi) = (lo.min(a), hi.max(z));
        false
    });
    whole |= lo <= 0.0 && hi >= 1.0;
    if let Geo::Edges { span, .. } = &mut edge {
        *span = (!whole).then_some([lo, hi]);
    }
    out.push(edge);
    true
}

/// The ends of the parts that a range selects, each with the point before it on the path.
/// Empty for a selector with no range.
pub fn selector_ends(g: &Geo, mat: &Mat4) -> Result<Vec<(Vec3, Vec3)>, String> {
    if let Geo::Group { items, .. } = g {
        let each: Result<Vec<_>, _> = items.iter().map(|i| selector_ends(i, mat)).collect();
        return Ok(each?.concat());
    }
    if !matches!(g, Geo::Edges { span: Some(_), .. }) {
        return Ok(Vec::new());
    }
    Ok(edges_paths(g, mat)?
        .into_iter()
        .flat_map(|p| [(p[0], p[1]), (p[p.len() - 1], p[p.len() - 2])])
        .collect())
}

/// The world-space segments a selective bevel's selector names — every
/// consecutive pair of an assembled path, exactly as
/// `realize.py::_bevel_selective` builds them.
pub fn selector_segments(g: &Geo, mat: &Mat4) -> Result<Vec<(Vec3, Vec3)>, String> {
    let mut out = Vec::new();
    for p in edges_paths(g, mat)? {
        for k in 0..p.len().saturating_sub(1) {
            out.push((p[k], p[k + 1]));
        }
    }
    Ok(out)
}

/// The edge count of a mesh's recovered face list — used by the tests and by
/// `Bridge`.
pub fn face_edge_count(m: &Mesh) -> usize {
    let r = region::merge(m);
    all_face_edges(&r, &r.of_tri).len()
}

const LENGTH_NO_EDGE: &str = "E-CAP: `length` found no edge: the two faces do not meet";
const LENGTH_UNKNOWN: &str =
    "E-CAP: `length` knows the edges of a box, and the rims of a `cyl` or a `cone`. This edge is another one, so \
     its length is not known before the solid is built. Bind the path that makes the edge, `let rim: Path = …`, \
     and use it for the solid and for `length(rim)`";

const LENGTH_RING: &str = "E-SORT: `length` is the arc length of ONE path, and the rim of an `annulus` is two circles. \
                           Measure one of them: `length(circle(r))`";

fn length_many(n: usize) -> String {
    format!(
        "E-SORT: `length` is the arc length of ONE path, and these are {n}. For one edge of a solid, name its two \
         faces: `length((∂ top) ∩ (∂ front))`"
    )
}

/// `length(geo)`: the arc length of a path, or of an edge of a solid whose form is known
/// exactly (`chart.py::path_or_edge_length`).
pub(crate) fn path_or_edge_length(geo: &Geo) -> Result<f64, String> {
    if matches!(geo, Geo::Edges { .. }) {
        return edge_length(geo);
    }
    let (base, mat) = peel_xf(geo);
    if let Geo::Prim { kind, params, .. } = base {
        if kind == "annulus" {
            return Err(LENGTH_RING.into());
        }
        if kind == "polygon" {
            let at = |p: &Value| [p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0), 0.0];
            let pts: Vec<Vec3> =
                params["pts"].as_array().into_iter().flatten().map(|p| mat.xform_point(at(p))).collect();
            return Ok(around(&pts));
        }
    }
    curve::path_length(geo_path_pieces(geo)).ok_or_else(|| LENGTH_UNKNOWN.into())
}

/// The length of the closed polyline through `pts`.
fn around(pts: &[Vec3]) -> f64 {
    neumaier_sum((0..pts.len()).map(|i| dist3(pts[i], pts[(i + 1) % pts.len()])))
}

enum Rim {
    Corners([Vec3; 4]),
    Circle(Piece, Mat4),
}

fn edge_length(e: &Geo) -> Result<f64, String> {
    let Geo::Edges { child, by, other, index, span, .. } = e else { return Err(LENGTH_UNKNOWN.into()) };
    if !matches!(by.as_str(), "boundary" | "shared") || index.is_some() {
        let n = if index.is_some() { 1 } else { edges_paths(e, &Mat4::IDENT)?.len() };
        return Err(if n == 1 { LENGTH_UNKNOWN.into() } else { length_many(n) });
    }
    let whole = if by == "boundary" {
        match rim(e, span.is_some()).ok_or(LENGTH_UNKNOWN)? {
            Rim::Corners(c) => around(&c),
            Rim::Circle(pc, mat) => curve::path_length(Some((vec![pc], mat))).ok_or(LENGTH_UNKNOWN)?,
        }
    } else {
        let one = |x: &Option<Box<Geo>>| x.as_deref().and_then(|x| rim(x, false));
        let (Some(Rim::Corners(a)), Some(Rim::Corners(b))) = (one(child), one(other)) else {
            return Err(LENGTH_UNKNOWN.into());
        };
        let near = 1e-9 * a.iter().chain(&b).flatten().fold(0.0f64, |m, c| m.max(c.abs()));
        let both: Vec<Vec3> = a.into_iter().filter(|p| b.iter().any(|q| dist3(*p, *q) <= near)).collect();
        match both[..] {
            [p, q] => dist3(p, q),
            [] | [_] => return Err(LENGTH_NO_EDGE.into()),
            _ => return Err(LENGTH_UNKNOWN.into()),
        }
    };
    Ok(span.map_or(whole, |[from, to]| whole * (to - from).abs()))
}

/// The rim of a flat face of a box, a `cyl` or a `cone`. `None` for each other face, and for a
/// part of an edge unless `part`.
fn rim(e: &Geo, part: bool) -> Option<Rim> {
    let Geo::Edges { child: Some(sel), by, index: None, span, .. } = e else { return None };
    let Geo::SurfaceSel { kind, host: Some(host), params } = &**sel else { return None };
    if by != "boundary" || kind != "planar" || (span.is_some() && !part) {
        return None;
    }
    let (mut base, mut mat) = (&**host, Mat4::IDENT);
    while let Geo::Xf { mat: m, child: Some(c), .. } = base {
        (base, mat) = (c, mat.matmul(&as_mat4(m)));
    }
    let Geo::Prim { kind, params: q, .. } = base else { return None };
    if kind == "box" {
        let ch = surface_chart(sel);
        return ch.charted.then(|| {
            Rim::Corners([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(u, v)| ch.sample(u, v).0))
        });
    }
    let n = match params.get("normal").filter(|n| !n.is_null()) {
        Some(n) => unit(std::array::from_fn(|k| n[k].as_f64().unwrap_or(0.0))),
        None => [0.0, 0.0, 1.0],
    };
    let r = match kind.as_str() {
        "cyl" => "r",
        "cone" if n[2] > 0.0 => "r1",
        "cone" => "r0",
        _ => return None,
    };
    if n[0].abs() > 1e-6 || n[1].abs() > 1e-6 {
        return None;
    }
    let z = 0.5 * geom_param(q, "h", 0.0) * if n[2] > 0.0 { 1.0 } else { -1.0 };
    let circle = Piece::Arc {
        center: [0.0, 0.0, z],
        radius: geom_param(q, r, 0.0),
        a0: 0.0,
        a1: 2.0 * std::f64::consts::PI,
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    Some(Rim::Circle(circle, mat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_cone};

    #[test]
    fn a_box_reports_twelve_edges_in_one_or_more_loops() {
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        assert_eq!(face_edge_count(&m), 12);
        let r = region::merge(&m);
        let segs: Vec<(Vec3, Vec3)> = all_face_edges(&r, &r.of_tri)
            .into_iter()
            .map(|(k, _)| (r.pos[k.0 as usize], r.pos[k.1 as usize]))
            .collect();
        let paths = assemble(&segs);
        let total: usize = paths.iter().map(|p| p.len() - 1).sum();
        assert_eq!(total, 12, "every edge lands in exactly one polyline");
    }

    #[test]
    fn a_cylinder_reports_its_rim_and_its_verticals() {
        let seg = 16;
        let m = bm_cone(1.0, 1.0, 2.0, seg);
        assert_eq!(face_edge_count(&m), 3 * seg);
    }
}
