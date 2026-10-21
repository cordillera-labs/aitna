//! Coplanar-region merge — the planar FACES of a triangle soup.
//!
//! The reference realizer builds `bmesh` faces of any arity: a cylinder cap is
//! ONE n-gon there, and Blender's `_clean_coincident` dissolves the coplanar
//! seams a boolean leaves, so a reference mesh's face set is its set of maximal
//! coplanar regions. This module emits TRIANGLES ONLY (`realize.rs`), so three
//! constructs that read the reference's face or edge list have no ground to
//! stand on until the regions come back:
//!
//! * `Bevel` — a "face edge" is a REGION boundary edge, and the angle limit
//!   compares REGION planes. A triangle-internal seam of a flat face carries a
//!   zero dihedral, so it never reaches the limit; but the bevel CONSTRUCTION
//!   insets each face polygon, which needs the polygon.
//! * `Sweep` along an `Edges` rail — `_raw_segments` walks `bm.edges`.
//! * `Bridge` — `_usable_in` picks the n-gon caps (`> 4` verts).
//!
//! # The predicate
//!
//! A REGION is a maximal edge-connected set of triangles that lie in ONE plane.
//! Membership is decided against a FIXED seed plane, never pairwise:
//!
//! * the seed is the largest-area unassigned triangle, so the seed plane is the
//!   best-conditioned one available and a sliver never mints a plane;
//! * a neighbour joins when all THREE of its vertices lie within
//!   `PLANE_TOL * diag` of the seed plane AND its own normal agrees in sign
//!   with the seed normal (`dot > 0`).
//!
//! Pairwise growth would CHAIN: on a fine curved surface each neighbour is
//! nearly coplanar with the last, so a sphere would merge into one region. A
//! fixed seed plane cannot chain, whatever the surface curvature.
//!
//! `PLANE_TOL` is `1e-6`, relative to the mesh's AABB diagonal. The floor under
//! it is the kernel's f32 coordinate quantization (`csg::quantize`, ~6e-8
//! relative), so 1e-6 clears the noise by ~16x. The ceiling over it is the
//! coarsest curved facet the corpus builds: a `seg = 48` lathe turns 7.5° per
//! facet, which puts a neighbouring facet's far vertex ~1e-1 · diag off the
//! plane — five orders above the tolerance. There is no third scale between
//! them, so the number is not a tuned one.
//!
//! # What a region is NOT
//!
//! It is not "whatever face the reference happens to hold". A relief plate's
//! flat area is many quads in Blender and ONE region here; a UV sphere's quads
//! are non-planar in Blender and two triangles each here. Neither case reaches
//! a consumer above: the relief plate carries no bevel and no `edges` read, and
//! a sphere's facet angle is under every angle limit. Where the reference's
//! faces ARE planar — every prim face, every boolean result after
//! `_clean_coincident` — the two agree.

use crate::mat4::Vec3;
use crate::realize::Mesh;
use std::collections::HashMap;

/// Plane tolerance, relative to the mesh AABB diagonal. See the module docs.
pub const PLANE_TOL: f64 = 1.0e-6;

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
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

/// One maximal coplanar face.
#[derive(Clone, Debug)]
pub struct Region {
    /// Indices into [`Regions::tris`].
    pub tris: Vec<u32>,
    /// Unit plane normal, pointing out of the solid (the triangles' own side).
    pub normal: Vec3,
    /// Plane offset: the plane is `normal · x = d`.
    pub d: f64,
    /// Boundary loops, as welded vertex indices. Each loop runs so the region's
    /// interior is on the LEFT seen from `+normal` — the winding the triangles
    /// already carry.
    pub loops: Vec<Vec<u32>>,
}

impl Region {
    /// The count of distinct boundary vertices — the arity the reference's
    /// n-gon would report.
    pub fn boundary_verts(&self) -> usize {
        self.loops.iter().map(|l| l.len()).sum()
    }

