//! Face SELECTION on a realized mesh — which triangles a `finish` target names.
//!
//! This is the resolver half of the per-face provenance substrate. The stamping
//! half lives in [`crate::realize`] ([`Mesh::stamp`](crate::mesh::Mesh::stamp))
//! and in each op that carries the layer through. The reference is
//! `aitna/bpy/render.py`: `_polys_from_geo` (provenance), `_select_polys` (the
//! geometric family), `_polys_side` (a slab's front/back) and `_face_components`
//! (the cardinality a `planar` target must have). Every function here answers in
//! TRIANGLE INDICES into the mesh, sorted, so a consumer never depends on a hash
//! iteration order.
//!
//! # The provenance id is STRUCTURAL here, and POSITIONAL in the reference
//!
//! The reference hashes the SOURCE SPAN of the node that produced a face
//! (`geo.py::prov_id`, a pure function of `(line, col, end_line, end_col)`). The
//! span is not a dataclass field, so `geo_to_json` does not write it and the IR
//! wire this port reads does not carry it. This port therefore hashes the NODE
//! ITSELF — [`prov_id`], a pure function of the node's own structure and of its
//! children's. Both ids answer the one question a resolver asks: does this face
//! come from THAT operand?
//!
//! The two schemes differ where the reference's does not: two structurally
//! IDENTICAL subtrees at two source positions carry two ids in the reference and
//! ONE id here. That is the honest answer for a wire that has dropped the
//! positions. A `finish … region` target reaches this port as the target's own geo
//! subtree (`compile.rs::seat_finish_region`, `{"kind": "provenance", "geo": …}`),
//! so the target is matched by structure and by nothing else.
//!
//! The nodes BELOW the target need more. Two bevelled slabs that differ in their
//! thickness can hold the same `quad`, and `faces from` one of them must not take
//! the faces of the other (AF-110). So a node that occurs more than one time in the
//! part takes an id that also names its parent ([`part_ids`]). A node that occurs
//! one time keeps the structural id.

use crate::geo::Geo;
use crate::mat4::{Mat4, Vec3};
use crate::mesh::{Mesh, PROV_UNSET};
use crate::region;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

// --------------------------------------------------------------------------- //
//  the provenance id                                                           //
// --------------------------------------------------------------------------- //

/// FNV-1a, 64-bit. Hand-rolled because the id must be STABLE: a resolver in
/// another process, or another build, must compute the same number for the same
/// node. `std::collections::hash_map::DefaultHasher` promises no such thing.
struct Fnv(u64);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn byte(&mut self, b: u8) {
        self.0 ^= b as u64;
        self.0 = self.0.wrapping_mul(0x100_0000_01b3);
    }
    fn u64(&mut self, v: u64) {
        for k in 0..8 {
            self.byte((v >> (8 * k)) as u8);
        }
    }
    fn f64(&mut self, v: f64) {
        // `-0.0` and `0.0` are the same number and differ in their bits.
        self.u64(if v == 0.0 { 0.0f64 } else { v }.to_bits());
    }
    fn str(&mut self, s: &str) {
        self.u64(s.len() as u64);
        for b in s.as_bytes() {
            self.byte(*b);
        }
    }
    fn value(&mut self, v: &Value) {
        match v {
            Value::Null => self.byte(0),
            Value::Bool(b) => {
                self.byte(1);
                self.byte(*b as u8);
            }
            Value::Number(n) => {
                self.byte(2);
                self.f64(n.as_f64().unwrap_or(f64::NAN));
            }
            Value::String(s) => {
                self.byte(3);
                self.str(s);
            }
            Value::Array(a) => {
                self.byte(4);
                self.u64(a.len() as u64);
                for x in a {
                    self.value(x);
                }
            }
            Value::Object(o) => {
                self.byte(5);
                self.u64(o.len() as u64);
                for (k, x) in o {
                    self.str(k);
                    self.value(x);
                }
            }
        }
    }
}

/// The children of a geo node, in field order.
fn children(g: &Geo) -> Vec<&Geo> {
    fn one(o: &Option<Box<Geo>>) -> Vec<&Geo> {
        o.as_deref().into_iter().collect()
    }
    match g {
        Geo::Mat4 { .. }
        | Geo::Prim { .. }
        | Geo::Path { .. }
        | Geo::MeshData { .. }
        | Geo::MaterialDef { .. }
        | Geo::TextureDef { .. }
        | Geo::TexOp { .. } => Vec::new(),
        Geo::Xf { mat, child, .. } => {
            let mut v = vec![mat.as_ref()];
            v.extend(one(child));
            v
        }
        Geo::Group { items, stamps, .. } => items.iter().chain(stamps.iter()).collect(),
        Geo::Weld { items, .. } | Geo::Hull { items } => items.iter().collect(),
        Geo::LoftN { sections, .. } => sections.iter().collect(),
        Geo::Smin { a, b, .. } | Geo::Op { a, b, .. } | Geo::Loft { a, b } | Geo::Bridge { a, b } => {
            let mut v = one(a);
            v.extend(one(b));
            v
        }
        Geo::Offset { child, .. }
        | Geo::Fracture { child, .. }
        | Geo::Shell { child, .. }
        | Geo::Bend { child, .. }
        | Geo::Fill { child }
        | Geo::Section { solid: child, .. }
        | Geo::Faces { child, .. } => one(child),
        Geo::Bevel { child, sel, .. } => {
            let mut v = one(child);
            v.extend(one(sel));
            v
        }
        Geo::Extrude { profile, .. } | Geo::Revolve { profile, .. } => one(profile),
        Geo::Sweep { profile: a, rail, .. } => {
            let mut v = one(a);
            v.extend(one(rail));
            v
        }
        Geo::Edges { child, other, .. } => {
            let mut v = one(child);
            v.extend(one(other));
            v
        }
        Geo::Finish { material, .. } => one(material),
        Geo::SurfaceSel { host, .. } => one(host),
        Geo::SubSurf { base, .. } | Geo::SideRef { base, .. } => one(base),
    }
}

