//! The realizer — a symbolic [`Geo`](crate::geo::Geo) tree to a triangle mesh.
//!
//! This is the Rust half of the realizer port (plan
//! `agent-plans/2026-08-03-realizer-port.md`, Part 6 step 3): the PURE-MATH
//! bucket, with no CSG kernel and no mesh-modifier algorithm. It covers the
//! closed-form primitives, the affine transform, group concatenation, the
//! revolve lathe, the sweep/loft/skin/bridge stitching, and explicit
//! `MeshData`. Every other `Geo` node returns `Err`, which the
//! `aitna realize --json` contract reports as the part's `error` and
//! `grammar_freeze/mesh_equiv.py` grades as a SKIP.
//!
//! The reference is `aitna/bpy/realize.py`, which builds `bmesh` faces of any
//! arity and lets Blender triangulate. This module emits TRIANGLES ONLY,
//! because the `aitna realize --json` contract fixes that.
//!
//! THE TRIANGULATION RULE. A PLANAR polygon denotes one surface, and each valid
//! triangulation covers it. A NON-PLANAR quad has no such surface: each of its
//! two diagonals gives a different one, with a different volume and different
//! surface distances. The diagonal is therefore part of the contract between
//! the two realizers (`DECISIONS.md`, "A non-planar quad splits at the first
//! corner of its loop"). [`Mesh::face`] applies the rule:
//!
//! * a triangle passes through unchanged;
//! * a QUAD `[p0, p1, p2, p3]` splits on the diagonal `p0–p2`. If the triangles
//!   `(p0, p1, p2)` and `(p0, p2, p3)` fold back on each other (the dot product
//!   of their normals is negative), it splits on `p1–p3`. This is the rule of
//!   Blender's own tessellator and of its EXACT boolean. A concave planar quad
//!   always folds on its outside diagonal, so the rule keeps it correct;
//! * a polygon of five or more corners is planar at each site that builds one.
//!   It fans from the first corner for a convex loop and ear-clips a non-convex
//!   one (a fan of a non-convex loop is a DIFFERENT SURFACE).
//!
//! The rule reads the loop, not the coordinates, so f32 and f64 noise cannot
//! change the diagonal of a quad that does not fold. Its cost is that each site
//! that builds a non-planar quad must start the loop at the corner where the
//! reference starts it, up to a half turn: a reversal that keeps the first
//! corner keeps the diagonal, and a rotation by ONE corner changes it. The sites
//! are [`bm_sweep`] (the direction comes from [`profile_loops`]) and
//! [`bridge_rings`]. The corner fill of a `bevel` is not aligned
//! (`TECH_DEBT.md`, "Non-planar faces that the split rule does not cover").
//!
//! Winding is outward — counter-clockwise seen from outside the solid — so the
//! divergence-theorem volume is positive. A negative-determinant transform
//! reverses it, and [`Mesh::transform`] reverses the winding back, exactly as
//! `realize.py::_bake` does.
//!
//! Every transcendental goes through `libm::` (ruling Q-e, `DECISIONS.md`).

use crate::detail;
use crate::geo::{Curve, Geo, Piece};
use crate::loft;
use crate::mat4::{Mat4, Vec3};
use crate::shade::{self, smooth_face, NormalField};
use serde_json::Value;

/// A triangle mesh in one space: flat positions plus triangle index triples,
/// with an optional per-triangle PROVENANCE id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// Vertex positions.
    pub pos: Vec<Vec3>,
    /// Triangles, wound counter-clockwise seen from outside.
    pub tris: Vec<[u32; 3]>,
    /// The provenance id of each triangle — which `Geo` node introduced it.
    /// See [`Mesh::stamp`] and [`crate::select`].
    ///
    /// INVARIANT: `prov` is EMPTY, or it holds exactly one entry per triangle.
    /// An empty `prov` is the no-provenance FAST PATH: every triangle reads
    /// [`PROV_UNSET`], and no op pays for the layer. A short `prov` is
    /// transient: an op appends triangles and [`Mesh::prov_pad`] fills the tail
    /// with [`PROV_UNSET`] at the next write. Because triangles are only ever
    /// APPENDED, the pad keeps every earlier entry on its own triangle.
    pub prov: Vec<u32>,
    /// The TEXTURE-SPACE map of each triangle, as an index into
    /// [`Mesh::tex_maps`] (R13, R18). Triangle `i` holds an affine map `T` from
    /// its realized position `p` to its texture-space position `p_tex = T·p`:
    /// the position with every PLACEMENT `Xf` (`Geo::Xf { place: true, .. }`)
    /// left out. See [`Mesh::tex_of`] and [`Mesh::compose_tex`].
    ///
    /// INVARIANT: the same as for `prov`. `tex` is EMPTY (every triangle reads
    /// the identity, the fast path), or it holds one index per triangle; a
    /// short `tex` is transient, and the pad fills the tail with index 0.
    ///
    /// An op that copies a triangle carries its map with its provenance id
    /// ([`Mesh::push_tri_from`]). An op that cannot trace a triangle to a source
    /// (the SDF trio's marching-cubes extract) returns no layer: its triangles
    /// read the identity at the level the op runs at, and a placement above
    /// it still composes. [`Mesh::texture_space`] gives a consumer the
    /// positions `p_tex`.
    pub tex: Vec<u32>,
    /// The table [`Mesh::tex`] indexes. It is empty when `tex` is empty;
    /// otherwise entry 0 is the identity.
    pub tex_maps: Vec<Mat4>,
    /// The smooth surfaces this mesh samples ([`crate::shade`]). It moves with
    /// the mesh, and no geometry reads it.
    pub field: NormalField,
    /// The first triangle of each quad of a curved wall ([`shade::smooth_face`]);
    /// the other half is the next triangle. A non-planar quad has a normal and
    /// corner angles of its own, and `crate::solidify` reads them. An op that
    /// builds a new mesh or concatenates two keeps no entry of its operands.
    pub quads: Vec<u32>,
    /// The copies of an array: `(item index, end triangle)` for each item of the
    /// OUTERMOST `Geo::Group` that made a mesh, in item order. The triangles of
    /// a copy run from the end of the copy before it to its own end. An item
    /// with no mesh has no entry, and the later items keep their index. Only a
    /// part whose `Geo` peels to a `Group` may read this record: an op above
    /// the group does not maintain it. See [`Mesh::copy_of_triangles`].
    pub copies: Vec<(u32, u32)>,
    /// The fingerprint of `pos` and `tris` at the moment the CSG kernel returned
    /// them, or `None`. Read it through [`Mesh::is_kernel_output`] only: the
    /// fields above are public, so an op can edit the mesh and leave the mark.
    pub(crate) kernel_mark: Option<u64>,
    /// The detail of the export that made this mesh. A finish finds the faces of an operand at the
    /// same detail.
    pub(crate) detail: Option<detail::Detail>,
}

/// The provenance id of a triangle no node has claimed — the reference's
/// sentinel `0` (`realize.py::_stamp_prov`).
pub const PROV_UNSET: u32 = 0;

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

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn muls(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

impl Mesh {
    /// An empty mesh.
    pub fn new() -> Mesh {
        Mesh::default()
    }

    /// The array item that made each triangle, from [`Mesh::copies`], or `None`
    /// when the record does not cover the mesh.
    pub fn copy_of_triangles(&self) -> Option<Vec<u32>> {
        let mut out: Vec<u32> = Vec::with_capacity(self.tris.len());
        for &(item, end) in &self.copies {
            if (end as usize) < out.len() {
                return None;
            }
            out.resize(end as usize, item);
        }
        (out.len() == self.tris.len()).then_some(out)
    }

    /// Append a vertex, returning its index.
    pub fn vert(&mut self, p: Vec3) -> u32 {
        self.pos.push(p);
        (self.pos.len() - 1) as u32
    }

    /// Append one polygon as triangles (the triangulation rule is in the module
    /// docstring). A loop of fewer than 3 distinct indices carries no area and
    /// is dropped, exactly as the ε metrics treat a degenerate face.
    pub fn face(&mut self, loop_: &[u32]) {
        match loop_.len() {
            0..=2 => {}
            3 => self.tris.push([loop_[0], loop_[1], loop_[2]]),
            _ => {
                let pts: Vec<Vec3> = loop_.iter().map(|&i| self.pos[i as usize]).collect();
                for t in triangulate(&pts) {
                    self.tris
                        .push([loop_[t[0]], loop_[t[1]], loop_[t[2]]]);
                }
            }
        }
    }

    /// Concatenate `other` into this mesh, re-basing its triangle indices. The
    /// provenance layer rides along: a `_join` CONCATENATION carries each
    /// side's own ids, exactly as Blender's `object.join` carries the FACE
    /// attribute (`realize.py`, the `_stamp_prov` docstring).
    pub fn extend(&mut self, other: &Mesh) {
        let base = self.pos.len() as u32;
        if !self.prov.is_empty() || !other.prov.is_empty() {
            self.prov_pad();
            self.prov.reserve(other.tris.len());
            for i in 0..other.tris.len() {
                self.prov.push(other.prov_of(i));
            }
        }
        if !self.tex.is_empty() || !other.tex.is_empty() {
            // this side may have no layer yet: its triangles read the identity,
            // index 0, so the layer starts as zeros up to here
            self.tex_intern(&Mat4::IDENT);
            self.tex.resize(self.tris.len(), 0);
            let remap: Vec<u32> = other.tex_maps.iter().map(|m| self.tex_intern(m)).collect();
            self.tex.reserve(other.tris.len());
            for i in 0..other.tris.len() {
                let k = other.tex.get(i).copied().unwrap_or(0) as usize;
                self.tex.push(remap.get(k).copied().unwrap_or(0));
            }
        }
        self.field.extend(&other.field);
        self.pos.extend_from_slice(&other.pos);
        self.tris
            .extend(other.tris.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
    }

    /// The TEXTURE-SPACE positions a texture mapping reads (R18): `(pos, tris)`
    /// with `pos[k] = T·p`. A mesh with no layer returns `None`, and the caller
    /// reads `self.pos` and `self.tris` unchanged. Otherwise each triangle gets
    /// its own three corners (one vertex may sit on triangles with different
    /// maps), so `tris[i] = [3i, 3i + 1, 3i + 2]`, and per-corner arrays keep
    /// the triangle order of `self.tris`.
    pub fn texture_space(&self) -> Option<(Vec<Vec3>, Vec<[u32; 3]>)> {
        if self.tex.is_empty() {
            return None;
        }
        let mut pos = Vec::with_capacity(3 * self.tris.len());
        for (i, t) in self.tris.iter().enumerate() {
            let m = self.tex_of(i);
            for &v in t {
                pos.push(m.xform_point(self.pos[v as usize]));
            }
        }
        let tris = (0..self.tris.len() as u32)
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect();
        Some((pos, tris))
    }

    /// The texture-space map `T` of triangle `i`: `p_tex = T·p` for every
    /// point `p` of the triangle. The identity when the mesh carries no layer.
    pub fn tex_of(&self, i: usize) -> Mat4 {
        match self.tex.get(i) {
            Some(&k) => self.tex_maps[k as usize].clone(),
            None => Mat4::IDENT,
        }
    }

    /// The index of `m` in [`Mesh::tex_maps`], appended when it is not there.
    /// The identity is index 0. The table is short (one entry per placement),
    /// so a linear search from the end, where the last entry added usually
    /// matches, is enough.
    fn tex_intern(&mut self, m: &Mat4) -> u32 {
        if self.tex_maps.is_empty() {
            self.tex_maps.push(Mat4::IDENT);
        }
        if *m == Mat4::IDENT {
            return 0;
        }
        if let Some(k) = self.tex_maps.iter().rposition(|e| e == m) {
            return k as u32;
        }
        self.tex_maps.push(m.clone());
        (self.tex_maps.len() - 1) as u32
    }

    /// Extend a NON-EMPTY texture layer to one entry per triangle, with the
    /// identity on the tail. A mesh with no layer keeps none.
    fn tex_pad(&mut self) {
        if !self.tex.is_empty() {
            self.tex.resize(self.tris.len(), 0);
        }
    }

    /// Give every triangle from index `start` to the end the texture map `m`.
    /// Use this after an op appends triangles that belong to one source
    /// triangle. An identity `m` on a mesh with no layer costs nothing.
    pub fn set_tex_tail(&mut self, start: usize, m: &Mat4) {
        if start >= self.tris.len() || (self.tex.is_empty() && *m == Mat4::IDENT) {
            return;
        }
        let k = self.tex_intern(m);
        self.tex.resize(start, 0);
        self.tex.resize(self.tris.len(), k);
    }

    /// Append one triangle that COPIES triangle `i` of `src`: it carries that
    /// triangle's provenance id and its texture map.
    pub fn push_tri_from(&mut self, t: [u32; 3], src: &Mesh, i: usize) {
        self.push_tri(t, src.prov_of(i));
        if !src.tex.is_empty() {
            let m = src.tex_of(i);
            self.set_tex_tail(self.tris.len() - 1, &m);
        }
    }

    /// Replace the whole texture layer: one map per triangle, or an empty
    /// vector for no layer. A layer of identities only is stored as no layer.
    pub fn set_tex_maps(&mut self, maps: &[Mat4]) {
        assert!(
            maps.is_empty() || maps.len() == self.tris.len(),
            "the texture layer holds one map per triangle"
        );
        self.tex.clear();
        self.tex_maps.clear();
        if maps.iter().all(|m| *m == Mat4::IDENT) {
            return;
        }
        for (i, m) in maps.iter().enumerate() {
            let k = self.tex_intern(m);
            self.tex.resize(i, 0);
            self.tex.push(k);
        }
    }

    /// LEFT-multiply every triangle's texture map by `c`: `T ← c·T`. The
    /// realizer calls this at a placement `Xf` (see the `Geo::Xf` arm of
    /// `realize_dispatch`, which derives `c`).
    pub fn compose_tex(&mut self, c: &Mat4) {
        if *c == Mat4::IDENT || self.tris.is_empty() {
            return;
        }
        if self.tex.is_empty() {
            self.tex_maps = vec![Mat4::IDENT, c.clone()];
            self.tex = vec![1; self.tris.len()];
            return;
        }
        self.tex_pad();
        // the new table is [I, c·E₀, c·E₁, …], so old index k becomes k + 1;
        // a triangle at the old identity (k = 0) reads c·I = c.
        let mut maps = Vec::with_capacity(self.tex_maps.len() + 1);
        maps.push(Mat4::IDENT);
        maps.extend(self.tex_maps.iter().map(|e| c.matmul(e)));
        self.tex_maps = maps;
        for k in self.tex.iter_mut() {
            *k += 1;
        }
    }

    /// Give each triangle that NO node has claimed yet (provenance
    /// [`PROV_UNSET`]) the texture map of a claimed triangle it shares a vertex
    /// with. These triangles are the op's OWN construction (a solidify rim, a
    /// bevel's chamfer strip, a bridge's stitch), and the source face they
    /// stand on is the face whose grain they continue. The walk is in triangle
    /// index order and repeats until nothing changes, so it is deterministic.
    /// A triangle that reaches no claimed triangle keeps its map. This runs
    /// only when the mesh carries both layers, so a mesh with no placement
    /// below it pays nothing.
    pub fn tex_fill_unclaimed(&mut self) {
        if self.tex.is_empty() || self.prov.is_empty() {
            return;
        }
        self.prov_pad();
        self.tex_pad();
        let mut at_vert: Vec<Option<u32>> = vec![None; self.pos.len()];
        let mut open: Vec<usize> = Vec::new();
        for (i, t) in self.tris.iter().enumerate() {
            if self.prov[i] == PROV_UNSET {
                open.push(i);
                continue;
            }
            for &v in t {
                at_vert[v as usize].get_or_insert(self.tex[i]);
            }
        }
        while !open.is_empty() {
            let before = open.len();
            open.retain(|&i| {
                let t = self.tris[i];
                let Some(k) = t.iter().find_map(|&v| at_vert[v as usize]) else {
                    return true;
                };
                self.tex[i] = k;
                for &v in &t {
                    at_vert[v as usize].get_or_insert(k);
                }
                false
            });
            if open.len() == before {
                break;
            }
        }
    }

    /// The provenance id of triangle `i` — [`PROV_UNSET`] when no node claimed
    /// it, and when the mesh carries no layer at all.
    pub fn prov_of(&self, i: usize) -> u32 {
        self.prov.get(i).copied().unwrap_or(PROV_UNSET)
    }

    /// Extend a NON-EMPTY provenance layer to one entry per triangle, with
    /// [`PROV_UNSET`] on the tail. A mesh with no layer keeps none — that is the
    /// fast path.
    fn prov_pad(&mut self) {
        if !self.prov.is_empty() {
            self.prov.resize(self.tris.len(), PROV_UNSET);
        }
    }

    /// Replace the whole provenance layer. The layer is empty (no provenance)
    /// or holds one id per triangle; anything else is a programming error, so
    /// this asserts.
    pub fn set_prov(&mut self, prov: Vec<u32>) {
        assert!(
            prov.is_empty() || prov.len() == self.tris.len(),
            "the provenance layer holds one id per triangle"
        );
        self.prov = prov;
    }

    /// Give each face id that `to` names its new one.
    fn rename_prov(&mut self, to: &std::collections::HashMap<u32, u32>) {
        for id in &mut self.prov {
            *id = to.get(id).copied().unwrap_or(*id);
        }
    }

    /// STAMP `pid` onto every triangle this mesh has not claimed yet — the port
    /// of `realize.py::_stamp_prov`.
    ///
    /// The realizer calls this BOTTOM-UP, so a leaf primitive claims its own
    /// triangles first and a combinator only back-fills the triangles its own
    /// construction introduced. A `pid` of [`PROV_UNSET`] stamps nothing.
    pub fn stamp(&mut self, pid: u32) {
        if pid == PROV_UNSET || self.tris.is_empty() {
            return;
        }
        if self.prov.is_empty() {
            self.prov = vec![pid; self.tris.len()];
            return;
        }
        self.prov_pad();
        for p in self.prov.iter_mut() {
            if *p == PROV_UNSET {
                *p = pid;
            }
        }
    }

    /// Append one triangle with its provenance id. Use this where an op copies
    /// a triangle from a source mesh and must carry that triangle's id.
    pub fn push_tri(&mut self, t: [u32; 3], pid: u32) {
        if !self.prov.is_empty() || pid != PROV_UNSET {
            self.prov.resize(self.tris.len(), PROV_UNSET);
            self.prov.push(pid);
        }
        self.tris.push(t);
    }

    /// [`Mesh::face`], with one provenance id on every triangle the
    /// triangulation emits.
    pub fn face_prov(&mut self, loop_: &[u32], pid: u32) {
        let before = self.tris.len();
        self.face(loop_);
        if (!self.prov.is_empty() || pid != PROV_UNSET) && self.tris.len() > before {
            self.prov.resize(before, PROV_UNSET);
            self.prov.resize(self.tris.len(), pid);
        }
    }

    /// Bake an affine transform into the positions. A REFLECTING transform
    /// (`det < 0`) turns every face inside-out, so the winding is reversed back
    /// — the port of `realize.py::_bake`.
    ///
    /// A mesh with a texture layer keeps `p_tex` through the transform, which
    /// is a MODELLING transform here: `p' = M·p` and `p_tex' = M·p_tex`, so
    /// each map becomes `T' = M·T·M⁻¹`. A singular `M` collapses the mesh, and
    /// then the maps stay as they are.
    pub fn transform(&mut self, mat: &Mat4) {
        let kernel_output = mat.linear_det().abs() >= 1e-15 && self.is_kernel_output();
        for p in self.pos.iter_mut() {
            *p = mat.xform_point(*p);
        }
        self.field.transform(mat);
        if !self.tex.is_empty() && mat.linear_det().abs() >= 1e-15 {
            let inv = mat.inverse();
            for e in self.tex_maps.iter_mut().skip(1) {
                *e = mat.matmul(&e.matmul(&inv));
            }
        }
        if mat.linear_det() < 0.0 {
            self.flip();
        }
        if kernel_output {
            self.mark_kernel_output();
        }
    }

    /// The fingerprint of the positions and the triangles (FNV-1a).
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut put = |v: u64| h = (h ^ v).wrapping_mul(0x100_0000_01b3).rotate_left(23);
        self.pos.iter().flatten().for_each(|c| put(c.to_bits()));
        self.tris.iter().flatten().for_each(|&i| put(u64::from(i)));
        h
    }

    /// Record that the CSG kernel made this mesh. `csg::boolean` calls it on its
    /// result, and an invertible [`Mesh::transform`] renews it.
    pub(crate) fn mark_kernel_output(&mut self) {
        self.kernel_mark = Some(self.fingerprint());
    }

    /// Is this mesh, as it is NOW, the output of the CSG kernel up to a pose? An
    /// edit of a position or a triangle after the boolean makes this false.
    pub(crate) fn is_kernel_output(&self) -> bool {
        self.kernel_mark.is_some_and(|k| k == self.fingerprint())
    }

    /// Reverse every triangle's winding.
    pub fn flip(&mut self) {
        for t in self.tris.iter_mut() {
            t.swap(1, 2);
        }
    }

    /// The divergence-theorem volume of the triangle soup. Positive when the
    /// mesh is closed and wound outward.
    pub fn signed_volume(&self) -> f64 {
        let mut v = 0.0;
        for t in &self.tris {
            let a = self.pos[t[0] as usize];
            let b = self.pos[t[1] as usize];
            let c = self.pos[t[2] as usize];
            v += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
        }
        v / 6.0
    }

    /// Orient a CLOSED mesh outward — the surrogate for `bmesh.ops.
    /// recalc_face_normals` on a closed body, which picks the globally outward
    /// orientation of a consistently wound surface. An OPEN surface has volume
    /// 0, so this leaves it untouched; that is correct, because no gated metric
    /// reads an open surface's winding.
    pub fn orient_outward(&mut self) {
        if self.signed_volume() < 0.0 {
            self.flip();
        }
    }

    /// Make the winding CONSISTENT across each connected component, then turn
    /// each component outward — the port of `bmesh.ops.recalc_face_normals`.
    ///
    /// Two triangles that share an edge agree when they traverse that edge in
    /// OPPOSITE directions. The walk flips whichever neighbour disagrees, so a
    /// mesh assembled from independently wound pieces (a loft's band plus its
    /// two caps) becomes one orientable surface; each component's divergence
    /// volume then fixes its global sign. An OPEN component has no meaningful
    /// sign, and no gated metric reads one.
    pub fn recalc_normals(&mut self) {
        let n = self.tris.len();
        let sides = crate::csg::Sides::of(&self.tris);
        let mut seen = vec![false; n];
        for start in 0..n {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let mut comp = vec![start];
            let mut stack = vec![start];
            while let Some(i) = stack.pop() {
                let t = self.tris[i];
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    for j in sides.on_edge(a, b) {
                        if j == i || seen[j] {
                            continue;
                        }
                        let u = self.tris[j];
                        // the neighbour agrees when it walks the shared edge b→a.
                        let agrees = [(u[0], u[1]), (u[1], u[2]), (u[2], u[0])]
                            .iter()
                            .any(|&(x, y)| x == b && y == a);
                        if !agrees {
                            self.tris[j].swap(1, 2);
                        }
                        seen[j] = true;
                        comp.push(j);
                        stack.push(j);
                    }
                }
            }
            let mut vol = 0.0;
            for &i in &comp {
                let t = self.tris[i];
                let (a, b, c) = (
                    self.pos[t[0] as usize],
                    self.pos[t[1] as usize],
                    self.pos[t[2] as usize],
                );
                vol += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]);
            }
            if vol < 0.0 {
                for &i in &comp {
                    self.tris[i].swap(1, 2);
                }
            }
        }
    }
}

/// Newell's normal of a closed loop, not normalized — robust for a
/// near-degenerate loop where a single cross product is not.
fn newell(pts: &[Vec3]) -> Vec3 {
    let n = pts.len();
    let mut nrm = [0.0f64; 3];
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        nrm[0] += (a[1] - b[1]) * (a[2] + b[2]);
        nrm[1] += (a[2] - b[2]) * (a[0] + b[0]);
        nrm[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    nrm
}

/// The mean of a non-empty point list.
fn mean(pts: &[Vec3]) -> Vec3 {
    let s = pts.iter().fold([0.0; 3], |s, &p| add(s, p));
    muls(s, 1.0 / pts.len() as f64)
}

/// Does the diagonal `p0–p2` fold the quad back on itself? The port of
/// Blender's `is_quad_flip_v3_first_third_fast`: the two triangles of that
/// diagonal have normals that point away from each other.
fn quad_folds(q: &[Vec3]) -> bool {
    let d = sub(q[2], q[0]);
    dot(cross(sub(q[1], q[0]), d), cross(sub(q[3], q[0]), d)) > 0.0
}

/// Triangulate one polygon, returning index triples INTO `pts`. The module
/// docstring states the rule.
///
/// A quad splits at its first corner, or at its second when the first folds it.
/// A larger convex loop fans from index 0. A larger non-convex loop is
/// ear-clipped in the plane of its Newell normal: a fan of a non-convex loop
/// covers area outside the polygon and misses area inside it, so it is a
/// different SURFACE — the `polygon` prim reaches this path.
fn triangulate(pts: &[Vec3]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 4 {
        return if quad_folds(pts) {
            vec![[0, 1, 3], [1, 2, 3]]
        } else {
            vec![[0, 1, 2], [0, 2, 3]]
        };
    }
    let nrm = unit(newell(pts));
    let convex = (0..n).all(|i| {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let c = pts[(i + 2) % n];
        dot(cross(sub(b, a), sub(c, b)), nrm) >= 0.0
    });
    if convex || norm(nrm) == 0.0 {
        return (1..n - 1).map(|i| [0, i, i + 1]).collect();
    }
    ear_clip(pts, nrm)
}

/// Ear clipping in the plane of `nrm`. O(n²), which is ample: the largest
/// corpus `polygon` is a few dozen points.
fn ear_clip(pts: &[Vec3], nrm: Vec3) -> Vec<[usize; 3]> {
    let n = pts.len();
    let mut left: Vec<usize> = (0..n).collect();
    let mut out: Vec<[usize; 3]> = Vec::with_capacity(n.saturating_sub(2));
    let convex_at = |a: Vec3, b: Vec3, c: Vec3| dot(cross(sub(b, a), sub(c, b)), nrm) > 0.0;
    let mut guard = 0;
    while left.len() > 3 && guard < 4 * n {
        guard += 1;
        let m = left.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if !convex_at(a, b, c) {
                continue;
            }
            let contains = left.iter().any(|&j| {
                j != ia && j != ib && j != ic && point_in_tri(pts[j], a, b, c, nrm)
            });
            if contains {
                continue;
            }
            out.push([ia, ib, ic]);
            left.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break; // self-intersecting or degenerate — fall through to the fan
        }
    }
    for i in 1..left.len().saturating_sub(1) {
        out.push([left[0], left[i], left[i + 1]]);
    }
    out
}

fn point_in_tri(p: Vec3, a: Vec3, b: Vec3, c: Vec3, nrm: Vec3) -> bool {
    let s1 = dot(cross(sub(b, a), sub(p, a)), nrm);
    let s2 = dot(cross(sub(c, b), sub(p, b)), nrm);
    let s3 = dot(cross(sub(a, c), sub(p, c)), nrm);
    (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0)
}

// --------------------------------------------------------------------------- //
//  resolution constants — the realizer-only tessellation profile               //
// --------------------------------------------------------------------------- //

/// Segments around a lathed/extruded ring (`realize.py::_CYL_SEG`).
pub const CYL_SEG: usize = 48;
/// Segments around a sphere's equator (`realize.py::_SPH_SEG`).
pub const SPH_SEG: usize = 32;