    /// Signed area of the region, from its boundary loops in the plane.
    pub fn area(&self, pos: &[Vec3]) -> f64 {
        let mut a = 0.0;
        for l in &self.loops {
            for k in 0..l.len() {
                let p = pos[l[k] as usize];
                let q = pos[l[(k + 1) % l.len()] as usize];
                a += dot(self.normal, cross(p, q));
            }
        }
        a / 2.0
    }
}

/// One manifold edge between two DIFFERENT regions — a face edge of the
/// reference's mesh.
#[derive(Clone, Copy, Debug)]
pub struct FaceEdge {
    /// Tail vertex, in the traversal direction of region `r0`.
    pub a: u32,
    /// Head vertex.
    pub b: u32,
    /// The region that traverses `a → b`.
    pub r0: u32,
    /// The region that traverses `b → a`.
    pub r1: u32,
    /// Angle between the two region normals, in radians — Blender's
    /// `angle_limit` reads exactly this (0 = flat).
    pub angle: f64,
    /// True when the solid's material is on the inside of the dihedral.
    pub convex: bool,
}

/// A welded, region-decomposed mesh.
#[derive(Clone, Debug)]
pub struct Regions {
    /// Welded vertex positions.
    pub pos: Vec<Vec3>,
    /// Welded triangles.
    pub tris: Vec<[u32; 3]>,
    /// The SOURCE triangle index in the input [`Mesh`] of each welded triangle.
    /// The weld drops a triangle that collapses, so this is not the identity;
    /// it is the map a provenance-carrying consumer reads
    /// (`bevel`, `bridge`, `crate::select`).
    pub src: Vec<u32>,
    /// Region index per triangle.
    pub of_tri: Vec<u32>,
    /// The regions, in seed order (largest-area seed first).
    pub regions: Vec<Region>,
}

/// Weld a triangle soup by EXACT coordinate bits.
///
/// Every mesh that reaches this module is already index-shared at its shared
/// vertices — the prim builders create each vertex once, and the kernel welds
/// its own output — so an exact key is enough and adds no tolerance of its own.
/// `-0.0` folds onto `0.0`, because the two are the same point and differ in
/// their bits.
fn weld_exact(m: &Mesh) -> (Vec<Vec3>, Vec<[u32; 3]>, Vec<u32>) {
    let mut map: HashMap<[u64; 3], u32> = HashMap::new();
    let mut pos: Vec<Vec3> = Vec::new();
    let mut remap: Vec<u32> = Vec::with_capacity(m.pos.len());
    for p in &m.pos {
        let z = |x: f64| if x == 0.0 { 0.0 } else { x };
        let q = [z(p[0]), z(p[1]), z(p[2])];
        let key = [q[0].to_bits(), q[1].to_bits(), q[2].to_bits()];
        let idx = *map.entry(key).or_insert_with(|| {
            pos.push(q);
            (pos.len() - 1) as u32
        });
        remap.push(idx);
    }
    let mut tris = Vec::with_capacity(m.tris.len());
    let mut src = Vec::with_capacity(m.tris.len());
    for (i, t) in m.tris.iter().enumerate() {
        let (a, b, c) = (
            remap[t[0] as usize],
            remap[t[1] as usize],
            remap[t[2] as usize],
        );
        if a != b && b != c && c != a {
            tris.push([a, b, c]);
            src.push(i as u32);
        }
    }
    (pos, tris, src)
}

fn tri_area_normal(pos: &[Vec3], t: [u32; 3]) -> Vec3 {
    let a = pos[t[0] as usize];
    let b = pos[t[1] as usize];
    let c = pos[t[2] as usize];
    let n = cross(sub(b, a), sub(c, a));
    [n[0] / 2.0, n[1] / 2.0, n[2] / 2.0]
}