/// Mix one node's OWN fields — everything except its children.
fn hash_own(g: &Geo, h: &mut Fnv) {
    h.str(crate::geo::geo_kind(g));
    match g {
        Geo::Mat4 { m, .. } => {
            for x in m {
                h.f64(*x);
            }
        }
        Geo::Prim { kind, params, .. } => {
            h.str(kind);
            h.value(params);
        }
        Geo::Group { rig, .. } => h.value(rig.as_ref().unwrap_or(&Value::Null)),
        Geo::Weld { fillet, .. } => h.f64(*fillet),
        Geo::Smin { k, .. } => h.f64(*k),
        Geo::Offset { distance, .. } => h.f64(*distance),
        Geo::Bevel { width, segments, faces, .. } => {
            h.f64(*width);
            h.u64(*segments as u64);
            if faces.is_some() {
                h.byte(1);
            }
        }
        Geo::Op { op, .. } => h.str(op),
        Geo::Extrude { height, .. } => h.f64(*height),
        // `pieces` is the exact curve `pts` samples, and rides no wire; the
        // sample decides the node's identity, exactly as `geo_to_json` decides.
        Geo::Path { pts, .. } => h.value(pts),
        Geo::Revolve { angle, axis, .. } => {
            h.f64(*angle);
            h.str(axis);
        }
        Geo::Edges { by, vec, index, span, .. } => {
            for x in span.iter().flatten() {
                h.f64(*x);
            }
            h.str(by);
            for x in vec.iter().flatten() {
                h.f64(*x);
            }
            h.u64(index.unwrap_or(-1) as u64);
        }
        Geo::Fracture {
            dist,
            count,
            nx,
            ny,
            nz,
            gap,
            seed,
            ..
        } => {
            h.str(dist);
            for x in [count, nx, ny, nz] {
                h.u64(*x as u64);
            }
            h.f64(*gap);
            h.f64(*seed);
        }
        Geo::Shell { thickness, .. } => h.f64(*thickness),
        Geo::Bend { path, at, up, .. } => {
            h.value(&serde_json::to_value(path).unwrap_or_default());
            h.f64(*at);
            for x in up.iter().flatten() {
                h.f64(*x);
            }
        }
        Geo::MeshData { verts, faces, spans } => {
            h.value(verts);
            h.value(faces);
            h.value(spans);
        }
        Geo::MaterialDef { .. } => {
            // `mid` is the material IDENTITY token, not part of the material's
            // VALUE. The provenance hash stands for what a node contributes to
            // the mesh, and a MaterialDef contributes no face, so the token stays
            // out: two materials with the same channels keep the same prov id.
            // The hash reads the COMPLETED material, so an unstated channel
            // hashes as its default, as it did before `null` channels existed.
            if let Geo::MaterialDef {
                base_colour: base_color,
                metallic,
                roughness,
                emission,
                emission_strength,
                transmission,
                ior,
                alpha,
                normal,
                flow,
                flow_width,
                name,
                mid: _,
                density: _,
                inside: _,
                label: _,
                held: _,
            } = crate::geo::complete(g)
            {
                for v in [&base_color, &metallic, &roughness, &emission, &normal, &flow, &name] {
                    h.value(v);
                }
                for x in [&emission_strength, &transmission, &ior, &alpha, &flow_width] {
                    h.f64(x.as_f64().unwrap_or(0.0));
                }
            }
        }
        Geo::TextureDef {
            image,
            pattern,
            scale,
            colours: colors,
            range,
            pitch,
            // the decode and the filter do not change the mesh
            ..
        } => {
            h.value(image);
            h.value(pattern);
            h.f64(*scale);
            for c in colors {
                h.value(c);
            }
            h.value(range);
            h.value(pitch);
        }
        Geo::TexOp { op, args } => {
            h.str(op);
            for a in args {
                h.value(a);
            }
        }
        Geo::Finish {
            target,
            uv,
            specificity,
            cycle,
            ..
        } => {
            h.value(target);
            h.str(uv);
            h.u64(*specificity as u64);
            for c in cycle {
                h.value(c);
            }
        }
        Geo::SurfaceSel { kind, params, .. } => {
            h.str(kind);
            h.value(params);
        }
        Geo::SubSurf { u0, u1, v0, v1, .. } => {
            for x in [u0, u1, v0, v1] {
                h.f64(*x);
            }
        }
        Geo::SideRef { side, .. } => h.str(side),
        Geo::Section { point, normal, .. } => {
            for x in point.iter().chain([normal]).flatten() {
                h.f64(*x);
            }
        }
        Geo::Faces {
            index, normal, cut, ..
        } => {
            h.value(index);
            h.value(normal);
            h.value(cut);
        }
        // the curves are a function of the sections, so they are not mixed again
        Geo::LoftN { ruled, .. } => h.u64(u64::from(*ruled)),
        Geo::Xf { .. }
        | Geo::Loft { .. }
        | Geo::Bridge { .. }
        | Geo::Sweep { .. }
        | Geo::Fill { .. }
        | Geo::Hull { .. } => {}
    }
}

fn hash_node(g: &Geo) -> u64 {
    let mut h = Fnv::new();
    hash_own(g, &mut h);
    for c in children(g) {
        h.u64(hash_node(c));
    }
    h.0
}

/// One node of a part, in PREORDER.
struct Node {
    at: *const Geo,
    /// The [`structural_id`] of the node.
    own: u32,
    /// The id of the node in the part ([`part_ids`]).
    id: u32,
    parent: usize,
    /// The nodes below it end before this index.
    end: usize,
}

/// The nodes of a part and their ids. The hash of a node holds the hashes below it, so one
/// walk from the leaves gives all of them.
pub struct Nodes(Vec<Node>);

impl Nodes {
    pub fn of(part: &Geo) -> Nodes {
        fn walk(g: &Geo, parent: usize, out: &mut Vec<Node>) -> u64 {
            let me = out.len();
            out.push(Node { at: std::ptr::from_ref(g), own: 0, id: 0, parent, end: 0 });
            let mut h = Fnv::new();
            hash_own(g, &mut h);
            for c in children(g) {
                h.u64(walk(c, me, out));
            }
            (out[me].own, out[me].end) = (banded(h.0), out.len());
            h.0
        }
        let mut nodes = Vec::new();
        walk(part, 0, &mut nodes);
        let mut seen: HashMap<u32, u32> = HashMap::new();
        nodes.iter().for_each(|n| *seen.entry(n.own).or_insert(0) += 1);
        for i in 0..nodes.len() {
            nodes[i].id = nodes[i].own;
            if seen[&nodes[i].own] > 1 {
                let mut h = Fnv::new();
                h.u64(nodes[i].own as u64);
                h.u64(if i == 0 { PROV_UNSET } else { nodes[nodes[i].parent].id } as u64);
                nodes[i].id = banded(h.0);
            }
        }
        Nodes(nodes)
    }

    /// Does the part hold a node with the structure of the id `own`?
    pub fn hold(&self, own: u32) -> bool {
        self.0.iter().any(|n| n.own == own)
    }
}