// --------------------------------------------------------------------------- //
//  primitives — closed form, in the prim's own local frame                     //
// --------------------------------------------------------------------------- //

/// The k-th ring angle of a `bmesh.ops.create_cone` / `create_uvsphere` ring:
/// Blender starts at +Y and steps CLOCKWISE seen from +Z (measured against
/// Blender 5.2). The reference calls those operators, so a port that stepped
/// the other way would place every facet seam elsewhere and move the AABB.
fn cone_angle(k: usize, n: usize) -> f64 {
    core::f64::consts::FRAC_PI_2 - 2.0 * core::f64::consts::PI * (k as f64) / (n as f64)
}

/// The k-th ring angle of `bmesh.ops.create_circle`: +Y, stepping COUNTER-
/// clockwise. It genuinely differs in direction from `create_cone` — measured,
/// not assumed (RESEARCH.md has the entry).
fn circle_angle(k: usize, n: usize) -> f64 {
    core::f64::consts::FRAC_PI_2 + 2.0 * core::f64::consts::PI * (k as f64) / (n as f64)
}

/// An axis-aligned box from `min`/`max` (`realize.py::_bm_box`).
pub fn bm_box(lo: Vec3, hi: Vec3) -> Mesh {
    let mut m = Mesh::new();
    let v: Vec<u32> = [
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [lo[0], hi[1], lo[2]],
        [lo[0], lo[1], hi[2]],
        [hi[0], lo[1], hi[2]],
        [hi[0], hi[1], hi[2]],
        [lo[0], hi[1], hi[2]],
    ]
    .into_iter()
    .map(|p| m.vert(p))
    .collect();
    for f in [
        [0usize, 1, 2, 3],
        [7, 6, 5, 4],
        [0, 4, 5, 1],
        [1, 5, 6, 2],
        [2, 6, 7, 3],
        [3, 7, 4, 0],
    ] {
        let l: Vec<u32> = f.iter().map(|&i| v[i]).collect();
        m.face(&l);
    }
    m.orient_outward();
    m
}

/// A cone/cylinder frustum about Z, `radius1` at `z = -h/2` and `radius2` at
/// `z = +h/2` — the port of `bmesh.ops.create_cone(cap_ends=True,
/// cap_tris=False)`. A zero radius collapses that end to an apex vertex, which
/// is what the operator does.
pub fn bm_cone(r0: f64, r1: f64, h: f64, seg: usize) -> Mesh {
    cone_mesh(r0, r1, h, seg, true)
}

/// [`bm_cone`]; `smooth` is false for a `prism`, whose sides are flat faces that
/// the author counts.
fn cone_mesh(r0: f64, r1: f64, h: f64, seg: usize, smooth: bool) -> Mesh {
    let seg = seg.max(3);
    let mut m = Mesh::new();
    let (z0, z1) = (-h / 2.0, h / 2.0);
    let ring = |m: &mut Mesh, r: f64, z: f64| -> Vec<u32> {
        if !smooth {
            // the corners of the polygon, from the top one clockwise, as the ring below
            let c = crate::pathmath::polygon_corners(seg, r);
            let at = |k: usize| c[(seg / 2 + 1 + seg - k) % seg];
            return (0..seg).map(|k| m.vert([at(k)[0], at(k)[1], z])).collect();
        }
        (0..seg)
            .map(|k| {
                let a = cone_angle(k, seg);
                m.vert([r * libm::cos(a), r * libm::sin(a), z])
            })
            .collect()
    };
    let bot: Vec<u32> = if r0 == 0.0 {
        vec![m.vert([0.0, 0.0, z0])]
    } else {
        ring(&mut m, r0, z0)
    };
    let top: Vec<u32> = if r1 == 0.0 {
        vec![m.vert([0.0, 0.0, z1])]
    } else {
        ring(&mut m, r1, z1)
    };
    // the wall's normal at the angle `a`: the slope of the meridian is constant
    let wall = |a: f64| [h * libm::cos(a), h * libm::sin(a), r0 - r1];
    for k in 0..seg {
        let k1 = (k + 1) % seg;
        let l: Vec<u32> = match (bot.len(), top.len()) {
            (1, _) => vec![bot[0], top[k], top[k1]],
            (_, 1) => vec![bot[k], top[0], bot[k1]],
            _ => vec![bot[k], top[k], top[k1], bot[k1]],
        };
        if !smooth {
            m.face(&l);
            continue;
        }
        let (n0, n1) = (wall(cone_angle(k, seg)), wall(cone_angle(k1, seg)));
        // an apex has one normal per facet, the one at the facet's middle
        let mid = shade::add(n0, n1);
        let n: Vec<Vec3> = match (bot.len(), top.len()) {
            (1, _) => vec![mid, n0, n1],
            (_, 1) => vec![n0, mid, n1],
            _ => vec![n0, n0, n1, n1],
        };
        smooth_face(&mut m, &l, &n);
    }
    if bot.len() > 1 {
        m.face(&bot);
    }
    if top.len() > 1 {
        let mut t = top.clone();
        t.reverse();
        m.face(&t);
    }
    m.orient_outward();
    m
}

/// A UV sphere (`bmesh.ops.create_uvsphere`, `u_segments = SPH_SEG`,
/// `v_segments = max(2, SPH_SEG / 2)`).
pub fn bm_sphere(r: f64) -> Mesh {
    let u = crate::detail::ring(r, SPH_SEG);
    let v = (u / 2).max(2);
    let mut m = Mesh::new();
    let north = m.vert([0.0, 0.0, r]);
    let mut rings: Vec<Vec<u32>> = Vec::with_capacity(v - 1);
    for i in 1..v {
        let th = core::f64::consts::PI * (i as f64) / (v as f64);
        let (z, rho) = (r * libm::cos(th), r * libm::sin(th));
        rings.push(
            (0..u)
                .map(|k| {
                    let a = cone_angle(k, u);
                    m.vert([rho * libm::cos(a), rho * libm::sin(a), z])
                })
                .collect(),
        );
    }
    let south = m.vert([0.0, 0.0, -r]);
    // the normal of a sphere about the origin is the position
    let ball = |m: &mut Mesh, l: &[u32]| {
        let n: Vec<Vec3> = l.iter().map(|&v| m.pos[v as usize]).collect();
        smooth_face(m, l, &n);
    };
    for k in 0..u {
        let k1 = (k + 1) % u;
        ball(&mut m, &[north, rings[0][k], rings[0][k1]]);
        for i in 0..rings.len() - 1 {
            ball(&mut m, &[rings[i][k], rings[i + 1][k], rings[i + 1][k1], rings[i][k1]]);
        }
        let last = rings.len() - 1;
        ball(&mut m, &[south, rings[last][k1], rings[last][k]]);
    }
    m.orient_outward();
    m
}

/// A filled circle in the XY plane (`bmesh.ops.create_circle(cap_ends=True)`).
/// Also the `ngon` prim, with `seg = sides`.
pub fn bm_disc(r: f64, seg: usize) -> Mesh {
    let seg = seg.max(3);
    let mut m = Mesh::new();
    let ring: Vec<u32> = (0..seg)
        .map(|k| {
            let a = circle_angle(k, seg);
            m.vert([r * libm::cos(a), r * libm::sin(a), 0.0])
        })
        .collect();
    m.face(&ring);
    m
}

/// The face of a regular polygon (`realize.py::_bm_ngon`). The first vertex is the top
/// corner, as in [`bm_disc`], so a loft between the two starts at one side.
fn bm_ngon(sides: usize, r: f64) -> Mesh {
    let c = crate::pathmath::polygon_corners(sides, r);
    let mut m = Mesh::new();
    let ring: Vec<u32> = (0..sides)
        .map(|k| c[(sides / 2 + 1 + k) % sides])
        .map(|p| m.vert([p[0], p[1], 0.0]))
        .collect();
    m.face(&ring);
    m
}

/// Record the rim from vertex `i` to vertex `j` of a circle about the origin.
fn round_rim(m: &mut Mesh, i: usize, j: usize) {
    let (a, b) = (m.pos[i], m.pos[j]);
    let s = if a[0] * b[1] - a[1] * b[0] < 0.0 { -1.0 } else { 1.0 };
    let t = |p: Vec3| unit([-s * p[1], s * p[0], 0.0]);
    m.field.push_rim(a, b, (t(a), t(b)));
}

/// [`round_rim`] on each side of the closed ring of vertices `ring`.
fn round_rims(m: &mut Mesh, ring: impl Iterator<Item = usize>) {
    let r: Vec<usize> = ring.collect();
    for k in 0..r.len() {
        round_rim(m, r[k], r[(k + 1) % r.len()]);
    }
}

/// A `w × h` rectangle centred on the origin in the XY plane.
pub fn bm_quad(w: f64, h: f64) -> Mesh {
    let (x, y) = (w / 2.0, h / 2.0);
    let mut m = Mesh::new();
    let l: Vec<u32> = [[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]]
        .into_iter()
        .map(|p| m.vert(p))
        .collect();
    m.face(&l);
    m
}

/// A filled n-gon face from an explicit coplanar point list, normal forced to
/// +Z like every other 2-D prim (`realize.py::_bm_polygon`).
pub fn bm_polygon(pts: &[Vec3]) -> Mesh {
    let mut m = Mesh::new();
    if pts.len() < 3 {
        return m;
    }
    let l: Vec<u32> = pts.iter().map(|&p| m.vert(p)).collect();
    m.face(&l);
    if m.tris.iter().any(|t| {
        let n = cross(
            sub(m.pos[t[1] as usize], m.pos[t[0] as usize]),
            sub(m.pos[t[2] as usize], m.pos[t[0] as usize]),
        );
        n[2] < 0.0
    }) {
        m.flip();
    }
    m
}

/// A flat ring between `inner` and `outer` (`realize.py::_bm_annulus`).
pub fn bm_annulus(inner: f64, outer: f64, seg: usize) -> Mesh {
    let seg = seg.max(3);
    let mut m = Mesh::new();
    let mut iv = Vec::with_capacity(seg);
    let mut ov = Vec::with_capacity(seg);
    for k in 0..seg {
        let a = 2.0 * core::f64::consts::PI * (k as f64) / (seg as f64);
        let (c, s) = (libm::cos(a), libm::sin(a));
        iv.push(m.vert([inner * c, inner * s, 0.0]));
        ov.push(m.vert([outer * c, outer * s, 0.0]));
    }
    round_rims(&mut m, (0..seg).map(|k| 2 * k));
    round_rims(&mut m, (0..seg).map(|k| 2 * k + 1));
    for k in 0..seg {
        let n = (k + 1) % seg;
        m.face(&[iv[k], ov[k], ov[n], iv[n]]);
    }
    m
}

/// A pie sector of radius `r` from `a0` to `a1` (`realize.py::_bm_sector`).
pub fn bm_sector(r: f64, a0: f64, a1: f64, seg: usize) -> Mesh {
    let span = a1 - a0;
    let n = (((seg as f64) * span.abs() / (2.0 * core::f64::consts::PI)) as usize + 1).max(2);
    let mut m = Mesh::new();
    let c = m.vert([0.0, 0.0, 0.0]);
    let rim: Vec<u32> = (0..=n)
        .map(|k| {
            let a = a0 + span * (k as f64) / (n as f64);
            m.vert([r * libm::cos(a), r * libm::sin(a), 0.0])
        })
        .collect();
    for k in 0..n {
        m.face(&[c, rim[k], rim[k + 1]]);
        round_rim(&mut m, rim[k] as usize, rim[k + 1] as usize);
    }
    m
}

// --------------------------------------------------------------------------- //
//  JSON param readers                                                          //
// --------------------------------------------------------------------------- //

fn f(v: &Value, key: &str) -> Result<f64, String> {
    v.get(key)
        .and_then(|x| x.as_f64())
        .ok_or_else(|| format!("prim param '{key}' missing or not a number"))
}

fn usz(v: &Value, key: &str) -> Result<usize, String> {
    let n = f(v, key)?;
    Ok(if n < 0.0 { 0 } else { n as usize })
}

fn vec3(v: &Value, key: &str) -> Result<Vec3, String> {
    let a = v
        .get(key)
        .and_then(|x| x.as_array())
        .ok_or_else(|| format!("prim param '{key}' missing or not a vector"))?;
    if a.len() < 3 {
        return Err(format!("prim param '{key}' is not a 3-vector"));
    }
    Ok([
        a[0].as_f64().unwrap_or(0.0),
        a[1].as_f64().unwrap_or(0.0),
        a[2].as_f64().unwrap_or(0.0),
    ])
}

pub(crate) fn points(v: &Value) -> Vec<Vec3> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| p.as_array())
                .map(|p| {
                    [
                        p.first().and_then(|x| x.as_f64()).unwrap_or(0.0),
                        p.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0),
                        p.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0),
                    ]
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One primitive in its local frame (`realize.py::_bm_prim`).
pub fn bm_prim(kind: &str, params: &Value) -> Result<Mesh, String> {
    Ok(match kind {
        "box" => bm_box(vec3(params, "min")?, vec3(params, "max")?),
        "cyl" => {
            let r = f(params, "r")?;
            bm_cone(r, r, f(params, "h")?, detail::ring(r, CYL_SEG))
        }
        "cone" => {
            let (r0, r1) = (f(params, "r0")?, f(params, "r1")?);
            bm_cone(r0, r1, f(params, "h")?, detail::ring(r0.max(r1), CYL_SEG))
        }
        "sphere" => bm_sphere(f(params, "r")?),
        "prism" => {
            let r = f(params, "r")?;
            cone_mesh(r, r, f(params, "h")?, usz(params, "sides")?.max(3), false)
        }
        "disc" => {
            let r = f(params, "r")?;
            let n = detail::ring(r, CYL_SEG);
            let mut m = bm_disc(r, n);
            round_rims(&mut m, 0..n);
            m
        }
        "quad" => bm_quad(f(params, "w")?, f(params, "h")?),
        "ngon" => bm_ngon(usz(params, "sides")?.max(3), f(params, "r")?),
        "polygon" => bm_polygon(&points(params.get("pts").unwrap_or(&Value::Null))),
        "annulus" => {
            let outer = f(params, "outer")?;
            bm_annulus(f(params, "inner")?, outer, detail::ring(outer, CYL_SEG))
        }
        "sector" => {
            let (r, a0, a1) = (f(params, "r")?, f(params, "a0")?, f(params, "a1")?);
            bm_sector(r, a0, a1, detail::sector(r, a1 - a0, CYL_SEG))
        }
        other => return Err(format!("unknown primitive '{other}'")),
    })
}

// --------------------------------------------------------------------------- //
//  profiles, rails and frames                                                  //
// --------------------------------------------------------------------------- //

/// Peel `Xf` wrappers off a node, accumulating their transform outer→inner
/// (`realize.py::_unwrap_xf`).
///
/// This peeler ignores the placement mark (R18). Every caller reads POINTS
/// from what it peels (a sweep profile or rail, an extrude wall's path, a
/// revolve meridian, a loft ring) and builds a new mesh from them, and that new
/// mesh has no texture layer: its texture space is the level it is built at.
fn unwrap_xf(g: &Geo) -> (Option<&Geo>, Mat4) {
    let mut mat = Mat4::IDENT;
    let mut cur = g;
    loop {
        match cur {
            Geo::Xf { mat: m, child, .. } => {
                if let Geo::Mat4 { m, .. } = m.as_ref() {
                    let mut a = [0.0f64; 16];
                    a[..m.len().min(16)].copy_from_slice(&m[..m.len().min(16)]);
                    mat = mat.matmul(&Mat4::of(a));
                }
                match child {
                    Some(c) => cur = c,
                    None => return (None, mat),
                }
            }
            _ => return (Some(cur), mat),
        }
    }
}

/// The polyline a `Path` value meshes at the canonical profile
/// (`realize.py::_mesh_pts`). The IR wire carries `Path.pts` — the canonical
/// SAMPLE of the exact pieces — and the reference measured `_mesh_pts` bit-equal
/// to `pts` at the standard profile (plan D4), so reading `pts` is the same
/// polyline. When a value-layer `pieces` list IS present, it is sampled through
/// `curve::sample_pieces`, the one canonical recipe.
fn path_points(g: &Geo) -> Option<Vec<Vec3>> {
    match g {
        Geo::Path { pts, pieces, .. } => {
            if pieces.is_empty() {
                Some(points(pts))
            } else {
                Some(crate::curve::sample_pieces(pieces))
            }
        }
        _ => None,
    }
}

fn closed_loop(pts: &[Vec3]) -> bool {
    pts.len() > 2 && crate::vecnorm::dist3(pts[0], pts[pts.len() - 1]) < 1e-6
}

/// Unit tangent at each rail point, central difference
/// (`realize.py::_rail_tangents`).
fn rail_tangents(pts: &[Vec3], closed: bool) -> Vec<Vec3> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let t = if closed {
                sub(pts[(i + 1) % n], pts[(i + n - 1) % n])
            } else if i == 0 {
                sub(pts[1], pts[0])
            } else if i == n - 1 {
                sub(pts[n - 1], pts[n - 2])
            } else {
                sub(pts[i + 1], pts[i - 1])
            };
            if norm(t) > 1e-9 {
                unit(t)
            } else {
                [0.0, 0.0, 1.0]
            }
        })
        .collect()
}

/// Rotate `v` about `axis` by `angle` (Rodrigues) — the vector form of the
/// quaternion the reference applies to a frame axis.
fn rotate_about(v: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let k = unit(axis);
    let (c, s) = (libm::cos(angle), libm::sin(angle));
    let kv = cross(k, v);
    let kd = dot(k, v);
    [
        v[0] * c + kv[0] * s + k[0] * kd * (1.0 - c),
        v[1] * c + kv[1] * s + k[1] * kd * (1.0 - c),
        v[2] * c + kv[2] * s + k[2] * kd * (1.0 - c),
    ]
}

fn angle_between(a: Vec3, b: Vec3) -> f64 {
    libm::atan2(norm(cross(a, b)), dot(a, b))
}

/// Per-rail-point parallel-transport frames `(origin, u, v)`
/// (`realize.py::_section_frames`), including the closed-rail holonomy unwind.
pub(crate) fn section_frames(pts: &[Vec3], closed: bool) -> Vec<(Vec3, Vec3, Vec3)> {
    let tangents = rail_tangents(pts, closed);
    let t0 = tangents[0];
    let reference = if t0[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut u = unit(cross(reference, t0));
    let mut v = unit(cross(t0, u));
    let mut out = vec![(pts[0], u, v)];
    for i in 1..pts.len() {
        let (tp, tc) = (tangents[i - 1], tangents[i]);
        let axis = cross(tp, tc);
        if norm(axis) > 1e-9 {
            let a = angle_between(tp, tc);
            u = unit(rotate_about(u, axis, a));
            v = unit(rotate_about(v, axis, a));
        }
        out.push((pts[i], u, v));
    }
    if !closed {
        return out;
    }
    let n = pts.len();
    let mut u_end = out[n - 1].1;
    let (tp, tc) = (tangents[n - 1], tangents[0]);
    let axis = cross(tp, tc);
    if norm(axis) > 1e-9 {
        u_end = unit(rotate_about(u_end, axis, angle_between(tp, tc)));
    }
    let drift = libm::atan2(dot(cross(u_end, out[0].1), t0), dot(u_end, out[0].1));
    if drift.abs() < 1e-9 {
        return out;
    }
    let seg: Vec<f64> = (0..n)
        .map(|i| crate::vecnorm::dist3(pts[(i + 1) % n], pts[i]))
        .collect();
    let total = {
        let s: f64 = seg.iter().sum();
        if s == 0.0 {
            1.0
        } else {
            s
        }
    };
    let mut acc = 0.0;
    let mut corrected = Vec::with_capacity(n);
    for (i, (p, ui, vi)) in out.iter().enumerate() {
        let roll = drift * (acc / total);
        corrected.push((
            *p,
            unit(rotate_about(*ui, tangents[i], roll)),
            unit(rotate_about(*vi, tangents[i], roll)),
        ));
        acc += seg[i];
    }
    corrected
}

/// The 2-D section of a sweep profile: `(verts2d, loops, caps)`
/// (`realize.py::_profile_section`).
///
/// A `Path` profile is an OUTLINE, so it never caps: open → a one-sided ribbon,
/// closed → a tube shell. A filled REGION (a prim / a planar CSG result) caps
/// both ends with its own faces, and its boundary loops become the walls.
///
/// The last field holds, for each loop, the tangents of the denoted outline at
/// the two ends of each step (`shade::path_sides`), in the section plane.
type Section = (Vec<[f64; 2]>, Vec<(Vec<usize>, bool)>, Vec<Vec<usize>>, Vec<Sides>);

/// The outline tangents at the two ends of each step of a chain or a loop.
type Sides = Vec<(Vec3, Vec3)>;

/// The denoted tangents of a `Path` chain: `pts` is its sample in its own frame
/// and `mat` its accumulated transform.
fn chain_sides(base: Option<&Geo>, pts: &[Vec3], mat: &Mat4) -> Sides {
    let pieces: &[Piece] = match base {
        Some(Geo::Path { pieces, .. }) => pieces,
        _ => &[],
    };
    shade::xform_sides(&shade::path_sides(pieces, pts), mat)
}

/// The denoted tangents of each step of a boundary loop of a flat region.
fn loop_sides(m: &Mesh, l: &[usize]) -> Sides {
    let rims = shade::RimReader::new(&m.field);
    (0..l.len())
        .map(|k| rims.side(m.pos[l[k]], m.pos[l[(k + 1) % l.len()]]))
        .collect()
}

fn profile_section(prof: Option<&Geo>) -> Result<Section, String> {
    let (base, mat) = match prof {
        Some(g) => unwrap_xf(g),
        None => (None, Mat4::IDENT),
    };
    if let Some(b) = base {
        if let Some(raw) = path_points(b) {
            let sides = chain_sides(base, &raw, &mat);
            let mut pts: Vec<Vec3> = raw.iter().map(|&p| mat.xform_point(p)).collect();
            let closed = closed_loop(&pts);
            if closed {
                pts.pop();
            }
            let verts2d: Vec<[f64; 2]> = pts.iter().map(|p| [p[0], p[1]]).collect();
            let idx: Vec<usize> = (0..verts2d.len()).collect();
            return Ok((verts2d, vec![(idx, closed)], Vec::new(), vec![sides]));
        }
    }
    // a filled region: realize it flat and read its boundary loops + faces.
    let region = match prof {
        Some(g) => detail::aside(|| realize_in(g, &Mat4::IDENT))?,
        None => None,
    };
    match region {
        Some(m) if !m.tris.is_empty() => {
            let verts2d: Vec<[f64; 2]> = m.pos.iter().map(|p| [p[0], p[1]]).collect();
            let caps: Vec<Vec<usize>> = m
                .tris
                .iter()
                .map(|t| vec![t[0] as usize, t[1] as usize, t[2] as usize])
                .collect();
            let loops: Vec<(Vec<usize>, bool)> =
                profile_loops(&m, base).into_iter().map(|l| (l, true)).collect();
            let sides = loops.iter().map(|(l, _)| loop_sides(&m, l)).collect();
            Ok((verts2d, loops, caps, sides))
        }
        // neither a face nor a path — the reference falls back to a small square
        // so the part still builds.
        _ => Ok((
            vec![
                [-0.025, -0.025],
                [0.025, -0.025],
                [0.025, 0.025],
                [-0.025, 0.025],
            ],
            vec![(vec![0, 1, 2, 3], true)],
            vec![vec![0, 1, 2, 3]],
            Vec::new(),
        )),
    }
}

/// Ordered vertex-index loops of a mesh's boundary — the edges used by exactly
/// one triangle (`realize.py::_boundary_loops`).
pub(crate) fn boundary_loops_of(m: &Mesh) -> Vec<Vec<usize>> {
    boundary_loops(m)
}

/// The boundary loops of a realized PROFILE region, in the shared direction
/// (`realize.py::_profile_loops`).
///
/// The direction of a profile loop selects the diagonal of each wall quad of a
/// `sweep` and of each cap-voted band quad of a `loft`, so it is part of the
/// triangulation rule. Each loop of a PRIM walks its vertex indexes in one
/// fixed sense: DOWN for `disc`, `ngon` and the inner rim of an `annulus`
/// (which holds vertex 0), UP for the rest. The sense is stated on the indexes
/// and not on the winding, so a mirrored profile sweeps the mirror image of the
/// original walls. A region that is not a prim has no such numbering; its loop
/// follows the winding of its faces.
fn profile_loops(m: &Mesh, base: Option<&Geo>) -> Vec<Vec<usize>> {
    let mut loops = boundary_loops(m);
    if let Some(Geo::Prim { kind, .. }) = base {
        for l in loops.iter_mut() {
            let down = match kind.as_str() {
                "disc" | "ngon" => true,
                "annulus" => l.contains(&0),
                _ => false,
            };
            let ups = (0..l.len()).filter(|&i| l[(i + 1) % l.len()] > l[i]).count();
            if (2 * ups < l.len()) != down {
                l[1..].reverse();
            }
        }
    }
    loops
}

fn boundary_loops(m: &Mesh) -> Vec<Vec<usize>> {
    use std::collections::HashMap;
    let mut count: HashMap<(usize, usize), i32> = HashMap::new();
    let mut dir: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    for t in &m.tris {
        for (a, b) in [
            (t[0] as usize, t[1] as usize),
            (t[1] as usize, t[2] as usize),
            (t[2] as usize, t[0] as usize),
        ] {
            let key = if a < b { (a, b) } else { (b, a) };
            *count.entry(key).or_insert(0) += 1;
            dir.entry(key).or_insert((a, b));
        }
    }
    let mut next: HashMap<usize, usize> = HashMap::new();
    for (key, n) in &count {
        if *n == 1 {
            let (a, b) = dir[key];
            next.insert(a, b);
        }
    }
    let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut starts: Vec<usize> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut out = Vec::new();
    for s in starts {
        if seen.contains(&s) {
            continue;
        }
        let mut loop_ = Vec::new();
        let mut cur = s;
        while seen.insert(cur) {
            loop_.push(cur);
            match next.get(&cur) {
                Some(&n) => cur = n,
                None => break,
            }
        }
        if loop_.len() >= 3 {
            out.push(loop_);
        }
    }
    out
}

/// The tightest DISCRETE turn radius of a rail polyline — the smallest
/// circumradius `abc / 4A` of three consecutive points
/// (`realize.py::_min_turn_radius`). Advisory only: [`check_sweep`] decides on
/// the exact crossing predicate, and this number only goes in the message.
fn min_turn_radius(pts: &[Vec3]) -> Option<f64> {
    let mut best = f64::INFINITY;
    for w in pts.windows(3) {
        let (a, b, c) = (w[0], w[1], w[2]);
        let (ab, bc, ca) = (norm(sub(b, a)), norm(sub(c, b)), norm(sub(a, c)));
        let area2 = norm(cross(sub(b, a), sub(c, a)));
        if area2 > 1e-12 {
            best = best.min(ab * bc * ca / (2.0 * area2));
        }
    }
    best.is_finite().then_some(best)
}

/// REFUSE a swept tube whose WALL folds through itself, and say why
/// (`realize.py::_check_walls`).
///
/// When the rail's turn radius drops below the profile's, the inner wall sweeps
/// past the centreline and the lofted skin self-intersects. Such a skin is not
/// a Solid: it bounds no well-defined volume, and the kernel refuses it as a
/// boolean operand. The refusal lands HERE, at the sweep that caused it, rather
/// than at the union that later consumed it.
///
/// `m` carries the WALL faces ONLY, and the caller applies the test only to a
/// sweep that has END CAPS — a closed section, so a Solid. Both restrictions are
/// load-bearing:
///
/// * an OPEN ribbon bounds no volume, so it cannot fold through itself in the
///   sense this refusal means;
/// * a cap lies in the plane its own boundary ring lies in, up to rounding. An
///   exact predicate on approximately-coplanar inputs reads that rounding as a
///   strict sign change, so a cap tested against the wall it caps reports a
///   crossing that is not there. Measured on `guard_rail::beam`: wall-vs-wall
///   clean, wall-vs-end-cap "crossing", and the reference disagreed only
///   because Blender stores the same coordinates in f32 and the rounding
///   vanishes. The WALL is where a fold is real and where the two backends
///   agree.
fn check_walls(m: &Mesh, rail: &[Vec3]) -> Result<(), String> {
    if !crate::csg::self_crosses(m) {
        return Ok(());
    }
    let hint = match min_turn_radius(rail) {
        Some(r) => format!(
            " The sampled rail's tightest turn radius is {r:.6}; the profile must fit \
             inside it."
        ),
        None => String::new(),
    };
    Err(format!(
        "a `sweep` whose profile is wider than the rail's turn radius folds through \
         itself — the swept skin self-intersects, so it is not a Solid and no boolean \
         can consume it.{hint} Widen the bend or narrow the profile."
    ))
}

/// Sweep a profile along a rail polyline (`realize.py::_bm_sweep`).
///
/// A sweep whose WALL folds through itself is refused by [`check_walls`], on
/// the same exact crossing predicate the kernel applies to a boolean operand.
/// The reference used to voxel-remesh such a skin into an outer hull; that heal
/// is gone from both sides (`DECISIONS.md`, "A `sweep` that folds through itself
/// is REFUSED, not healed").
///
/// `check` is false for an `Edges` rail — an edge TRACE is decoration, not an
/// operand, and a thin tube round a closed rim's 90° corner overlaps by a hair
/// on purpose. The reference exempts the same path.
fn bm_sweep(
    prof: Option<&Geo>,
    rail: &[Vec3],
    rail_sides: &[(Vec3, Vec3)],
    check: bool,
) -> Result<Mesh, String> {
    if rail.len() < 2 {
        return Ok(bm_box([-0.025, -0.025, 0.0], [0.025, 0.025, 0.01]));
    }
    let mut pts = rail.to_vec();
    let rail_closed = closed_loop(&pts);
    if rail_closed {
        pts.pop();
    }
    let (verts2d, loops, caps, sides) = profile_section(prof)?;
    let mut m = Mesh::new();
    let frames = section_frames(&pts, rail_closed);
    let rings: Vec<Vec<u32>> = frames
        .iter()
        .map(|(p, u, v)| {
            verts2d
                .iter()
                .map(|xy| m.vert(add(*p, add(muls(*u, xy[0]), muls(*v, xy[1])))))
                .collect()
        })
        .collect();
    let n = pts.len();
    let span = if rail_closed { n } else { n - 1 };
    // The wall at a ring is normal to two tangents: the outline tangent, posed by
    // the ring's frame, and the direction ALONG the wall. That is the rail
    // tangent where the rail is smooth at the ring; at a corner of the rail each
    // side has its own direction, the wall edge itself.
    let along = |i: usize, end: bool| -> Option<Vec3> {
        let (own, near) = if end {
            (rail_sides[i].1, (i + 1 < span || rail_closed).then(|| rail_sides[(i + 1) % span].0))
        } else {
            (rail_sides[i].0, (i > 0 || rail_closed).then(|| rail_sides[(i + span - 1) % span].1))
        };
        let smooth = match (end, near) {
            (_, None) => true,
            (true, Some(t)) => shade::smooth_join(own, t),
            (false, Some(t)) => shade::smooth_join(t, own),
        };
        smooth.then_some(own)
    };
    let posed = |i: usize, t: Vec3| {
        let (_, u, v) = &frames[i];
        add(muls(*u, t[0]), muls(*v, t[1]))
    };
    for i in 0..span {
        let i1 = (i + 1) % n;
        let (a, b) = (&rings[i], &rings[i1]);
        let (da, db) = (along(i, false), along(i, true));
        for (li, (loop_, closed)) in loops.iter().enumerate() {
            let l = loop_.len();
            let steps = if *closed { l } else { l.saturating_sub(1) };
            for k in 0..steps {
                let p = loop_[k];
                let q = loop_[(k + 1) % l];
                let l4 = [a[p], a[q], b[q], b[p]];
                let Some(&(tp, tq)) = sides.get(li).and_then(|s| s.get(k)) else {
                    m.face(&l4);
                    continue;
                };
                let wall = |d: Option<Vec3>, v: usize| {
                    d.unwrap_or_else(|| sub(m.pos[b[v] as usize], m.pos[a[v] as usize]))
                };
                let n4 = [
                    cross(posed(i, tp), wall(da, p)),
                    cross(posed(i, tq), wall(da, q)),
                    cross(posed(i1, tq), wall(db, q)),
                    cross(posed(i1, tp), wall(db, p)),
                ];
                smooth_face(&mut m, &l4, &n4);
            }
        }
    }
    // The refusal is decided HERE, on the wall faces alone and before the caps
    // join them — see [`check_walls`] for why the caps must stay out of it.
    if check && !caps.is_empty() {
        check_walls(&m, &pts)?;
    }
    if !rail_closed {
        for cap in &caps {
            let first: Vec<u32> = cap.iter().rev().map(|&i| rings[0][i]).collect();
            m.face(&first);
            let last: Vec<u32> = cap.iter().map(|&i| rings[n - 1][i]).collect();
            m.face(&last);
        }
    }
    m.recalc_normals();
    Ok(m)
}

/// Extrude an OPEN path straight up (+Z) into a ruled wall Surface — no caps
/// (`realize.py::_extrude_wall`).
///
/// The reference builds the wall in the PROFILE's own frame and poses it with
/// the accumulated transform afterwards, exactly like `revolve`, so an offset or
/// rotated extrude lands in the right place. A profile that is not a `Path` of
/// at least two points has no wall, and the reference returns no mesh.
fn extrude_wall(prof: Option<&Geo>, height: f64, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let Some(g) = prof else { return Ok(None) };
    let (base, pmat) = unwrap_xf(g);
    let Some(pts) = base.and_then(path_points) else {
        return Ok(None);
    };
    if pts.len() < 2 {
        return Ok(None);
    }
    let sides = chain_sides(base, &pts, &pmat);
    let pts: Vec<Vec3> = pts.iter().map(|&p| pmat.xform_point(p)).collect();
    let mut m = Mesh::new();
    let bot: Vec<u32> = pts.iter().map(|&p| m.vert(p)).collect();
    let top: Vec<u32> = pts
        .iter()
        .map(|&p| m.vert([p[0], p[1], p[2] + height]))
        .collect();
    for i in 0..pts.len() - 1 {
        let up = [0.0, 0.0, 1.0];
        let (n0, n1) = (cross(sides[i].0, up), cross(sides[i].1, up));
        smooth_face(&mut m, &[bot[i], bot[i + 1], top[i + 1], top[i]], &[n0, n1, n1, n0]);
    }
    m.recalc_normals();
    m.transform(mat);
    Ok(Some(m))
}

/// An open profile's 3-D point chain in its own frame — the meridian a
/// `revolve` lathes (`realize.py::_open_profile_obj`).
/// `(chain, closed)` — a chain whose first and last points coincide loses the
/// repeated point and reports CLOSED (the third field holds the step tangents), because the reference then links the wrap
/// edge `(v[-1], v[0])` and the lathe closes into a solid rather than a shell.
fn open_profile_points(prof: Option<&Geo>) -> Option<(Vec<Vec3>, bool, Sides)> {
    let (base, mat) = unwrap_xf(prof?);
    let raw = path_points(base?)?;
    let mut pts: Vec<Vec3> = raw
        .iter()
        .map(|&p| mat.xform_point(p))
        .collect();
    if pts.len() < 2 {
        return None;
    }
    let sides = chain_sides(base, &raw, &mat);
    let closed = closed_loop(&pts);
    if closed {
        pts.pop();
    }
    Some((pts, closed, sides))
}

/// True when every edge of the triangle soup has exactly two incident
/// triangles, so the mesh is a closed surface with no boundary edge.
fn is_closed_surface(m: &Mesh) -> bool {
    use std::collections::HashMap;
    if m.tris.is_empty() {
        return false;
    }
    let mut count: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            *count.entry(key).or_insert(0) += 1;
        }
    }
    count.values().all(|&n| n == 2)
}