/// Decompose a mesh into maximal coplanar regions. See the module docs for the
/// predicate.
pub fn merge(m: &Mesh) -> Regions {
    let (pos, tris, src) = weld_exact(m);
    let n = tris.len();

    // scale: the AABB diagonal, the same "part's own scale" the ε gate uses.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = if pos.is_empty() {
        1.0
    } else {
        norm(sub(hi, lo)).max(1.0e-12)
    };
    let tol = PLANE_TOL * diag;

    // triangle adjacency across shared undirected edges.
    let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            by_edge.entry(key).or_default().push(i);
        }
    }

    // seeds: largest area first, ties by triangle index — deterministic.
    let areas: Vec<f64> = tris
        .iter()
        .map(|&t| norm(tri_area_normal(&pos, t)))
        .collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| {
        areas[j]
            .partial_cmp(&areas[i])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(i.cmp(&j))
    });

    let mut of_tri = vec![u32::MAX; n];
    let mut regions: Vec<Region> = Vec::new();
    for &seed in &order {
        if of_tri[seed] != u32::MAX {
            continue;
        }
        let sn = unit(tri_area_normal(&pos, tris[seed]));
        let sd = dot(sn, pos[tris[seed][0] as usize]);
        let rid = regions.len() as u32;
        of_tri[seed] = rid;
        let mut members = vec![seed];
        let mut stack = vec![seed];
        while let Some(i) = stack.pop() {
            let t = tris[i];
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let key = if a < b { (a, b) } else { (b, a) };
                for &j in by_edge.get(&key).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if of_tri[j] != u32::MAX {
                        continue;
                    }
                    let u = tris[j];
                    let on_plane = u
                        .iter()
                        .all(|&v| (dot(sn, pos[v as usize]) - sd).abs() <= tol);
                    if !on_plane || dot(tri_area_normal(&pos, u), sn) <= 0.0 {
                        continue;
                    }
                    of_tri[j] = rid;
                    members.push(j);
                    stack.push(j);
                }
            }
        }
        members.sort_unstable();
        // Refit the plane over the whole region, area-weighted: the seed plane
        // decided MEMBERSHIP, the refit reports the region's own best plane.
        let mut an = [0.0, 0.0, 0.0];
        for &i in &members {
            let a = tri_area_normal(&pos, tris[i]);
            an = [an[0] + a[0], an[1] + a[1], an[2] + a[2]];
        }
        let normal = if norm(an) > 0.0 { unit(an) } else { sn };
        let mut wsum = 0.0;
        let mut dsum = 0.0;
        for &i in &members {
            let w = areas[i];
            let c = tris[i].iter().fold([0.0; 3], |acc: Vec3, &v| {
                let p = pos[v as usize];
                [
                    acc[0] + p[0] / 3.0,
                    acc[1] + p[1] / 3.0,
                    acc[2] + p[2] / 3.0,
                ]
            });
            wsum += w;
            dsum += w * dot(normal, c);
        }
        let d = if wsum > 0.0 { dsum / wsum } else { sd };
        regions.push(Region {
            tris: members.iter().map(|&i| i as u32).collect(),
            normal,
            d,
            loops: Vec::new(),
        });
    }

    let mut out = Regions {
        pos,
        tris,
        src,
        of_tri,
        regions,
    };
    out.build_loops();
    out
}

impl Regions {
    /// The provenance id of welded triangle `i`, read off the mesh this
    /// decomposition came from.
    pub fn prov_of(&self, m: &Mesh, i: usize) -> u32 {
        m.prov_of(self.src[i] as usize)
    }

    /// The DOMINANT provenance id of one region — the id most of its triangles
    /// carry, by triangle count, with the SMALLEST id winning a tie.
    ///
    /// A region is one maximal coplanar face, and a face is normally the work
    /// of ONE node, so this reads a single id. It is a vote only where two
    /// nodes contribute coplanar triangles to one face; the consumer is the
    /// bevel repair path, which replaces a region's triangles with a fresh
    /// triangulation and therefore has no per-triangle source to carry.
    pub fn dominant_prov(&self, m: &Mesh, rid: usize) -> u32 {
        if m.prov.is_empty() {
            return crate::realize::PROV_UNSET;
        }
        let mut count: HashMap<u32, usize> = HashMap::new();
        for &ti in &self.regions[rid].tris {
            *count.entry(self.prov_of(m, ti as usize)).or_insert(0) += 1;
        }
        count
            .into_iter()
            .max_by_key(|&(id, n)| (n, std::cmp::Reverse(id)))
            .map(|(id, _)| id)
            .unwrap_or(crate::realize::PROV_UNSET)
    }