/// The BAND every provenance id lives in: bit 30 set, so an id is `2³⁰ …
/// 2³¹−1`.
///
/// The band is what makes the id safe to hand to the CSG kernel. The kernel's
/// `MeshGL.face_id` is one field with two meanings: the id the caller supplied,
/// or — when the caller supplied none — the kernel's own `coplanar_id`, a
/// TRIANGLE INDEX (`manifold_meshgl.rs:296`). A triangle index cannot reach
/// 2³⁰, so a returned id in this band is the port's own, and one below it is the
/// kernel's. `csg::boolean` reads exactly that.
pub const PROV_BAND: u32 = 0x4000_0000;

/// Fold a raw hash into the provenance band. 30 bits of entropy remain, so a
/// collision between two nodes of one asset is ~n²/2³¹ — under 1e-3 at a
/// thousand nodes.
fn banded(h: u64) -> u32 {
    ((h as u32) & (PROV_BAND - 1)) | PROV_BAND
}

thread_local! {
    /// The ids of the part that this thread realizes, by the address of the node.
    static PART: std::cell::RefCell<Option<HashMap<*const Geo, u32>>> =
        const { std::cell::RefCell::new(None) };
}

/// The id of each node of a part. A node whose structure occurs one time in the part
/// has the structural id. A node that occurs more than one time has an id that mixes
/// the structure with the id of its parent, so equal nodes of two different operands
/// have two ids. Equal nodes of two EQUAL operands have two ids too, and
/// [`target_ids`] gives both.
fn part_ids(part: &Geo) -> HashMap<*const Geo, u32> {
    Nodes::of(part).0.iter().map(|n| (n.at, n.id)).collect()
}

/// Do `f`, the realization of `part`, with the ids of [`part_ids`] in force.
pub fn with_part_ids<T>(part: &Geo, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<HashMap<*const Geo, u32>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PART.with(|p| *p.borrow_mut() = self.0.take());
        }
    }
    let ids = part_ids(part);
    let _restore = Restore(PART.with(|p| p.borrow_mut().replace(ids)));
    f()
}

/// A deterministic NONZERO id for one geo node, in the [`PROV_BAND`] — the
/// sibling of the reference's `geo.py::prov_id`, which hashes a source span. In a
/// part that [`with_part_ids`] realizes, the id is the one of [`part_ids`]. A node
/// that the realizer builds itself has the structural id. See the module docs.
pub fn prov_id(g: &Geo) -> u32 {
    let known = PART.with(|p| p.borrow().as_ref()?.get(&std::ptr::from_ref(g)).copied());
    known.unwrap_or_else(|| structural_id(g))
}

/// For each node of `first`, its id, and the id of the same node of `copy`, an equal shape
/// in the part that [`with_part_ids`] realizes. The faces that a bevel or a round made on a
/// node have ids of their own, and they are here too. Equal nodes with one id in `first`
/// have one parent id there, so they have one id in `copy` too, and the result is a
/// function. An id that is not here is equal in both: the span of a relief mark, and a node
/// that the realizer built.
pub fn ids_of_copy(first: &Geo, copy: &Geo) -> HashMap<u32, u32> {
    fn walk(a: &Geo, b: &Geo, out: &mut HashMap<u32, u32>) {
        let ids = (prov_id(a), prov_id(b));
        out.insert(ids.0, ids.1);
        for word in MADE_BY {
            out.insert(made_id(ids.0, word), made_id(ids.1, word));
        }
        for (a, b) in children(a).into_iter().zip(children(b)) {
            walk(a, b, out);
        }
    }
    let mut out = HashMap::new();
    walk(first, copy, &mut out);
    out
}

pub fn structural_id(g: &Geo) -> u32 {
    banded(hash_node(g))
}

/// True when `id` is one of the port's provenance ids rather than a kernel
/// triangle index. See [`PROV_BAND`].
pub fn is_prov_id(id: u32) -> bool {
    id >= PROV_BAND
}

/// The reference's OWN provenance id for one source span — a port of
/// `geo.py::prov_id`, digit for digit.
///
/// One node kind needs it. A `MeshData` relief carries `spans`, a per-face
/// source span, on the IR wire (`geo.py`'s `MeshData.spans`), and the reference
/// pre-stamps each relief face with the span of the MARK that raised it, so one
/// face of a multi-mark relief is finishable on its own. The span rides the
/// wire, so this port reproduces the reference's id exactly rather than
/// inventing a structural one and losing the per-mark distinction.
///
/// `span` is the wire's `[line, col, end_line, end_col]`; anything else is not a
/// span and returns [`PROV_UNSET`].
pub fn prov_id_of_span(span: &Value) -> u32 {
    let Some(a) = span.as_array() else {
        return PROV_UNSET;
    };
    if a.len() < 4 {
        return PROV_UNSET;
    }
    let n = |i: usize| a[i].as_i64().unwrap_or(0) as i128;
    let h = (n(0) * 1_000_003 + n(1) * 1009 + n(2) * 101 + n(3)) & 0x7FFF_FFFF;
    // The reference's own 31-bit number, folded into the port's band — the band
    // is a kernel requirement (see [`PROV_BAND`]), and the fold keeps the
    // reference's low 30 bits, so two spans that differ still differ here.
    banded(h as u64)
}

/// The words of `made:`, the ops that make faces on the edges of a solid
/// (`vocab.py::MADE_BY`).
pub const MADE_BY: [&str; 2] = ["bevel", "round"];

/// The id of a face that the op `by` made on an edge of the faces with id `owner`.
/// It names both, so a boolean carries the answer to "whose face" and "made by
/// what" in the one id that the kernel keeps.
pub fn made_id(owner: u32, by: &str) -> u32 {
    let mut h = Fnv::new();
    h.u64(owner as u64);
    h.str(by);
    banded(h.0)
}