/// Lathe a profile about Z — the port of the Blender `SCREW` modifier the
/// reference drives (`realize.py`, the `Revolve` arm): `steps = CYL_SEG`,
/// `axis = Z`, `use_merge_vertices = True`.
///
/// A FULL turn (|angle| within 1e-9 of 2π) closes the loop: the last ring IS
/// the first, which is exactly what merge-vertices does to the seam. A partial
/// turn keeps `steps + 1` distinct rings and caps the two open ends when the
/// meridian is a closed loop.
fn bm_revolve(prof: Option<&Geo>, angle: f64, steps: impl Fn(f64, f64) -> usize) -> Result<Mesh, String> {
    // a FILLED region revolves as a solid: its boundary loop is the meridian.
    let (chain, chain_closed, sides) = match open_profile_points(prof) {
        Some(pc) => pc,
        None => {
            let region = match prof {
                Some(g) => detail::aside(|| realize_in(g, &Mat4::IDENT))?,
                None => None,
            };
            let m = region.ok_or_else(|| "revolve: no profile".to_string())?;
            let loops = boundary_loops(&m);
            let l = loops
                .into_iter()
                .next()
                .ok_or_else(|| "revolve: profile has no boundary".to_string())?;
            let sides = loop_sides(&m, &l);
            (l.iter().map(|&i| m.pos[i]).collect::<Vec<Vec3>>(), true, sides)
        }
    };
    if chain.len() < 2 {
        return Err("revolve: meridian too short".into());
    }
    let full = (angle.abs() - 2.0 * core::f64::consts::PI).abs() < 1e-9;
    // one count for the whole meridian, from its widest point
    let widest = chain.iter().map(|p| libm::hypot(p[0], p[1])).fold(0.0, f64::max);
    let steps = steps(widest, if full { core::f64::consts::TAU } else { angle });
    let nring = if full { steps } else { steps + 1 };
    let mut m = Mesh::new();
    // `use_merge_vertices`: a meridian point nearer the axis than the SCREW
    // `merge_threshold` (its default, 0.01 stored as f32) is ONE vertex, snapped
    // exactly onto the axis at `(0, 0, z)` and shared by every ring. Measured on
    // Blender 5.2.2: r = 0.0099 merges, r = 0.0101 does not, and a small ring
    // whose chord is under 0.01 does not merge (the merge is radial, not a merge
    // by distance). A quad with one merged end is then a triangle, and a quad
    // with two merged ends (a meridian edge ON the axis) has no face — Blender
    // keeps it as a wire edge, which carries no triangle (RESEARCH, the SCREW
    // on-axis merge entry).
    let merge_r = f64::from(0.01f32);
    let on_axis: Vec<bool> = chain
        .iter()
        .map(|p| p[0] * p[0] + p[1] * p[1] < merge_r * merge_r)
        .collect();
    let mut rings: Vec<Vec<u32>> = Vec::with_capacity(nring);
    for s in 0..nring {
        let a = angle * (s as f64) / (steps as f64);
        let (c, si) = (libm::cos(a), libm::sin(a));
        let ring: Vec<u32> = chain
            .iter()
            .enumerate()
            .map(|(k, p)| match (on_axis[k], rings.first()) {
                (true, Some(r0)) => r0[k],
                (true, None) => m.vert([0.0, 0.0, p[2]]),
                (false, _) => m.vert([p[0] * c - p[1] * si, p[0] * si + p[1] * c, p[2]]),
            })
            .collect();
        rings.push(ring);
    }
    let nseg = if full { nring } else { nring - 1 };
    let nc = chain.len();
    let csteps = if chain_closed { nc } else { nc - 1 };
    for s in 0..nseg {
        let (a, b) = (&rings[s], &rings[(s + 1) % nring]);
        for k in 0..csteps {
            let k1 = (k + 1) % nc;
            // The normal at the meridian point `j`, at the sweep parameter `u`,
            // is normal to the meridian tangent and to the motion `ẑ × p` of the
            // point. A pole has no motion: it reads the direction of the facet's
            // middle, where every point of its step moves the same way.
            let at = |j: usize, t: Vec3, u: f64| {
                let u = if on_axis[j] { s as f64 + 0.5 } else { u };
                let q = if on_axis[j] { chain[if j == k { k1 } else { k }] } else { chain[j] };
                let g = angle * u / (steps as f64);
                let (c, si) = (libm::cos(g), libm::sin(g));
                let turn = |v: Vec3| [v[0] * c - v[1] * si, v[0] * si + v[1] * c, v[2]];
                let q = turn(q);
                cross([-q[1], q[0], 0.0], turn(t))
            };
            let (t0, t1) = sides[k];
            let (u0, u1) = (s as f64, (s + 1) as f64);
            match (on_axis[k], on_axis[k1]) {
                (true, true) => {}
                (true, false) => smooth_face(
                    &mut m,
                    &[a[k], a[k1], b[k1]],
                    &[at(k, t0, u0), at(k1, t1, u0), at(k1, t1, u1)],
                ),
                (false, true) => smooth_face(
                    &mut m,
                    &[a[k], a[k1], b[k]],
                    &[at(k, t0, u0), at(k1, t1, u0), at(k, t0, u1)],
                ),
                (false, false) => smooth_face(
                    &mut m,
                    &[a[k], a[k1], b[k1], b[k]],
                    &[at(k, t0, u0), at(k1, t1, u0), at(k1, t1, u1), at(k, t0, u1)],
                ),
            }
        }
    }
    if !full && chain_closed {
        let first: Vec<u32> = rings[0].clone();
        m.face(&first);
        let mut last: Vec<u32> = rings[nring - 1].clone();
        last.reverse();
        m.face(&last);
    }
    // The quads above wind as `∂meridian × ∂ring`, where `∂ring` follows the
    // sign of `angle`. The spec front of a revolved sheet is `∂p1 × ∂p2` with
    // `p1` = the sweep angle, right-hand about +Z, and `p2` = the meridian
    // parameter (op-sem §3.4), so the front is `θ̂ × ∂meridian` whatever the
    // sign of `angle`. For `angle < 0` the quads already wind that way; for
    // `angle > 0` they wind the other way, and the flip below corrects it.
    // A lathe that closes (a full turn, or a sector capped by a closed
    // meridian) denotes a SOLID instead, and a solid winds OUTWARD whatever the
    // meridian direction or the rotation sense: the signed volume decides.
    // RESEARCH, "A revolved solid winds OUTWARD".
    if is_closed_surface(&m) {
        m.orient_outward();
    } else if angle > 0.0 {
        m.flip();
    }
    Ok(m)
}

/// The 3-D boundary vertex loops of a profile, its own transform baked
/// (`realize.py::_profile_loops_3d`): a filled region through its realized
/// face, a `Path` through its point chain.
/// Each loop comes with the outline tangents of its steps.
fn profile_loops_3d(g: Option<&Geo>) -> Result<Vec<(Vec<Vec3>, Sides)>, String> {
    let Some(g) = g else { return Ok(Vec::new()) };
    if let Ok(Some(m)) = detail::aside(|| realize_in(g, &Mat4::IDENT)) {
        if !m.tris.is_empty() {
            return Ok(profile_loops(&m, unwrap_xf(g).0)
                .into_iter()
                .map(|l| (l.iter().map(|&i| m.pos[i]).collect(), loop_sides(&m, &l)))
                .collect());
        }
    }
    let (base, mat) = unwrap_xf(g);
    if let Some(raw) = base.and_then(path_points) {
        let mut sides = chain_sides(base, &raw, &mat);
        let mut pts: Vec<Vec3> = raw.iter().map(|&p| mat.xform_point(p)).collect();
        if closed_loop(&pts) {
            pts.pop();
        } else if let (Some(&a), Some(&b)) = (pts.last(), pts.first()) {
            // the loft closes an open chain with a straight step
            let c = unit(sub(b, a));
            sides.push((c, c));
        }
        return Ok(vec![(pts, sides)]);
    }
    Ok(Vec::new())
}

/// A profile is a FILL (a region that caps to a Solid) unless it is a `Path`
/// outline, which lofts to an uncapped shell (`realize.py::_is_fill`).
fn is_fill(g: Option<&Geo>) -> bool {
    match g {
        None => true,
        Some(x) => !matches!(unwrap_xf(x).0, Some(Geo::Path { .. })),
    }
}

/// Ruled stitching between two closed rings (`bmesh.ops.bridge_loops`).
///
/// Blender's operator aligns the two loops before it walks them. This port
/// makes that alignment explicit: it tries both traversal DIRECTIONS of `rb`
/// and every rotational OFFSET of the ring with more samples (`rb` when they have
/// the same count), and keeps the pairing with the smallest total
/// squared distance — the pairing a reader would call "the obvious one". Rings
/// of different lengths pair by PROPORTIONAL index, which is the reference's
/// documented "best-effort" for a mismatched count.
///
/// THE DIAGONAL. The operator walks both loops in one common direction and makes
/// each quad `[b, b_next, a_next, a]`, so the diagonal runs from `b` to the NEXT
/// corner of `a`. It takes the direction whose loop normals point from `rb` to
/// `ra`. Two caps outvote that choice when they agree with each other: the walk
/// then follows the cap faces, which `capped` says are `ra` and the reverse of
/// `rb`. The code below computes the same direction, and starts each quad at the
/// corner that gives the same diagonal. It keeps the winding of the band.
///
/// `sa` and `sb` hold the outline tangents of the steps of each ring. A band is
/// ruled, so its normal at a corner is normal to the outline tangent there and
/// to the ruling, the line to the paired point of the other ring.
fn bridge_rings(
    m: &mut Mesh,
    (ra, sa): (&[u32], &[(Vec3, Vec3)]),
    (rb, sb): (&[u32], &[(Vec3, Vec3)]),
    capped: bool,
) {
    let (na, nb) = (ra.len(), rb.len());
    if na < 3 || nb < 3 {
        return;
    }
    let pa: Vec<Vec3> = ra.iter().map(|&i| m.pos[i as usize]).collect();
    let pb: Vec<Vec3> = rb.iter().map(|&i| m.pos[i as usize]).collect();
    let steps = na.max(nb);
    let map_b = |k: usize, off: usize, rev: bool| -> usize {
        let j = (k * nb) / steps;
        let j = if rev { (nb - j) % nb } else { j };
        if na > nb { j } else { (j + off) % nb }
    };
    // a coarse ring has too few starts to fit a fine one, so the fine one moves
    let map_a = |k: usize, off: usize| -> usize {
        if na > nb { (k + off) % na } else { (k * na) / steps }
    };
    let mut best = (f64::INFINITY, 0usize, false);
    for rev in [false, true] {
        for off in 0..steps {
            let mut cost = 0.0;
            for k in 0..steps {
                let d = sub(pa[map_a(k, off)], pb[map_b(k, off, rev)]);
                cost += dot(d, d);
            }
            if cost < best.0 {
                best = (cost, off, rev);
            }
        }
    }
    let (_, off, rev) = best;
    // `along`: the operator's walk follows the order of `ra`.
    let along = if capped && !rev {
        true
    } else {
        let (na, mut nb_) = (unit(newell(&pa)), unit(newell(&pb)));
        if rev {
            nb_ = muls(nb_, -1.0);
        }
        dot(add(na, nb_), sub(mean(&pa), mean(&pb))) >= 0.0
    };
    for k in 0..steps {
        let k1 = (k + 1) % steps;
        let a0 = ra[map_a(k, off)];
        let a1 = ra[map_a(k1, off)];
        let b0 = rb[map_b(k, off, rev)];
        let b1 = rb[map_b(k1, off, rev)];
        // the tangents at the two ends of the step `i` to `j` of a ring, in the
        // direction of the walk; a ring that rests has no step, and the point
        // takes the tangent of the outline's next step
        let step = |s: &[(Vec3, Vec3)], n: usize, i: usize, j: usize| {
            if j == (i + 1) % n || i == j {
                s[i]
            } else {
                (muls(s[j].1, -1.0), muls(s[j].0, -1.0))
            }
        };
        let (ia, ja) = (map_a(k, off), map_a(k1, off));
        let (ta0, ta1) = step(sa, na, ia, ja);
        let (tb0, tb1) = step(sb, nb, map_b(k, off, rev), map_b(k1, off, rev));
        let at = |v: u32| m.pos[v as usize];
        let (r0, r1) = (sub(at(b0), at(a0)), sub(at(b1), at(a1)));
        // a point that rests ends two rulings, and it takes their mean
        let pair = |rests: bool| if rests { [add(r0, r1); 2] } else { [r0, r1] };
        let (qa, qb) = (pair(a0 == a1), pair(b0 == b1));
        let (na0, na1) = (cross(ta0, qa[0]), cross(ta1, qa[1]));
        let (nb0, nb1) = (cross(tb0, qb[0]), cross(tb1, qb[1]));
        let (mut face, mut normals) = if along {
            (vec![b0, a0, a1, b1], vec![nb0, na0, na1, nb1])
        } else {
            (vec![a0, a1, b1, b0], vec![na0, na1, nb1, nb0])
        };
        // a ring that rests gives a triangle. A face with a repeated corner agrees with
        // each neighbour, whatever its side, and `recalc_normals` then turns wrong faces.
        if let Some(i) = (0..4).find(|&i| face[i] == face[(i + 1) % 4]) {
            face.remove(i);
            normals.remove(i);
        }
        smooth_face(m, &face, &normals);
    }
}

/// A `Path` profile under any transforms (`loft.py::path_section`): its samples
/// and its exact curve. `None` for a region.
fn path_section(g: Option<&Geo>) -> Option<(Vec<Vec3>, loft::Section)> {
    let (base, mat) = unwrap_xf(g?);
    let Some(p @ Geo::Path { pieces, .. }) = base else { return None };
    let pts = path_points(p).filter(|v| !v.is_empty())?;
    let pcs = if pieces.is_empty() { loft::lines(&pts) } else { pieces.clone() };
    let world = pts.iter().map(|&q| mat.xform_point(q)).collect();
    Some((world, (pcs, mat)))
}

/// The open sheet between two paired sections (`realize.py::_bm_loft_sheet`): one
/// quad for each step, wound to the side that the chart calls the front
/// (`chart::loft_ribbon`, profile × ruling). Two equal consecutive samples share
/// one vertex. `sides` holds the section tangents of each step.
fn bm_loft_sheet(pairs: &[loft::Pair], sides: &[loft::StepSides]) -> Mesh {
    let mut m = Mesh::new();
    let mut col = |side: fn(&loft::Pair) -> Vec3| -> Vec<u32> {
        let mut out: Vec<u32> = Vec::with_capacity(pairs.len());
        for (k, pr) in pairs.iter().enumerate() {
            let p = side(pr);
            let same = k > 0 && p == side(&pairs[k - 1]);
            out.push(if same { out[k - 1] } else { m.vert(p) });
        }
        out
    };
    let (a, b) = (col(|p| p.0), col(|p| p.1));
    for k in 0..pairs.len().saturating_sub(1) {
        let mut f = vec![a[k], a[k + 1], b[k + 1], b[k]];
        f.dedup(); // the two columns share no vertex, so equal ones are adjacent
        let n = sheet_normals(&m, &f, pairs[k], pairs[k + 1], &sides[k]);
        smooth_face(&mut m, &f, &n);
    }
    m
}

/// The surface normals at the corners `f` of one step of an open loft sheet
/// (`shade.py::sheet_facet`): profile × ruling. A section that is one point has no
/// tangent, so it reads the other one, and its corner takes the mean of the step.
fn sheet_normals(m: &Mesh, f: &[u32], p0: loft::Pair, p1: loft::Pair, side: &loft::StepSides) -> Vec<Vec3> {
    const ZERO: Vec3 = [0.0; 3];
    let at = |q: loft::Pair, ta: Vec3, tb: Vec3| {
        let rule = sub(q.1, q.0);
        let (pa, pb) = (if ta == ZERO { tb } else { ta }, if tb == ZERO { ta } else { tb });
        (shade::unit(cross(pa, rule)), shade::unit(cross(pb, rule)))
    };
    let ((a0, a1), (b0, b1)) = *side;
    let (n0, n1) = (at(p0, a0, b0), at(p1, a1, b1));
    let corners = [(p0.0, n0.0), (p1.0, n1.0), (p1.1, n1.1), (p0.1, n0.1)];
    f.iter()
        .map(|&v| {
            let p = m.pos[v as usize];
            corners.iter().filter(|(q, _)| *q == p).fold(ZERO, |s, (_, n)| add(s, *n))
        })
        .collect()
}

/// [`profile_loops_3d`], and the exact outline for a region with rounded corners
/// ([`loft::rounded`]): at the canonical step count of a loft (op-sem §3.4).
fn loft_loops(g: Option<&Geo>) -> Result<Vec<(Vec<Vec3>, Sides)>, String> {
    let Some((pieces, mat)) = g.and_then(|g| loft::rounded(g, false)) else { return profile_loops_3d(g) };
    let mut pts = crate::curve::sample_pieces(&pieces);
    let sides = shade::xform_sides(&shade::path_sides(&pieces, &pts), &mat);
    pts.pop();
    Ok(vec![(pts.into_iter().map(|p| mat.xform_point(p)).collect(), sides)])
}

/// Do all vertices of `m` lie in one plane (`realize.py::_mesh_plane`)?
fn is_flat(m: &Mesh) -> bool {
    let n = m.tris.iter().fold([0.0; 3], |n, t| {
        let [a, b, c] = t.map(|i| m.pos[i as usize]);
        add(n, cross(sub(b, a), sub(c, a)))
    });
    let n = unit(n);
    dot(n, n) > 0.0 && m.pos.iter().all(|&p| dot(sub(p, m.pos[0]), n).abs() <= 1e-4)
}

/// `round(r)` of the flat region `child` (`realize.py::_rounded_region`): ONE face on its
/// exact outline. It faces the same way as the sharp region. The steps of its arcs carry the
/// tangents of the arcs.
fn rounded_region(g: &Geo, child: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let Some(old) = realize_in(child, mat)? else { return Ok(None) };
    let up = |m: &Mesh| {
        m.tris.iter().fold([0.0; 3], |n, t| {
            let [a, b, c] = t.map(|i| m.pos[i as usize]);
            add(n, cross(sub(b, a), sub(c, a)))
        })
    };
    let (pieces, _) = loft::rounded(g, true).ok_or(loft::NO_ROUND)?;
    let steps: Vec<usize> = pieces
        .iter()
        .map(|p| match p {
            crate::geo::Piece::Arc { radius, .. } => loft::region_steps(p, detail::ring(*radius, CYL_SEG)),
            _ => loft::region_steps(p, CYL_SEG),
        })
        .collect();
    let mut pts: Vec<Vec3> = vec![crate::curve::piece_point(&pieces[0], 0.0)];
    for (pc, &n) in pieces.iter().zip(&steps) {
        pts.extend(&crate::curve::sample_piece(pc, n)[1..]);
    }
    let mut m = Mesh::new();
    for (w, t) in pts.windows(2).zip(shade::path_sides_at(&pieces, &pts, &steps)) {
        m.field.push_rim(w[0], w[1], t);
    }
    pts.pop();
    let ring: Vec<u32> = pts.into_iter().map(|p| m.vert(p)).collect();
    m.face(&ring);
    m.transform(mat);
    if dot(up(&m), up(&old)) < 0.0 {
        m.flip();
    }
    Ok(Some(m))
}