    /// The source triangle (an index into `m`) of the first triangle of region
    /// `rid` that carries the region's [`Regions::dominant_prov`] id. A rebuilt
    /// face copies its provenance id AND its texture map from this triangle.
    /// `None` for a region with no triangle.
    pub fn dominant_src(&self, m: &Mesh, rid: usize) -> Option<usize> {
        let dom = self.dominant_prov(m, rid);
        self.regions[rid]
            .tris
            .iter()
            .map(|&ti| self.src[ti as usize] as usize)
            .find(|&s| m.prov_of(s) == dom)
    }

    /// Chain each region's boundary directed edges into cycles.
    ///
    /// A directed edge `a → b` of a member triangle is INTERIOR to the region
    /// when `b → a` also belongs to the region; otherwise it is on the
    /// boundary, already oriented with the region's interior on its left. A
    /// pinch vertex has more than one outgoing boundary edge; the walk takes
    /// the LOWEST head index there, which is arbitrary but fixed.
    fn build_loops(&mut self) {
        let mut owner: Vec<Vec<(u32, u32)>> = vec![Vec::new(); self.regions.len()];
        let mut dir: HashMap<(u32, u32), u32> = HashMap::new();
        for (i, t) in self.tris.iter().enumerate() {
            let r = self.of_tri[i];
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                dir.insert((a, b), r);
                owner[r as usize].push((a, b));
            }
        }
        for (rid, reg) in self.regions.iter_mut().enumerate() {
            let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
            for &(a, b) in &owner[rid] {
                if dir.get(&(b, a)).copied() == Some(rid as u32) {
                    continue; // interior seam
                }
                next.entry(a).or_default().push(b);
            }
            for v in next.values_mut() {
                v.sort_unstable();
            }
            let mut starts: Vec<u32> = next.keys().copied().collect();
            starts.sort_unstable();
            for s in starts {
                while next.get(&s).map(|v| !v.is_empty()).unwrap_or(false) {
                    let mut lp = vec![s];
                    let mut cur = s;
                    loop {
                        let nxt = match next.get_mut(&cur) {
                            Some(v) if !v.is_empty() => v.remove(0),
                            _ => break,
                        };
                        if nxt == s {
                            break;
                        }
                        lp.push(nxt);
                        cur = nxt;
                    }
                    if lp.len() >= 3 {
                        reg.loops.push(lp);
                    }
                }
            }
        }
    }

    /// The face edges — every manifold edge whose two triangles belong to
    /// DIFFERENT regions, with the angle and the convexity the bevel reads.
    ///
    /// The result is sorted by `(a, b)`, so a consumer's order never depends on
    /// a hash iteration.
    pub fn face_edges(&self) -> Vec<FaceEdge> {
        let mut dir: HashMap<(u32, u32), u32> = HashMap::new();
        for (i, t) in self.tris.iter().enumerate() {
            let r = self.of_tri[i];
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                dir.insert((a, b), r);
            }
        }
        let mut out: Vec<FaceEdge> = Vec::new();
        for (&(a, b), &r0) in dir.iter() {
            if a > b {
                continue; // each undirected edge once, from its lower end
            }
            let r1 = match dir.get(&(b, a)) {
                Some(&r) => r,
                None => continue, // a boundary edge of an open surface
            };
            if r0 == r1 {
                continue;
            }
            let n0 = self.regions[r0 as usize].normal;
            let n1 = self.regions[r1 as usize].normal;
            let c = dot(n0, n1).clamp(-1.0, 1.0);
            let t = sub(self.pos[b as usize], self.pos[a as usize]);
            out.push(FaceEdge {
                a,
                b,
                r0,
                r1,
                angle: libm::acos(c),
                convex: dot(cross(n0, n1), t) > 0.0,
            });
        }
        out.sort_by_key(|e| (e.a, e.b));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_cone, bm_sphere};

    #[test]
    fn box_merges_to_six_quads() {
        let r = merge(&bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]));
        assert_eq!(r.pos.len(), 8);
        assert_eq!(r.regions.len(), 6);
        for reg in &r.regions {
            assert_eq!(reg.tris.len(), 2);
            assert_eq!(reg.loops.len(), 1);
            assert_eq!(reg.loops[0].len(), 4, "a box face is a quad");
            assert!((reg.area(&r.pos) - 4.0).abs() < 1e-12);
        }
        let fe = r.face_edges();
        assert_eq!(fe.len(), 12, "a box has twelve face edges");
        for e in &fe {
            assert!((e.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
            assert!(e.convex);
        }
    }

    #[test]
    fn cylinder_keeps_its_caps_as_n_gons() {
        let seg = 16;
        let r = merge(&bm_cone(1.0, 1.0, 2.0, seg));
        // two caps + `seg` side quads
        assert_eq!(r.regions.len(), seg + 2);
        let caps: Vec<&Region> = r
            .regions
            .iter()
            .filter(|g| g.loops[0].len() == seg)
            .collect();
        assert_eq!(caps.len(), 2);
        let fe = r.face_edges();
        // 2 * seg rim edges at 90 degrees, plus `seg` vertical edges at 2pi/seg
        assert_eq!(fe.len(), 3 * seg);
        let rim = fe
            .iter()
            .filter(|e| (e.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9)
            .count();
        assert_eq!(rim, 2 * seg);
        let side = fe
            .iter()
            .filter(|e| (e.angle - 2.0 * std::f64::consts::PI / seg as f64).abs() < 1e-9)
            .count();
        assert_eq!(side, seg);
        assert!(fe.iter().all(|e| e.convex));
    }

    #[test]
    fn a_sphere_never_chains_into_one_region() {
        let m = bm_sphere(1.0);
        let r = merge(&m);
        // A fixed seed plane cannot chain across a curved surface, whatever the
        // facet angle: the sphere comes back as its own facets, never as one
        // region. A UV-sphere quad IS planar (its two latitude chords are
        // parallel), so each quad merges back to one region and each polar
        // triangle stays alone — which is exactly the reference's face set.
        let u = 32;
        let v = 16;
        assert_eq!(r.tris.len(), 2 * u + (v - 2) * u * 2);
        assert_eq!(r.regions.len(), 2 * u + (v - 2) * u);
        assert!(r.regions.iter().all(|g| g.loops.len() == 1));
    }

    #[test]
    fn a_concave_edge_reports_concave() {
        // an L: a unit box with a quarter notch, built by hand so the test does
        // not depend on the CSG kernel.
        let mut m = Mesh::new();
        // prism cross-section in XY (an L), extruded in Z from 0 to 1.
        let poly: [[f64; 2]; 6] = [
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ];
        let bot: Vec<u32> = poly.iter().map(|p| m.vert([p[0], p[1], 0.0])).collect();
        let top: Vec<u32> = poly.iter().map(|p| m.vert([p[0], p[1], 1.0])).collect();
        let mut b = bot.clone();
        b.reverse();
        m.face(&b);
        m.face(&top);
        for k in 0..poly.len() {
            let k1 = (k + 1) % poly.len();
            m.face(&[bot[k], bot[k1], top[k1], top[k]]);
        }
        m.recalc_normals();
        let r = merge(&m);
        assert_eq!(r.regions.len(), 8, "two L caps plus six walls");
        let fe = r.face_edges();
        let concave: Vec<&FaceEdge> = fe.iter().filter(|e| !e.convex).collect();
        assert_eq!(concave.len(), 1, "the notch's inner edge is the only one");
        let e = concave[0];
        let p = r.pos[e.a as usize];
        let q = r.pos[e.b as usize];
        assert!((p[0] - 1.0).abs() < 1e-12 && (p[1] - 1.0).abs() < 1e-12);
        assert!((q[0] - 1.0).abs() < 1e-12 && (q[1] - 1.0).abs() < 1e-12);
        assert!((e.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }
}