/// The id of each node of `g` in PREORDER, so the ids of operand `a` of `a ∪ b`
/// come before those of `b`, and the items of a `weld` keep their order.
fn ordered_ids(g: &Geo) -> Vec<u32> {
    fn walk(g: &Geo, out: &mut Vec<u32>) {
        out.push(prov_id(g));
        for c in children(g) {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    walk(g, &mut out);
    out
}

/// The match set for `faces from target` in `part` (the reference's
/// `geo.py::prov_ids`): the ids below each occurrence of `target`, and nothing from a
/// different operand that holds an equal node. The faces that a `bevel` or a `round` made
/// on the target belong to it. With `made`, only the faces that this op
/// made on the target.
///
/// `target` is the [`structural_id`] of the target.
pub fn target_ids(part: &Nodes, target: u32, made: Option<&str>) -> HashSet<u32> {
    let mut own = HashSet::new();
    for (i, n) in part.0.iter().enumerate().filter(|(_, n)| n.own == target) {
        // the realizer can build a copy of a node, and a copy has the structural id
        own.extend(part.0[i..n.end].iter().flat_map(|m| [m.own, m.id]));
    }
    match made {
        Some(by) => own.into_iter().map(|id| made_id(id, by)).collect(),
        None => own.iter().flat_map(|&id| [id, made_id(id, MADE_BY[0]), made_id(id, MADE_BY[1])]).collect(),
    }
}

/// Which operand owns a face that an op makes between two faces: the FIRST one in
/// the order of the source (AF-136).
pub struct Owners {
    by: &'static str,
    /// id of a face of the child → its place in the source, and the id that owns it
    rank: HashMap<u32, (usize, u32)>,
}

impl Owners {
    /// The owners among the faces of `child`, for the op `by`.
    pub fn new(child: &Geo, by: &'static str) -> Owners {
        let mut rank = HashMap::new();
        for (k, id) in ordered_ids(child).into_iter().enumerate() {
            rank.entry(id).or_insert((k, id));
            for b in MADE_BY {
                rank.entry(made_id(id, b)).or_insert((k, id));
            }
        }
        Owners { by, rank }
    }

    /// The id for a face that the op makes between faces with the ids `around`.
    pub fn made(&self, around: impl IntoIterator<Item = u32>) -> u32 {
        around
            .into_iter()
            .filter(|&id| id != PROV_UNSET)
            .map(|id| self.rank.get(&id).copied().unwrap_or((usize::MAX, id)))
            .min()
            .map_or(PROV_UNSET, |(_, id)| made_id(id, self.by))
    }
}

// --------------------------------------------------------------------------- //
//  the resolvers                                                               //
// --------------------------------------------------------------------------- //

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

/// The AREA-scaled normal of triangle `i` — zero-length for a degenerate one.
fn tri_normal(m: &Mesh, i: usize) -> Vec3 {
    let t = m.tris[i];
    let (a, b, c) = (
        m.pos[t[0] as usize],
        m.pos[t[1] as usize],
        m.pos[t[2] as usize],
    );
    cross(sub(b, a), sub(c, a))
}

/// The centre of triangle `i`.
pub(crate) fn tri_center(m: &Mesh, i: usize) -> Vec3 {
    let t = m.tris[i];
    let mut c = [0.0; 3];
    for &v in &t {
        let p = m.pos[v as usize];
        for k in 0..3 {
            c[k] += p[k] / 3.0;
        }
    }
    c
}

/// The mesh's AABB size — the reference's `obj.dimensions`.
fn dimensions(m: &Mesh) -> Vec3 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if m.pos.is_empty() {
        return [0.0; 3];
    }
    [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
}

/// The default half-angle of the reference's normal tests, in degrees
/// (`render.py::_polys_by_normal`, `_polys_on_plane`).
pub const NORMAL_TOL_DEG: f64 = 33.0;

/// Does this mesh hold a triangle no node has claimed?
///
/// The reference reads the same question to decide whether an EMPTY provenance
/// answer is trustworthy: an id set that matches nothing on a fully-claimed mesh
/// IS an empty region, and one on a mesh with unclaimed faces is a dropped layer
/// (`render.py::_polys_from_geo`).
pub fn has_unclaimed(m: &Mesh) -> bool {
    m.prov.len() < m.tris.len() || m.prov.contains(&PROV_UNSET)
}

/// `faces from X` — the triangles that the operand `g` gave to the realized `part`, by
/// PROVENANCE.
///
/// The port of `render.py::_polys_from_geo`'s fast path, and it is the whole
/// path: the port has no proximity backstop, because it has no way to realize
/// one operand in the frame the finished part already sits in. Where the layer
/// cannot answer, the answer is EMPTY, and [`has_unclaimed`] reports whether the
/// emptiness is a real one.
pub fn faces_from(m: &Mesh, part: &Geo, g: &Geo) -> Vec<usize> {
    with_ids(m, &target_ids(&Nodes::of(part), structural_id(g), None))
}

/// The triangles whose provenance id is in `ids`.
pub fn with_ids(m: &Mesh, ids: &HashSet<u32>) -> Vec<usize> {
    (0..m.tris.len())
        .filter(|&i| ids.contains(&m.prov_of(i)))
        .collect()
}

/// Triangles whose outward normal points along `n`, within `tol_deg`
/// (`render.py::_polys_by_normal`).
pub fn by_normal(m: &Mesh, n: Vec3, tol_deg: f64) -> Vec<usize> {
    if norm(n) < 1e-9 {
        return Vec::new();
    }
    let n = unit(n);
    let c = libm::cos(tol_deg.to_radians());
    (0..m.tris.len())
        .filter(|&i| looks_along(m, i, n, c))
        .collect()
}

/// Does triangle `i` face the unit direction `n`, within the angle whose cosine is `c`?
fn looks_along(m: &Mesh, i: usize, n: Vec3, c: f64) -> bool {
    let f = tri_normal(m, i);
    norm(f) > 1e-9 && dot(unit(f), n) >= c
}

/// The point of the great-circle arc from `p` to `q` that is nearest to `n`: the angle to it, and
/// where it is, from 0 to 1. An arc of no length is the same everywhere, so it gives 0.5.
fn nearest_on_arc(n: Vec3, p: Vec3, q: Vec3) -> (f64, f64) {
    let angle = |c: Vec3| libm::atan2(norm(cross(n, c)), dot(n, c));
    let axis = cross(p, q);
    if norm(axis) < 1e-6 {
        return (angle(p), 0.5);
    }
    let u = unit(axis);
    let to = libm::atan2(dot(cross(p, n), u), dot(p, n) - dot(n, u) * dot(p, u));
    let t = to / libm::atan2(norm(axis), dot(p, q));
    if t > 0.0 && t < 1.0 {
        return (libm::asin(dot(n, u).abs().min(1.0)), t);
    }
    let (a, b) = (angle(p), angle(q));
    if a <= b { (a, 0.0) } else { (b, 1.0) }
}

/// The nearest that the normals of the facet `ns` come to `n`: at any point, and at a point that
/// is not on a seam. `seam[k]` is the edge from corner `k` to the next one, and `on[k]` says if
/// corner `k` is on a seam.
fn facet_reach(n: Vec3, ns: &[Vec3; 3], seam: [bool; 3], on: [bool; 3]) -> (f64, f64) {
    let det = |a: Vec3, b: Vec3, c: Vec3| dot(a, cross(b, c));
    let d = det(ns[0], ns[1], ns[2]);
    if d.abs() > 1e-12 && dot(n, ns[0]) > 0.0 {
        let w = [det(n, ns[1], ns[2]) / d, det(ns[0], n, ns[2]) / d, det(ns[0], ns[1], n) / d];
        if w.iter().all(|x| *x > SEAM_T) {
            return (0.0, 0.0);
        }
    }
    let (mut any, mut inside) = (f64::INFINITY, f64::INFINITY);
    for k in 0..3 {
        let j = (k + 1) % 3;
        let (b, t) = nearest_on_arc(n, ns[k], ns[j]);
        any = any.min(b);
        let at_seam = seam[k] || (t < SEAM_T && on[k]) || (t > 1.0 - SEAM_T && on[j]);
        if !at_seam {
            inside = inside.min(b);
        }
    }
    (any, inside)
}

/// A point this near to the end of an edge, as a part of its length, is the end.
const SEAM_T: f64 = 1e-4;
/// The largest turn (radians) between two facets of one wall at a point with no normal, the tip of
/// a cone: the cutoff of the shading fallback.
const TIP_TURN: f64 = crate::shade::CREASE_DEG * core::f64::consts::PI / 180.0;
/// Two angles (radians) this near are one angle.
const SEAM_ANGLE: f64 = 2e-5;

/// `faces(s, normal: n)` for a finish: the triangles of the faces of the SHAPE that look along
/// `n`, within `tol_deg` (`render.py::_faces_by_normal`).
///
/// A flat face looks along its normal. A curved face, such as the wall of a cylinder, is ONE
/// face, so the filter takes it whole when it looks along `n` somewhere: its facets are the
/// precision of the mesh, and the language does not name them (DECISIONS, AF-311). The place must
/// not be the seam where the face goes on smoothly into another one. A rounded edge of a cube
/// looks along +Z only where it meets the top, and there the face along +Z is the top.
///
/// A curved face is a set of facets that one operand or one cut made, joined where the exact
/// normal goes on. The band of a `round` along one edge is a face, and so is each corner of it. A
/// facet with no exact normal is judged by itself ([`crate::shade::pieces`]).
pub fn faces_by_normal(m: &Mesh, n: Vec3, tol_deg: f64) -> Vec<usize> {
    let all: Vec<usize> = (0..m.tris.len()).collect();
    CurvedFaces::of(m, None).toward(m, &all, n, tol_deg)
}

/// The curved faces of a mesh, for [`faces_by_normal`], [`each_copy`] and a selector that is
/// geometry ([`crate::edges::faces_mesh`]): the facets of one face are joined, and a facet that is
/// flat has no piece.
pub(crate) struct CurvedFaces {
    pieces: Vec<Option<crate::shade::Piece>>,
    /// The first facet of the face of each facet.
    face: Vec<usize>,
    normals: Vec<[Vec3; 3]>,
    /// The edges of each facet that are on a seam, and its corners.
    seam: Vec<[bool; 3]>,
    on: Vec<[bool; 3]>,
}

impl CurvedFaces {
    /// `copy_of` gives the array item of each triangle. A face does not go from one copy into
    /// the next one, also when the two touch.
    pub(crate) fn of(m: &Mesh, copy_of: Option<&[u32]>) -> CurvedFaces {
        let pieces = crate::shade::pieces(m);
        let count = m.tris.len();
        let mut face: Vec<usize> = (0..count).collect();
        let mut seam = vec![[false; 3]; count];
        if pieces.iter().all(Option::is_none) {
            return CurvedFaces { pieces, face, normals: Vec::new(), seam, on: Vec::new() };
        }
        // what a facet belongs to: its copy, the operand or the cut that made it, and the piece of it
        let own = |i: usize| (copy_of.map_or(0, |c| c[i]), m.prov_of(i), pieces[i]);
        let ns = crate::shade::corner_normals(m);
        let key = |v: u32| m.pos[v as usize].map(|x| (x + 0.0).to_bits());
        let mut edges: HashMap<[[u64; 3]; 2], Vec<(usize, usize)>> = HashMap::new();
        for (i, t) in m.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                edges.entry(if a < b { [a, b] } else { [b, a] }).or_default().push((i, k));
            }
        }
        fn root(face: &mut [usize], mut i: usize) -> usize {
            while face[i] != i {
                face[i] = face[face[i]];
                i = face[i];
            }
            i
        }
        type Owner = (u32, u32, Option<crate::shade::Piece>);
        let mut on: HashSet<([u64; 3], Owner)> = HashSet::new(); // a point, and whose seam it is on
        for (ends, users) in &edges {
            let [(i, k), (j, l)] = users[..] else { continue };
            // the exact normals at the two ends of the edge, in one order for both sides
            let at = |i: usize, k: usize| {
                let (p, q) = (ns[i][k], ns[i][(k + 1) % 3]);
                if key(m.tris[i][k]) == ends[0] { [p, q] } else { [q, p] }
            };
            let (a, b) = (at(i, k), at(j, l));
            let turn = [0, 1].map(|e| libm::atan2(norm(cross(a[e], b[e])), dot(a[e], b[e])));
            // at the tip of a cone the surface has no normal, so there one end must do
            let tip = pieces[i].is_some() && own(i) == own(j) && turn[0].max(turn[1]) < TIP_TURN;
            if (if tip { turn[0].min(turn[1]) } else { turn[0].max(turn[1]) }) > crate::shade::SMOOTH_SIN {
                continue;
            }
            if pieces[i].is_some() && own(i) == own(j) {
                let (x, y) = (root(&mut face, i), root(&mut face, j));
                face[x.max(y)] = x.min(y);
                continue;
            }
            for (i, k) in [(i, k), (j, l)] {
                seam[i][k] = true;
                on.extend(ends.iter().map(|e| (*e, own(i))));
            }
        }
        for (i, f) in face.clone().into_iter().enumerate() {
            face[i] = root(&mut face, f);
        }
        let on = (0..count).map(|i| m.tris[i].map(|v| on.contains(&(key(v), own(i))))).collect();
        CurvedFaces { pieces, face, normals: ns, seam, on }
    }

    /// The curved face that triangle `i` samples, as its first facet. `None` for a flat one.
    pub(crate) fn face_of(&self, i: usize) -> Option<usize> {
        self.pieces[i].map(|_| self.face[i])
    }

    /// The triangles of `own` whose face looks along `n`, in the order of the mesh.
    pub(crate) fn toward(&self, m: &Mesh, own: &[usize], n: Vec3, tol_deg: f64) -> Vec<usize> {
        if norm(n) < 1e-9 {
            return Vec::new();
        }
        let n = unit(n);
        let c = libm::cos(tol_deg.to_radians());
        let mut reach: HashMap<usize, (f64, f64)> = HashMap::new();
        for &i in own.iter().filter(|&&i| self.pieces[i].is_some()) {
            let (any, inside) = facet_reach(n, &self.normals[i], self.seam[i], self.on[i]);
            let r = reach.entry(self.face[i]).or_insert((f64::INFINITY, f64::INFINITY));
            *r = (r.0.min(any), r.1.min(inside));
        }
        let tol = tol_deg.to_radians();
        own.iter()
            .copied()
            .filter(|&i| match self.pieces[i] {
                Some(_) => {
                    let (any, inside) = reach[&self.face[i]];
                    any <= tol && inside <= any + SEAM_ANGLE
                }
                None => looks_along(m, i, n, c),
            })
            .collect()
    }
}