/// The flat region where the plane `(point, normal)` cuts a solid (`realize.py::_section`),
/// with its front on the side of `normal`. The kernel cuts the solid with the half space
/// behind the plane, and the region is the faces that lie ON the plane. `point` defaults to
/// the centre of the bounds. The plane lies in the frame of the solid, so `mat` moves both.
fn section_mesh(
    solid: &Geo,
    point: Option<Vec3>,
    normal: Vec3,
    mat: &Mat4,
) -> Result<Option<Mesh>, String> {
    let Some(m) = detail::aside(|| realize_in(solid, &Mat4::IDENT))? else { return Ok(None) };
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let centre: Vec3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
    let at = point.unwrap_or(centre);
    let n = unit(normal);
    let reach = 2.0 * (norm(sub(hi, lo)) + norm(sub(at, centre))).max(1e-6);
    let mut behind = Mesh::new();
    let turn = crate::eval::align_z(n);
    let slab = Geo::Prim {
        kind: "box".into(),
        params: serde_json::json!({ "min": [-reach, -reach, -reach], "max": [reach, reach, 0.0] }),
        x: None,
    };
    if let Some(s) = realize_in(&slab, &Mat4::translate(at).matmul(&turn))? {
        behind = s;
    }
    let Some(cut) = crate::csg::boolean(&m, &behind, "intersect")? else { return Ok(None) };
    let on = |p: Vec3| dot(sub(p, at), n).abs() < 1e-6 * reach;
    let mut out = Mesh::new();
    let mut own: std::collections::HashMap<u32, u32> = Default::default();
    for t in cut.tris.iter().filter(|t| t.iter().all(|&v| on(cut.pos[v as usize]))) {
        let t = t.map(|v| *own.entry(v).or_insert_with(|| out.vert(cut.pos[v as usize])));
        out.face(&t);
    }
    out.transform(mat);
    Ok((!out.tris.is_empty()).then_some(out))
}

/// Skin between two profiles (`realize.py::_bm_loft`). Two FILLED regions cap
/// to a Solid; two CLOSED loops with a `Path` outline give an uncapped tube; two
/// OPEN Paths give a sheet. A profile that has nothing to loft is refused.
///
/// NOT GRADED by `mesh_equiv` today: no corpus part realizes a `Loft` node
/// directly — every corpus `loft(` is consumed as a Surface chart or folded
/// into a boolean, so its part SKIPs on the enclosing node. The stitching is
/// therefore verified only by this module's own tests.
fn bm_loft(a: Option<&Geo>, b: Option<&Geo>) -> Result<Mesh, String> {
    let (sa, sb) = (path_section(a), path_section(b));
    if let (Some((qa, ca)), Some((qb, cb))) = (&sa, &sb) {
        if loft::topology(qa, qb)? == loft::Kind::Open {
            return Ok(bm_loft_sheet(&loft::sheet_pairs(ca, cb), &loft::sheet_sides(ca, cb)));
        }
    }
    let (la, lb) = (loft_loops(a)?, loft_loops(b)?);
    let (pa, sides_a) = la.first().ok_or_else(|| loft::no_outline_msg("first"))?;
    let (pb, sides_b) = lb.first().ok_or_else(|| loft::no_outline_msg("second"))?;
    // an open Path beside a region
    if [&sa, &sb].iter().any(|s| s.as_ref().is_some_and(|q| loft::kind(&q.0) == loft::Kind::Open)) {
        return Err(loft::TOPOLOGY_MSG.into());
    }
    for (p, which) in [(pa, "first"), (pb, "second")] {
        if p.len() < 3 {
            return Err(loft::short_ring_msg(which));
        }
    }
    let mut m = Mesh::new();
    let ra: Vec<u32> = pa.iter().map(|&p| m.vert(p)).collect();
    let rb: Vec<u32> = pb.iter().map(|&p| m.vert(p)).collect();
    let capped = is_fill(a) && is_fill(b);
    bridge_rings(&mut m, (&ra, sides_a), (&rb, sides_b), capped);
    if capped {
        m.face(&ra);
        let mut back: Vec<u32> = rb.clone();
        back.reverse();
        m.face(&back);
        m.recalc_normals();
    }
    Ok(m)
}

/// `loft([a, b, c, …])`: the ONE mesh of [`loft::skin`]
/// (`realize.py::_bm_loft_n`). Its faces carry their side.
pub(crate) fn bm_loft_n(curves: &[Vec<crate::geo::Piece>], ruled: bool, capped: bool) -> Mesh {
    let skin = loft::skin(curves, ruled, capped);
    let mut m = Mesh::new();
    m.pos = skin.verts;
    for (f, n) in &skin.faces {
        match n {
            Some(n) => smooth_face(&mut m, f, n),
            None => m.face(f),
        }
    }
    m
}

// --------------------------------------------------------------------------- //
//  fracture — dice a solid into fragments, then intersect each cell            //
// --------------------------------------------------------------------------- //

/// The world-space AABB of a realized mesh (`realize.py::_mesh_bbox`).
pub(crate) fn mesh_bbox(m: &Mesh) -> Option<(Vec3, Vec3)> {
    if m.pos.is_empty() {
        return None;
    }
    let mut lo = m.pos[0];
    let mut hi = m.pos[0];
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Some((lo, hi))
}

/// `n` deterministic 3-D seed points inside `[lo, hi]` (`realize.py::_seeds3d`).
/// `voronoi` relaxes them by three Lloyd steps on an 8³ probe grid, so the
/// shards come out evenly sized; `poisson` throws darts for blue noise; any
/// other spelling keeps the plain hashed points.
fn seeds3d(n: usize, seed: f64, dist: &str, lo: Vec3, hi: Vec3) -> Vec<Vec3> {
    let dims = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let pt = |i: usize, salt: f64| -> Vec3 {
        [
            lo[0] + crate::vocab::hash01(&[seed, i as f64, 0.0, salt]) * dims[0],
            lo[1] + crate::vocab::hash01(&[seed, i as f64, 1.0, salt]) * dims[1],
            lo[2] + crate::vocab::hash01(&[seed, i as f64, 2.0, salt]) * dims[2],
        ]
    };
    let mut pts: Vec<Vec3> = (0..n).map(|i| pt(i, 0.0)).collect();
    if dist == "poisson" {
        let r = 0.55 * (dims[0] * dims[1] * dims[2] / (n.max(1) as f64)).cbrt();
        let r2 = r * r;
        let mut acc: Vec<Vec3> = Vec::new();
        let mut tries = 0usize;
        while acc.len() < n && tries < n * 40 {
            let c = pt(tries, 7.0);
            if acc.iter().all(|a| {
                let d = sub(c, *a);
                dot(d, d) > r2
            }) {
                acc.push(c);
            }
            tries += 1;
        }
        if !acc.is_empty() {
            pts = acc;
        }
    } else if dist == "voronoi" {
        let mut gp: Vec<Vec3> = Vec::with_capacity(512);
        for i in 0..8 {
            for j in 0..8 {
                for k in 0..8 {
                    gp.push([
                        lo[0] + (i as f64 + 0.5) / 8.0 * dims[0],
                        lo[1] + (j as f64 + 0.5) / 8.0 * dims[1],
                        lo[2] + (k as f64 + 0.5) / 8.0 * dims[2],
                    ]);
                }
            }
        }
        for _ in 0..3 {
            let mut acc = vec![([0.0f64; 3], 0usize); pts.len()];
            for q in &gp {
                let mut bi = 0usize;
                let mut bd = f64::INFINITY;
                for (si, s) in pts.iter().enumerate() {
                    let d = sub(*q, *s);
                    let d = dot(d, d);
                    if d < bd {
                        bd = d;
                        bi = si;
                    }
                }
                for (k, qk) in q.iter().enumerate() {
                    acc[bi].0[k] += qk;
                }
                acc[bi].1 += 1;
            }
            pts = acc
                .iter()
                .zip(pts.iter())
                .map(|((s, c), p)| {
                    if *c > 0 {
                        [s[0] / *c as f64, s[1] / *c as f64, s[2] / *c as f64]
                    } else {
                        *p
                    }
                })
                .collect();
        }
    }
    pts
}

/// Split a solid into fragment solids, joined into one mesh
/// (`realize.py::_fracture`). `dist:grid` dices the AABB into `nx×ny×nz`
/// blocks; `voronoi` / `poisson` carve `count` organic shards, each the
/// intersection of the solid with one convex Voronoi cell. `gap` is the kerf:
/// an interior cut recedes by `gap/2` per side so the crack reads, and the
/// outer surface — trimmed by the solid itself — stays untouched.
fn fracture(src: &Mesh, g: &Geo) -> Result<Option<Mesh>, String> {
    let Some((lo, hi)) = mesh_bbox(src) else {
        return Ok(None);
    };
    let mut out = Mesh::new();
    let mut any = false;
    for cell in &fracture_cells(lo, hi, g)? {
        if let Some(mut frag) = crate::csg::boolean(src, cell, "intersect")? {
            if !frag.tris.is_empty() {
                // each fragment reads the one field of the source, set below
                frag.field = NormalField::default();
                out.extend(&frag);
                out.copies.push((out.copies.len() as u32, out.tris.len() as u32));
                any = true;
            }
        }
    }
    out.field = src.field.clone();
    Ok(if any { Some(out) } else { None })
}

/// Is the value the pieces of one `fracture`, moved or cut?
fn holds_pieces(g: &Geo) -> bool {
    match g {
        Geo::Fracture { .. } => true,
        Geo::Xf { child: Some(c), .. } => holds_pieces(c),
        Geo::Weld { items, .. } | Geo::Group { items, .. } => matches!(&items[..], [one] if holds_pieces(one)),
        Geo::Op { op, a: Some(a), .. } => op != "union" && holds_pieces(a),
        _ => false,
    }
}

/// A cut of the pieces of a `fracture` is the cut of each piece. With no `gap:` the pieces touch,
/// and the f32 rounding makes them cross, so together they are no operand (AF-381).
fn cut_each_piece(pieces: &Mesh, by: &Mesh, op: &str) -> Result<Option<Mesh>, String> {
    let mut out = Mesh::new();
    let mut start = 0;
    for &(_, end) in &pieces.copies {
        let mut one = Mesh { field: pieces.field.clone(), ..Mesh::default() };
        for t in start..end {
            let ids = pieces.tris[t as usize].map(|v| one.vert(pieces.pos[v as usize]));
            one.push_tri_from(ids, pieces, t as usize);
        }
        start = end;
        one.mark_kernel_output(); // the kernel made each piece, and a pose keeps the exemption
        if let Some(mut m) = crate::csg::boolean(&one, by, op)? {
            if out.tris.is_empty() {
                out.field = std::mem::take(&mut m.field);
            }
            m.field = NormalField::default();
            out.extend(&m);
            out.copies.push((out.copies.len() as u32, out.tris.len() as u32));
        }
    }
    Ok((!out.tris.is_empty()).then_some(out))
}

/// The cells of the `Geo::Fracture` `g` over the box from `lo` to `hi`: convex solids that
/// together cover the box, less the gap.
pub(crate) fn fracture_cells(lo: Vec3, hi: Vec3, g: &Geo) -> Result<Vec<Mesh>, String> {
    let Geo::Fracture {
        dist,
        count,
        nx,
        ny,
        nz,
        gap,
        seed,
        ..
    } = g
    else {
        return Err("fracture: not a Fracture node".into());
    };
    // The voronoi/poisson refusal that stood here lifted on 2026-08-05: the
    // reference's `_convex_cell` now caps each section as it cuts it (the
    // single-cap-at-the-end defect is fixed at the source) and the fracture
    // goldens are rebaked from the corrected cells. `fracture_probe::tie_down`
    // tiles its kerf-0 block exactly on both sides.
    let half = gap * 0.5;
    let mut cells: Vec<Mesh> = Vec::new();
    if dist == "grid" {
        let (nx, ny, nz) = ((*nx).max(1) as usize, (*ny).max(1) as usize, (*nz).max(1) as usize);
        let d = [
            (hi[0] - lo[0]) / nx as f64,
            (hi[1] - lo[1]) / ny as f64,
            (hi[2] - lo[2]) / nz as f64,
        ];
        for i in 0..nx {
            for j in 0..ny {
                for k in 0..nz {
                    let ijk = [i, j, k];
                    let n = [nx, ny, nz];
                    let mut c0 = [0.0f64; 3];
                    let mut c1 = [0.0f64; 3];
                    for a in 0..3 {
                        c0[a] = lo[a]
                            + ijk[a] as f64 * d[a]
                            + if ijk[a] > 0 { half } else { -1e-3 };
                        c1[a] = lo[a] + (ijk[a] + 1) as f64 * d[a]
                            - if ijk[a] < n[a] - 1 { half } else { -1e-3 };
                    }
                    if (0..3).any(|a| c1[a] <= c0[a]) {
                        continue;
                    }
                    cells.push(bm_box(c0, c1));
                }
            }
        }
    } else {
        // organic shards: the Voronoi partition of `count` seeds, each cell the
        // expanded AABB clipped by every perpendicular bisector, shifted toward
        // the seed by gap/2 to open the crack.
        let mrg: Vec<f64> = (0..3).map(|a| 0.05 * (hi[a] - lo[a]) + 1e-3).collect();
        let elo = [lo[0] - mrg[0], lo[1] - mrg[1], lo[2] - mrg[2]];
        let ehi = [hi[0] + mrg[0], hi[1] + mrg[1], hi[2] + mrg[2]];
        let seeds = seeds3d((*count).max(1) as usize, *seed, dist, lo, hi);
        for (si, s) in seeds.iter().enumerate() {
            let mut planes: Vec<(Vec3, Vec3)> = Vec::new();
            for (sj, o) in seeds.iter().enumerate() {
                if sj == si {
                    continue;
                }
                let d = sub(*o, *s);
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if l < 1e-9 {
                    continue;
                }
                let no = [d[0] / l, d[1] / l, d[2] / l];
                let mid = [
                    (s[0] + o[0]) / 2.0,
                    (s[1] + o[1]) / 2.0,
                    (s[2] + o[2]) / 2.0,
                ];
                planes.push((
                    [
                        mid[0] - no[0] * half,
                        mid[1] - no[1] * half,
                        mid[2] - no[2] * half,
                    ],
                    no,
                ));
            }
            if let Some(c) = crate::csg::convex_cell(elo, ehi, &planes) {
                cells.push(c);
            }
        }
    }
    Ok(cells)
}

// --------------------------------------------------------------------------- //
//  the dispatcher                                                              //
// --------------------------------------------------------------------------- //

/// Flatten nested `weld` folds into operand leaves + fillet radii
/// (`_weld_leaves`, realize.py:1482). `smin` is NOT flattened — it is binary
/// and realized recursively, so per-pair `k` is honoured.
fn weld_leaves<'g>(g: &'g Geo, acc: &mut Vec<&'g Geo>, fillets: &mut Vec<f64>) {
    if let Geo::Weld { items, fillet } = g {
        fillets.push(*fillet);
        for it in items {
            weld_leaves(it, acc, fillets);
        }
    } else {
        acc.push(g);
    }
}

/// Two `(point, unit normal)` planes lie in the SAME plane
/// (`_planes_coplanar`, realize.py:1474): parallel normals in either
/// orientation, coincident offset, both at the reference's 1e-3.
fn planes_coplanar(p: (Vec3, Vec3), q: (Vec3, Vec3)) -> bool {
    let ((p0, n0), (q0, n)) = (p, q);
    let d0 = dot(n0, p0);
    let d = dot(n, q0);
    dot(n0, n).abs() >= 1.0 - 1e-3 && (d - d0).abs().min((d + d0).abs()) <= 1e-3
}

/// Why a node that the evaluator gives has no mesh, in the author's words.
fn not_geometry(g: &Geo) -> String {
    match g {
        Geo::SurfaceSel { kind, .. } => format!(
            "`{kind}(…) on s` names a face to mount on or to paint, and it is not geometry: \
             `faces(s, normal: n)` gives a flat face as a Surface"
        ),
        Geo::SubSurf { .. } => "a patch `S @ (a..b, c..d)` is a place to mount on, and it is not \
                                geometry: write a smaller region"
            .into(),
        Geo::SideRef { .. } => "`S.front` and `S.back` name a side to mount on, and they are not \
                                geometry: use `S`"
            .into(),
        other => format!("this kernel builds no mesh for a `{}`", geo_kind(other)),
    }
}

/// The reference's type name for a geo node, the discriminant the provenance hash mixes
/// (`crate::select`).
pub(crate) fn geo_kind(g: &Geo) -> &'static str {
    match g {
        Geo::Mat4 { .. } => "Mat4",
        Geo::Prim { .. } => "Prim",
        Geo::Xf { .. } => "Xf",
        Geo::Group { .. } => "Group",
        Geo::Weld { .. } => "Weld",
        Geo::Hull { .. } => "Hull",
        Geo::Smin { .. } => "Smin",
        Geo::Offset { .. } => "Offset",
        Geo::Bevel { .. } => "Bevel",
        Geo::Op { .. } => "Op",
        Geo::Extrude { .. } => "Extrude",
        Geo::Path { .. } => "Path",
        Geo::Sweep { .. } => "Sweep",
        Geo::Revolve { .. } => "Revolve",
        Geo::Loft { .. } => "Loft",
        Geo::LoftN { .. } => "LoftN",
        Geo::Bridge { .. } => "Bridge",
        Geo::Edges { .. } => "Edges",
        Geo::Fracture { .. } => "Fracture",
        Geo::Shell { .. } => "Shell",
        Geo::MeshData { .. } => "MeshData",
        Geo::MaterialDef { .. } => "MaterialDef",
        Geo::TextureDef { .. } => "TextureDef",
        Geo::TexOp { .. } => "TexOp",
        Geo::Finish { .. } => "Finish",
        Geo::SurfaceSel { .. } => "SurfaceSel",
        Geo::SubSurf { .. } => "SubSurf",
        Geo::SideRef { .. } => "SideRef",
        Geo::Faces { .. } => "Faces",
        Geo::Fill { .. } => "Fill",
        Geo::Section { .. } => "Section",
    }
}

/// Realize one Geo tree to a world-space triangle mesh.
///
/// `Ok(None)` is the reference's "this node has no mesh of its own" — a bare
/// `Path` or `Edges` value, or an empty `Group`. `Err` names the first
/// unported node, which the CLI reports as the error of the part.
pub fn realize(g: &Geo) -> Result<Option<Mesh>, String> {
    realize_in(g, &Mat4::IDENT)
}

/// Realize one OPERAND of a kernel boolean (coordinator ruling A,
/// 2026-08-05, extended to `Group`), and a `weld` alone. A raw-geo Group VALUE is a
/// CONCATENATION, but the kernel's input gate refuses a
/// self-overlapping or non-manifold concatenation, and the honest operand is
/// the regularized union: when either flows into a boolean, this substitutes
/// the kernel fold-union of the CONSTITUENTS — each one individually clean —
/// never a repair of the concatenation's raw triangles. The fold is
/// BOTTOM-UP: a constituent that is itself a weld or Group recurses through
/// this same function, so it folds its OWN leaves into one solid before its
/// siblings see it — a flat fold over every leaf at every depth in one pass
/// accumulates quantize-weld error across many pairwise kernel unions
/// (`tower_crane`'s `mast_braces`: 8 nested 4-strut welds fail flattened into
/// one 32-leaf fold, and pass folded bottom-up). Everything else realizes as
/// its value:
///
/// * a FILLETED weld (`r > 0`) is already ONE closed SDF solid;
/// * an all-planar coplanar weld is already the planar 2-D union;
/// * a Group whose own concatenation already clears the kernel's input gate
///   (disjoint or cleanly-touching constituents) is used as-is;
/// * an `Xf` chain is peeled with the same composition as the `Xf` arm, so
///   `weld(…) |> move(…)` is seen through.
pub(crate) fn realize_boolean_operand(g: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let mut out = realize_boolean_operand_dispatch(g, mat)?;
    if let Some(m) = out.as_mut() {
        m.tex_fill_unclaimed();
        m.stamp(crate::select::prov_id(g));
    }
    Ok(out)
}

// --------------------------------------------------------------------------- //
//  the same-slab extrusion route                                               //
// --------------------------------------------------------------------------- //

/// One recognized leaf of a same-slab extrusion group.
struct SlabLeaf<'g> {
    /// The leaf's extrusion PROFILE, realized in the GROUP's frame — that is,
    /// under the leaf's own `Xf` chain alone, with the caller's `mat` left off.
    /// The chain is in-plane (see [`slab_leaf`]), so this mesh lies in one
    /// `z = const` plane and its XY coordinates are the exact 2-D profile.
    profile: Mesh,
    /// The `Geo::Extrude` node. Its id is what a leaf's WALL triangles carry on
    /// the 3-D fold path, so the 2-D route stamps the same id on the rim.
    node: &'g Geo,
}

/// The slab a leaf occupies in the group's frame: `(base z, height, ccw)`.
/// Every field must match BIT-FOR-BIT across the group.
type Slab = (f64, f64, bool);

/// One leaf's provenance id and the 2-D segments of its profile boundary — what
/// the rim attribution matches a wall triangle against.
type LeafBoundary = (u32, Vec<([f64; 2], [f64; 2])>);

/// The leaf transform couples nothing into or out of `z`: the third row is
/// exactly `(0, 0, 1, 0)`, and `x'`/`y'` do not read `z`.
///
/// This is the algebraic form of "the transform acts IN-PLANE only". `rotz`, an
/// XY translation and any in-plane linear map satisfy it; `rotx`, `roty`, a `z`
/// scale and a `z` move all break it. Every test is an exact `== 0.0` / `== 1.0`
/// — a transform that is merely CLOSE to in-plane is not recognized.
fn xf_is_in_plane(m: &Mat4) -> bool {
    let m = &m.m;
    m[2] == 0.0 && m[6] == 0.0 && m[8] == 0.0 && m[9] == 0.0 && m[10] == 1.0 && m[11] == 0.0
}

/// The 2-D signed area of triangle `t` of `m`, in XY.
fn area2(m: &Mesh, t: [u32; 3]) -> f64 {
    let (a, b, c) = (
        m.pos[t[0] as usize],
        m.pos[t[1] as usize],
        m.pos[t[2] as usize],
    );
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The total 2-D signed area of `m` in XY.
fn signed_area2(m: &Mesh) -> f64 {
    m.tris.iter().map(|t| area2(m, *t)).sum()
}

/// Recognize ONE leaf as an extrusion over a definite slab of the group's frame.
///
/// The predicate, in full:
///
/// * the leaf is an `Xf` chain over a `Geo::Extrude` that carries a profile.
///   The chain composes exactly as `realize_boolean_operand`'s `Xf` arm
///   composes it, but from the IDENTITY — the caller's `mat` is COMMON to every
///   leaf, so it cannot break the co-slab relation and is applied once, at the
///   end. Any other leaf kind (a prim, a nested weld, a boolean, a sweep) fails
///   here.
/// * every matrix in that chain passes [`xf_is_in_plane`], so the leaf's own
///   transform moves the profile inside its plane and nowhere else.
/// * the profile realizes, through the same `realize_in` call the
///   `Geo::Extrude` arm makes, to a non-empty mesh.
/// * EVERY vertex of that profile carries a BIT-IDENTICAL `z`. `solidify`
///   displaces along the corner-angle-weighted vertex normal, and a mesh whose
///   vertices share one `z` has every triangle normal exactly `[0, 0, ±1]` —
///   the cross product's first two components are exactly zero. So the leaf is
///   a prism over `[z0, z0 ± h]` of this frame, exactly.
/// * the height is finite and non-zero.
/// * the profile's signed area is non-zero. Its SIGN is the slab direction:
///   `+` (counter-clockwise from `+Z`) extrudes to `z0 + h`, `−` to `z0 − h`.
fn slab_leaf<'g>(g: &'g Geo) -> Option<(SlabLeaf<'g>, Slab)> {
    let mut m = Mat4::IDENT;
    // the texture-space correction of the chain's PLACEMENT matrices, composed
    // exactly as the `Geo::Xf` arm composes it (see [`place_correction`])
    let mut c = Mat4::IDENT;
    let mut cur = g;
    while let Geo::Xf {
        mat: xm,
        child,
        place,
    } = cur
    {
        let inner = match xm.as_ref() {
            Geo::Mat4 { m: mm, .. } => {
                let mut a = Mat4::IDENT.m;
                a[..mm.len().min(16)].copy_from_slice(&mm[..mm.len().min(16)]);
                Mat4::of(a)
            }
            _ => Mat4::IDENT,
        };
        if !xf_is_in_plane(&inner) {
            return None;
        }
        if *place {
            if let Some(k) = place_correction(&m, &inner) {
                c = c.matmul(&k);
            }
        }
        m = m.matmul(&inner);
        cur = child.as_deref()?;
    }
    let Geo::Extrude {
        profile: Some(p),
        height, ..
    } = cur
    else {
        return None;
    };
    if !height.is_finite() || *height == 0.0 {
        return None;
    }
    let mut profile = realize_in(p, &m).ok()??;
    if profile.tris.is_empty() || profile.pos.is_empty() {
        return None;
    }
    profile.compose_tex(&c);
    let z0 = profile.pos[0][2];
    if !z0.is_finite() || profile.pos.iter().any(|q| q[2] != z0) {
        return None;
    }
    let area = signed_area2(&profile);
    if !area.is_finite() || area == 0.0 {
        return None;
    }
    Some((SlabLeaf { profile, node: cur }, (z0, *height, area > 0.0)))
}

/// Is `p` inside triangle `t` of `m`, projected to XY? Orientation-agnostic:
/// the three edge cross products agree in sign, a zero counting as either.
fn point_in_tri2(p: [f64; 2], m: &Mesh, t: [u32; 3]) -> bool {
    let v: [[f64; 3]; 3] = [
        m.pos[t[0] as usize],
        m.pos[t[1] as usize],
        m.pos[t[2] as usize],
    ];
    let (mut pos, mut neg) = (false, false);
    for k in 0..3 {
        let (a, b) = (v[k], v[(k + 1) % 3]);
        let d = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if d > 0.0 {
            pos = true;
        } else if d < 0.0 {
            neg = true;
        }
    }
    !(pos && neg)
}

/// The squared XY distance from `p` to the segment `a → b`.
fn seg_dist2(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a[0] + dx * t, a[1] + dy * t);
    (p[0] - qx) * (p[0] - qx) + (p[1] - qy) * (p[1] - qy)
}

