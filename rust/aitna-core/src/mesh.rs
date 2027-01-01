//! The triangle mesh that each stage of a build reads and writes: positions, triangles, and the
//! layers that go with a triangle (provenance, texture space, normals, copies).
//!
//! It knows no geometry node. [`crate::realize`] makes the meshes.

use crate::detail;
use crate::mat4::{Mat4, Vec3};
use crate::normal_field::NormalField;
use crate::rail::Way;
use std::rc::Rc;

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
    /// For each map of a solid that a `bend` made, the exact [`Way`] that it stands for. It is empty,
    /// or it holds an entry for each map. Only a cut reads it ([`crate::bend::follow`]), and a mesh
    /// has it only inside [`crate::csg::patterned`].
    pub ways: Vec<Option<Rc<Way>>>,
    /// Private to [`Mesh::tex_intern`]. Each write to an entry of `tex_maps` empties it.
    #[doc(hidden)]
    pub tex_index: TexIndex,
    /// The smooth surfaces this mesh samples ([`crate::shade`]). It moves with
    /// the mesh, and no geometry reads it.
    pub field: NormalField,
    /// The first triangle of each quad of a curved wall ([`crate::shade::smooth_face`]);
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
    /// Was the mesh made inside [`crate::csg::patterned`]? The finish makes the operands in the same way.
    pub(crate) grain: bool,
}

/// The provenance id of a triangle no node has claimed — the reference's
/// sentinel `0` (`realize.py::_stamp_prov`).
pub const PROV_UNSET: u32 = 0;

pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn norm(v: Vec3) -> f64 {
    crate::vecnorm::vector_norm(&mut [v[0], v[1], v[2]])
}

pub(crate) fn unit(v: Vec3) -> Vec3 {
    let n = norm(v);
    if n > 0.0 {
        [v[0] / n, v[1] / n, v[2] / n]
    } else {
        v
    }
}

pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn muls(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// The texture space of a triangle: its map, and the [`Way`] behind it.
pub type Texture = (Mat4, Option<Rc<Way>>);

/// Where each map of [`Mesh::tex_maps`] stands, so that a bent solid, which has one map for
/// each triangle, does not search its table for each of them. It holds the first `seen`
/// entries and reads the rest when it is asked. A clone starts empty.
#[derive(Debug, Default)]
pub struct TexIndex {
    seen: usize,
    at: std::collections::HashMap<TexKey, u32>,
}

impl Clone for TexIndex {
    fn clone(&self) -> TexIndex {
        TexIndex::default()
    }
}

/// Up to this number of maps a linear search is used.
pub(crate) const TEX_SHORT: usize = 32;

type TexKey = ([u64; 12], usize);

/// The numbers of `m`, with one zero for `0.0` and `-0.0`: equal maps have equal keys. The second
/// number is the place of the way in the memory.
fn tex_key(m: &Mat4, way: Option<&Rc<Way>>) -> TexKey {
    (std::array::from_fn(|k| (m.m[k] + 0.0).to_bits()), way.map_or(0, |w| Rc::as_ptr(w) as usize))
}

impl PartialEq for TexIndex {
    /// Two meshes are equal whatever each of them has looked up.
    fn eq(&self, _: &TexIndex) -> bool {
        true
    }
}

impl TexIndex {
    /// The last entry of `maps` that equals `m` and has the way `way`.
    fn find(&mut self, maps: &[Mat4], ways: &[Option<Rc<Way>>], m: &Mat4, way: Option<&Rc<Way>>) -> Option<u32> {
        let way_of = |k: usize| ways.get(k).and_then(Option::as_ref);
        if maps.len() <= TEX_SHORT {
            let same = |k: &usize| maps[*k] == *m && way_of(*k).map(Rc::as_ptr) == way.map(Rc::as_ptr);
            return (0..maps.len()).rev().find(same).map(|k| k as u32);
        }
        for (k, e) in maps.iter().enumerate().skip(self.seen) {
            self.at.insert(tex_key(e, way_of(k)), k as u32);
        }
        self.seen = maps.len();
        self.at.get(&tex_key(m, way)).copied()
    }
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
            self.tex_intern(&Mat4::IDENT, None);
            self.tex.resize(self.tris.len(), 0);
            let way_of = |k: usize| other.ways.get(k).and_then(Option::as_ref);
            let remap: Vec<u32> =
                other.tex_maps.iter().enumerate().map(|(k, m)| self.tex_intern(m, way_of(k))).collect();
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

    /// [`Mesh::tex_of`], and the way of the bent solid that the triangle is on.
    pub fn texture_of(&self, i: usize) -> Texture {
        let k = self.tex.get(i).map_or(0, |&k| k as usize);
        (self.tex_of(i), self.ways.get(k).cloned().flatten())
    }

    /// The index of `m` with the way `way` in [`Mesh::tex_maps`], appended when it is not there.
    /// The identity with no way is index 0.
    fn tex_intern(&mut self, m: &Mat4, way: Option<&Rc<Way>>) -> u32 {
        if self.tex_maps.is_empty() {
            self.tex_maps.push(Mat4::IDENT);
        }
        if *m == Mat4::IDENT && way.is_none() {
            return 0;
        }
        if let Some(k) = self.tex_index.find(&self.tex_maps, &self.ways, m, way) {
            return k;
        }
        self.tex_push(m, way);
        (self.tex_maps.len() - 1) as u32
    }

    fn tex_push(&mut self, m: &Mat4, way: Option<&Rc<Way>>) {
        if way.is_some() || !self.ways.is_empty() {
            self.ways.resize(self.tex_maps.len(), None);
            self.ways.push(way.cloned());
        }
        self.tex_maps.push(m.clone());
    }

    /// Change each way by `f`. Triangles that share a way share the new one.
    fn change_ways(&mut self, f: impl Fn(&Way) -> Way) {
        let mut new: std::collections::HashMap<*const Way, Rc<Way>> = Default::default();
        for w in self.ways.iter_mut().flatten() {
            *w = Rc::clone(new.entry(Rc::as_ptr(w)).or_insert_with(|| Rc::new(f(w))));
        }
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
    fn set_tex_tail(&mut self, start: usize, (m, way): &Texture) {
        if start >= self.tris.len() || (self.tex.is_empty() && *m == Mat4::IDENT && way.is_none()) {
            return;
        }
        let k = self.tex_intern(m, way.as_ref());
        self.tex.resize(start, 0);
        self.tex.resize(self.tris.len(), k);
    }

    /// Append one triangle that COPIES triangle `i` of `src`: it carries that
    /// triangle's provenance id and its texture map.
    pub fn push_tri_from(&mut self, t: [u32; 3], src: &Mesh, i: usize) {
        self.push_tri(t, src.prov_of(i));
        if !src.tex.is_empty() {
            let m = src.texture_of(i);
            self.set_tex_tail(self.tris.len() - 1, &m);
        }
    }

    /// Replace the whole texture layer: one map per triangle, or an empty
    /// vector for no layer. A layer of identities only is stored as no layer.
    pub fn set_tex_maps(&mut self, maps: &[Mat4]) {
        self.set_layer(maps.iter().map(|m| (m, None)));
    }

    /// [`Mesh::set_tex_maps`], with the ways.
    pub fn set_textures(&mut self, maps: &[Texture]) {
        self.set_layer(maps.iter().map(|(m, way)| (m, way.as_ref())));
    }

    fn set_layer<'a>(&mut self, maps: impl ExactSizeIterator<Item = (&'a Mat4, Option<&'a Rc<Way>>)> + Clone) {
        assert!(
            maps.len() == 0 || maps.len() == self.tris.len(),
            "the texture layer holds one map per triangle"
        );
        self.tex.clear();
        self.tex_maps.clear();
        self.ways.clear();
        self.tex_index = TexIndex::default();
        if maps.clone().all(|(m, _)| *m == Mat4::IDENT) {
            return;
        }
        // a bent solid has a map for each triangle, so this does not search the table
        self.tex_maps.push(Mat4::IDENT);
        let mut known: std::collections::HashMap<TexKey, u32> = Default::default();
        known.insert(tex_key(&Mat4::IDENT, None), 0);
        for (m, way) in maps {
            let k = *known.entry(tex_key(m, way)).or_insert_with(|| {
                self.tex_push(m, way);
                (self.tex_maps.len() - 1) as u32
            });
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
        if !self.ways.is_empty() {
            self.ways.resize(self.tex_maps.len() - 1, None);
            self.ways.insert(0, None);
            self.change_ways(|w| w.moved(c, &Mat4::IDENT));
        }
        self.tex_index = TexIndex::default();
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
    pub(crate) fn rename_prov(&mut self, to: &std::collections::HashMap<u32, u32>) {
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
            self.change_ways(|w| w.moved(mat, &inv));
            self.tex_index = TexIndex::default();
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
        let sides = Sides::of(&self.tris);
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
pub(crate) fn newell(pts: &[Vec3]) -> Vec3 {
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
pub(crate) fn mean(pts: &[Vec3]) -> Vec3 {
    let s = pts.iter().fold([0.0; 3], |s, &p| add(s, p));
    muls(s, 1.0 / pts.len() as f64)
}

/// Does the diagonal `p0–p2` fold the quad back on itself? The port of
/// Blender's `is_quad_flip_v3_first_third_fast`: the two triangles of that
/// diagonal have normals that point away from each other.
pub(crate) fn quad_folds(q: &[Vec3]) -> bool {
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
pub(crate) fn triangulate(pts: &[Vec3]) -> Vec<[usize; 3]> {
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
pub(crate) fn ear_clip(pts: &[Vec3], nrm: Vec3) -> Vec<[usize; 3]> {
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

pub(crate) fn point_in_tri(p: Vec3, a: Vec3, b: Vec3, c: Vec3, nrm: Vec3) -> bool {
    let s1 = dot(cross(sub(b, a), sub(p, a)), nrm);
    let s2 = dot(cross(sub(c, b), sub(p, b)), nrm);
    let s3 = dot(cross(sub(a, c), sub(p, c)), nrm);
    (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0)
}

/// The three sides of each triangle, by the edge that they lie on. It is a bucket for each
/// vertex and no hash map, because the gates ask each edge of each operand.
pub(crate) struct Sides {
    /// Vertex `v` has the entries `first[v]..first[v + 1]`.
    pub(crate) first: Vec<u32>,
    /// `(greater vertex, side)` for each side whose lesser vertex is the one of the bucket,
    /// sorted. Side `3 * t + k` goes from corner `k` of triangle `t` to the next corner.
    of: Vec<(u32, u32)>,
}

impl Sides {
    pub(crate) fn of(tris: &[[u32; 3]]) -> Sides {
        let ends = |t: &[u32; 3], k: usize| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
        let most = tris.iter().flatten().max().map_or(0, |&v| v as usize + 1);
        let mut first = vec![0u32; most + 1];
        for t in tris {
            (0..3).for_each(|k| first[ends(t, k).0 as usize + 1] += 1);
        }
        for v in 0..most {
            first[v + 1] += first[v];
        }
        let mut next = first.clone();
        let mut of = vec![(0, 0); 3 * tris.len()];
        for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (v, w) = ends(t, k);
                of[next[v as usize] as usize] = (w, (3 * i + k) as u32);
                next[v as usize] += 1;
            }
        }
        for v in 0..most {
            of[first[v] as usize..first[v + 1] as usize].sort_unstable();
        }
        Sides { first, of }
    }

    pub(crate) fn at(&self, v: usize) -> &[(u32, u32)] {
        &self.of[self.first[v] as usize..self.first[v + 1] as usize]
    }

    /// Does the side go from its lesser vertex to its greater one?
    pub(crate) fn goes_up(&self, tris: &[[u32; 3]], side: u32) -> bool {
        let (t, k) = (tris[side as usize / 3], side as usize % 3);
        t[k] < t[(k + 1) % 3]
    }

    /// The triangles with a side on the edge `a`–`b`, in the order of their index.
    pub(crate) fn on_edge(&self, a: u32, b: u32) -> impl Iterator<Item = usize> + '_ {
        let here = self.at(a.min(b) as usize);
        let from = here.partition_point(|s| s.0 < a.max(b));
        here[from..].iter().take_while(move |s| s.0 == a.max(b)).map(|s| s.1 as usize / 3)
    }
}

/// Ordered vertex-index loops of a mesh's boundary — the edges used by exactly
/// one triangle (`realize.py::_boundary_loops`).
pub(crate) fn boundary_loops(m: &Mesh) -> Vec<Vec<usize>> {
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