/// The faces of a selector on an array or an instance, by the direction of EACH copy
/// (`render.py::_polys_each_copy`, AF-235): of the triangles of a copy that face its
/// direction, the faces of [`faces_by_normal`] for a `family` (`faces`), and the outermost plane for
/// `planar`. The tolerance is that of [`on_plane`], from the size of the copy. `copy_of`
/// gives the array item of each triangle. One direction, or a mesh with no record of its
/// items, reads the mesh as one piece.
pub fn each_copy(
    m: &Mesh,
    dirs: &[Vec3],
    copy_of: Option<&[u32]>,
    family: bool,
    tol_deg: f64,
) -> Vec<usize> {
    let copy_of = copy_of.filter(|_| dirs.len() > 1);
    let mut items = vec![Vec::new(); dirs.len()];
    for i in 0..m.tris.len() {
        match copy_of {
            Some(c) => items.get_mut(c[i] as usize).into_iter().for_each(|own| own.push(i)),
            None => items.iter_mut().for_each(|own| own.push(i)),
        }
    }
    let each = dirs.iter().zip(&items);
    let mut hit: Vec<usize> = if family {
        let faces = CurvedFaces::of(m, copy_of);
        each.flat_map(|(&n, own)| faces.toward(m, own, n, tol_deg)).collect()
    } else {
        each.flat_map(|(&n, own)| outermost(m, own, n, tol_deg)).collect()
    };
    hit.sort_unstable();
    hit.dedup();
    hit
}