/// Compose a weld/union group whose leaves are extrusions over ONE shared slab
/// as an EXACT 2-D polygon union, extruded once.
///
/// **Why the route exists.** The 3-D kernel's own union output carries a
/// ~1e-14 penetration at a degenerate coplanar seam, and `csg::check_operand`'s
/// exact proper-crossing predicate rightly reads that as a crossing — so a fold
/// of same-slab extrusions can produce an accumulator that fails the gate the
/// next fold step applies to it (TECH_DEBT, "`fold_union`'s accumulator can fail
/// its own re-entry gate"; `desk_fan`'s three-blade rotor is the corpus case).
/// Crossing-freedom is not part of EITHER kernel's contract (RESEARCH, "The
/// boolean kernels guarantee topological validity, NOT crossing-freedom"), so
/// the fix sits upstream of the kernel: compose the leaves where the question is
/// exact — in 2-D, through `CrossSection` — and hand the kernel one prism with
/// no seam in it. Since 2026-12-28 the gate also exempts the kernel's own output from
/// the crossing test (`Mesh::kernel_mark`); this route still gives the cleaner mesh.
///
/// **The frame.** Recognition runs in the GROUP's frame, under each leaf's own
/// `Xf` chain and no more. `mat` is common to every leaf, and an affine map
/// carries one plane to one plane, so a group that shares a slab in the group's
/// frame shares it under `mat` too. Working below `mat` is what lets the tests
/// be exact `==` comparisons on a `z = const` plane even when the part is
/// attached at an angle — `desk_fan`'s head sits on a 15° mount, so its rotor
/// blades share NO world axis at all.
///
/// **Conservative by construction.** A false negative costs one profile realize
/// and the old fold runs unchanged; a false positive is a correctness bug. So
/// every leaf must pass [`slab_leaf`], and all leaves must agree BIT-FOR-BIT on
/// the slab base, the height and the winding sign. One leaf moved along the
/// axis, tilted out of the plane, or of another kind disqualifies the WHOLE
/// group.
///
/// **Provenance.** The route reproduces the fold path's answer by REGION rather
/// than triangle for triangle, which no re-triangulation can do:
///
/// * a cap triangle takes the provenance of the leaf PROFILE triangle that
///   contains its centroid — the same id the fold path's cap fragments carry,
///   because the fold cuts those fragments out of the very same profile
///   triangles;
/// * a rim triangle takes the id of the `Extrude` node of the leaf whose profile
///   boundary it stands on — the id `realize_in` stamps on that leaf's own walls;
/// * anything neither rule places stays [`PROV_UNSET`], and the caller's
///   bottom-up stamp claims it for the weld node, exactly as a boolean's new cut
///   faces are claimed.
///
/// Returns `None` on any recognition failure, which is the caller's signal to
/// run the 3-D fold unchanged.
///
/// The height of the slab is a length of the group's frame, so a scale in `mat` moves the
/// finished solid (see `realize_dispatch`). A mirror does too: it turns the outline round,
/// and `solidify` lifts to the side that the outline faces.
fn compose_same_slab_group(items: &[Geo], mat: &Mat4) -> Option<Mesh> {
    if !keeps_lengths(mat) || mat.linear_det() < 0.0 {
        let _frame = detail::frame(mat);
        let mut m = detail::aside(|| compose_same_slab_group(items, &Mat4::IDENT))?;
        m.transform(mat);
        return Some(m);
    }
    if items.len() < 2 {
        return None;
    }
    let mut leaves: Vec<SlabLeaf> = Vec::with_capacity(items.len());
    let mut slab: Option<Slab> = None;
    for it in items {
        let (leaf, s) = slab_leaf(it)?;
        match slab {
            None => slab = Some(s),
            Some(k) if k == s => {}
            Some(_) => return None,
        }
        leaves.push(leaf);
    }
    let (z0, h, ccw) = slab?;

    // the 2-D union, in the group's frame where the profiles are exact
    let mut sets: Vec<Vec<Vec<[f64; 2]>>> = Vec::with_capacity(leaves.len());
    for l in &leaves {
        let loops = boundary_loops_of(&l.profile);
        if loops.is_empty() {
            return None;
        }
        sets.push(
            loops
                .iter()
                .map(|lp| {
                    lp.iter()
                        .map(|&i| [l.profile.pos[i][0], l.profile.pos[i][1]])
                        .collect()
                })
                .collect(),
        );
    }
    let mut region = crate::csg::union_regions_xy(&sets, z0)?;
    if !ccw {
        region.flip();
    }

    // the cap provenance, which `solidify` carries onto BOTH shells
    let mut rprov = vec![PROV_UNSET; region.tris.len()];
    let mut rtex = vec![Mat4::IDENT; region.tris.len()];
    for (i, t) in region.tris.iter().enumerate() {
        if area2(&region, *t) == 0.0 {
            continue;
        }
        let (a, b, c) = (
            region.pos[t[0] as usize],
            region.pos[t[1] as usize],
            region.pos[t[2] as usize],
        );
        let cen = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
        'leaf: for l in &leaves {
            for (j, lt) in l.profile.tris.iter().enumerate() {
                if point_in_tri2(cen, &l.profile, *lt) {
                    rprov[i] = l.profile.prov_of(j);
                    rtex[i] = l.profile.tex_of(j);
                    break 'leaf;
                }
            }
        }
    }
    if rprov.iter().any(|&p| p != PROV_UNSET) {
        region.set_prov(rprov);
    }

    // the region's own 2-D coordinates, kept for the rim attribution below —
    // `solidify` indexes its two shells `i` and `i + n` off this same block.
    let flat2: Vec<[f64; 2]> = region.pos.iter().map(|p| [p[0], p[1]]).collect();
    let n = region.pos.len();

    // into the caller's frame, then the SINGLE extrusion — the same `solidify`
    // call, with the same height, that the `Geo::Extrude` arm makes for one leaf
    for p in region.pos.iter_mut() {
        *p = mat.xform_point(*p);
    }
    // the texture maps follow the positions into the caller's frame: a map `T`
    // of the group's frame reads `mat·T·mat⁻¹` there (see `Mesh::transform`)
    let into_caller = |t: &Mat4| -> Mat4 {
        if *t == Mat4::IDENT || mat.linear_det().abs() < 1e-15 {
            t.clone()
        } else {
            mat.matmul(&t.matmul(&mat.inverse()))
        }
    };
    let rtex: Vec<Mat4> = rtex.iter().map(into_caller).collect();
    region.set_tex_maps(&rtex);
    for l in &leaves {
        region.field.extend(&l.profile.field);
    }
    region.field.transform(mat);
    let mut solid = solidify(&region, h, false);

    // the rim provenance: the wall of the leaf whose profile boundary it stands on
    let bounds: Vec<LeafBoundary> = leaves
        .iter()
        .zip(&sets)
        .map(|(l, set)| {
            let mut segs = Vec::new();
            for lp in set {
                for k in 0..lp.len() {
                    segs.push((lp[k], lp[(k + 1) % lp.len()]));
                }
            }
            (crate::select::prov_id(l.node), segs)
        })
        .collect();
    // a leaf's WALL takes the map of its own profile, as the solidify of that
    // profile does on the 3-D fold path
    let wall_tex: Vec<Mat4> = leaves
        .iter()
        .map(|l| into_caller(&l.profile.tex_of(0)))
        .collect();
    let mut stex: Vec<Mat4> = (0..solid.tris.len()).map(|i| solid.tex_of(i)).collect();
    // `solidify` lays its two shells down first, two triangles per region
    // triangle, and the rim after them — so the rim is exactly the tail.
    let shells = 2 * region.tris.len();
    let tris = solid.tris.clone();
    let mut sprov: Vec<u32> = (0..solid.tris.len()).map(|i| solid.prov_of(i)).collect();
    for (i, slot) in sprov.iter_mut().enumerate().skip(shells) {
        if *slot != PROV_UNSET {
            continue;
        }
        let t = tris[i];
        let mut cen = [0.0f64; 2];
        for k in 0..3 {
            let q = flat2[t[k] as usize % n];
            cen[0] += q[0] / 3.0;
            cen[1] += q[1] / 3.0;
        }
        let mut best = f64::INFINITY;
        for (li, (id, segs)) in bounds.iter().enumerate() {
            for (s0, s1) in segs {
                let d = seg_dist2(cen, *s0, *s1);
                if d < best {
                    best = d;
                    *slot = *id;
                    stex[i] = wall_tex[li].clone();
                }
            }
        }
    }
    if sprov.iter().any(|&p| p != PROV_UNSET) {
        solid.set_prov(sprov);
    }
    solid.set_tex_maps(&stex);
    Some(solid)
}

fn realize_boolean_operand_dispatch(g: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    match g {
        Geo::Xf {
            mat: xm,
            child,
            place,
        } => {
            let inner = match xm.as_ref() {
                Geo::Mat4 { m, .. } => {
                    let mut a = Mat4::IDENT.m;
                    a[..m.len().min(16)].copy_from_slice(&m[..m.len().min(16)]);
                    Mat4::of(a)
                }
                _ => Mat4::IDENT,
            };
            match child {
                Some(c) => {
                    let out = realize_boolean_operand(c, &mat.matmul(&inner))?;
                    Ok(place_tex(out, *place, mat, &inner))
                }
                None => Ok(None),
            }
        }
        Geo::Weld { items, .. } => {
            // The r>0 (fillet) decision needs the fillet across the WHOLE fold,
            // nested welds included — `weld_leaves` is right for that, and it is
            // the same query as the fillet leg (`realize_in`'s `Geo::Weld`
            // arm) runs.
            let mut all_leaves: Vec<&Geo> = Vec::new();
            let mut all_fillets: Vec<f64> = Vec::new();
            weld_leaves(g, &mut all_leaves, &mut all_fillets);
            let r = all_fillets.iter().copied().filter(|f| *f > 0.0).fold(0.0, f64::max);
            if r > 0.0 {
                return realize_in(g, mat);
            }
            // The SAME-SLAB EXTRUSION route, tried FIRST: when every immediate
            // item is an extrusion over one shared slab, the group composes as
            // an exact 2-D union and extrudes ONCE, so the degenerate coplanar
            // seam never reaches the 3-D kernel. See `compose_same_slab_group`.
            // A recognition miss costs one profile realize per leaf and falls
            // straight through to the bottom-up fold below.
            if let Some(m) = compose_same_slab_group(items, mat) {
                return Ok(Some(m));
            }
            // Regularize ONE LEVEL at a time: each IMMEDIATE item goes back
            // through `realize_boolean_operand`, so a NESTED weld (`weld(radial(…)
            // of {…})` embedded as one item of an outer `weld(linear(…) of {…})`
            // — `mast_braces` in `tower_crane`, 8 items each a 4-strut weld) first
            // folds ITS OWN leaves into one clean solid, and only THEN joins its
            // siblings. A single flat `weld_leaves` fold over every leaf at every
            // depth (32 struts in one 31-step left fold, here) accumulates
            // quantize-weld error across many pairwise kernel unions and produces
            // a mesh the input gate refuses (coordinator ruling A, 2026-08-05,
            // extended: bottom-up composition beats a flat fold for a nested
            // concatenation). Each sub-weld's OWN 4-leaf fold is independently
            // clean — `tower_crane`'s `braces_one` proves it standalone.
            let mut objs: Vec<Mesh> = Vec::new();
            for it in items {
                if let Some(m) = realize_boolean_operand(it, mat)? {
                    objs.push(m);
                }
            }
            if objs.is_empty() {
                return Ok(None);
            }
            if objs.iter().all(|m| crate::csg::mesh_plane(m).is_some()) {
                return realize_in(g, mat);
            }
            crate::csg::fold_union(&objs)
        }
        Geo::Group { items, .. } => {
            // A raw-geo Group (a combinator's `of { <raw geo> }` body — `mirror_geo`
            // /`scatter`, no rig) realizes to the mesh-EXTEND concatenation
            // (`realize_in`'s `Geo::Group` arm), exactly like an unfilleted weld's
            // `_join`. Most Groups the kernel already accepts as-is — disjoint
            // copies, or copies that only TOUCH. Try that value first; only when
            // the kernel's own input gate refuses it do we fall back to the
            // fold-union of the CONSTITUENTS (coordinator ruling A, 2026-08-05,
            // extended from Weld to any concatenation) — each constituent
            // recurses through `realize_boolean_operand`, so a weld nested inside
            // a group still unions its own leaves first. If the union route ALSO
            // fails, the direct concatenation's own named refusal stands — no
            // repair heuristic on raw triangles ever runs.
            let direct = realize_in(g, mat)?;
            let Some(dm) = &direct else { return Ok(None) };
            if crate::csg::operand_passes_gate(dm) {
                return Ok(direct);
            }
            let mut objs: Vec<Mesh> = Vec::new();
            for it in items {
                if let Some(m) = realize_boolean_operand(it, mat)? {
                    objs.push(m);
                }
            }
            if objs.is_empty() || objs.iter().all(|m| crate::csg::mesh_plane(m).is_some()) {
                return Ok(direct);
            }
            match crate::csg::fold_union(&objs) {
                Ok(r) => Ok(r),
                Err(_) => Ok(direct),
            }
        }
        _ => realize_in(g, mat),
    }
}

/// The texture-space correction at one PLACEMENT `Xf` (R18): the map `C` that
/// takes the child's texture-space positions out of the placement `p`.
///
/// The child realizes under `mat·P`, where `mat` is the matrix accumulated
/// above this `Xf` and `P` is its own matrix. Each triangle's map `T` holds the
/// texture-space position RELATIVE to the realized level: `T·p = mat·P·X·q`,
/// where `X` is the child's chain with its own placements left out. This node
/// wants `T'·p = mat·X·q`, so `T' = C·T` with `C = mat·P⁻¹·mat⁻¹`.
///
/// Nested placements compose. Take `mat·P·Q·q` with `P` and `Q` both marked.
/// At `Q` (realized under `mat·P`): `C_Q = (mat·P)·Q⁻¹·(mat·P)⁻¹`, and
/// `C_Q·mat·P·Q·q = mat·P·q`. At `P` (under `mat`): `C_P = mat·P⁻¹·mat⁻¹`, and
/// `C_P·mat·P·q = mat·q`. So `C_P·C_Q` removes both placements and keeps every
/// modelling matrix, inside or outside, in its place. An unmarked `Xf` changes
/// no map, because `T` is already relative to the realized level.
///
/// A singular `P` (a scale of 0) collapses the child, and a singular `mat`
/// leaves no inverse; in both cases the maps stay as they are.
fn place_correction(mat: &Mat4, p: &Mat4) -> Option<Mat4> {
    if p.linear_det().abs() < 1e-15 || mat.linear_det().abs() < 1e-15 {
        return None;
    }
    Some(mat.matmul(&p.inverse()).matmul(&mat.inverse()))
}

/// Apply [`place_correction`] to the realized child of an `Xf` when the `Xf`
/// carries the placement mark; return the child unchanged otherwise.
fn place_tex(out: Option<Mesh>, place: bool, mat: &Mat4, p: &Mat4) -> Option<Mesh> {
    let mut out = out;
    if place {
        if let (Some(m), Some(c)) = (out.as_mut(), place_correction(mat, p)) {
            m.compose_tex(&c);
        }
    }
    out
}

/// The uniform scale of `mat` when it is a similarity, else `None`. `s > 0`, and
/// a scale within 1e-9 of 1 is 1. A mirror passes: the sign of the determinant tells it.
fn similarity(mat: &Mat4) -> Option<f64> {
    let l = |r: usize, c: usize| mat.m[4 * r + c];
    let s = mat.linear_det().abs().cbrt();
    let s = if (s - 1.0).abs() < 1e-9 { 1.0 } else { s };
    let similar = s > 0.0
        && (0..3).all(|i| {
            (0..3).all(|j| {
                let d: f64 = (0..3).map(|k| l(k, i) * l(k, j)).sum();
                let want = if i == j { s * s } else { 0.0 };
                (d - want).abs() <= 1e-9 * s * s
            })
        });
    similar.then_some(s)
}

/// Split the matrix above a boolean into the frame the boolean runs in and the
/// pose of its result: `mat = pose · inner`, `inner = s·I` with `s` the uniform
/// scale of `mat`. `None` when `mat` turns nothing off the axes, or is not a
/// similarity; the boolean then runs under `mat` itself.
///
/// Two operands often share a plane (the bases of an outer and an inner cone). In
/// the authored frame the shared plane is axis-aligned, so the float32 operands of
/// the kernel agree on it exactly. After a turn each vertex rounds on its own, the
/// two planes differ by about 1e-9, and the exact kernel cuts every pair of their
/// triangles: `cone ∖ cone` gave 1166 triangles for 380, with more than 1000
/// crossings (RESEARCH, "A turn breaks the coincident faces of a boolean").
///
/// The scale stays inside, so that the pose is a rigid motion.
fn authored_frame(mat: &Mat4) -> Option<(Mat4, Mat4)> {
    let l = |r: usize, c: usize| mat.m[4 * r + c];
    if (0..3).all(|r| (0..3).filter(|&c| l(r, c) != 0.0).count() <= 1) {
        return None; // each axis maps to an axis
    }
    let s = similarity(mat)?;
    if s == 1.0 {
        return Some((Mat4::IDENT, Mat4::of(mat.m)));
    }
    Some((Mat4::scale([s; 3]), mat.matmul(&Mat4::scale([1.0 / s; 3]))))
}

/// Realize one node, then STAMP its provenance id onto every triangle the node
/// left unclaimed — the port of `realize.py::realize`'s wrapper around
/// `_realize_dispatch`.
///
/// The stamp is BOTTOM-UP, and that is the whole rule of the layer: a child
/// realizes first and claims its own triangles, so the combinator above it only
/// back-fills the triangles its OWN construction introduced (a bevel's chamfer
/// strip, a solidify's rim, a boolean's new cut face). An op that CANNOT track a
/// triangle back to a source triangle — the SDF trio's marching-cubes extract —
/// leaves everything unclaimed, and the healing node claims the lot, exactly as
/// the reference's remesh does.
pub(crate) fn realize_in(g: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let mut out = realize_dispatch(g, mat)?;
    if let Some(m) = out.as_mut() {
        m.tex_fill_unclaimed();
        m.stamp(crate::select::prov_id(g));
    }
    Ok(out)
}

/// How far the squared length of an axis of a frame can be from 1. A chain of turns, or an
/// axis that the source gives to a few digits, is not exact.
const UNIT_EPS: f64 = 1e-6;

/// How far two unit axes can lean. A frame of a sampled chart takes `v` along a chord of a
/// facet and the normal from the surface, so they lean by half a step: `π/48 = 0.0654`
/// (AF-252). That is no scale.
const LEAN: f64 = 0.1;

/// Does `mat` keep a length? A scale changes the length of an axis of its linear part `M`,
/// or makes the axes lean. The entries of `Mᵀ·M` hold both.
fn keeps_lengths(mat: &Mat4) -> bool {
    let l = |r: usize, c: usize| mat.m[4 * r + c];
    (0..3).all(|i| {
        (0..3).all(|j| {
            let d: f64 = (0..3).map(|k| l(k, i) * l(k, j)).sum();
            if i == j { (d - 1.0).abs() <= UNIT_EPS } else { d.abs() <= LEAN }
        })
    })
}

/// Does the node `g` hold a length that its arm applies to realized vertices: a height, a
/// thickness, an offset, a width, a blend radius, a gap? `round` of a flat region is not
/// one: its arm rounds the exact outline in the frame of the node.
fn holds_length(g: &Geo) -> bool {
    match g {
        Geo::Extrude { .. }
        | Geo::Shell { .. }
        | Geo::Offset { .. }
        | Geo::Smin { .. }
        | Geo::Fracture { .. } => true,
        Geo::Bevel { .. } => !crate::loft::is_rounded(g),
        Geo::Weld { .. } => {
            let (mut leaves, mut fillets) = (Vec::new(), Vec::new());
            weld_leaves(g, &mut leaves, &mut fillets);
            fillets.iter().any(|f| *f > 0.0)
        }
        _ => false,
    }
}

/// The mesh of a `smoothmin`, a `weld(…, fillet:)` or a solid `offset`: the one
/// extraction of the whole tree of them ([`crate::sdf`]). It runs in the frame of the
/// node, so a placement moves the mesh and does not make a new one.
fn soft_mesh(g: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let Some(f) = detail::aside(|| soft_of(g, &Mat4::IDENT))? else { return Ok(None) };
    let mut m = crate::sdf::surface(&f);
    shade::crease(&mut m, 0);
    m.transform(mat);
    Ok((!m.tris.is_empty()).then_some(m))
}

/// The field of `g` under the affine map `mat`. A node with no exact field gives its
/// mesh.
fn soft_of(g: &Geo, mat: &Mat4) -> Result<Option<crate::sdf::Soft>, String> {
    use crate::sdf::Soft;
    let all = |items: &mut dyn Iterator<Item = &Geo>| -> Result<Vec<Soft>, String> {
        let mut out = Vec::new();
        for x in items {
            out.extend(soft_of(x, mat)?);
        }
        Ok(out)
    };
    // the length of one unit of the frame, if the map is a similarity
    let col = |k: usize| [mat.m[k], mat.m[4 + k], mat.m[8 + k]];
    let unit = dot(col(0), col(0)).sqrt();
    let similar = unit > 0.0 && keeps_lengths(&mat.matmul(&Mat4::scale([1.0 / unit; 3])));
    match g {
        Geo::Prim { kind, params, .. } => {
            if let Some(f) = soft_prim(kind, params, mat) {
                return Ok(Some(f));
            }
        }
        Geo::Xf { mat: xm, child: Some(c), .. } => {
            if let Geo::Mat4 { m, .. } = xm.as_ref() {
                let mut a = Mat4::IDENT.m;
                a[..m.len().min(16)].copy_from_slice(&m[..m.len().min(16)]);
                return soft_of(c, &mat.matmul(&Mat4::of(a)));
            }
        }
        Geo::Group { items, .. } => {
            let v = all(&mut items.iter())?;
            return Ok((!v.is_empty()).then(|| Soft::union(v)));
        }
        Geo::Smin { a, b, k } if similar => {
            let mut v = all(&mut [a, b].into_iter().flatten().map(|x| x.as_ref()))?;
            return Ok(match v.len() {
                0 => None,
                1 => v.pop(),
                _ if *k <= 0.0 => Some(Soft::union(v)),
                _ => Some(Soft::smooth(v, k * unit)),
            });
        }
        Geo::Weld { .. } if similar => {
            let (mut leaves, mut fillets) = (Vec::new(), Vec::new());
            weld_leaves(g, &mut leaves, &mut fillets);
            let v = all(&mut leaves.into_iter())?;
            let r = fillets.into_iter().fold(0.0, f64::max) * unit;
            if v.is_empty() {
                return Ok(None);
            }
            let f = Soft::union(v);
            return Ok(Some(if r > 0.0 { f.close(r) } else { f }));
        }
        Geo::Offset { child: Some(c), distance } if similar => {
            // the offset of an open surface moves its vertices, and it has no inside
            let open = !is_solid(c)
                && realize_in(c, &Mat4::IDENT)?.is_some_and(|m| crate::solidify::is_open(&m));
            if !open {
                let Some(f) = soft_of(c, mat)? else { return Ok(None) };
                return Ok(Some(if distance.abs() < 1e-9 { f } else { f.offset(distance * unit) }));
            }
        }
        _ => {}
    }
    Ok(realize_in(g, mat)?.map(|m| Soft::Tris(crate::sdf::Tris::new(&m))))
}

/// Is `g` a solid, from its node alone? `false` means that only the mesh can tell.
fn is_solid(g: &Geo) -> bool {
    match g {
        Geo::Smin { .. } => true,
        Geo::Prim { kind, .. } => {
            matches!(kind.as_str(), "box" | "cyl" | "cone" | "sphere" | "prism")
        }
        Geo::Xf { child: Some(c), .. } | Geo::Offset { child: Some(c), .. } => is_solid(c),
        Geo::Group { items, .. } | Geo::Weld { items, .. } => items.iter().any(is_solid),
        _ => false,
    }
}

/// The exact field of a primitive under `mat`, if the primitive stays in a class that
/// has one: a sphere under each affine map, a box with orthogonal axes, and a cylinder or
/// a cone with a round section.
fn soft_prim(kind: &str, params: &Value, mat: &Mat4) -> Option<crate::sdf::Soft> {
    use crate::sdf::{Rigid, Shape, Soft};
    let col = |k: usize| [mat.m[k], mat.m[4 + k], mat.m[8 + k]];
    let c = [col(0), col(1), col(2)];
    let l = c.map(|v| dot(v, v).sqrt());
    let origin = mat.xform_point([0.0; 3]);
    if l.iter().any(|x| *x <= 0.0) {
        return None;
    }
    let square = (0..3).all(|i| dot(c[i], c[(i + 1) % 3]).abs() <= UNIT_EPS * l[i] * l[(i + 1) % 3]);
    let axes: [Vec3; 3] = core::array::from_fn(|i| c[i].map(|x| x / l[i]));
    let near = |a: f64, b: f64| (a - b).abs() <= UNIT_EPS * a.max(b);
    match kind {
        "sphere" => {
            let r = f(params, "r").ok().filter(|r| *r > 0.0)?;
            let (axes, e) = if square { (axes, l) } else { crate::sdf::principal(c) };
            Some(Soft::Shape(
                Rigid { origin, axes },
                if near(e[0], e[1]) && near(e[1], e[2]) {
                    Shape::Sphere(r * e[0])
                } else {
                    Shape::Ellipsoid(e.map(|x| r * x))
                },
            ))
        }
        "box" if square => {
            let (lo, hi) = (vec3(params, "min").ok()?, vec3(params, "max").ok()?);
            let h: Vec3 = core::array::from_fn(|k| (hi[k] - lo[k]).abs() * 0.5 * l[k]);
            let mid = core::array::from_fn(|k| (hi[k] + lo[k]) * 0.5);
            h.iter()
                .all(|x| *x > 0.0)
                .then(|| Soft::Shape(Rigid { origin: mat.xform_point(mid), axes }, Shape::Box(h)))
        }
        "cyl" | "cone" if square && near(l[0], l[1]) => {
            let (r0, r1) = if kind == "cyl" {
                let r = f(params, "r").ok()?;
                (r, r)
            } else {
                (f(params, "r0").ok()?, f(params, "r1").ok()?)
            };
            let h = f(params, "h").ok()?;
            (r0.min(r1) >= 0.0 && r0.max(r1) > 0.0 && h > 0.0).then(|| {
                Soft::Shape(
                    Rigid { origin, axes },
                    Shape::Cone(r0 * l[0], r1 * l[0], 0.5 * h * l[2]),
                )
            })
        }
        _ => None,
    }
}

fn realize_dispatch(g: &Geo, mat: &Mat4) -> Result<Option<Mesh>, String> {
    let _frame = detail::frame(mat);
    // A length is a number of the frame of its node, so a scale above the node scales it.
    // The arms below apply it to vertices that `mat` already moved. That is the same thing
    // only when `mat` keeps every length.
    if holds_length(g) && !keeps_lengths(mat) {
        let mut out = detail::aside(|| realize_dispatch(g, &Mat4::IDENT))?;
        if let Some(m) = out.as_mut() {
            m.transform(mat);
        }
        return Ok(out);
    }
    match g {
        Geo::Prim { kind, params, .. } => {
            let mut m = bm_prim(kind, params)?;
            m.transform(mat);
            Ok(Some(m))
        }

        Geo::Xf {
            mat: xm,
            child,
            place,
        } => {
            let inner = match xm.as_ref() {
                Geo::Mat4 { m, .. } => {
                    let mut a = Mat4::IDENT.m;
                    a[..m.len().min(16)].copy_from_slice(&m[..m.len().min(16)]);
                    Mat4::of(a)
                }
                _ => Mat4::IDENT,
            };
            match child {
                Some(c) => {
                    let out = realize_in(c, &mat.matmul(&inner))?;
                    Ok(place_tex(out, *place, mat, &inner))
                }
                None => Ok(None),
            }
        }

        Geo::Group { items, .. } => {
            let mut out = Mesh::new();
            let mut copies = Vec::new();
            let mut made = Vec::new();
            for (i, it) in items.iter().enumerate() {
                if let Some(m) = realize_item(it, mat, &mut made)? {
                    out.extend(&m);
                    copies.push((i as u32, out.tris.len() as u32));
                }
            }
            let any = !copies.is_empty();
            out.copies = copies;
            Ok(any.then_some(out))
        }

        Geo::MeshData { verts, faces, spans } => {
            let vs = points(verts);
            let mut m = Mesh::new();
            for v in &vs {
                m.vert(*v);
            }
            if let Some(fa) = faces.as_array() {
                // PER-FACE provenance: a region relief's face belongs to the
                // MARK that raised it, not to the relief node as a whole, so
                // the reference pre-stamps it from `spans` before the bottom-up
                // pass reaches this node (`realize.py`, the `MeshData` arm).
                // A pre-stamped face is no longer unclaimed, so the node's own
                // stamp skips it and the boolean carries it through.
                let sp = spans.as_array();
                for (i, face) in fa.iter().enumerate() {
                    let l: Vec<u32> = face
                        .as_array()
                        .map(|a| a.iter().filter_map(|i| i.as_u64()).map(|i| i as u32).collect())
                        .unwrap_or_default();
                    let pid = sp
                        .and_then(|s| s.get(i))
                        .map(crate::select::prov_id_of_span)
                        .unwrap_or(PROV_UNSET);
                    m.face_prov(&l, pid);
                }
            }
            m.recalc_normals();
            // a relief arrives as faces alone, so its smooth pieces are not known
            shade::crease(&mut m, 0);
            m.transform(mat);
            Ok(Some(m))
        }

        Geo::Sweep { profile, rail } => {
            // An `Edges` rail is a GROUP of rails (M2): the sweep maps over each
            // assembled polyline, so a twelve-edge wireframe stays twelve tubes.
            // `edges_paths` already bakes `mat` into world coordinates, so the
            // swept mesh needs no second transform — the same rule the reference
            // states at `realize.py:1676`.
            if let Some(rg @ Geo::Edges { .. }) = rail.as_deref() {
                let paths = crate::edges::edges_paths(rg, mat)?;
                let mut acc = Mesh::new();
                for pts in paths {
                    if pts.len() < 2 {
                        continue;
                    }
                    let piece = bm_sweep(profile.as_deref(), &pts, &edge_sides(&pts), false)?;
                    acc.extend(&piece);
                }
                return Ok(if acc.tris.is_empty() { None } else { Some(acc) });
            }
            let (rail_pts, sides): (Vec<Vec3>, Sides) = match rail.as_deref() {
                Some(r) => {
                    let (base, rmat) = unwrap_xf(r);
                    let _frame = detail::frame(&mat.matmul(&rmat));
                    match base.and_then(path_points) {
                        Some(p) => {
                            let sides = chain_sides(base, &p, &rmat);
                            (p.iter().map(|&q| rmat.xform_point(q)).collect(), sides)
                        }
                        None => {
                            return Err("the rail of a `sweep` is a Path or an edge set".into())
                        }
                    }
                }
                None => Default::default(),
            };
            let mut m = bm_sweep(profile.as_deref(), &rail_pts, &sides, true)?;
            m.transform(mat);
            Ok(Some(m))
        }

        Geo::Bevel { child: Some(c), .. } if loft::is_rounded(g) => rounded_region(g, c, mat),

        Geo::Bevel {
            width,
            child,
            sel,
            segments,
            faces,
        } => {
            let c = match child.as_deref() {
                Some(g) => realize_in(g, mat)?,
                None => None,
            };
            let Some(m) = c else { return Ok(None) };
            // a face of a solid is flat too, and its outline is not known exactly
            if *segments > 1 && sel.is_none() && is_flat(&m) {
                return Err(loft::NO_ROUND.into());
            }
            let picked = match sel.as_deref() {
                Some(s) => Some(crate::edges::selector_segments(s, mat)?),
                None => None,
            };
            // the steps of a `bevel` are flat faces that the author counted
            let steps = match *segments {
                n if n > 1 && faces.is_none() => detail::round(*width, n as usize) as i64,
                n => n,
            };
            Ok(Some(crate::bevel::bevel(
                &m,
                *width,
                steps,
                faces.is_some(),
                picked.as_deref(),
                &match sel.as_deref() {
                    Some(s) => crate::edges::selector_ends(s, mat)?,
                    None => Vec::new(),
                },
                child
                    .as_deref()
                    .map(|c| crate::select::Owners::new(c, crate::select::MADE_BY[usize::from(*segments > 1 && faces.is_none())]))
                    .as_ref(),
            )?))
        }

        Geo::Revolve { profile, angle, .. } => {
            let mut m = bm_revolve(profile.as_deref(), *angle, |r, turn| detail::sector(r, turn, CYL_SEG))?;
            m.transform(mat);
            Ok(Some(m))
        }

        Geo::Loft { a, b } => {
            let mut m = bm_loft(a.as_deref(), b.as_deref())?;
            m.transform(mat);
            Ok(Some(m))
        }

        Geo::LoftN { sections, curves, ruled } => {
            let (ruled, capped) = (*ruled, loft::capped(sections));
            let mut m = crate::csg_store::loft(curves, ruled, capped, || bm_loft_n(curves, ruled, capped));
            m.transform(mat);
            Ok(Some(m))
        }

        // The CSG kernel's three arms. The reference's `Op` arm dispatches on
        // TYPE: two coplanar planar surfaces take the 2-D route, anything else
        // is a 3-D solid boolean. `crate::csg` holds both, and the whole
        // integration contract with them.
        Geo::Op { op, a, b } => {
            // Coincident faces are exact in the frame the author wrote, and a
            // turn breaks them ([`authored_frame`]).
            if let Some((inner, pose)) = authored_frame(mat) {
                let mut out = realize_dispatch(g, &inner)?;
                if let Some(m) = out.as_mut() {
                    m.transform(&pose);
                }
                return Ok(out);
            }
            let ma = match a.as_deref() {
                Some(g) => realize_boolean_operand(g, mat)?,
                None => None,
            };
            let mb = match b.as_deref() {
                Some(g) => realize_boolean_operand(g, mat)?,
                None => None,
            };
            // the reference returns whichever operand exists on its own.
            let (ma, mb) = match (ma, mb) {
                (Some(x), Some(y)) => (x, y),
                (x, y) => return Ok(x.or(y)),
            };
            if let Some(r) = crate::csg::planar_boolean(&ma, &mb, op) {
                return r;
            }
            // build-time coplanarity: if BOTH operands are flat surfaces in
            // DIFFERENT planes, a 3-D boolean produces a non-planar result the
            // type calls Planar. The reference raises; so does this.
            if crate::csg::mesh_plane(&ma).is_some() && crate::csg::mesh_plane(&mb).is_some() {
                return Err(format!(
                    "'{op}' of non-coplanar planar surfaces — a planar 2-D boolean \
                     needs both surfaces in ONE plane"
                ));
            }
            if op != "union" && !ma.copies.is_empty() && a.as_deref().is_some_and(holds_pieces) {
                return cut_each_piece(&ma, &mb, op);
            }
            crate::csg::boolean(&ma, &mb, op)
        }

        // The solidify family (`crate::solidify`). The reference realizes the
        // profile FIRST and dispatches on what came back: a filled region
        // solidifies to a prism, and an OPEN path — which realizes to no mesh at
        // all — extrudes to a ruled wall with no caps.
        Geo::Extrude { profile, height, .. } => {
            let child = match profile.as_deref() {
                Some(g) => realize_in(g, mat)?,
                None => None,
            };
            match child {
                Some(c) => Ok(Some(solidify(&c, *height, false))),
                None => extrude_wall(profile.as_deref(), *height, mat),
            }
        }

        Geo::Fill { child: Some(path) } => {
            let (base, pmat) = unwrap_xf(path);
            let Some(raw) = base.and_then(path_points) else {
                return Err("`fill` needs a closed path, for example `circle(r)` or \
                            `polyline([…])` that ends where it starts"
                    .into());
            };
            let mut pts: Vec<Vec3> = raw.iter().map(|&p| pmat.xform_point(p)).collect();
            let sides = chain_sides(base, &raw, &pmat);
            if !closed_loop(&pts) {
                return Err("`fill` needs a closed path, and this one is open".into());
            }
            let mut m = Mesh::new();
            for (w, t) in pts.windows(2).zip(sides) {
                m.field.push_rim(w[0], w[1], t);
            }
            pts.pop();
            let ring: Vec<u32> = pts.iter().map(|&p| m.vert(p)).collect();
            m.face(&ring);
            m.transform(mat);
            Ok((!m.tris.is_empty()).then_some(m))
        }

        Geo::Section { solid: Some(solid), point, normal } => section_mesh(solid, *point, *normal, mat),

        Geo::Faces { .. } => crate::edges::faces_mesh(g, mat),

        Geo::Shell { child, thickness } => {
            let c = match child.as_deref() {
                Some(g) => realize_in(g, mat)?,
                None => None,
            };
            // `_shell` takes `abs(t)`: a wall has no direction to be negative in.
            Ok(c.map(|m| solidify(&m, thickness.abs(), true)))
        }

        Geo::Offset { child, distance } => {
            let Some(child) = child.as_deref() else { return Ok(None) };
            // the closed-solid Minkowski offset, on the field of the operand
            if distance.abs() >= 1e-9 && is_solid(child) {
                return soft_mesh(g, mat);
            }
            let Some(m) = realize_in(child, mat)? else { return Ok(None) };
            // the reference's first line in BOTH offset legs: an offset of
            // nothing is the object itself.
            if distance.abs() < 1e-9 {
                return Ok(Some(m));
            }
            if !crate::solidify::is_open(&m) {
                return soft_mesh(g, mat);
            }
            let mut out = crate::solidify::surface_offset(&m, *distance);
            shade::offset_field(&m, &mut out);
            Ok(Some(out))
        }

        Geo::Weld { .. } => {
            // Flatten nested `weld` folds into operand leaves + fillet radii
            // (`_weld_leaves`, realize.py:1482): ONE closing pass serves the
            // whole fold, at the largest positive fillet.
            let mut leaves: Vec<&Geo> = Vec::new();
            let mut fillets: Vec<f64> = Vec::new();
            weld_leaves(g, &mut leaves, &mut fillets);
            let r = fillets.iter().copied().filter(|f| *f > 0.0).fold(0.0, f64::max);
            if r > 0.0 && leaves.iter().any(|l| is_solid(l)) {
                return soft_mesh(g, mat);
            }
            let mut objs: Vec<Mesh> = Vec::new();
            for leaf in leaves {
                if let Some(m) = realize_in(leaf, mat)? {
                    objs.push(m);
                }
            }
            if objs.is_empty() {
                return Ok(None);
            }
            // build-time coplanarity (`_weld_coplanar_ok`): refuse when the
            // operands are ALL flat surfaces in DIFFERENT planes — the result
            // would be silently non-Planar though the type says Planar.
            let planes: Vec<Option<(Vec3, Vec3)>> =
                objs.iter().map(crate::csg::mesh_plane).collect();
            if planes.len() >= 2 && planes.iter().all(|p| p.is_some()) {
                let p0 = planes[0].unwrap();
                if !planes[1..].iter().all(|p| planes_coplanar(p0, p.unwrap())) {
                    return Err("weld of non-coplanar planar surfaces — a planar \
                                ∪-fold needs every surface in one plane; orient \
                                them coplanar first"
                        .to_string());
                }
                // all coplanar flat surfaces: the 2-D union fold, the same
                // route `Op` takes. A flat sheet has no volume for the
                // rolling ball, so no closing pass runs.
                let mut acc = objs[0].clone();
                for p in &objs[1..] {
                    match crate::csg::planar_boolean(&acc, p, "union") {
                        Some(r) => match r? {
                            Some(m) => acc = m,
                            None => return Ok(None),
                        },
                        None => match crate::csg::boolean(&acc, p, "union")? {
                            Some(m) => acc = m,
                            None => return Ok(None),
                        },
                    }
                }
                return Ok(Some(acc));
            }
            if r > 0.0 { soft_mesh(g, mat) } else { realize_boolean_operand(g, mat) }
        }

        Geo::Hull { items } => hull(items, mat),

        // `k: 0` is the plain union, and a union needs no lattice: `a ∪ b`
        Geo::Smin { a, b, k } if *k <= 0.0 => {
            let (op, a, b) = ("union".into(), a.clone(), b.clone());
            realize_dispatch(&Geo::Op { op, a, b }, mat)
        }
        Geo::Smin { .. } => soft_mesh(g, mat),

        Geo::Fracture { child, .. } => {
            let src = match child.as_deref() {
                Some(g) => realize_in(g, mat)?,
                None => None,
            };
            match src {
                Some(m) => fracture(&m, g),
                None => Ok(None),
            }
        }

        Geo::Bridge { a, b } => {
            let ma = match a.as_deref() {
                Some(g) => realize_in(g, mat)?,
                None => None,
            };
            let mb = match b.as_deref() {
                Some(g) => realize_in(g, mat)?,
                None => None,
            };
            match (ma, mb) {
                (Some(x), Some(y)) => Ok(Some(crate::bridge::bridge(&x, &y))),
                (x, y) => Ok(x.or(y)),
            }
        }

        // a bare path / edge value is PATH geometry — not renderable on its own.
        Geo::Path { .. } | Geo::Edges { .. } => Ok(None),

        other => Err(not_geometry(other)),
    }
}

/// The points of the operands of a [`Geo::Hull`], and what they know about curves.
#[derive(Default)]
struct Cloud {
    pts: Vec<Vec3>,
    field: NormalField,
    /// An operand has a curved surface or a curved outline.
    curved: bool,
}

impl Cloud {
    fn read(&mut self, g: &Geo, mat: &Mat4) -> Result<(), String> {
        match g {
            Geo::Xf { mat: m, child: Some(c), .. } => {
                self.read(c, &mat.matmul(&crate::geom::as_mat4(m)))
            }
            Geo::Group { items, .. } => items.iter().try_for_each(|it| self.read(it, mat)),
            // a path has no mesh, so its own samples are its points
            Geo::Path { pieces, .. } => {
                let pts = path_points(g).unwrap_or_default();
                let sides = chain_sides(Some(g), &pts, mat);
                let at: Vec<Vec3> = pts.iter().map(|p| mat.xform_point(*p)).collect();
                for (w, t) in at.windows(2).zip(sides) {
                    self.field.push_rim(w[0], w[1], t);
                }
                self.curved |= pieces.iter().any(|p| !matches!(p, Piece::Line { .. }));
                self.pts.extend(at);
                Ok(())
            }
            Geo::Edges { .. } => {
                self.pts.extend(crate::edges::edges_paths(g, mat)?.into_iter().flatten());
                Ok(())
            }
            _ => {
                if let Some(m) = realize_in(g, mat)? {
                    self.pts.extend(m.tris.iter().flatten().map(|&v| m.pos[v as usize]));
                    self.curved |= !m.field.is_empty();
                    self.field.extend(&m.field);
                }
                Ok(())
            }
        }
    }
}

/// The convex hull of the points of `items` (op-sem §3.6): a solid with planar facets, or
/// a flat region when all points lie in one plane.
fn hull(items: &[Geo], mat: &Mat4) -> Result<Option<Mesh>, String> {
    use crate::hull;
    let mut cloud = Cloud::default();
    items.iter().try_for_each(|it| cloud.read(it, mat))?;
    let pts = &cloud.pts;
    if pts.is_empty() {
        return Ok(None);
    }
    let (dim, size, n) = hull::span(pts);
    let mut m = Mesh::new();
    match dim {
        0 | 1 => return Err(hull::NO_AREA.into()),
        2 => {
            let n = hull::front(n, mat);
            let ring: Vec<u32> = hull::outline(pts, n, size).into_iter().map(|p| m.vert(p)).collect();
            m.face(&ring);
            m.field.rims = cloud.field.rims;
        }
        _ => {
            let h = hull::convex_hull(pts);
            let loops = hull::facets(&h, size)
                .unwrap_or_else(|| h.faces.iter().map(|f| f.to_vec()).collect());
            let mut at = vec![u32::MAX; h.verts.len()];
            for lp in &loops {
                let ring: Vec<u32> = lp
                    .iter()
                    .map(|&v| {
                        if at[v] == u32::MAX {
                            at[v] = m.vert(h.verts[v]);
                        }
                        at[v]
                    })
                    .collect();
                m.face(&ring);
            }
            // the hull of flat shapes is a polytope; a curved one has no facet map
            if cloud.curved {
                shade::crease(&mut m, 0);
            }
        }
    }
    Ok(Some(m))
}

/// `crate::solidify::solidify` with the normal field of its result.
fn solidify(m: &Mesh, t: f64, even: bool) -> Mesh {
    let mut out = crate::solidify::solidify(m, t, even);
    if t != 0.0 {
        shade::solidify_field(m, &mut out);
    }
    out
}

/// The step tangents of an EDGE rail. The edges of a mesh are polylines, so the
/// fallback cutoff ([`shade::CREASE_DEG`]) decides which joints are smooth. A
/// smooth joint has the central-difference tangent that the frames use.
fn edge_sides(pts: &[Vec3]) -> Sides {
    let mut out = shade::path_sides(&[], pts);
    let n = out.len();
    let lim = libm::cos(shade::CREASE_DEG.to_radians());
    let first = if closed_loop(pts) { 0 } else { 1 };
    let chord: Vec<Vec3> = out.iter().map(|s| s.0).collect();
    for j in first..n {
        let i = (j + n - 1) % n;
        if dot(chord[i], chord[j]) > lim {
            let (l0, l1) = (norm(sub(pts[i + 1], pts[i])), norm(sub(pts[j + 1], pts[j])));
            let t = unit(add(muls(chord[i], l0), muls(chord[j], l1)));
            out[i].1 = t;
            out[j].0 = t;
        }
    }
    out
}

/// Give every `Path` of `g` the exact pieces that `curves` holds for its points.
/// The wire carries `Path.pts` alone (`Geo::Path`), and the points do not say
/// whether they sample a curve or are the corners of a polyline.
fn attach_curves(g: &mut Geo, curves: &[Curve]) {
    if let Geo::Path { pts, pieces, .. } = g {
        if pieces.is_empty() {
            let p = points(pts);
            if let Some(c) = curves.iter().find(|c| c.pts == p) {
                *pieces = c.pieces.clone();
            }
        }
        return;
    }
    for c in g.children_mut() {
        attach_curves(c, curves);
    }
}

/// [`realize_value`], with the exact curves the part's paths sample
/// (`PartNode::curves`).
pub fn realize_part(v: &Value, curves: &[Curve]) -> Result<Option<Mesh>, String> {
    Ok(realize_part_in(v, curves, &mut |_, make| make())?.map(|p| p.mesh))
}

/// The mesh of a part at its place, and the shape it is a copy of.
pub struct Placed {
    pub mesh: Mesh,
    pub shape: ShapeOf,
}

/// The shape of a part and its place. Two parts with one [`ShapeOf::key`] have the same
/// triangles, and `pose` moves the positions `pos` of the shape to the place.
pub struct ShapeOf {
    /// The number of `Xf` nodes above the shape, and the uniform scale inside it, which is
    /// negative for a mirrored part ([`OwnFrame::inner`]).
    depth: usize,
    scale: f64,
    /// A proper rigid motion.
    pub pose: Mat4,
    /// The positions in the frame of the shape. `None` when `pose` is the identity: the
    /// positions of the mesh are these.
    pub pos: Option<Vec<Vec3>>,
    /// `Mesh::tex` and `Mesh::tex_maps` in the frame of the shape, beside `pos`.
    tex: (Vec<u32>, Vec<Mat4>),
    /// Each `Xf` above the shape is a PLACEMENT, so the texture space of the part is the
    /// texture space of the shape.
    pub placed_only: bool,
}

impl ShapeOf {
    /// The key that [`realize_part_in`] asks its store with, from the same inputs.
    pub fn key(&self, v: &Value, curves: &[Curve]) -> Vec<u8> {
        let shape = (0..self.depth).fold(v, |v, _| &v["child"]);
        shape_key(self.scale, shape, curves)
    }

    /// [`Mesh::texture_space`] of the shape, where the texture of the part rides the shape
    /// (`placed_only`), so equal shapes give equal bits. `None` where the part must read its
    /// own mesh. `mesh` is the placed mesh.
    pub fn texture_space(&self, mesh: &Mesh) -> Option<(Vec<Vec3>, Vec<[u32; 3]>)> {
        let pos = self.pos.as_ref().filter(|_| self.placed_only)?;
        let (tex, tex_maps) = self.tex.clone();
        let own = Mesh { pos: pos.clone(), tris: mesh.tris.clone(), tex, tex_maps, ..Mesh::default() };
        let (mut pos, tris) = own.texture_space().unwrap_or((own.pos, own.tris));
        if self.scale < 0.0 {
            // the mirror is a placement: the texture rides the shape below it
            pos.iter_mut().for_each(|p| p[0] = -p[0]);
        }
        Some((pos, tris))
    }
}

/// The result of one realize.
pub type Realized = Result<Option<Mesh>, String>;

/// How [`realize_part_in`] gets the mesh of a shape: the function that writes the key of
/// the shape, and the function that makes the mesh. A caller with no store writes no key.
pub type ShapeStore<'a> =
    dyn FnMut(&dyn Fn() -> Vec<u8>, &mut dyn FnMut() -> Realized) -> Realized + 'a;

/// [`realize_part`], where `store` can return a mesh it holds. The mesh of a shape is a
/// function of its key alone, so a store that compares whole keys changes no byte.
///
/// A part realizes in its OWN frame (DECISIONS, "A part is realized in its own frame"):
/// the chain of `Xf` nodes on its outside is `pose · s·I` with `s` the uniform scale, the
/// shape below the chain realizes under `s·I`, and the pose moves the finished mesh. Two
/// parts with one shape at two places thus have one key. [`own_frame`] names the parts
/// that realize in place.
pub fn realize_part_in(
    v: &Value,
    curves: &[Curve],
    store: &mut ShapeStore,
) -> Result<Option<Placed>, String> {
    let _t = crate::timings::span(crate::timings::Stage::Realize);
    if v.is_null() {
        return Ok(None);
    }
    let mut g: Geo = crate::geo::decode(v).map_err(|e| format!("geo decode: {e}"))?;
    if !curves.is_empty() {
        attach_curves(&mut g, curves);
    }
    // The face ids of `part_ids` are a function of the shape: it occurs one time in the
    // part, so the nodes above it give it no other id. So they come from the shape, below
    // the store, and equal shapes have equal ids.
    use crate::select::with_part_ids;
    let Some(own) = own_frame(&g, &Mat4::IDENT) else {
        let make = &mut || with_part_ids(&g, || realize(&g));
        let mesh = store(&|| shape_key(1.0, v, curves), make)?;
        let shape = ShapeOf {
            depth: 0,
            scale: 1.0,
            pose: Mat4::IDENT,
            pos: None,
            tex: Default::default(),
            placed_only: true,
        };
        return Ok(mesh.map(|mut mesh| {
            mesh.detail = detail::current();
            Placed { mesh, shape }
        }));
    };
    let wire = own.chain.iter().fold(v, |w, _| &w["child"]);
    let key = || shape_key(own.scale, wire, curves);
    let made = store(&key, &mut || with_part_ids(own.shape, || realize_in(own.shape, &own.inner())));
    Ok(made?.map(|m| {
        let mut placed = put(m, own);
        placed.mesh.detail = detail::current();
        placed
    }))
}

/// Move the mesh of a shape to its place.
fn put(mut m: Mesh, own: OwnFrame) -> Placed {
    let pos = (own.pose != Mat4::IDENT).then(|| m.pos.clone());
    let tex = pos.as_ref().map(|_| (m.tex.clone(), m.tex_maps.clone())).unwrap_or_default();
    if pos.is_some() {
        // The kernel states f32 positions. Under a pose that keeps the axes, a boolean in
        // place states f32 positions too, so two parts that meet in one plane agree on
        // it, and `W-ZFIGHT` reads that. A turned boolean has no such positions to keep.
        let snap = authored_frame(&own.pose).is_none()
            && m.is_kernel_output()
            && m.pos.iter().all(|p| crate::csg::quantize(*p) == *p);
        m.transform(&own.pose);
        if snap {
            m.pos.iter_mut().for_each(|p| *p = crate::csg::quantize(*p));
            m.mark_kernel_output();
        }
    }
    // what each `Xf` arm of the chain does to the mesh of its child, inside out
    for (node, above, mat, place) in own.chain.iter().rev() {
        m = place_tex(Some(m), *place, above, mat).unwrap_or_default();
        m.tex_fill_unclaimed();
        m.stamp(crate::select::prov_id(node));
    }
    let shape = ShapeOf {
        depth: own.chain.len(),
        scale: own.scale,
        placed_only: own.chain.iter().all(|(_, _, mat, place)| *place || *mat == Mat4::IDENT),
        pose: own.pose,
        pos,
        tex,
    };
    Placed { mesh: m, shape }
}

/// The meshes of the shapes that one group made: the scale, the shape, its mesh.
type Made<'a> = Vec<(f64, &'a Geo, Option<Mesh>)>;

/// Realize one item of a group. An item that holds a boolean, a bevel, a hull or a
/// fracture realizes in its OWN frame, as a part does, and a later item with an equal
/// shape is a copy of its mesh. Any other item realizes in place: it is as cheap as the
/// copy, and its mesh does not depend on the place.
fn realize_item<'a>(g: &'a Geo, mat: &Mat4, made: &mut Made<'a>) -> Realized {
    /// The shapes that a group remembers. The search is linear.
    const MOST: usize = 64;
    let own = match g {
        Geo::Xf { .. } if is_costly(g) => own_frame(g, mat),
        _ => None,
    };
    let Some(own) = own else { return realize_in(g, mat) };
    let old = made.iter().find(|(s, shape, _)| *s == own.scale && *shape == own.shape);
    let mesh = match old {
        Some((_, shape, mesh)) => mesh.clone().map(|mut m| {
            // Equal nodes of two items have two face ids (`select::part_ids`).
            m.rename_prov(&crate::select::ids_of_copy(shape, own.shape));
            m
        }),
        None => {
            let mesh = realize_in(own.shape, &own.inner())?;
            if made.len() < MOST {
                made.push((own.scale, own.shape, mesh.clone()));
            }
            mesh
        }
    };
    Ok(mesh.map(|m| put(m, own).mesh))
}

/// Does the realizer run the boolean kernel, the bevel, the hull or the fracture here?
fn is_costly(g: &Geo) -> bool {
    matches!(
        g,
        Geo::Op { .. } | Geo::Bevel { .. } | Geo::Hull { .. } | Geo::Fracture { .. }
    ) || g.children().into_iter().any(is_costly)
}

/// The key of a shape: all that its mesh is a function of. It holds the bits of each number,
/// and `Debug` writes the shortest decimal that reads back as the same `f64`, so two keys are
/// equal only for equal inputs. `Value` has an `Eq` of its own, which calls 0.0 and -0.0
/// equal and so cannot serve.
#[inline(never)]
pub fn shape_key(scale: f64, wire: &Value, curves: &[Curve]) -> Vec<u8> {
    let mut key = Vec::new();
    value_key(wire, &mut key);
    key.extend_from_slice(&scale.to_bits().to_le_bytes());
    detail::key().iter().for_each(|k| key.extend_from_slice(&k.to_le_bytes()));
    if !curves.is_empty() {
        key.extend_from_slice(format!("{curves:?}").as_bytes());
    }
    key
}

/// Append `v`: a byte for its kind, then its length or its bits, then its items. No value is
/// the start of another one.
fn value_key(v: &Value, key: &mut Vec<u8>) {
    fn put(key: &mut Vec<u8>, kind: u8, word: u64) {
        key.push(kind);
        key.extend_from_slice(&word.to_le_bytes());
    }
    match v {
        Value::Null => key.push(0),
        Value::Bool(b) => key.push(1 + u8::from(*b)),
        Value::Number(n) => match (n.as_u64(), n.as_i64()) {
            (Some(n), _) => put(key, 3, n),
            (_, Some(n)) => put(key, 4, n as u64),
            _ => put(key, 5, n.as_f64().unwrap_or(f64::NAN).to_bits()),
        },
        Value::String(s) => {
            put(key, 6, s.len() as u64);
            key.extend_from_slice(s.as_bytes());
        }
        Value::Array(items) => {
            put(key, 7, items.len() as u64);
            items.iter().for_each(|x| value_key(x, key));
        }
        Value::Object(items) => {
            put(key, 8, items.len() as u64);
            for (name, x) in items {
                put(key, 6, name.len() as u64);
                key.extend_from_slice(name.as_bytes());
                value_key(x, key);
            }
        }
    }
}

/// A part split into its shape and its place: `place = pose · inner`, with `inner = s·I`,
/// or `diag(-s, s, s)` for a mirrored part, whose `scale` is `-s`. So `pose` is a proper
/// motion, and the mirrored copies of one shape have one key and one mesh.
struct OwnFrame<'a> {
    /// Each `Xf` of the outer chain: the node, the matrix above it, its own matrix and
    /// its placement mark.
    chain: Vec<(&'a Geo, Mat4, Mat4, bool)>,
    shape: &'a Geo,
    scale: f64,
    pose: Mat4,
}