/// Of the triangles `own` that face `normal`, the ones in the outermost plane.
fn outermost(m: &Mesh, own: &[usize], normal: Vec3, tol_deg: f64) -> Vec<usize> {
    if norm(normal) < 1e-9 {
        return Vec::new();
    }
    let n = unit(normal);
    let c = libm::cos(tol_deg.to_radians());
    let (mut lo, mut hi, mut top) = ([f64::MAX; 3], [f64::MIN; 3], f64::MIN);
    let mut found = Vec::new();
    for &i in own {
        for &v in &m.tris[i] {
            for k in 0..3 {
                lo[k] = lo[k].min(m.pos[v as usize][k]);
                hi[k] = hi[k].max(m.pos[v as usize][k]);
            }
        }
        if looks_along(m, i, n, c) {
            let h = dot(tri_center(m, i), n);
            top = top.max(h);
            found.push((i, h));
        }
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let near = (0.02 * size).max(1e-3);
    found.into_iter().filter(|(_, h)| top - h < near).map(|(i, _)| i).collect()
}

/// Triangles lying IN one plane and facing its normal
/// (`render.py::_polys_on_plane`) — the `planar on X` and `cap on X` targets.
/// The plane test, rather than a bare normal match, is what keeps the selector
/// off a parallel face elsewhere on the solid.
///
/// `norm(f) > 1e-9` is the ZERO-AREA guard, and it is one predicate shared with
/// the reference: `f` is the unnormalized cross product, so `norm(f) = 2·A`, and
/// `render.py::_has_normal` spells the same test as `p.area * 2.0 > 1e-9`.
/// Blender hands a degenerate polygon the default unit `(0, 0, 1)`, which would
/// otherwise pass a `+Z` plane test that no real face at its position passes.
/// See DECISIONS, "A zero-area polygon is invisible to plane selection".
pub fn on_plane(m: &Mesh, point: Vec3, normal: Vec3, tol_deg: f64) -> Vec<usize> {
    if norm(normal) < 1e-9 {
        return Vec::new();
    }
    let n = unit(normal);
    let d = dimensions(m);
    let dtol = (0.02 * d[0].max(d[1]).max(d[2])).max(1e-3);
    let c = libm::cos(tol_deg.to_radians());
    (0..m.tris.len())
        .filter(|&i| {
            let f = tri_normal(m, i);
            norm(f) > 1e-9
                && dot(unit(f), n) >= c
                && dot(sub(tri_center(m, i), point), n).abs() < dtol
        })
        .collect()
}

/// The triangles that are not on an end cap (`render.py::_polys_tubular`). A cap plane matches a
/// normal of either sign, and a triangle of no area is on no cap.
pub fn off_caps(m: &Mesh, caps: &[(Vec3, Vec3)]) -> Vec<usize> {
    let d = dimensions(m);
    let dtol = (0.02 * d[0].max(d[1]).max(d[2])).max(1e-3);
    let c = libm::cos(30f64.to_radians());
    let on = |i: usize| {
        let f = tri_normal(m, i);
        norm(f) > 1e-9
            && caps.iter().any(|&(p, n)| {
                dot(unit(f), n).abs() > c && dot(sub(tri_center(m, i), p), n).abs() < dtol
            })
    };
    (0..m.tris.len()).filter(|&i| !on(i)).collect()
}

/// `caps X` / `cap on X at:…` — the union of several cap planes
/// (`render.py::_select_polys`, the `capplanes` arm).
pub fn on_planes(m: &Mesh, planes: &[(Vec3, Vec3)], tol_deg: f64) -> Vec<usize> {
    let mut hit: HashSet<usize> = HashSet::new();
    for &(p, n) in planes {
        hit.extend(on_plane(m, p, n, tol_deg));
    }
    let mut out: Vec<usize> = hit.into_iter().collect();
    out.sort_unstable();
    out
}

/// The triangles of the front or the back of a slab: `.front` and `.back` (op-sem §3.4,
/// `render.py::_polys_side`).
///
/// A slab is a sheet that `thicken`, `extrude` or `shell` gave a thickness. A triangle is
/// on the front when its normal agrees with the front normal of the SHEET at the nearest
/// point, and on the back when it is opposite. The sheet carries every transform of the
/// slab, so a turn never changes the answer.
///
/// A value with no slab in it keeps a rule of thumb: the sign of the world normal on the
/// thin axis. A bare sheet is one face for both sides.
pub fn side(m: &Mesh, geo: &Geo, front: bool) -> Vec<usize> {
    let sheet = slab_sheet(geo);
    if !sheet.is_empty() {
        let want = if front { 0.5 } else { -0.5 };
        return (0..m.tris.len())
            .filter(|&i| {
                let f = tri_normal(m, i);
                if norm(f) <= 1e-12 {
                    return false;
                }
                let [a, b, c] = m.tris[i].map(|v| m.pos[v as usize]);
                let at = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
                let mut best = (f64::INFINITY, [0.0; 3]);
                for (t, n) in &sheet {
                    let d = dist2_tri(at, t);
                    if d < best.0 {
                        best = (d, *n);
                    }
                }
                (dot(unit(f), best.1) - want) * want > 0.0
            })
            .collect();
    }
    let mut sums = [0.0f64; 3];
    for i in 0..m.tris.len() {
        let f = tri_normal(m, i);
        let area = norm(f) / 2.0;
        if area <= 0.0 {
            continue;
        }
        let u = unit(f);
        for k in 0..3 {
            sums[k] += area * u[k].abs();
        }
    }
    let ax = (0..3)
        .max_by(|&i, &j| sums[i].partial_cmp(&sums[j]).unwrap_or(std::cmp::Ordering::Equal))
        .filter(|_| sums.iter().any(|&s| s != 0.0))
        .unwrap_or(2);
    let broad: Vec<usize> = (0..m.tris.len())
        .filter(|&i| {
            let f = tri_normal(m, i);
            norm(f) > 1e-9 && unit(f)[ax].abs() > 0.5
        })
        .collect();
    let sel: Vec<usize> = broad
        .iter()
        .copied()
        .filter(|&i| (unit(tri_normal(m, i))[ax] >= 0.0) == front)
        .collect();
    // A bare (un-thickened) double-sided sheet is ONE face shown both ways: when
    // the requested side has no geometry of its own, the broad faces still paint.
    if sel.is_empty() {
        broad
    } else {
        sel
    }
}

/// The sheet of each slab in `g`, for [`slab_sheet`]. A cutter gives none.
fn slab_sheets<'a>(g: &'a Geo, mat: &Mat4, out: &mut Vec<(&'a Geo, Mat4)>) {
    match g {
        Geo::Xf { mat: m, child: Some(c), .. } => {
            slab_sheets(c, &mat.matmul(&crate::geom::as_mat4(m)), out)
        }
        Geo::Bevel { child: Some(c), .. } | Geo::Offset { child: Some(c), .. } => {
            slab_sheets(c, mat, out)
        }
        Geo::Op { op, a, b } => {
            a.iter().for_each(|x| slab_sheets(x, mat, out));
            if op == "union" {
                b.iter().for_each(|x| slab_sheets(x, mat, out));
            }
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } => {
            items.iter().for_each(|x| slab_sheets(x, mat, out))
        }
        Geo::Extrude { profile: Some(c), .. } | Geo::Shell { child: Some(c), .. } => {
            out.push((c, mat.clone()))
        }
        _ => {}
    }
}

/// The triangles of the slab sheets of `g`, each with its front normal. Empty when `g`
/// has no slab (`realize.py::slab_sheet`).
fn slab_sheet(g: &Geo) -> Vec<([Vec3; 3], Vec3)> {
    let mut found = Vec::new();
    slab_sheets(g, &Mat4::IDENT, &mut found);
    let mut out = Vec::new();
    for (g, mat) in found {
        // no mesh: the profile is an open path, which makes a wall and no slab
        let Ok(Some(m)) = crate::realize::realize_in(g, &mat) else { continue };
        for i in 0..m.tris.len() {
            let n = tri_normal(&m, i);
            if norm(n) > 1e-12 {
                out.push((m.tris[i].map(|v| m.pos[v as usize]), unit(n)));
            }
        }
    }
    out
}

/// The squared distance from `p` to a triangle (Ericson, "Real-Time Collision Detection",
/// 5.1.5).
fn dist2_tri(p: Vec3, [a, b, c]: &[Vec3; 3]) -> f64 {
    let at = |o: Vec3, d: Vec3, t: f64| [0, 1, 2].map(|k| o[k] + d[k] * t);
    let (ab, ac, ap) = (sub(*b, *a), sub(*c, *a), sub(p, *a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    let bp = sub(p, *b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    let cp = sub(p, *c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    let (va, vb, vc) = (d3 * d6 - d5 * d4, d5 * d2 - d1 * d6, d1 * d4 - d3 * d2);
    let q = if d1 <= 0.0 && d2 <= 0.0 {
        *a
    } else if d3 >= 0.0 && d4 <= d3 {
        *b
    } else if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        at(*a, ab, d1 / (d1 - d3))
    } else if d6 >= 0.0 && d5 <= d6 {
        *c
    } else if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        at(*a, ac, d2 / (d2 - d6))
    } else if va <= 0.0 && d4 >= d3 && d5 >= d6 {
        at(*b, sub(*c, *b), (d4 - d3) / ((d4 - d3) + (d5 - d6)))
    } else {
        let s = va + vb + vc;
        at(at(*a, ab, vb / s), ac, vc / s)
    };
    let d = sub(p, q);
    dot(d, d)
}

/// The maximal COPLANAR faces of the mesh, each as its own triangle indices,
/// in `region::merge`'s deterministic seed order.
///
/// This is the geometric family's own ground: a `planar` target names ONE such
/// face, and [`components`] states how many a selection actually covers.
pub fn planar_faces(m: &Mesh) -> Vec<Vec<usize>> {
    let r = region::merge(m);
    r.regions
        .iter()
        .map(|g| {
            let mut v: Vec<usize> = g.tris.iter().map(|&t| r.src[t as usize] as usize).collect();
            v.sort_unstable();
            v
        })
        .collect()
}

/// How many CONNECTED components the triangles `idxs` form — adjacency is a
/// shared VERTEX POSITION (`render.py::_face_components`).
///
/// This is the CARDINALITY of a selector's answer. `planar` names exactly one
/// face, so a count other than 1 is the ambiguity a consumer must refuse rather
/// than paint over.
pub fn components(m: &Mesh, idxs: &[usize]) -> usize {
    use std::collections::HashMap;
    if idxs.is_empty() {
        return 0;
    }
    let mut parent: Vec<usize> = (0..idxs.len()).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let key = |p: Vec3| {
        let z = |x: f64| if x == 0.0 { 0.0 } else { x };
        [z(p[0]).to_bits(), z(p[1]).to_bits(), z(p[2]).to_bits()]
    };
    let mut first: HashMap<[u64; 3], usize> = HashMap::new();
    for (k, &i) in idxs.iter().enumerate() {
        for &v in &m.tris[i] {
            let vk = key(m.pos[v as usize]);
            match first.get(&vk) {
                Some(&o) => {
                    let (ra, rb) = (find(&mut parent, k), find(&mut parent, o));
                    if ra != rb {
                        parent[ra.max(rb)] = ra.min(rb);
                    }
                }
                None => {
                    first.insert(vk, k);
                }
            }
        }
    }
    (0..idxs.len())
        .map(|k| find(&mut parent, k))
        .collect::<HashSet<usize>>()
        .len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_cone};
    use serde_json::json;

    fn prim(kind: &str, params: Value) -> Geo {
        Geo::Prim {
            kind: kind.into(),
            params, x: None,
        }
    }

    fn a_box(x: f64) -> Geo {
        prim(
            "box",
            json!({"min": [x, 0.0, 0.0], "max": [x + 1.0, 1.0, 1.0]}),
        )
    }

    #[test]
    fn the_id_is_structural_stable_and_nonzero() {
        let a = a_box(0.0);
        let b = a_box(0.0);
        let c = a_box(2.0);
        assert_eq!(prov_id(&a), prov_id(&b), "one structure, one id");
        assert_ne!(prov_id(&a), prov_id(&c), "a moved box is another operand");
        assert_ne!(prov_id(&a), PROV_UNSET);
        // the id of a node depends on its CHILDREN, not only on its own fields.
        let u = Geo::Op {
            op: "union".into(),
            a: Some(Box::new(a.clone())),
            b: Some(Box::new(c.clone())),
        };
        let v = Geo::Op {
            op: "union".into(),
            a: Some(Box::new(a.clone())),
            b: Some(Box::new(a.clone())),
        };
        assert_ne!(prov_id(&u), prov_id(&v));
        // and a subtree's set holds every node under it.
        let ids = target_ids(&Nodes::of(&u), structural_id(&u), None);
        assert!(ids.contains(&prov_id(&u)));
        assert!(ids.contains(&prov_id(&a)));
        assert!(ids.contains(&prov_id(&c)));
        // the id of the node, and one for the faces that a bevel or a round makes on it
        assert_eq!(ids.len(), 3 * (1 + MADE_BY.len()));
    }

    #[test]
    fn faces_from_reads_the_stamped_layer() {
        let g = a_box(0.0);
        let h = a_box(2.0);
        let mut m = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        m.stamp(prov_id(&g));
        let mut n = bm_box([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]);
        n.stamp(prov_id(&h));
        m.extend(&n);
        assert_eq!(m.prov.len(), m.tris.len());
        let part = Geo::Weld { items: vec![g.clone(), h.clone()], fillet: 0.0 };
        assert_eq!(faces_from(&m, &part, &g).len(), 12);
        assert_eq!(faces_from(&m, &part, &h).len(), 12);
        assert!(faces_from(&m, &part, &g).iter().all(|&i| i < 12));
        assert!(faces_from(&m, &g, &h).is_empty(), "an operand that the part does not hold");
        assert!(!has_unclaimed(&m));
    }

    /// The exit test of the substrate: a REALIZED boolean, resolved by
    /// provenance alone.
    ///
    /// `box ∖ cyl` opens a bore. Every triangle of the bore wall belongs to the
    /// CUTTER and every triangle of the outside belongs to the box, and
    /// `faces_from` separates the two with no geometry test of any kind — the
    /// property the whole layer exists to give a `finish` selector.
    #[test]
    fn a_realized_boolean_resolves_by_provenance() {
        let boxy = prim("box", json!({"min": [-1.0, -1.0, -1.0], "max": [1.0, 1.0, 1.0]}));
        let bore = prim("cyl", json!({"r": 0.5, "h": 4.0}));
        let g = Geo::Op {
            op: "diff".into(),
            a: Some(Box::new(boxy.clone())),
            b: Some(Box::new(bore.clone())),
        };
        let m = crate::realize::realize(&g).unwrap().unwrap();
        let wall = faces_from(&m, &g, &bore);
        let shell = faces_from(&m, &g, &boxy);
        assert!(!wall.is_empty() && !shell.is_empty());
        assert_eq!(wall.len() + shell.len(), m.tris.len(), "every triangle is claimed");
        assert!(!has_unclaimed(&m));
        // the bore wall is the set of triangles within the bore radius.
        for &i in &wall {
            let c = tri_center(&m, i);
            let r = (c[0] * c[0] + c[1] * c[1]).sqrt();
            assert!(r < 0.5 + 1e-6, "a cutter face at radius {r}");
        }
        for &i in &shell {
            let c = tri_center(&m, i);
            let far = c[0].abs().max(c[1].abs()).max(c[2].abs());
            assert!(far > 1.0 - 1e-6, "a box face off the box surface: {c:?}");
        }
        // the whole tree's id set covers both operands, so `faces from <the
        // boolean>` is the whole part.
        assert_eq!(faces_from(&m, &g, &g).len(), m.tris.len());
    }

    #[test]
    fn a_box_has_six_planar_faces_and_each_is_one_component() {
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let faces = planar_faces(&m);
        assert_eq!(faces.len(), 6);
        for f in &faces {
            assert_eq!(f.len(), 2);
            assert_eq!(components(&m, f), 1);
        }
        // the whole box is ONE connected body, six faces or not.
        assert_eq!(components(&m, &(0..m.tris.len()).collect::<Vec<_>>()), 1);
    }

    #[test]
    fn the_normal_and_plane_tests_pick_one_face_each() {
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let top = by_normal(&m, [0.0, 0.0, 1.0], NORMAL_TOL_DEG);
        assert_eq!(top.len(), 2, "the +Z face is two triangles");
        // a bare normal match takes the parallel face too when the plane moves,
        // the plane test does not.
        let on_top = on_plane(&m, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0], NORMAL_TOL_DEG);
        assert_eq!(on_top, top);
        let off = on_plane(&m, [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], NORMAL_TOL_DEG);
        assert!(off.is_empty(), "the −Z plane holds no +Z-facing face");
        assert_eq!(components(&m, &top), 1);
    }

    #[test]
    fn a_cylinder_cap_selects_as_one_face() {
        let seg = 16;
        let m = bm_cone(1.0, 1.0, 2.0, seg);
        let d = dimensions(&m);
        let top = on_plane(&m, [0.0, 0.0, d[2] / 2.0], [0.0, 0.0, 1.0], NORMAL_TOL_DEG);
        assert_eq!(top.len(), seg - 2, "the cap fan");
        assert_eq!(components(&m, &top), 1);
    }

    #[test]
    fn the_slab_split_reads_the_thin_axis() {
        let m = bm_box([-1.0, -1.0, 0.0], [1.0, 1.0, 0.05]);
        let bare = Geo::Path { pts: Value::Null, pieces: Vec::new(), seg: None };
        let front = side(&m, &bare, true);
        let back = side(&m, &bare, false);
        assert_eq!(front.len(), 2);
        assert_eq!(back.len(), 2);
        assert!(front.iter().all(|i| !back.contains(i)));
    }
}