impl OwnFrame<'_> {
    /// The matrix that the shape realizes under.
    fn inner(&self) -> Mat4 {
        if self.scale == 1.0 {
            Mat4::IDENT
        } else {
            Mat4::scale([self.scale, self.scale.abs(), self.scale.abs()])
        }
    }
}

/// Split a part, or an item of a group under `mat`, or `None` when it realizes in place:
/// no `Xf` on the outside, a place that is not a similarity (an uneven scale), or an SDF below. The grid of the SDF mesher stands in the frame that it runs
/// in, so its mesh is not a function of the shape alone.
fn own_frame<'a>(g: &'a Geo, mat: &Mat4) -> Option<OwnFrame<'a>> {
    let mut chain = Vec::new();
    let (mut shape, mut at) = (g, mat.clone());
    while let Geo::Xf { mat, child: Some(c), place } = shape {
        let own = crate::geom::as_mat4(mat);
        let above = at.clone();
        at = at.matmul(&own);
        chain.push((shape, above, own, *place));
        shape = c;
    }
    if chain.is_empty() || meshes_sdf(shape) {
        return None;
    }
    let size = similarity(&at)?;
    let scale = if at.linear_det() < 0.0 { -size } else { size };
    let own = OwnFrame { chain, shape, scale, pose: Mat4::IDENT };
    let pose = if scale == 1.0 { at } else { at.matmul(&own.inner().inverse()) };
    Some(OwnFrame { pose, ..own })
}

/// Can the SDF mesher run in this shape? These are the arms of `realize_dispatch` that
/// call [`crate::sdf`].
fn meshes_sdf(g: &Geo) -> bool {
    matches!(g, Geo::Smin { .. } | Geo::Offset { .. })
        || matches!(g, Geo::Weld { fillet, .. } if *fillet > 0.0)
        || g.children().into_iter().any(meshes_sdf)
}

/// Deserialize a wire `geo` payload and realize it. A `Path` of the wire has no
/// exact pieces, so its curves shade as the polylines the wire states.
pub fn realize_value(v: &Value) -> Result<Option<Mesh>, String> {
    realize_part(v, &[])
}

/// Sample a travel rail's exact pieces — re-exported so a caller does not have
/// to reach into `curve` for the one canonical recipe.
pub fn sample_pieces(pieces: &[Piece]) -> Vec<Vec3> {
    crate::curve::sample_pieces(pieces)
}

// --------------------------------------------------------------------------- //
//  the REST pose the reference realizer bakes                                  //
// --------------------------------------------------------------------------- //

/// A joint's LOCAL matrix in the REST pose the REFERENCE REALIZER bakes.
///
/// For a hinge, spin or slide this is exactly [`crate::rigmath::joint_local`]
/// at the rest DOF. For a TRAVEL joint it is NOT: the reference's
/// `render.build_rig` seats the empty at the joint's `pivot` with
/// `track_z_y(axis)`, and `evaluator.eval_joints` filled that pivot/axis by
/// sampling the rail's EXACT curve at the rest fraction. `rigmath::joint_local`
/// instead samples the CANONICAL POLYLINE (spec §3.7.1), which is the chord
/// approximation — on a `circle(0.4)` rail the two differ by 8e-4, three orders
/// above this differential's probe tolerance. So the rest pose reads `pivot` /
/// `axis` straight off the IR, which is what the Blender-baked goldens hold.
/// The polyline law stays the runtime ANIMATION contract (`rigmath_golden`);
/// this is the rest-bake law. RESEARCH.md carries the entry.
fn rest_joint_local(j: &crate::rigmath::Joint) -> Mat4 {
    use crate::rigmath::{travel_frame, JointKind};
    match j.kind {
        JointKind::Travel => {
            Mat4::translate(j.pivot).matmul(&travel_frame(j.rail_turn, j.axis))
        }
        _ => crate::rigmath::joint_local(j, j.rest),
    }
}

/// WORLD matrix per PART in the rest pose the reference realizer bakes — the
/// composition law of [`crate::rigmath::part_worlds`] over
/// [`rest_joint_local`]. A part absent from `owner` is static: its transform is
/// already baked into its vertices, so it poses at the identity.
pub fn rest_part_worlds(
    joints: &[crate::rigmath::Joint],
    owner: &std::collections::HashMap<String, String>,
) -> std::collections::HashMap<String, Mat4> {
    use crate::rigmath::JointKind;
    use std::collections::HashMap;

    let by: HashMap<&str, &crate::rigmath::Joint> =
        joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let mut jw: HashMap<String, Mat4> = HashMap::new();

    fn world(
        name: &str,
        by: &HashMap<&str, &crate::rigmath::Joint>,
        out: &mut HashMap<String, Mat4>,
        stack: &[&str],
    ) -> Mat4 {
        if let Some(w) = out.get(name) {
            return w.clone();
        }
        let j = by[name];
        let loc = rest_joint_local(j);
        let w = match &j.parent {
            Some(p) if by.contains_key(p.as_str()) && !stack.contains(&p.as_str()) => {
                let parent = by[p.as_str()];
                let mut next: Vec<&str> = stack.to_vec();
                next.push(name);
                let pw = world(p.as_str(), by, out, &next);
                if parent.kind == JointKind::Travel {
                    pw.matmul(&loc)
                } else {
                    let pp = parent.pivot;
                    pw.matmul(&Mat4::translate([-pp[0], -pp[1], -pp[2]]))
                        .matmul(&loc)
                }
            }
            _ => loc,
        };
        out.insert(name.to_string(), w.clone());
        w
    }

    for j in joints {
        world(&j.id, &by, &mut jw, &[]);
    }
    let mut out: HashMap<String, Mat4> = HashMap::new();
    for (part, jid) in owner {
        let (Some(j), Some(w)) = (by.get(jid.as_str()), jw.get(jid)) else {
            continue;
        };
        if j.kind == JointKind::Travel {
            out.insert(part.clone(), w.clone());
        } else {
            let p = j.pivot;
            out.insert(part.clone(), w.matmul(&Mat4::translate([-p[0], -p[1], -p[2]])));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Realize each part of a source; the keys that the store saw, and the meshes.
    fn shapes(src: &str) -> (Vec<Vec<u8>>, Vec<Mesh>) {
        let program = crate::parse(src).unwrap();
        let crate::ast::StmtKind::Shape { name, body } = &program[0].kind else {
            panic!("the program is one shape");
        };
        let ir = crate::compile::compile_static(name, body, src, None, &Default::default(), &program)
            .unwrap();
        let mut keys = Vec::new();
        let made = ir.parts.iter().map(|p| {
            realize_part_in(&p.geo, &p.curves, &mut |k, make| {
                keys.push(k());
                make()
            })
        });
        let made = made.map(|m| m.unwrap().unwrap().mesh).collect();
        (keys, made)
    }

    /// One shape at three heights and turned: one key, one triangle list. A boolean that
    /// ran in place rounded each height on its own, and `round` then gave three results.
    #[test]
    fn a_shape_has_one_mesh_at_each_place() {
        let shape = "(cube((0.56, 0.4, 0.3)) ∪ (cone(radius_base: 0.15, height: 0.2, radius_top: 0.06) \
                     |> rotx(pi / 2) |> move((0, 0.24, 0.03)))) |> round(0.025)";
        let src = format!(
            "x = shape {{\n  part a = {shape}\n  part b = {shape} |> move((0, 0, 1))\n  \
             part c = {shape} |> move((3, 0, 2.02))\n  \
             part d = {shape} |> rotz(0.3) |> move((0, 5, 0))\n}}\n"
        );
        let (keys, made) = shapes(&src);
        for i in 1..4 {
            assert_eq!(keys[i], keys[0], "part {i}: the place is not in the key");
            assert_eq!(made[i].tris, made[0].tris, "part {i}: the triangles");
            assert!((made[i].signed_volume() - made[0].signed_volume()).abs() < 1e-7);
        }
    }

    /// A flat operand is refused at each place. In place, the rounding of the move gave the
    /// flat cone a small volume, so the boolean accepted it there (generated program 340).
    #[test]
    fn a_flat_operand_is_refused_at_each_place() {
        for place in ["", " |> move((0.69, 0.92, 1.09))"] {
            let src = format!(
                "x = shape {{\n  part a = (cone(0.18, 0, 0.22) ∪ cyl(0.3, 0.28)){place}\n}}\n"
            );
            let program = crate::parse(&src).unwrap();
            let crate::ast::StmtKind::Shape { name, body } = &program[0].kind else {
                panic!("the program is one shape");
            };
            let none = Default::default();
            let ir = crate::compile::compile_static(name, body, &src, None, &none, &program);
            let part = &ir.unwrap().parts[0];
            let why = realize_part(&part.geo, &part.curves).unwrap_err();
            assert!(why.contains("zero-thickness"), "{place}: {why}");
        }
    }

    /// An uneven scale and an SDF realize in place, so the place is in the key.
    #[test]
    fn a_place_that_is_no_rigid_move_stays_in_the_key() {
        let two = |shape: &str, place: &str| {
            let src = format!("x = shape {{\n  part a = {shape}\n  part b = {shape} |> {place}\n}}\n");
            let (k, _) = shapes(&src);
            k[0] == k[1]
        };
        let box_ = "(cube(0.2) ∖ cyl(0.05, 1))";
        assert!(two(box_, "move((1, 0, 0))"));
        assert!(!two(box_, "scale((1, 2, 1))"));
        assert!(!two(box_, "scale(2)"), "the scale is in the key");
        assert!(!two("(cube(0.2) |> offset(0.02))", "move((1, 0, 0))"));
        assert_eq!(own_frame_of_mirror(), Some(-1.0), "a mirror is in the key");
    }

    fn own_frame_of_mirror() -> Option<f64> {
        let mut m = Mat4::IDENT.m;
        m[0] = -1.0;
        let g = Geo::Xf {
            mat: Box::new(Geo::Mat4 { m: m.to_vec(), x: None }),
            child: Some(Box::new(Geo::Group { items: Vec::new(), rig: None, stamps: Vec::new() })),
            place: false,
        };
        own_frame(&g, &Mat4::IDENT).map(|o| o.scale)
    }

    /// Mirrored copies of one shape have one key and one triangle list, and each is a solid
    /// that faces out, at the place that the matrices say.
    #[test]
    fn mirrored_copies_share_a_shape() {
        let one = "(cube(0.2) ∖ (cyl(0.05, 1) |> move((0.04, 0.02, 0))))";
        let src = format!(
            "x = shape {{\n  part a = {one}\n  part b = {one} |> scale((1, -1, 1)) |> move((1, 0, 0))\n  \
             part c = {one} |> move((0.3, 0, 0)) |> scale((-1, 1, 1)) |> rotate(0.7, (0, 0, 1), about: origin)\n}}\n"
        );
        let (k, m) = shapes(&src);
        assert!(k[1] == k[2] && k[0] != k[1]);
        assert_eq!(m[1].tris, m[2].tris);
        let mean = |m: &Mesh, f: &dyn Fn(&Vec3) -> f64| m.pos.iter().map(f).sum::<f64>() / m.pos.len() as f64;
        let (x, y) = (mean(&m[0], &|p| p[0]), mean(&m[0], &|p| p[1]));
        assert!((mean(&m[1], &|p| p[0]) - (1.0 + x)).abs() < 1e-3 && (mean(&m[1], &|p| p[1]) + y).abs() < 1e-3);
        let (s, c) = 0.7f64.sin_cos();
        let (u, v) = (-(x + 0.3), y);
        assert!((mean(&m[2], &|p| p[0]) - (c * u - s * v)).abs() < 1e-3);
        assert!((mean(&m[2], &|p| p[1]) - (s * u + c * v)).abs() < 1e-3);
        for t in &m {
            assert!((t.signed_volume() - m[0].signed_volume()).abs() < 1e-7);
        }
    }

    /// Two parts that meet in one plane agree on it, though one of them moved there: the
    /// top of the mount is at 1.35 + 0.04, the top of the mast at 1.39.
    #[test]
    fn a_moved_boolean_keeps_the_shared_plane() {
        let src = "x = shape {\n  part mount = ((cube((0.2, 0.2, 0.04)) |> move((0, 0, 0.02))) \
                   ∖ cyl(0.05, 1)) |> move((0, 0, 1.35))\n  \
                   part mast = (cube((0.3, 0.3, 0.08)) |> move((0, 0, 1.35))) ∖ cyl(0.02, 9)\n}\n";
        let (_, made) = shapes(src);
        let top = |m: &Mesh| m.pos.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        assert_eq!(top(&made[0]).to_bits(), top(&made[1]).to_bits());
    }

    /// The items of an array: equal booleans have one triangle list at each place, a nested
    /// array too. The mesh of a turned item is the first mesh, turned.
    #[test]
    fn equal_items_of_a_group_have_one_mesh() {
        let one = "(cube((0.56, 0.4, 0.3)) ∖ cyl(0.1, 1)) |> round(0.025)";
        let src = format!(
            "x = shape {{\n  part a = {one}\n  \
             part row = map(count: 3) of {{ k: index -> {one} |> rotz(k * 0.4) |> move((k * 1.7, 0, k * 0.83)) }}\n  \
             part net = map(count: 2) of {{ j: index -> map(count: 3) of {{ k: index -> {one} |> move((k, 0, 0)) }} \
             |> move((0, j * 1.1, 0)) }}\n}}\n"
        );
        let (_, made) = shapes(&src);
        let (n, v) = (made[0].tris.len(), made[0].pos.len() as u32);
        for (part, items) in [(&made[1], 3), (&made[2], 6)] {
            assert_eq!(part.tris.len(), items * n);
            for i in 0..items {
                let item = &part.tris[i * n..(i + 1) * n];
                let base = i as u32 * v;
                assert!(item.iter().zip(&made[0].tris).all(|(t, u)| *t == u.map(|c| c + base)), "item {i}");
            }
            let want = made[0].signed_volume() * items as f64;
            assert!((part.signed_volume() - want).abs() < 1e-6);
        }
        assert_eq!(made[1].copies.len(), 3, "the record of the copies stays");
    }

    /// An item with no boolean realizes in place, as before.
    #[test]
    fn a_cheap_item_is_not_costly() {
        let (_, made) = shapes("x = shape {\n  part a = linear(count: 3, offset: (1, 0, 0)) of { cube(0.2) }\n}\n");
        assert_eq!(made[0].tris.len(), 36);
        let cube = |place: f64| Geo::Xf {
            mat: Box::new(Geo::Mat4 { m: Mat4::translate([place, 0.0, 0.0]).m.to_vec(), x: None }),
            child: Some(Box::new(Geo::Group { items: Vec::new(), rig: None, stamps: Vec::new() })),
            place: false,
        };
        assert!(!is_costly(&cube(1.0)));
    }

    /// Each input reaches the key: the sign of a zero, the last bit of a number, the
    /// scale and the exact curves.
    #[test]
    fn the_shape_key_holds_each_bit_of_its_inputs() {
        let at = |x: f64| shape_key(1.0, &serde_json::json!({ "m": [x] }), &[]);
        assert_ne!(at(0.0), at(-0.0));
        assert_ne!(at(0.1), at(f64::from_bits(0.1f64.to_bits() + 1)));
        let curve = |x: f64| Curve {
            pts: vec![[0.0; 3]],
            pieces: vec![Piece::Line { a: [0.0; 3], b: [x, 0.0, 0.0] }],
        };
        let with = |s: f64, c: &[Curve]| shape_key(s, &serde_json::json!({}), c);
        assert_ne!(with(1.0, &[]), with(1.0, &[curve(1.0)]));
        assert_ne!(with(1.0, &[curve(0.0)]), with(1.0, &[curve(-0.0)]));
        assert_ne!(with(1.0, &[curve(1.0)]), with(1.0, &[curve(1.0), curve(1.0)]));
        assert_ne!(with(1.0, &[]), with(2.0, &[]));
    }

    fn closed_and_positive(m: &Mesh, want: f64, tol: f64) {
        let v = m.signed_volume();
        assert!(
            (v - want).abs() <= tol,
            "volume {v} vs want {want} (tol {tol})"
        );
    }

    /// The SCREW `use_merge_vertices` law, measured on Blender 5.2.2 at
    /// `steps = 4` for the closed meridian (0,0,0)→(1,0,0)→(1,0,1)→(0,0,1): 10
    /// vertices (two poles snapped onto the axis), a 4-triangle fan at each pole,
    /// 4 quads on the wall, and NO face for the meridian edge on the axis. Before
    /// the port, that edge lathed into zero-area triangles INSIDE the solid, and
    /// the r49 `rusted_oil_drum::body` probe distances read them.
    #[test]
    fn revolve_merges_on_axis_meridian_points_like_screw() {
        let prof = Geo::Path {
            pts: serde_json::json!([
                [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]
            ]),
            pieces: Vec::new(),
            seg: None,
        };
        let m = bm_revolve(Some(&prof), 2.0 * core::f64::consts::PI, |_, _| 4).expect("revolve");
        assert_eq!(m.pos.len(), 10, "vertices");
        assert_eq!(m.tris.len(), 16, "triangles");
        let poles: Vec<Vec3> = m.pos.iter().copied().filter(|p| p[0] == 0.0 && p[1] == 0.0).collect();
        assert_eq!(poles, vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        for t in &m.tris {
            assert!(t[0] != t[1] && t[1] != t[2] && t[0] != t[2], "degenerate triangle {t:?}");
        }
        // A point within the 0.01 merge radius snaps onto the axis; 0.0101 does not.
        let near = |r: f64| Geo::Path {
            pts: serde_json::json!([[r, 0.0, 0.0], [1.0, 0.0, 0.0]]),
            pieces: Vec::new(),
            seg: None,
        };
        let m = bm_revolve(Some(&near(0.0099)), 2.0 * core::f64::consts::PI, |_, _| 48).expect("revolve");
        assert_eq!(m.pos.len(), 49);
        assert_eq!(m.pos[0], [0.0, 0.0, 0.0]);
        let m = bm_revolve(Some(&near(0.0101)), 2.0 * core::f64::consts::PI, |_, _| 48).expect("revolve");
        assert_eq!(m.pos.len(), 96);
    }

    /// A closed lathe winds OUTWARD for every meridian direction and rotation
    /// sense. An open lathe faces the spec front `θ̂ × ∂meridian`.
    #[test]
    fn a_lathe_winds_by_the_spec_front_in_every_direction_and_sense() {
        let loop_pts = |pts: serde_json::Value| Geo::Path { pts, pieces: Vec::new(), seg: None };
        let up = serde_json::json!([
            [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]
        ]);
        let down = serde_json::json!([
            [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]
        ]);
        let tau = 2.0 * core::f64::consts::PI;
        for pts in [up, down] {
            for angle in [tau, -tau] {
                let m = bm_revolve(Some(&loop_pts(pts.clone())), angle, |_, _| 48).expect("revolve");
                assert!(is_closed_surface(&m));
                let v = m.signed_volume();
                // a 48-gon cylinder of radius 1 and height 1
                assert!(v > 3.1 && v < core::f64::consts::PI, "volume {v} for {pts} at {angle}");
            }
        }
        // an open meridian is a sheet: its front is `θ̂ × ∂meridian` (op-sem
        // §3.4), whatever the sign of the angle. A facet near angle 0 sits at
        // +X, where `θ̂ = +Y`, so an upward meridian faces +X (outward) and a
        // downward meridian faces -X (inward).
        let radial_front = |pts: serde_json::Value, angle: f64| {
            let m = bm_revolve(Some(&loop_pts(pts)), angle, |_, _| 48).expect("revolve");
            assert!(!is_closed_surface(&m));
            let (mut sum, mut n) = (0i64, 0i64);
            for t in &m.tris {
                let (a, b, c) = (m.pos[t[0] as usize], m.pos[t[1] as usize], m.pos[t[2] as usize]);
                let nx = (b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]);
                let ny = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
                let cen = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
                sum += if cen[0] * nx + cen[1] * ny > 0.0 { 1 } else { -1 };
                n += 1;
            }
            (sum, n)
        };
        let upm = serde_json::json!([[1.0, 0.0, 0.0], [1.0, 0.0, 1.0]]);
        let downm = serde_json::json!([[1.0, 0.0, 1.0], [1.0, 0.0, 0.0]]);
        for angle in [tau, -tau, core::f64::consts::PI, -core::f64::consts::PI] {
            let (s, n) = radial_front(upm.clone(), angle);
            assert_eq!(s, n, "an upward meridian must face outward at {angle}");
            let (s, n) = radial_front(downm.clone(), angle);
            assert_eq!(s, -n, "a downward meridian must face inward at {angle}");
        }
    }

    #[test]
    fn box_volume_and_winding() {
        let m = bm_box([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]);
        closed_and_positive(&m, 24.0, 1e-12);
    }

    #[test]
    fn cylinder_volume_is_the_inscribed_prism() {
        let m = bm_cone(1.0, 1.0, 2.0, CYL_SEG);
        // a regular 48-gon prism, not a circle: r² · n/2 · sin(2π/n) · h
        let want = 0.5 * (CYL_SEG as f64) * libm::sin(2.0 * core::f64::consts::PI / 48.0) * 2.0;
        closed_and_positive(&m, want, 1e-9);
    }

    #[test]
    fn cone_apex_collapses_and_stays_outward() {
        let m = bm_cone(1.0, 0.0, 3.0, CYL_SEG);
        let want = 0.5 * (CYL_SEG as f64) * libm::sin(2.0 * core::f64::consts::PI / 48.0) * 3.0
            / 3.0;
        closed_and_positive(&m, want, 1e-9);
    }

    #[test]
    fn sphere_is_closed_and_outward() {
        let m = bm_sphere(1.0);
        assert!(m.signed_volume() > 3.9 && m.signed_volume() < 4.19);
    }

    #[test]
    fn ring_phase_matches_blender() {
        // create_cone starts at +Y and steps CLOCKWISE; create_circle starts at
        // +Y and steps COUNTER-clockwise. Measured on Blender 5.2.
        let c = bm_cone(1.0, 1.0, 2.0, 4);
        assert!((c.pos[0][0] - 0.0).abs() < 1e-12 && (c.pos[0][1] - 1.0).abs() < 1e-12);
        assert!(c.pos[1][0] > 0.99, "cone ring 2nd vertex is at +X (clockwise)");
        let d = bm_disc(1.0, 4);
        assert!((d.pos[0][1] - 1.0).abs() < 1e-12);
        assert!(d.pos[1][0] < -0.99, "circle 2nd vertex is at −X (ccw)");
    }

    #[test]
    fn non_convex_polygon_ear_clips_to_its_own_area() {
        // an L-shaped hexagon: a fan from vertex 0 would cover the notch.
        let pts = vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 2.0, 0.0],
            [0.0, 2.0, 0.0],
        ];
        let m = bm_polygon(&pts);
        let mut area = 0.0;
        for t in &m.tris {
            let (a, b, c) = (m.pos[t[0] as usize], m.pos[t[1] as usize], m.pos[t[2] as usize]);
            area += 0.5 * cross(sub(b, a), sub(c, a))[2].abs();
        }
        assert!((area - 3.0).abs() < 1e-12, "L-hexagon area {area}, want 3");
    }

    #[test]
    fn a_reflection_reverses_the_winding() {
        let mut m = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        m.transform(&Mat4::scale([-1.0, 1.0, 1.0]));
        assert!(m.signed_volume() > 0.0, "mirrored box must stay outward");
    }

    fn box_geo(min: [f64; 3], max: [f64; 3]) -> Geo {
        Geo::Prim {
            kind: "box".into(),
            params: serde_json::json!({ "min": min, "max": max }), x: None,
        }
    }

    /// A raw-geo `Group` of two OVERLAPPING cubes, unioned with a third
    /// disjoint cube. The Group's own mesh-extend concatenation crosses
    /// itself at the cubes' shared boundary (the kernel's input gate refuses
    /// it), so `realize_boolean_operand`'s `Geo::Group` arm must fall back to
    /// the fold-union of the two cubes — no refusal, and no double-count of
    /// their overlap (coordinator ruling A, 2026-08-05, extended to Group).
    #[test]
    fn group_operand_of_a_boolean_folds_overlapping_constituents() {
        // The exact pair `csg::tests::a_crossing_pair_is_a_self_intersection`
        // uses to prove the gate DOES refuse this overlap (a corner overlap,
        // not a face-aligned touch): box [0,1]³ and box [0.5,2]³, sharing the
        // [0.5,1]³ corner.
        let group = Geo::Group {
            items: vec![
                box_geo([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
                box_geo([0.5, 0.5, 0.5], [2.0, 2.0, 2.0]),
            ],
            rig: None,
            stamps: Vec::new(),
        };
        let third = box_geo([10.0, 10.0, 10.0], [11.0, 11.0, 11.0]);
        let g = Geo::Op {
            op: "union".into(),
            a: Some(Box::new(group)),
            b: Some(Box::new(third)),
        };
        let m = realize(&g).unwrap().unwrap();
        // union(box0, box1) = 1 + 3.375 − 0.125 (the [0.5,1]³ overlap) =
        // 4.25, plus the disjoint box's own 1 = 5.25. A double-count (no
        // fold-union fallback) would read 5.375; a refusal would panic the
        // `unwrap()` above.
        let got = m.signed_volume();
        assert!((got - 5.25).abs() < 1e-6, "union volume {got}, want 5.25");
    }

    fn disc_at(r: f64, z: f64) -> Geo {
        Geo::Xf {
            mat: Box::new(Geo::Mat4 {
                m: Mat4::translate([0.0, 0.0, z]).m.to_vec(), x: None,
            }),
            child: Some(Box::new(Geo::Prim {
                kind: "disc".into(),
                params: serde_json::json!({ "r": r }), x: None,
            })),
            place: false,
        }
    }

    /// `bm_sweep` along the polyline `rail`.
    fn swept(prof: Option<&Geo>, rail: &[Vec3], check: bool) -> Result<Mesh, String> {
        bm_sweep(prof, rail, &shade::path_sides(&[], rail), check)
    }

    /// A rail arc of radius `rho`, sampled `n+1` times over a quarter turn in
    /// the XY plane — the tightest thing a sweep can follow.
    fn arc_rail(rho: f64, n: usize) -> Vec<Vec3> {
        (0..=n)
            .map(|i| {
                let a = core::f64::consts::FRAC_PI_2 * (i as f64) / (n as f64);
                [rho * libm::cos(a), rho * libm::sin(a), 0.0]
            })
            .collect()
    }

    #[test]
    fn a_sweep_wider_than_its_bend_is_refused_not_healed() {
        // A 7 mm tube cannot follow a 2 mm bend: the inner wall sweeps past the
        // centreline, the lofted skin crosses itself, and the result is not a
        // Solid. The realizer refuses it AT THE SWEEP.
        let prof = disc_at(0.007, 0.0);
        let err = swept(Some(&prof), &arc_rail(0.002, 16), true).unwrap_err();
        assert!(err.contains("folds through itself"), "{err}");
        assert!(err.contains("turn radius"), "{err}");

        // The SAME profile on a bend it fits inside is untouched — the refusal
        // is a predicate on the wall, not a blanket ban on curved sweeps.
        assert!(swept(Some(&prof), &arc_rail(0.05, 16), true).is_ok());

        // An `Edges` rail takes the same tight bend and is EXEMPT by construction.
        assert!(swept(Some(&prof), &arc_rail(0.002, 16), false).is_ok());
    }

    #[test]
    fn an_open_ribbon_sweep_is_never_refused() {
        // An open profile sweeps a one-sided ribbon. It bounds no volume, so it
        // cannot fold through itself in the sense the refusal means, however
        // tight the bend.
        let prof = Geo::Path {
            pts: serde_json::json!([[-0.007, 0.0, 0.0], [0.007, 0.0, 0.0]]),
            pieces: Vec::new(),
            seg: None,
        };
        let rail = arc_rail(0.002, 16);
        let m = swept(Some(&prof), &rail, true).unwrap();
        assert!(!boundary_loops(&m).is_empty(), "the ribbon must be open");
    }

    #[test]
    fn a_concave_capped_section_is_not_a_false_positive() {
        // `guard_rail::beam`: a W-beam profile on a bent polyline. The WALL is
        // clean; each end CAP is coplanar with its own boundary ring only up to
        // rounding, so testing the caps too reported a crossing that is not
        // there — and the reference disagreed, because Blender's f32 storage
        // rounds the same coordinates flat. The refusal must not fire here.
        let pts = serde_json::json!([
            [-0.12, -0.04, 0.0], [-0.08, -0.04, 0.0], [-0.04, 0.0, 0.0], [0.0, -0.02, 0.0],
            [0.04, 0.0, 0.0], [0.08, -0.04, 0.0], [0.12, -0.04, 0.0], [0.12, 0.04, 0.0],
            [0.08, 0.04, 0.0], [0.04, 0.02, 0.0], [0.0, 0.04, 0.0], [-0.04, 0.02, 0.0],
            [-0.08, 0.04, 0.0], [-0.12, 0.04, 0.0]]);
        let prof = Geo::Prim {
            kind: "polygon".into(),
            params: serde_json::json!({ "pts": pts }), x: None,
        };
        let rail: Vec<Vec3> = vec![
            [0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 1.2], [5.0, 0.0, 1.2]];
        assert!(swept(Some(&prof), &rail, true).is_ok());
    }

    #[test]
    fn loft_between_two_discs_is_the_frustum() {
        // Two filled regions cap to a Solid, so the loft of a 48-gon disc onto a
        // smaller one at height h is exactly the 48-gon frustum:
        //   V = h/3 · (A0 + A1 + √(A0·A1)),  A = n/2 · r² · sin(2π/n)
        let (r0, r1, h) = (0.3, 0.15, 0.5);
        let g = Geo::Loft {
            a: Some(Box::new(disc_at(r0, 0.0))),
            b: Some(Box::new(disc_at(r1, h))),
        };
        let m = realize(&g).unwrap().unwrap();
        let poly = |r: f64| {
            0.5 * (CYL_SEG as f64) * r * r * libm::sin(2.0 * core::f64::consts::PI / 48.0)
        };
        let (a0, a1) = (poly(r0), poly(r1));
        let want = h / 3.0 * (a0 + a1 + (a0 * a1).sqrt());
        let got = m.signed_volume();
        assert!((got - want).abs() < 1e-9, "loft volume {got}, want {want}");
    }

    /// AF-90: `round(r)` of a region reaches the mesh. The inscribed outline of a quarter
    /// arc in 12 steps has the area `6 r² sin(7.5°)`.
    #[test]
    fn a_rounded_region_has_the_area_of_its_outline() {
        let round = |w: f64, h: f64, r: f64| Geo::Bevel {
            width: r,
            child: Some(Box::new(Geo::Prim {
                kind: "quad".into(),
                params: serde_json::json!({ "w": w, "h": h }), x: None,
            })),
            sel: None,
            segments: 4,
            faces: None,
        };
        let area = |g: &Geo| {
            let m = realize(g).unwrap().unwrap();
            m.tris.iter().fold(0.0, |s, t| {
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                let n = cross(sub(b, a), sub(c, a));
                assert!(n[2] > 0.0, "faces up");
                s + 0.5 * n[2]
            })
        };
        let cut = |r: f64| r * r * (4.0 - 24.0 * libm::sin(core::f64::consts::PI / 24.0));
        for r in [0.0, 0.1, 0.3] {
            let got = area(&round(1.0, 0.6, r));
            assert!((got - (0.6 - cut(r))).abs() < 1e-14, "{r}: {got}");
        }
        // two arcs that need more than an edge have no outline
        assert!(realize(&round(1.0, 0.6, 0.31)).is_err());
    }

    /// AF-91: a square and a disc make one solid in either order. `rotz` of the disc by a
    /// part of a step also needs the finer ring to move.
    #[test]
    fn a_loft_of_unequal_rings_faces_outward_in_either_order() {
        let quad = || Geo::Prim {
            kind: "quad".into(),
            params: serde_json::json!({ "w": 1.0, "h": 1.0 }), x: None,
        };
        let disc = || disc_at(0.5, 1.0);
        let vol = |a: Geo, b: Geo| {
            let m = realize(&loft_of(a, b)).unwrap().unwrap();
            assert!(m.tris.iter().all(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]));
            // closed and consistent: each directed edge has its opposite, once
            let mut edges = std::collections::HashSet::new();
            for t in &m.tris {
                for e in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    assert!(edges.insert(e), "edge {e:?} twice");
                }
            }
            assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
            m.signed_volume()
        };
        let (one, two) = (vol(quad(), disc()), vol(disc(), quad()));
        assert!((one - two).abs() < 1e-12, "{one} {two}");
        assert!((one - 0.9277).abs() < 0.005, "{one}");
    }

    fn loft_of(a: Geo, b: Geo) -> Geo {
        Geo::Loft { a: Some(Box::new(a)), b: Some(Box::new(b)) }
    }

    fn poly(pts: &[Vec3]) -> Geo {
        Geo::Path { pts: serde_json::json!(pts), pieces: Vec::new(), seg: None }
    }

    #[test]
    fn loft_of_two_open_paths_is_an_open_sheet() {
        // D-a: 3 points give 2 quads. The realizer used to close each chain into a
        // ring, which added a third quad across the chord.
        let row = |z: f64| poly(&[[-0.4, 0.0, z], [0.0, 0.4, z], [0.4, 0.0, z]]);
        let m = realize(&loft_of(row(0.0), row(0.8))).unwrap().unwrap();
        assert_eq!((m.tris.len(), m.pos.len()), (4, 6));
        assert!(!is_closed_surface(&m));
        // both quads face the chart's front, profile × ruling
        for t in &m.tris {
            let [p, q, r] = t.map(|i| m.pos[i as usize]);
            assert!(cross(sub(q, p), sub(r, p))[1] < 0.0, "a triangle faces the back");
        }
    }

    #[test]
    fn loft_of_two_segments_is_one_quad_not_a_stand_in_box() {
        // D-b: a 2-point pair used to return a 5 cm box.
        let g = loft_of(
            poly(&[[-0.4, 0.0, 0.0], [0.4, 0.0, 0.0]]),
            poly(&[[-0.2, 0.0, 0.8], [0.6, 0.0, 0.8]]),
        );
        let m = realize(&g).unwrap().unwrap();
        assert_eq!((m.tris.len(), m.pos.len()), (2, 4));
        assert_eq!(m.pos[2], [-0.2, 0.0, 0.8]);
    }

    #[test]
    fn loft_to_a_point_is_a_fan() {
        let g = loft_of(
            poly(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]),
            poly(&[[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]]),
        );
        let m = realize(&g).unwrap().unwrap();
        assert_eq!((m.tris.len(), m.pos.len()), (2, 4));
    }

    #[test]
    fn a_profile_that_cannot_be_lofted_is_refused() {
        // D-b: each of these used to return a 5 cm box.
        let cube = Geo::Prim {
            kind: "box".into(),
            params: serde_json::json!({"min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0]}),
            x: None,
        };
        let seg = || poly(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
        let point = || poly(&[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        let there_and_back = poly(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        for (g, want) in [
            (loft_of(cube.clone(), disc_at(0.3, 1.0)), "the first `loft` profile has no outline"),
            (loft_of(disc_at(0.3, 1.0), cube), "the second `loft` profile has no outline"),
            (loft_of(there_and_back, disc_at(0.3, 1.0)), "fewer than 3 distinct points"),
            (loft_of(seg(), disc_at(0.3, 1.0)), "must agree topologically"),
            (loft_of(point(), point()), "collapse to a point"),
        ] {
            let err = realize(&g).unwrap_err().to_string();
            assert!(err.contains(want), "{err}");
        }
    }

    /// The fracture seeds are pinned against the REFERENCE's own `_seeds3d`,
    /// computed on `fracture_probe`'s block AABB. The corpus cannot pin them
    /// today, because `Geo::Fracture{dist:voronoi}` is refused (see `fracture`),
    /// so this test is the only gate on the Lloyd relaxation and the dart throw.
    #[test]
    fn fracture_seeds_match_the_reference() {
        let (lo, hi) = ([-0.3, -0.2, -0.15], [0.3, 0.2, 0.15]);
        let v = seeds3d(9, 6.0, "voronoi", lo, hi);
        assert_eq!(v.len(), 9);
        let want0 = [0.211824324324, 0.104054054054, -0.013682432432];
        let want8 = [-0.047916666667, 0.144444444444, 0.034375];
        for k in 0..3 {
            assert!((v[0][k] - want0[k]).abs() < 5e-12, "voronoi seed 0: {:?}", v[0]);
            assert!((v[8][k] - want8[k]).abs() < 5e-12, "voronoi seed 8: {:?}", v[8]);
        }
        let p = seeds3d(6, 0.0, "poisson", lo, hi);
        assert_eq!(p.len(), 6);
        let want = [0.294795539137, 0.042454309016, -0.057221747702];
        for k in 0..3 {
            assert!((p[0][k] - want[k]).abs() < 5e-12, "poisson seed 0: {:?}", p[0]);
        }
    }

    #[test]
    fn unported_nodes_name_themselves() {
        let g = Geo::SubSurf {
            base: None,
            u0: 0.0,
            u1: 1.0,
            v0: 0.0,
            v1: 1.0,
        };
        assert!(realize(&g).unwrap_err().contains("a place to mount on"));
    }

    /// `Xf` of a rotation by `a` radians about X.
    fn turned_about_x(a: f64, child: Geo) -> Geo {
        let (c, s) = (libm::cos(a), libm::sin(a));
        let mat = format!(
            r#"{{"$":"Mat4","m":[1,0,0,0,0,{c},{ms},0,0,{s},{c},0,0,0,0,1]}}"#,
            ms = -s
        );
        Geo::Xf {
            mat: Box::new(serde_json::from_str(&mat).expect("matrix fixture")),
            child: Some(Box::new(child)),
            place: false,
        }
    }

    /// A round boss that stands on a round cap: `cyl(1, 2)` unioned with
    /// `cyl(0.8, 0.2)` at the centre of its top.
    fn boss_on_a_cap() -> Geo {
        serde_json::from_str(
            r#"{"$":"Op","op":"union",
                "a":{"$":"Prim","kind":"cyl","params":{"r":1.0,"h":2.0}},
                "b":{"$":"Xf","mat":{"$":"Mat4","m":[1,0,0,0,0,1,0,0,0,0,1,1,0,0,0,1]},
                     "child":{"$":"Prim","kind":"cyl","params":{"r":0.8,"h":0.2}}}}"#,
        )
        .expect("boss fixture")
    }

    /// REGRESSION (2026-12-28). A union that a rotation turns and a second
    /// boolean then reads as its operand: the head of the former
    /// `sensor_tower`, whose pan and tilt made 6 of the 8 `W-DETACH` builds
    /// fail with "boolean operand b self-intersects". The rotation must not
    /// decide whether the asset builds, so every angle must build, and every
    /// angle must give the volume of the unturned solid.
    #[test]
    fn a_turned_union_is_a_clean_operand_of_the_next_boolean() {
        // a tool wholly inside the turned solid at every angle about X
        let build = |a: f64| {
            realize(&Geo::Op {
                op: "diff".into(),
                a: Some(Box::new(turned_about_x(a, boss_on_a_cap()))),
                b: Some(Box::new(box_geo([-0.1; 3], [0.1; 3]))),
            })
        };
        let want = build(0.0).unwrap().unwrap().signed_volume();
        for k in 1..=40 {
            let a = 0.05 * k as f64;
            let m = build(a)
                .unwrap_or_else(|e| panic!("turned by {a}: {e}"))
                .unwrap();
            let got = m.signed_volume();
            assert!((got - want).abs() < 1e-5, "turned by {a}: {got}, want {want}");
        }
    }

    /// The same defect through the fold of a weld.
    #[test]
    fn a_turned_union_is_a_clean_item_of_a_welded_operand() {
        let build = |a: f64| {
            let weld = Geo::Weld {
                items: vec![
                    turned_about_x(a, boss_on_a_cap()),
                    turned_about_x(a, box_geo([-0.2, -0.2, -3.0], [0.2, 0.2, 0.0])),
                ],
                fillet: 0.0,
            };
            realize(&Geo::Op {
                op: "diff".into(),
                a: Some(Box::new(weld)),
                b: Some(Box::new(box_geo([-0.1; 3], [0.1; 3]))),
            })
        };
        // the tool turns relative to the weld but stays inside it
        let want = build(0.0).unwrap().unwrap().signed_volume();
        for k in 1..=40 {
            let a = 0.05 * k as f64;
            let got = build(a)
                .unwrap_or_else(|e| panic!("turned by {a}: {e}"))
                .unwrap()
                .signed_volume();
            assert!((got - want).abs() < 1e-5, "turned by {a}: {got}, want {want}");
        }
    }

    // ----------------------------------------------------------------- //
    //  the same-slab extrusion route                                     //
    // ----------------------------------------------------------------- //

    /// `desk_fan`'s rotor blade, as the compiler emits it: a disc scaled in X,
    /// moved out along X, extruded 3 mm, and turned by `deg` about Z.
    fn blade_leaf(deg: f64) -> String {
        let (c, s) = (libm::cos(deg.to_radians()), libm::sin(deg.to_radians()));
        format!(
            r#"{{"$":"Xf","mat":{{"$":"Mat4","m":[{c},{ms},0,0,{s},{c},0,0,0,0,1,0,0,0,0,1]}},
               "child":{{"$":"Extrude","height":0.003,"profile":
                 {{"$":"Xf","mat":{{"$":"Mat4","m":[1,0,0,0.055,0,1,0,0,0,0,1,0,0,0,0,1]}},
                   "child":{{"$":"Xf","mat":{{"$":"Mat4","m":[3.5,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}},
                     "child":{{"$":"Prim","kind":"disc","params":{{"r":0.02}}}}}}}}}}}}"#,
            ms = -s
        )
    }

    /// Wrap `leaves` in an unfilleted weld.
    fn weld_of(leaves: &[String]) -> Geo {
        let src = format!(r#"{{"$":"Weld","fillet":0.0,"items":[{}]}}"#, leaves.join(","));
        serde_json::from_str(&src).expect("weld fixture")
    }

    /// A `move((0, 0, dz))` wrapped round a leaf — the recognition-NEGATIVE
    /// transform: it takes the leaf off the group's shared slab.
    fn z_moved(leaf: &str, dz: f64) -> String {
        format!(
            r#"{{"$":"Xf","mat":{{"$":"Mat4","m":[1,0,0,0,0,1,0,0,0,0,1,{dz},0,0,0,1]}},"child":{leaf}}}"#
        )
    }

    /// The corpus case (`desk_fan`'s `head__rotor`): three thin same-slab blades
    /// on a ZERO-radius ring — so all three meet at one coincident pivot — welded
    /// and then unioned with a hub. On the 3-D fold this fails
    /// `csg::check_operand` at step 2 (TECH_DEBT, "`fold_union`'s accumulator can
    /// fail its own re-entry gate"). The 2-D route composes the blades exactly and
    /// the hub union then proceeds on a clean operand.
    #[test]
    fn same_slab_rotor_realizes_through_the_two_d_route() {
        let blades = weld_of(&[blade_leaf(0.0), blade_leaf(120.0), blade_leaf(240.0)]);
        let composed = match &blades {
            Geo::Weld { items, .. } => compose_same_slab_group(items, &Mat4::IDENT),
            _ => unreachable!(),
        };
        let composed = composed.expect("three same-slab blades are recognized");
        // one prism, not three: the 2-D union has ONE slab and no interior seam
        assert!(crate::csg::operand_passes_gate(&composed));
        let v = composed.signed_volume();
        assert!(
            (v - 3.6246e-5).abs() < 1e-8,
            "the 2-D union volume {v} must match the upstream differential's \
             3-blade union volume"
        );

        // provenance: nothing is left unclaimed, and every leaf still selects a
        // region of the composed prism (`faces from <leaf>`)
        assert!(!crate::select::has_unclaimed(&composed));
        match &blades {
            Geo::Weld { items, .. } => {
                for it in items {
                    assert!(
                        !crate::select::faces_from(&composed, &blades, it).is_empty(),
                        "`faces from <leaf>` must still select"
                    );
                }
            }
            _ => unreachable!(),
        }

        // and the whole `hub union blades` realizes, which is what the fold refuses
        let src = format!(
            r#"{{"$":"Op","op":"union",
                 "a":{{"$":"Prim","kind":"cyl","params":{{"r":0.02,"h":0.015}}}},
                 "b":{}}}"#,
            serde_json::to_string(&blades).unwrap()
        );
        let rotor: Geo = serde_json::from_str(&src).expect("rotor fixture");
        let m = realize(&rotor).expect("the rotor realizes").expect("non-empty");
        assert!(m.signed_volume() > 4.0e-5, "hub ∪ blades: {}", m.signed_volume());
    }

    /// A mirror across the axis of the slab turns each outline round. The solid stays on its
    /// own side of the plane.
    #[test]
    fn a_mirrored_same_slab_group_stays_on_its_side() {
        let blades = weld_of(&[blade_leaf(0.0), blade_leaf(120.0)]);
        let span = |mat: &Mat4| {
            let m = realize_boolean_operand(&blades, mat).expect("realizes").expect("non-empty");
            assert!(m.signed_volume() > 0.0);
            let z = m.pos.iter().map(|p| p[2]);
            (z.clone().fold(f64::INFINITY, f64::min), z.fold(f64::NEG_INFINITY, f64::max))
        };
        assert_eq!(span(&Mat4::IDENT), span(&Mat4::scale([1.0, -1.0, 1.0])));
    }

    /// The recognition NEGATIVE: one leaf moved along the extrusion axis leaves
    /// the shared slab, so the group is not recognized and the 3-D fold runs
    /// unchanged. The moved leaf also breaks the coincident coplanar seam, so
    /// the fold SUCCEEDS here — which is the point: the fallback is the old path,
    /// untouched, and it still answers.
    #[test]
    fn a_leaf_off_the_slab_falls_back_to_the_fold() {
        let blades = weld_of(&[
            blade_leaf(0.0),
            blade_leaf(120.0),
            z_moved(&blade_leaf(240.0), 0.001),
        ]);
        match &blades {
            Geo::Weld { items, .. } => assert!(
                compose_same_slab_group(items, &Mat4::IDENT).is_none(),
                "a leaf off the slab must NOT be recognized"
            ),
            _ => unreachable!(),
        }
        // the operand path still answers, through the 3-D fold, and its answer
        // spans BOTH slabs (0 … 0.004) — the single-extrusion route cannot
        // produce that, so the span is proof the fallback ran
        let m = realize_boolean_operand(&blades, &Mat4::IDENT)
            .expect("the fold path still answers")
            .expect("non-empty");
        let zs: Vec<f64> = m.pos.iter().map(|p| p[2]).collect();
        let span = zs.iter().cloned().fold(f64::MIN, f64::max)
            - zs.iter().cloned().fold(f64::MAX, f64::min);
        assert!(span > 0.0035, "the fold's own two-slab answer: span {span}");
    }

    /// A tilted leaf (`rotx`) is refused too — the extrusion no longer runs
    /// along the group's shared axis, and the exact `xf_is_in_plane` test says so
    /// without any tolerance.
    #[test]
    fn a_tilted_leaf_is_not_recognized() {
        let (c, s) = (libm::cos(0.3), libm::sin(0.3));
        let tilted = format!(
            r#"{{"$":"Xf","mat":{{"$":"Mat4","m":[1,0,0,0,0,{c},{ms},0,0,{s},{c},0,0,0,0,1]}},
                 "child":{}}}"#,
            blade_leaf(240.0),
            ms = -s
        );
        let blades = weld_of(&[blade_leaf(0.0), blade_leaf(120.0), tilted]);
        match &blades {
            Geo::Weld { items, .. } => assert!(
                compose_same_slab_group(items, &Mat4::IDENT).is_none(),
                "a tilted leaf must NOT be recognized"
            ),
            _ => unreachable!(),
        }
    }

    /// The route survives an arbitrary GROUP transform — `desk_fan`'s head sits
    /// on a 15° mount, so its blades share no WORLD axis. Recognition runs below
    /// `mat`, where the slab is exact.
    #[test]
    fn the_group_transform_may_be_any_affine() {
        let blades = weld_of(&[blade_leaf(0.0), blade_leaf(120.0), blade_leaf(240.0)]);
        let tilt = Mat4::rot('y', 0.2).matmul(&Mat4::translate([0.0, 0.0, 0.025]));
        let m = match &blades {
            Geo::Weld { items, .. } => compose_same_slab_group(items, &tilt),
            _ => unreachable!(),
        }
        .expect("a tilted GROUP frame does not block recognition");
        assert!(crate::csg::operand_passes_gate(&m));
        // a rigid frame moves no volume
        let v = m.signed_volume();
        assert!((v - 3.6246e-5).abs() < 1e-8, "volume under a rigid frame: {v}");
    }

    // ----------------------------------------------------------------------- //
    //  the texture-space layer (R13, R18)                                      //
    // ----------------------------------------------------------------------- //

    /// One `Xf` over `child`, with the placement mark `place`.
    fn xf_of(m: &Mat4, child: Geo, place: bool) -> Geo {
        Geo::Xf {
            mat: Box::new(Geo::Mat4 { m: m.m.to_vec(), x: None }),
            child: Some(Box::new(child)),
            place,
        }
    }

    fn close3(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    /// `M·P·N·Q·q` with `P` and `Q` marked: every vertex reads
    /// `p_tex = M·N·q`. The modelling matrices stay, inside and outside the
    /// placements, and both placements drop out.
    #[test]
    fn nested_placements_drop_out_of_the_texture_space() {
        let m = Mat4::rot('z', 0.3).matmul(&Mat4::scale([2.0, 1.0, 1.0]));
        let p = Mat4::translate([5.0, 1.0, 0.0]).matmul(&Mat4::scale_uniform(2.0));
        let n = Mat4::rot('x', 0.7);
        let q = Mat4::scale([-1.0, 1.0, 1.0]).matmul(&Mat4::translate([0.0, 3.0, 0.0]));
        let leaf = box_geo([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]);
        let g = xf_of(
            &m,
            xf_of(&p, xf_of(&n, xf_of(&q, leaf, true), false), true),
            false,
        );
        let mesh = realize(&g).unwrap().unwrap();
        let bare = bm_box([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]);
        let want = m.matmul(&n);
        assert_eq!(mesh.pos.len(), bare.pos.len());
        for (i, t) in mesh.tris.iter().enumerate() {
            let tm = mesh.tex_of(i);
            for &v in t {
                let got = tm.xform_point(mesh.pos[v as usize]);
                // the box builder emits its vertices in one order, so vertex
                // `v` of the placed box is vertex `v` of the bare box
                assert!(
                    close3(got, want.xform_point(bare.pos[v as usize])),
                    "{got:?}"
                );
            }
        }
    }

    /// No placement mark, no layer: the fast path every unplaced mesh keeps.
    #[test]
    fn an_unmarked_transform_adds_no_layer() {
        let g = xf_of(
            &Mat4::scale_uniform(2.0),
            box_geo([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
            false,
        );
        let m = realize(&g).unwrap().unwrap();
        assert!(m.tex.is_empty() && m.tex_maps.is_empty());
        assert!(m.texture_space().is_none());
    }

    /// A concatenation keeps each triangle on its own map, also when the first
    /// mesh has no layer yet (a copy at the identity placement).
    #[test]
    fn a_concatenation_aligns_the_texture_layer() {
        let mut a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let mut b = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let c = Mat4::translate([-2.0, 0.0, 0.0]);
        b.compose_tex(&c);
        let n = a.tris.len();
        a.extend(&b);
        assert_eq!(a.tex.len(), a.tris.len());
        assert!((0..n).all(|i| a.tex_of(i) == Mat4::IDENT));
        assert!((n..a.tris.len()).all(|i| a.tex_of(i) == c));
    }

    /// A stamped copy unioned into a host keeps the copy's own map on the
    /// copy's faces through the kernel boolean, and the host keeps the
    /// identity. The geometry is the geometry of the same union without the
    /// mark, vertex for vertex.
    #[test]
    fn a_kernel_union_carries_each_operands_texture_map() {
        let host = box_geo([0.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
        let shift = Mat4::translate([1.5, 0.25, 0.25]);
        let cube = || box_geo([0.0, 0.0, 0.0], [1.0, 0.5, 0.5]);
        let union = |place: bool| Geo::Op {
            op: "union".into(),
            a: Some(Box::new(host.clone())),
            b: Some(Box::new(xf_of(&shift, cube(), place))),
        };
        let placed = realize(&union(true)).unwrap().unwrap();
        let plain = realize(&union(false)).unwrap().unwrap();
        assert_eq!(placed.pos, plain.pos, "the mark moves no vertex");
        assert_eq!(placed.tris, plain.tris, "the mark changes no triangle");
        assert_eq!(placed.prov, plain.prov, "the mark changes no provenance id");
        assert!(plain.tex.is_empty());
        assert_eq!(placed.tex.len(), placed.tris.len());
        let inv = shift.inverse();
        let (mut on_copy, mut on_host) = (0, 0);
        for (i, t) in placed.tris.iter().enumerate() {
            let c = t.iter().fold([0.0; 3], |a, &v| {
                add(a, muls(placed.pos[v as usize], 1.0 / 3.0))
            });
            if c[0] > 2.0 + 1e-9 {
                // outside the host: the copy's own faces
                assert_eq!(placed.tex_of(i), inv, "a copy face reads the copy's frame");
                on_copy += 1;
            } else if c[0] < 1.5 - 1e-9 {
                assert_eq!(
                    placed.tex_of(i),
                    Mat4::IDENT,
                    "a host face reads the identity"
                );
                on_host += 1;
            }
        }
        assert!(
            on_copy > 0 && on_host > 0,
            "{on_copy} copy, {on_host} host faces"
        );
    }

    /// The same-slab route re-triangulates a weld of placed blades in 2-D. Each
    /// cap and rim triangle still takes its own blade's map, so every blade's
    /// texture-space positions lie on the UNROTATED blade.
    #[test]
    fn the_same_slab_route_carries_each_leafs_map() {
        let placed = |deg: f64| -> String {
            blade_leaf(deg).replacen(r#"{"$":"Xf","#, r#"{"$":"Xf","place":true,"#, 1)
        };
        let blades = weld_of(&[placed(0.0), placed(120.0), placed(240.0)]);
        let m = match &blades {
            Geo::Weld { items, .. } => compose_same_slab_group(items, &Mat4::IDENT),
            _ => unreachable!(),
        }
        .expect("the blades share one slab");
        let (tp, _) = m.texture_space().expect("placed blades carry a layer");
        // the unrotated blade: an ellipse 0.07 × 0.02 round (0.055, 0). A hub
        // triangle takes the map of the blade that holds its centroid, so its
        // far corners may sit past the blade's inner end; the outer end and
        // the width bound every corner. Without the marks, the blades at 120°
        // and 240° reach |y| ≈ 0.108. The 2-D union works at f32.
        for p in tp {
            assert!(
                p[1].abs() <= 0.02 + 1e-5,
                "texture-space y {} off the blade",
                p[1]
            );
            assert!(p[0] <= 0.055 + 0.07 + 1e-5, "texture-space x {}", p[0]);
        }
    }
}
