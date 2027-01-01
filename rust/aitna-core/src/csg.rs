//! The CSG kernel boundary — every call into `manifold-rust` passes through here.
//!
//! This is Part 6 step 4 of the realizer port (plan
//! `agent-plans/2026-08-03-realizer-port.md`): `Geo::Op`, the planar leg of the
//! reference's `_planar_boolean`, and `Geo::Fracture`'s per-cell intersect. The
//! kernel is ratified in `DECISIONS.md`, "The realizer kernel is
//! `manifold-rust`, adopted on measurement". That record carries a SEVEN-POINT
//! integration contract; this module is where each point is satisfied, and each
//! one is named at the code that satisfies it:
//!
//! 1. **Quantize to f32 at the boundary** — [`quantize`], the ONE site.
//! 2. **Force evaluation per operation** — [`boolean`] calls
//!    `Manifold::boolean`, which the crate evaluates EAGERLY (it returns a
//!    resolved `ManifoldImpl`, not a CSG tree node). `forced_evaluation_is_eager`
//!    below verifies that rather than assuming it.
//! 3. **Never `is_empty()`** — [`from_kernel`] reads the triangle list, and
//!    [`boolean`] tests emptiness through `volume()`.
//! 4. **Never `volume()` for inversion** — it returns `.abs()`. The port reads
//!    orientation from its OWN divergence sum ([`Mesh::signed_volume`]).
//! 5. **Gate the inputs** — [`check_operand`] refuses a non-closed, an
//!    inconsistently wound, a zero-volume and a self-intersecting operand
//!    BEFORE the kernel sees it.
//! 6. **Never `batch_boolean`** — the crate's is a naive left fold. This module
//!    exposes no n-ary entry point at all; [`fold_union`] states the fold order
//!    the callers use.
//! 7. **The C++-reference submodule** is a build concern of the crate's own
//!    test suite, not of this port.
//!
//! [`Mesh::signed_volume`]: crate::mesh::Mesh::signed_volume

use crate::csg_store;
use crate::hash::Quick;
use crate::mesh::Texture;
use crate::mat4::{Mat4, Vec3};
use crate::mesh::{Mesh, Sides};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error, MeshGL, OpType};
use num_rational::BigRational;
use std::collections::HashMap;
use std::rc::Rc;

// --------------------------------------------------------------------------- //
//  1. quantization — the ONE f32 site                                          //
// --------------------------------------------------------------------------- //

/// Round one coordinate to f32 and widen it back to f64.
///
/// `manifold-rust` downcasts every imported coordinate to f32 regardless
/// (`manifold_meshgl.rs::from_mesh_gl64`), so the quantization happens whether
/// the port asks for it or not. The port asks for it, in this one function, so
/// that the value the kernel works on is the value the port can also compute,
/// print and compare. It is the same single-precision regime Blender stores its
/// mesh coordinates in, which is why the ε differential's tolerances are
/// unchanged by the kernel swap.
pub fn quantize1(x: f64) -> f64 {
    x as f32 as f64
}

/// [`quantize1`] on each coordinate of a point.
pub fn quantize(p: Vec3) -> Vec3 {
    [quantize1(p[0]), quantize1(p[1]), quantize1(p[2])]
}

// --------------------------------------------------------------------------- //
//  5. the input gates                                                          //
// --------------------------------------------------------------------------- //

/// Weld a triangle soup into an index-shared mesh at the QUANTIZED positions,
/// and drop the triangles that collapse.
///
/// Two vertices that quantize to the same f32 triple ARE the same vertex to the
/// kernel, so the port merges them itself. Without this the kernel sees a
/// boundary edge where the mesh has none and reports `NotManifold`.
fn weld(m: &Mesh) -> Mesh {
    let mut map: HashMap<[u32; 3], u32, Quick> = HashMap::default();
    let mut out = Mesh::new();
    let mut remap: Vec<u32> = Vec::with_capacity(m.pos.len());
    for p in &m.pos {
        let q = quantize(*p);
        let key = [
            (q[0] as f32).to_bits(),
            (q[1] as f32).to_bits(),
            (q[2] as f32).to_bits(),
        ];
        let idx = *map.entry(key).or_insert_with(|| out.vert(q));
        remap.push(idx);
    }
    for (i, t) in m.tris.iter().enumerate() {
        let (a, b, c) = (
            remap[t[0] as usize],
            remap[t[1] as usize],
            remap[t[2] as usize],
        );
        if a != b && b != c && c != a {
            out.push_tri_from([a, b, c], m, i);
        }
    }
    out
}

/// Quantize the positions and KEEP the mesh's own index sharing — the operand
/// as the author's own topology states it. Triangles that collapse under the
/// quantization drop out, exactly as in [`weld`].
///
/// This is the form [`gated`] tries FIRST. See that function for why the port
/// cannot merge by position unconditionally.
fn quantized(m: &Mesh) -> Mesh {
    let mut out = Mesh::new();
    for p in &m.pos {
        out.vert(quantize(*p));
    }
    for (i, t) in m.tris.iter().enumerate() {
        let (a, b, c) = (
            out.pos[t[0] as usize],
            out.pos[t[1] as usize],
            out.pos[t[2] as usize],
        );
        if a != b && b != c && c != a {
            out.push_tri_from(*t, m, i);
        }
    }
    out
}

/// The operand the kernel gets: [`quantized`] when the mesh's OWN topology
/// already clears the gate, otherwise [`weld`]ed.
///
/// A position merge is a REPAIR, not a normalization. It is right for a
/// `_join` CONCATENATION, whose parts carry no shared indices at all — there
/// the kernel would see a boundary edge where the surface has none. It is
/// WRONG for a mesh that is already index-shared and closed, because two
/// distinct vertices may legitimately sit at ONE position: a PINCH, where two
/// sheets of the surface touch at a point but the surface does not join
/// there. Merging the pinch fuses four faces onto one directed edge and turns
/// a closed surface into a non-manifold one.
///
/// Measured on `tower_crane::yellow_super` (2026-08-06): the 4-strut
/// `braces_one` fold-union returns a 28-vertex, 52-triangle mesh with ZERO
/// boundary and ZERO doubled directed edges, in which vertices 19 and 20 hold
/// the same f64 position — the apex where two rotated struts touch. The weld
/// merged them and produced four doubled directed edges. The two positions
/// are bit-identical in f64, so neither a part-local quantization frame nor a
/// magnitude-aware ε can separate them; only keeping the mesh's own indices
/// can. The earlier "f32 quantization at magnitude" reading of this defect
/// was wrong — see `RESEARCH.md`.
///
/// The second value is the answer of [`closed_and_oriented`] for the mesh returned.
fn gated(m: &Mesh) -> (Mesh, Result<(), String>) {
    let q = quantized(m);
    if closed_and_oriented(&q).is_ok() {
        return (q, Ok(()));
    }
    let c = contracted(m);
    if closed_and_oriented(&c).is_ok() {
        return (c, Ok(()));
    }
    // each triangle, also one that lost its area: the indices still close
    let mut all = Mesh::new();
    for p in &m.pos {
        all.vert(quantize(*p));
    }
    for (i, t) in m.tris.iter().enumerate() {
        all.push_tri_from(*t, m, i);
    }
    if closed_and_oriented(&all).is_ok() {
        return (all, Ok(()));
    }
    let w = weld(m);
    let closed = closed_and_oriented(&w);
    (w, closed)
}

/// [`quantized`], with the two ends of each edge that lost its length made one vertex.
///
/// A boolean can give an edge that is shorter than an f32 step. [`quantized`] drops the two
/// triangles on it and leaves a slit, because their other edges have different indices at one
/// position. A [`weld`] closes the slit, and it also joins each other pair at one position. This
/// joins only the ends of the edge itself.
fn contracted(m: &Mesh) -> Mesh {
    fn root(to: &mut [u32], mut i: u32) -> u32 {
        while to[i as usize] != i {
            to[i as usize] = to[to[i as usize] as usize];
            i = to[i as usize];
        }
        i
    }
    let pos: Vec<_> = m.pos.iter().map(|p| quantize(*p)).collect();
    let mut to: Vec<u32> = (0..pos.len() as u32).collect();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if pos[a as usize] == pos[b as usize] {
                let (a, b) = (root(&mut to, a), root(&mut to, b));
                to[a.max(b) as usize] = a.min(b);
            }
        }
    }
    let mut out = Mesh::new();
    for p in pos {
        out.vert(p);
    }
    for (i, t) in m.tris.iter().enumerate() {
        let t = t.map(|v| root(&mut to, v));
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            out.push_tri_from(t, m, i);
        }
    }
    out
}

/// Why an operand cannot go to the kernel — the message the CLI reports and
/// `mesh_equiv` groups the SKIP under.
fn closed_and_oriented(m: &Mesh) -> Result<(), String> {
    // Every DIRECTED edge appears exactly once, and its reverse appears exactly
    // once: that is "closed" and "consistently wound" in one pass, with no
    // tolerance anywhere. A boundary edge (no reverse) or a doubled directed
    // edge (two faces wound the same way across it) both fail.
    let sides = Sides::of(&m.tris);
    let mut open = false;
    for v in 0..sides.first.len() - 1 {
        // the sides of one edge stand together
        for edge in sides.at(v).chunk_by(|a, b| a.0 == b.0) {
            let up = edge.iter().filter(|s| sides.goes_up(&m.tris, s.1)).count();
            let down = edge.len() - up;
            if up > 1 || down > 1 {
                return Err("a directed edge is used twice".into());
            }
            open |= up != down;
        }
    }
    if open {
        return Err("an edge has no opposite face".into());
    }
    Ok(())
}

/// Does any pair of NON-ADJACENT triangles cross?
///
/// A self-intersecting closed operand is one of the kernel's three
/// silent-wrong-answer classes: it is accepted with `NoError` and a wrong
/// divergence volume. The test is exact and it is a PROPER-crossing test —
/// two triangles that only touch (a tangent union, the `fuel_depot` case) do
/// NOT cross, so the gate does not reject them.
///
/// A tree of boxes finds the pairs whose boxes touch, so the cost is about linear in the
/// triangle count.
fn self_intersects(m: &Mesh) -> bool {
    let mut hit = false;
    each_crossing(m, &|_, _| true, &mut |_, _, _| {
        hit = true;
        true
    });
    hit
}

/// Do two triangles that `test` names cross by more than `depth`?
pub(crate) fn parts_cross(m: &Mesh, test: &dyn Fn(usize, usize) -> bool, depth: f64) -> bool {
    let mut hit = false;
    each_crossing(m, test, &mut |_, d, _| {
        hit |= d > depth;
        hit
    });
    hit
}

/// The pairs of parts that cross, as [`self_crosses`] counts a crossing. `part` holds the part of each
/// triangle.
pub(crate) fn crossing_parts(m: &Mesh, part: &[usize]) -> std::collections::BTreeSet<(usize, usize)> {
    let size = m.pos.iter().flatten().fold(0.0f64, |s, x| s.max(x.abs()));
    let mut out = std::collections::BTreeSet::new();
    each_crossing(m, &|_, _| true, &mut |[i, j], d, _| {
        if d > TOUCH_REL * size {
            out.insert((part[i].min(part[j]), part[i].max(part[j])));
        }
        false
    });
    out
}

/// What the proper crossings of one mesh amount to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Crossing {
    /// The number of triangle pairs that cross.
    pub pairs: usize,
    /// The deepest crossing. The depth of one crossing is the least move that
    /// undoes it: the distance from the nearer end of the edge to the plane of the
    /// triangle, or from the hit point to the nearest side of the triangle.
    pub depth: f64,
    /// An UPPER BOUND on the volume that the surface encloses twice. A pair with
    /// depth `d` adds `d` times the area of its smaller triangle.
    pub volume_bound: f64,
}

/// The [`Crossing`] of `m`, or `None` when no two of its triangles cross.
pub(crate) fn crossing(m: &Mesh) -> Option<Crossing> {
    // The rounding of a sum follows the order of its terms, and the order of
    // `each_crossing` follows its tree. The sorted terms have one sum.
    let mut depth = 0.0f64;
    let mut terms: Vec<f64> = Vec::new();
    each_crossing(m, &|_, _| true, &mut |_, d, area| {
        depth = depth.max(d);
        terms.push(d * area);
        false
    });
    terms.sort_by(f64::total_cmp);
    (!terms.is_empty()).then(|| Crossing {
        pairs: terms.len(),
        depth,
        volume_bound: terms.iter().sum(),
    })
}

thread_local! {
    /// The deepest [`Crossing`] that the gate let through since the last
    /// [`take_admitted_crossing`].
    static ADMITTED: std::cell::Cell<Option<Crossing>> = const { std::cell::Cell::new(None) };
    /// Is a review in progress? Only the review reads [`ADMITTED`], and the test that
    /// fills it was up to a third of a realize, so a build does not run it.
    static MEASURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// See [`patterned`].
    static GRAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f`, which makes the mesh of a part, and say if its finish has a solid pattern. Two copies that
/// lie flush then keep a triangle each where their texture spaces differ (AF-491). Without a pattern
/// nothing reads the texture space, and the kernel fuses the two.
pub fn patterned<R>(on: bool, f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            GRAIN.with(|g| g.set(self.0));
        }
    }
    let _back = Back(GRAIN.with(|g| g.replace(on)));
    f()
}

/// Is this thread inside [`patterned`]? A store that keeps meshes needs it in its key.
pub(crate) fn grain() -> bool {
    GRAIN.with(std::cell::Cell::get)
}

/// Run `f` and measure the crossings of each operand of the kernel's own making.
pub(crate) fn measuring<R>(f: impl FnOnce() -> R) -> R {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            MEASURE.with(|m| m.set(false));
        }
    }
    let _off = Off;
    MEASURE.with(|m| m.set(true));
    f()
}

/// Take, and clear, the deepest crossing that a boolean of this thread accepted
/// in an operand of the kernel's own making. A caller that wants the answer for
/// one part takes it before and after it realizes the part.
pub(crate) fn take_admitted_crossing() -> Option<Crossing> {
    ADMITTED.with(std::cell::Cell::take)
}

/// Call `visit` with the depth of each proper crossing of two non-adjacent
/// triangles, and the area of the smaller triangle, until `visit` returns true.
/// `test` names the pairs to look at.
fn each_crossing(m: &Mesh, test: &dyn Fn(usize, usize) -> bool, visit: &mut dyn FnMut([usize; 2], f64, f64) -> bool) {
    let n = m.tris.len();
    if n < 4 {
        return;
    }
    let tri = |i: usize| {
        let t = m.tris[i];
        [
            m.pos[t[0] as usize],
            m.pos[t[1] as usize],
            m.pos[t[2] as usize],
        ]
    };
    let area = |p: [Vec3; 3]| {
        let c = cross3(sub3(p[1], p[0]), sub3(p[2], p[0]));
        0.5 * dot3(c, c).sqrt()
    };
    let crosses = |(i, j): (usize, usize), visit: &mut dyn FnMut([usize; 2], f64, f64) -> bool| {
        let (p, q) = (tri(i), tri(j));
        tris_cross(p, q).is_some_and(|d| visit([i, j], d, area(p).min(area(q))))
    };
    let bounds = |i: usize| {
        let [a, b, c] = tri(i);
        let lo: Vec3 = std::array::from_fn(|k| a[k].min(b[k]).min(c[k]));
        let hi: Vec3 = std::array::from_fn(|k| a[k].max(b[k]).max(c[k]));
        (lo, hi)
    };
    let boxes: Vec<(Vec3, Vec3)> = (0..n).map(bounds).collect();
    let tree = crate::shade::Tree::new(&(0..n).map(tri).collect::<Vec<_>>());
    tree.touching_pairs(&boxes, &mut |i, j| {
        test(i, j) && !share_vertex(m.tris[i], m.tris[j]) && crosses((i.min(j), i.max(j)), &mut *visit)
    });
}

fn share_vertex(a: [u32; 3], b: [u32; 3]) -> bool {
    a.iter().any(|x| b.contains(x))
}

/// Do two triangles cross PROPERLY — does an edge of one pass strictly through
/// the interior of the other?
///
/// A shared face, a shared edge and a tangent touch all give a zero signed
/// volume somewhere and are not crossings. Only a STRICT sign change of the
/// two endpoints against the other triangle's plane, with a strictly interior
/// hit, counts.
/// The answer is the depth of the deeper crossing ([`Crossing::depth`]).
fn tris_cross(p: [Vec3; 3], q: [Vec3; 3]) -> Option<f64> {
    match (edge_through(p, q), edge_through(q, p)) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn edge_through(e: [Vec3; 3], t: [Vec3; 3]) -> Option<f64> {
    let n = cross3(sub3(t[1], t[0]), sub3(t[2], t[0]));
    let area2 = dot3(n, n);
    if area2 == 0.0 {
        return None;
    }
    let mut deepest: Option<f64> = None;
    for (a, b) in [(e[0], e[1]), (e[1], e[2]), (e[2], e[0])] {
        let da = dot3(n, sub3(a, t[0]));
        let db = dot3(n, sub3(b, t[0]));
        if !((da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0)) {
            continue; // no strict crossing of the plane
        }
        let s = da / (da - db);
        let x = [
            a[0] + s * (b[0] - a[0]),
            a[1] + s * (b[1] - a[1]),
            a[2] + s * (b[2] - a[2]),
        ];
        let inside = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
            .iter()
            .all(|&(u, v)| dot3(n, cross3(sub3(v, u), sub3(x, u))) > 0.0);
        if inside && goes_through(a, b, t) {
            // The least move that undoes the crossing: pull the nearer end back to
            // the plane, or move the edge across the nearest side of the triangle.
            let to_side = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
                .iter()
                .map(|&(u, v)| {
                    let (side, r) = (sub3(v, u), sub3(x, u));
                    let c = cross3(side, r);
                    (dot3(c, c) / dot3(side, side)).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            let d = (da.abs().min(db.abs()) / area2.sqrt()).min(to_side);
            deepest = Some(deepest.map_or(d, |x| x.max(d)));
        }
    }
    deepest
}

/// Does the edge from `a` to `b` go through the inside of the triangle `t`, in exact arithmetic?
///
/// A bevel puts corners on the line of an edge of another face. The two only touch, and the
/// rounding of [`edge_through`] can make a touch a crossing, so a hit needs this proof (AF-424).
fn goes_through(a: Vec3, b: Vec3, t: [Vec3; 3]) -> bool {
    let [a, b, u, v, w] = [a, b, t[0], t[1], t[2]].map(|p| p.map(BigRational::from_float));
    let exact = |p: [Option<BigRational>; 3]| -> Option<[BigRational; 3]> {
        let [x, y, z] = p;
        Some([x?, y?, z?])
    };
    let (Some(a), Some(b), Some(u), Some(v), Some(w)) = (exact(a), exact(b), exact(u), exact(v), exact(w)) else {
        return true; // a coordinate that is not finite: the float answer stays
    };
    // the sign of the volume of the tetrahedron `o p q r`
    let side = |o: &[BigRational; 3], p: &[BigRational; 3], q: &[BigRational; 3], r: &[BigRational; 3]| {
        let d = |m: &[BigRational; 3]| -> [BigRational; 3] { std::array::from_fn(|k| &m[k] - &o[k]) };
        let (p, q, r) = (d(p), d(q), d(r));
        let minor = |i: usize, j: usize| &q[i] * &r[j] - &q[j] * &r[i];
        let det = &p[0] * minor(1, 2) - &p[1] * minor(0, 2) + &p[2] * minor(0, 1);
        det.cmp(&BigRational::from_integer(0.into()))
    };
    let (from, to) = (side(&u, &v, &w, &a), side(&u, &v, &w, &b));
    let turn = side(&a, &b, &u, &v);
    from.is_ne()
        && to == from.reverse()
        && turn.is_ne()
        && side(&a, &b, &v, &w) == turn
        && side(&a, &b, &w, &u) == turn
}

fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot3(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Does `m` cross itself? The proper-crossing predicate of [`self_intersects`] without
/// the crossings of a touch, published for the realizer's sweep refusal — a swept
/// skin that folds through itself is refused at the SWEEP, with the same
/// predicate the kernel would later apply to it as an operand.
///
/// A crossing that is not deeper than the rounding of an f32 position is no fold. A tube
/// around a closed rail with a sharp corner has walls that touch along a line, and each
/// position rounds, so the touch reads as a crossing of 3e-17 m (AF-513).
pub(crate) fn self_crosses(m: &Mesh) -> bool {
    let size = m.pos.iter().flatten().fold(0.0f64, |s, x| s.max(x.abs()));
    parts_cross(m, &|_, _| true, TOUCH_REL * size)
}

/// Two steps of an f32, relative to the largest coordinate (`realize.py::_TOUCH_REL`).
const TOUCH_REL: f64 = f32::EPSILON as f64 * 2.0;

/// [`self_crosses`] with the vertices at one f32 position taken as ONE vertex, so that the
/// two sides of a seam are neighbours. A loft whose last section is its first one again
/// has such a seam: its triangles touch, and the rounding of the predicate can make a
/// touch a crossing (AF-280). No position moves.
pub(crate) fn self_crosses_at_seams(m: &Mesh) -> bool {
    let mut first: HashMap<[u32; 3], u32> = HashMap::new();
    let ids: Vec<u32> = (0u32..)
        .zip(&m.pos)
        // `+ 0.0` makes one zero of the two
        .map(|(i, p)| *first.entry(p.map(|x| (x as f32 + 0.0).to_bits())).or_insert(i))
        .collect();
    let mut one = Mesh::new();
    one.pos = m.pos.clone();
    for t in &m.tris {
        let [a, b, c] = t.map(|v| ids[v as usize]);
        if a != b && b != c && c != a {
            one.tris.push([a, b, c]);
        }
    }
    self_intersects(&one)
}

/// True when `m` clears the kernel's own input gate — quantized, welded,
/// closed, consistently wound, non-degenerate, and self-crossing-free — the
/// same test [`to_kernel`] applies before importing an operand.
///
/// `realize_boolean_operand`'s `Geo::Group` arm uses this to decide whether a
/// raw-geo Group's own concatenation is already fit for the kernel, or must
/// fall back to a fold-union of its constituents (coordinator ruling A,
/// 2026-08-05).
pub(crate) fn operand_passes_gate(m: &Mesh) -> bool {
    let (w, closed) = gated(m);
    check_operand(&w, closed, "").is_ok()
}

/// The full input gate, on the WELDED mesh: closed, consistently wound,
/// non-degenerate in volume, and free of self-crossings. The gate itself rounds each
/// position to an f32, so it takes the tolerance of [`self_crosses`].
fn check_operand(m: &Mesh, closed: Result<(), String>, which: &str) -> Result<(), String> {
    check_closed(m, closed, which)?;
    if self_crosses(m) {
        return Err(format!("boolean operand {which} self-intersects"));
    }
    Ok(())
}

/// The part of [`check_operand`] that each operand must pass: closed,
/// consistently wound, and not zero-thickness.
fn check_closed(m: &Mesh, closed: Result<(), String>, which: &str) -> Result<(), String> {
    if m.tris.is_empty() {
        return Err(format!("boolean operand {which} has no triangles"));
    }
    closed.map_err(|why| {
        format!("boolean operand {which} is not a closed oriented surface ({why})")
    })?;
    if m.signed_volume() == 0.0 {
        return Err(format!("boolean operand {which} is zero-thickness"));
    }
    Ok(())
}

// --------------------------------------------------------------------------- //
//  the kernel boundary                                                         //
// --------------------------------------------------------------------------- //

/// A gated, welded, quantized mesh as a `Manifold`.
///
/// The import goes through `MeshGL` (f32) rather than `MeshGL64`, so that the
/// downcast the crate performs anyway is the port's own [`quantize`] and there
/// is no second, invisible rounding.
/// The port hands the kernel its own PROVENANCE ids in `MeshGL.face_id`, and
/// reads them back off the result. This is the kernel's NATIVE per-face
/// provenance, and it is exact: `boolean_result_assemble::update_reference`
/// copies the whole `TriRef` of the operand triangle a result triangle was cut
/// from, `face_id` included, so an output triangle names the INPUT TRIANGLE that
/// produced it — not a plane, not a proximity.
///
/// Two properties of the field make it usable, and both are checked here rather
/// than assumed:
///
/// * The id must not be confused with the kernel's OWN answer. With no input
///   id the kernel exports `coplanar_id`, a triangle index
///   (`manifold_meshgl.rs:296`). [`crate::select::PROV_BAND`] puts every port id
///   at 2³⁰ or above, which no triangle index reaches.
/// * The id must not reach the kernel's PROPERTY interpolation, which treats
///   `face_id` as a triangle index (`boolean_result_assemble.rs:72,142`). It
///   cannot: that code returns at once for `num_prop == 0`, and this import
///   carries positions only (`num_prop: 3`, no extra properties).
///
/// The port does NOT set `run_original_id`. That field would give the same
/// answer at OPERAND granularity, and the kernel SORTS the output triangles by
/// it (`manifold_meshgl.rs:268-273`), so writing it would reorder the output
/// mesh for no gain.
fn to_kernel(m: &Mesh, which: &str) -> Result<Rc<Operand>, String> {
    // A result of the kernel is seldom an operand two times, and the cut itself is kept. A
    // review measures each operand as it arrives ([`take_admitted_crossing`]).
    if m.is_kernel_output() || MEASURE.with(std::cell::Cell::get) {
        return prepared(m, which);
    }
    let id = csg_store::shape(m);
    if let Some(kept) = csg_store::operand(id) {
        return Ok(kept);
    }
    let made = prepared(m, which)?;
    csg_store::keep_operand(id, m.tris.len(), &made);
    Ok(made)
}

/// [`to_kernel`] without the store.
fn prepared(m: &Mesh, which: &str) -> Result<Rc<Operand>, String> {
    let (w, closed) = gated(&numbered(m));
    // The kernel's own output is exempt from the crossing test, and from that test
    // alone (DECISIONS, "The kernel's own output skips the crossing test").
    if m.is_kernel_output() {
        check_closed(&w, closed, which)?;
        if let Some(c) = MEASURE.with(std::cell::Cell::get).then(|| crossing(&w)).flatten() {
            ADMITTED.with(|x| {
                if x.get().is_none_or(|old| old.depth < c.depth) {
                    x.set(Some(c));
                }
            });
        }
    } else {
        check_operand(&w, closed, which)?;
    }
    let (man, id) = import(&w, Vec::new());
    match man.status() {
        Error::NoError => {}
        e => {
            return Err(format!(
                "boolean operand {which} rejected by the kernel: {}",
                e.to_str()
            ))
        }
    }
    let (faces, speaker, whole) = kernel_faces(&man, &w);
    Ok(Rc::new(Operand { man, id, faces, speaker, whole }))
}

/// The positions and the triangles of `m`, with the index of each triangle in its
/// provenance layer, so that [`gated`] carries the index.
fn numbered(m: &Mesh) -> Mesh {
    let mut out = Mesh { pos: m.pos.clone(), tris: m.tris.clone(), ..Mesh::default() };
    out.set_prov((0u32..).take(m.tris.len()).map(|i| i | crate::select::PROV_BAND).collect());
    out
}

/// The index that [`numbered`] gave to triangle `i` of a gated mesh.
fn number_of(w: &Mesh, i: usize) -> u32 {
    w.prov_of(i) & !crate::select::PROV_BAND
}

/// The import of a gated mesh, with one `face_id` for each triangle, or with none, and the
/// number of the import. The kernel gives that number to the triangles of a result.
fn import(w: &Mesh, face_id: Vec<u32>) -> (Manifold, u32) {
    let id = Manifold::reserve_ids(1);
    let man = Manifold::from_mesh_gl(&MeshGL {
        num_prop: 3,
        vert_properties: w
            .pos
            .iter()
            .flat_map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect(),
        tri_verts: w.tris.iter().flat_map(|t| [t[0], t[1], t[2]]).collect(),
        face_id,
        run_original_id: vec![id],
        ..Default::default()
    });
    (man, id)
}

/// One imported operand. It is a function of the positions and the triangles alone, so
/// `csg_store` shares it between the booleans of a build.
pub(crate) struct Operand {
    man: Manifold,
    /// See [`import`]. No two imports have the same number.
    id: u32,
    /// For each face of the kernel, the first triangle of the mesh on it.
    faces: HashMap<u32, u32, Quick>,
    /// The rest of [`kernel_faces`].
    speaker: Vec<u32>,
    whole: bool,
}

/// The faces that the kernel sees on a gated mesh `w`, and the way back to the mesh.
///
/// The kernel numbers its own coplanar faces (`coplanar_id`), and each triangle of a result
/// keeps the number of the face that it was cut from. So the port reads its layers back
/// through that number, and gives the kernel no id of its own: an id that differs inside one
/// face stops the kernel from the removal of an edge there (`edge_op::collapse_edge` asks
/// `TriRef::same_face`). MEASURED on `assets/lib/u_joint.aitna::cardan__upper_fork`: one id
/// for each triangle gave 1680 vertices, and none gave 1656.
///
/// The first triangle of a face, in the order of the kernel, speaks for the face. The two
/// sides pair a triangle by its QUANTIZED POSITION, the coordinates that both hold, bit for
/// bit. This is the granularity of the reference: `aitna_prov` is one id for a face.
///
/// On import the kernel removes degenerate triangles, so an operand that is a boolean result
/// often has a few slivers with no kernel triangle. The second value is the first triangle of
/// the face of each triangle of `w`; a sliver speaks for itself. The third value says that
/// `w` has no sliver.
fn kernel_faces(man: &Manifold, w: &Mesh) -> (HashMap<u32, u32, Quick>, Vec<u32>, bool) {
    let g = man.get_mesh_gl(-1);
    let np = g.num_prop as usize;
    let mut by_key: HashMap<[[u32; 3]; 3], usize, Quick> = HashMap::default();
    by_key.reserve(w.tris.len());
    for (i, t) in w.tris.iter().enumerate() {
        let k = tri_key(t.map(|v| pos_key(w.pos[v as usize])));
        // of two identical triangles the FIRST one pairs, by index
        by_key.entry(k).or_insert(i);
    }
    let vert = |v: u32| -> [u32; 3] {
        let o = v as usize * np;
        std::array::from_fn(|k| f32_key(g.vert_properties[o + k]))
    };
    let mut faces: HashMap<u32, u32, Quick> = HashMap::default();
    let mut speaker: Vec<Option<u32>> = vec![None; w.tris.len()];
    for (t, &face) in g.tri_verts.as_chunks::<3>().0.iter().zip(&g.face_id) {
        if let Some(&i) = by_key.get(&tri_key(t.map(vert))) {
            speaker[i] = Some(*faces.entry(face).or_insert(number_of(w, i)));
        }
    }
    let whole = speaker.iter().all(Option::is_some);
    let own = |(i, s): (usize, Option<u32>)| s.unwrap_or(number_of(w, i));
    (faces, speaker.into_iter().enumerate().map(own).collect(), whole)
}

/// The provenance id of triangle `i`, and the index of its texture map: its LAYERS.
fn pair_of(m: &Mesh, i: usize) -> (u32, u32) {
    (m.prov_of(i), m.tex.get(i).copied().unwrap_or(0))
}

fn has_one_pair(m: &Mesh) -> bool {
    (1..m.tris.len()).all(|i| pair_of(m, i) == pair_of(m, 0))
}

/// One operand of one boolean.
struct Side {
    operand: Rc<Operand>,
    /// The second import, with one id for each `(provenance id, texture map)` pair (R18),
    /// and for each id the triangle of the mesh that has the provenance id and the one that has the map.
    tagged: Option<(Manifold, u32, Vec<[u32; 2]>)>,
}

impl Side {
    /// The operand of `mesh`, for a cut that gives the numbers of its faces back (`numbered`)
    /// or does not. The port gives the kernel an id for each pair in two cases: the numbers
    /// do not come back, or the kernel dropped a sliver, which keeps the pair of its own. A
    /// mesh with one pair needs neither.
    fn new(mesh: &Mesh, operand: Rc<Operand>, numbered: bool) -> Side {
        let mut tagged = None;
        let tex = |i: usize| mesh.tex.get(i).copied().unwrap_or(0);
        // a face with two texture spaces: the triangle that speaks for it has only one
        // `speaker` goes by the triangles of the gated mesh, which can be fewer than those of `mesh`
        let gate = grain().then(|| gated(&self::numbered(mesh)));
        let own = |i: usize| gate.as_ref().map_or(i, |g| number_of(&g.0, i) as usize);
        let flush = gate.is_some() && operand.speaker.iter().enumerate().any(|(i, &s)| tex(own(i)) != tex(s as usize));
        if flush || !(numbered && operand.whole) && !has_one_pair(mesh) {
            let mut ids: HashMap<(u32, u32), u32> = HashMap::new();
            let mut back: Vec<[u32; 2]> = Vec::new();
            let face_id = operand
                .speaker
                .iter()
                .enumerate()
                .map(|(i, &s)| {
                    // the face keeps its one provenance id, and only the map can differ inside it
                    let t = if flush { own(i) as u32 } else { s };
                    *ids.entry((mesh.prov_of(s as usize), tex(t as usize))).or_insert_with(|| {
                        back.push([s, t]);
                        crate::select::PROV_BAND + back.len() as u32 - 1
                    })
                })
                .collect();
            let (man, id) = import(&gated(mesh).0, face_id);
            tagged = matches!(man.status(), Error::NoError).then_some((man, id, back));
        }
        Side { operand, tagged }
    }

    fn man(&self) -> &Manifold {
        self.tagged.as_ref().map_or(&self.operand.man, |t| &t.0)
    }

    fn id(&self) -> u32 {
        self.tagged.as_ref().map_or(self.operand.id, |t| t.1)
    }

    /// The triangle of the mesh that speaks for the face `id` of a result, and the one with its map.
    fn source(&self, id: u32) -> [u32; 2] {
        match &self.tagged {
            Some((_, _, back)) => back[(id - crate::select::PROV_BAND) as usize],
            // no entry, or a number of another numbering: the mesh has one pair
            None => [self.operand.faces.get(&id).copied().unwrap_or(0); 2],
        }
    }
}

/// A triangle's position key, rotated so the smallest vertex key comes first.
/// The rotation is winding-preserving, so two triangles pair only when they are
/// the same triangle wound the same way.
fn tri_key(k: [[u32; 3]; 3]) -> [[u32; 3]; 3] {
    let s = (0..3).min_by_key(|&i| k[i]).unwrap_or(0);
    [k[s], k[(s + 1) % 3], k[(s + 2) % 3]]
}

/// The bit of [`from_kernel`]'s sources that says "operand `b`".
const OF_B: u32 = 1 << 31;

/// The result of `a op b` as the port's mesh, and for each triangle the triangle of the
/// operand that speaks for it and the one that has its texture map, with [`OF_B`] for one of `b`.
///
/// The kernel sorts the triangles of a result by the number of the import that they come
/// from. An operand can be older than the other one, so the port puts those of `a` first.
/// Reads the TRIANGLE LIST, never `is_empty()` — a coplanar intersection returns
/// a non-empty zero-volume shell, so `is_empty()` is not an emptiness test.
fn from_kernel(man: &Manifold, a: &Side, b: &Side) -> (Mesh, Vec<[u32; 2]>) {
    let g = man.get_mesh_gl(-1);
    let np = g.num_prop as usize;
    let mut out = Mesh::new();
    for i in 0..g.num_vert() {
        let o = i * np;
        out.vert([
            g.vert_properties[o] as f64,
            g.vert_properties[o + 1] as f64,
            g.vert_properties[o + 2] as f64,
        ]);
    }
    let mut src: Vec<[u32; 2]> = Vec::with_capacity(g.face_id.len());
    for (side, bit) in [(a, 0), (b, OF_B)] {
        for (run, ends) in g.run_original_id.iter().zip(g.run_index.windows(2)) {
            if *run != side.id() {
                continue;
            }
            for i in ends[0] as usize / 3..ends[1] as usize / 3 {
                out.tris.push(std::array::from_fn(|k| g.tri_verts[3 * i + k]));
                src.push(side.source(g.face_id[i]).map(|s| s | bit));
            }
        }
    }
    (out, src)
}

// --------------------------------------------------------------------------- //
//  cavity-island winding — the port of `_recalc_preserve_cavities`             //
//  (realize.py, commit d068968; coordinator ruling B, 2026-08-05)              //
// --------------------------------------------------------------------------- //

/// The quantized-position key of one vertex: the f32 bit patterns after
/// [`quantize`]. `-0.0` normalizes to `+0.0` so the two zero encodings name
/// one position. Two vertices with equal keys ARE one position to the
/// kernel, whatever their indices.
fn pos_key(p: Vec3) -> [u32; 3] {
    let q = quantize(p);
    [
        f32_key(q[0] as f32),
        f32_key(q[1] as f32),
        f32_key(q[2] as f32),
    ]
}

/// One f32 coordinate as its bit pattern, with `-0.0` normalized to `+0.0`.
fn f32_key(v: f32) -> u32 {
    (if v == 0.0 { 0.0f32 } else { v }).to_bits()
}

/// The triangle islands of `m`: triangles joined through a shared QUANTIZED
/// vertex position — the reference's `_face_islands` joins faces through a
/// shared vertex, and quantized position is what "same vertex" means at the
/// kernel boundary. Returns triangle-index lists, ordered by each island's
/// smallest triangle index (deterministic).
fn tri_islands(m: &Mesh) -> Vec<Vec<usize>> {
    let n = m.tris.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut owner: HashMap<[u32; 3], usize, Quick> = HashMap::default();
    for (i, t) in m.tris.iter().enumerate() {
        for &v in t {
            let key = pos_key(m.pos[v as usize]);
            match owner.get(&key) {
                Some(&o) => {
                    let (ra, rb) = (find(&mut parent, i), find(&mut parent, o));
                    if ra != rb {
                        parent[ra.max(rb)] = ra.min(rb);
                    }
                }
                None => {
                    owner.insert(key, i);
                }
            }
        }
    }
    // the root of an island is its first triangle
    let mut of_root: Vec<usize> = vec![usize::MAX; n];
    let mut islands: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        if of_root[r] == usize::MAX {
            of_root[r] = islands.len();
            islands.push(Vec::new());
        }
        islands[of_root[r]].push(i);
    }
    islands
}

/// The signed divergence-theorem volume of one triangle island. Positive =
/// outward winding; negative = inward (a CAVITY skin); zero carries no sign
/// (the reference's `_island_winding_sign` 0 case).
fn island_volume(m: &Mesh, isl: &[usize]) -> f64 {
    let mut vol = 0.0;
    for &i in isl {
        let t = m.tris[i];
        let (a, b, c) = (
            m.pos[t[0] as usize],
            m.pos[t[1] as usize],
            m.pos[t[2] as usize],
        );
        vol += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    vol / 6.0
}

/// More work than this is not done: the pieces that can meet, and their triangles.
const TWICE_CAP: (usize, usize) = (400, 200_000);

/// The volume that the signed volume of `m` counts more than once, because closed pieces of it
/// overlap (two copies of an array). `None` when the answer costs more than [`TWICE_CAP`] or
/// the kernel gives none. A cavity belongs to the piece around it.
pub(crate) fn counted_twice(m: &Mesh) -> Option<f64> {
    type Bounds = (Vec3, Vec3);
    struct Piece {
        bounds: Bounds,
        tris: Vec<usize>,
        volume: f64,
    }
    let boxed = |isl: &[usize]| -> Bounds {
        let points = isl.iter().flat_map(|&i| m.tris[i]).map(|v| m.pos[v as usize]);
        points.fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
            (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
        })
    };
    let islands = tri_islands(m);
    if islands.len() < 2 {
        return Some(0.0);
    }
    let whole: f64 = islands.iter().map(|i| island_volume(m, i)).sum();
    let outward = whole.signum();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut cavities = Vec::new();
    for isl in islands {
        let v = island_volume(m, &isl) * outward;
        (if v > 0.0 { &mut pieces } else { &mut cavities }).push(Piece { bounds: boxed(&isl), tris: isl, volume: v });
    }
    for c in cavities {
        let holds = |p: &Piece| {
            (0..3).all(|k| p.bounds.0[k] <= c.bounds.0[k] && c.bounds.1[k] <= p.bounds.1[k])
        };
        let host = pieces.iter_mut().filter(|p| holds(p)).min_by(|a, b| a.volume.total_cmp(&b.volume));
        if let Some(host) = host {
            host.tris.extend(c.tris);
            host.volume += c.volume;
        }
    }
    // the clusters of pieces whose boxes share an inside
    let n = pieces.len();
    let mut root: Vec<usize> = (0..n).collect();
    fn find(r: &mut [usize], mut i: usize) -> usize {
        while r[i] != i {
            r[i] = r[r[i]];
            i = r[i];
        }
        i
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| pieces[a].bounds.0[0].total_cmp(&pieces[b].bounds.0[0]));
    for (at, &i) in order.iter().enumerate() {
        for &j in &order[at + 1..] {
            let ((alo, ahi), (blo, bhi)) = (pieces[i].bounds, pieces[j].bounds);
            if blo[0] >= ahi[0] {
                break;
            }
            let size = (0..3).map(|k| ahi[k] - alo[k]).fold(0.0, f64::max);
            if (0..3).all(|k| ahi[k].min(bhi[k]) - alo[k].max(blo[k]) > 1e-9 * size) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                root[a.max(b)] = a.min(b);
            }
        }
    }
    let mut clusters: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        clusters.entry(find(&mut root, i)).or_default().push(i);
    }
    clusters.retain(|_, c| c.len() > 1);
    let members: Vec<usize> = clusters.values().flatten().copied().collect();
    if members.len() > TWICE_CAP.0 || members.iter().map(|&i| pieces[i].tris.len()).sum::<usize>() > TWICE_CAP.1 {
        return None;
    }
    let mut twice = 0.0;
    for c in clusters.values() {
        let meshes: Vec<Mesh> = c
            .iter()
            .map(|&i| {
                let mut one = Mesh { pos: m.pos.clone(), tris: pieces[i].tris.iter().map(|&t| m.tris[t]).collect(), ..Mesh::default() };
                if outward < 0.0 {
                    one.flip();
                }
                weld(&one)
            })
            .collect();
        let union = fold_union(&meshes).ok()??;
        twice += c.iter().map(|&i| pieces[i].volume).sum::<f64>() - union.signed_volume();
    }
    // the kernel places a cut to about 1e-7 of the size
    Some(if twice > 1e-6 * whole.abs() { twice } else { 0.0 })
}

/// Restore cavity winding after the kernel repair (ruling B) — the port of
/// `_recalc_preserve_cavities` (realize.py, commit d068968).
///
/// An inward-wound island denotes a CAVITY. The kernel read-back is
/// sign-correct — MEASURED on 2026-08-05: a shelled cube ∪ a disjoint box
/// reads back `8, −1, +0.064`, and cube ∖ inner-cube reads back `8, −1` —
/// but [`Mesh::recalc_normals`] turns EVERY island outward, which converts
/// the cavity into phantom solid material. So, exactly as the reference
/// does: record each island's sign, run the repair (it fixes the islands
/// with NO well-defined sign), then re-flip any signed island the repair
/// flipped. The repair only swaps triangle windings, so the island
/// partition and indices are identical before and after.
///
/// The operand-matching alternative (force each untouched passthrough
/// island to its OPERAND's sign) is wrong by measurement: a subtract-
/// created cavity is operand `b`'s island passed through with the OPPOSITE
/// sign, and forcing the operand sign read cube ∖ inner-cube as volume 9,
/// not 7. The kernel's own answer is the correct source for every signed
/// island.
fn recalc_preserve_cavities(out: &mut Mesh) {
    let islands = tri_islands(out);
    let pre: Vec<f64> = islands.iter().map(|isl| island_volume(out, isl)).collect();
    out.recalc_normals();
    for (isl, pre_vol) in islands.iter().zip(pre) {
        if pre_vol == 0.0 {
            continue; // no incoming sign — the repair's answer stands
        }
        let vol = island_volume(out, isl);
        if vol != 0.0 && (vol > 0.0) != (pre_vol > 0.0) {
            for &i in isl {
                out.tris[i].swap(1, 2);
            }
        }
    }
}

/// The three operations the wire spells.
fn op_type(op: &str) -> Result<OpType, String> {
    Ok(match op {
        "union" => OpType::Add,
        "diff" => OpType::Subtract,
        "intersect" => OpType::Intersect,
        other => return Err(format!("unknown boolean op '{other}'")),
    })
}

/// ONE 3-D boolean, gated both sides, forced, and read back.
///
/// `Ok(None)` is an EMPTY result — the whole solid was cut away. Emptiness is
/// read from `volume()`, never from `is_empty()`; a zero-volume shell that the
/// kernel still reports as non-empty carries no solid and no gated metric.
pub fn boolean(a: &Mesh, b: &Mesh, op: &str) -> Result<Option<Mesh>, String> {
    let ty = op_type(op)?;
    let key = (!MEASURE.with(std::cell::Cell::get)).then(|| (csg_store::shape(a), csg_store::shape(b), ty));
    let kept = key.and_then(csg_store::cut).filter(|cut| cut.serves(a, b));
    let cut = match kept {
        Some(cut) => cut,
        None => {
            let cut = Rc::new(solve(a, b, ty)?);
            if let Some(key) = key {
                csg_store::keep_cut(key, &cut);
            }
            cut
        }
    };
    let Some((made, src)) = &cut.made else {
        return Ok(None);
    };
    let mut out = made.clone();
    // The provenance carry: a triangle of the result has the provenance id and the texture
    // map of the operand triangle that speaks for it. One whose source has no id stays
    // UNSET, so the realizer's bottom-up stamp claims it for the boolean node, exactly as
    // `realize.py::_stamp_prov` does.
    let from = |s: u32| (if s & OF_B == 0 { a } else { b }, (s & !OF_B) as usize);
    if !(a.prov.is_empty() && b.prov.is_empty()) {
        let prov: Vec<u32> = src.iter().map(|s| from(s[0])).map(|(m, i)| m.prov_of(i)).collect();
        if prov.iter().any(|&p| p != crate::mesh::PROV_UNSET) {
            out.set_prov(prov);
        }
    }
    if !(a.tex.is_empty() && b.tex.is_empty()) {
        let mut at: Vec<u32> = src.iter().map(|s| s[1]).collect();
        if op != "union" {
            wall_sources(&out, &mut at, |s| {
                let (m, i) = from(s);
                m.texture_of(i)
            });
        }
        let maps: Vec<Texture> = at.into_iter().map(from).map(|(m, i)| m.texture_of(i)).collect();
        out.set_textures(&maps);
        if op != "union" && !a.ways.is_empty() {
            let wall: Vec<bool> = src.iter().map(|s| s[1] & OF_B != 0).collect();
            crate::bend::follow(&mut out, &wall);
        }
    }
    out.field = both_fields(a, b, &out);
    Ok(Some(out))
}

/// Two texture maps with each entry this close are one map.
const ONE_MAP: f64 = 1e-4;

/// `at` holds the source of the texture map of each triangle of a cut ([`from_kernel`]), and `map` gives the map
/// of a source. The wall of a cut shows the grain of the solid that is CUT, `a` (AF-487). `a` can hold several
/// maps, so each FLAT FACE of the wall takes ONE: the map that lies beside the greatest length of its rim. A face
/// with no triangle of `a` beside it takes its map from the faces of the wall beside it, in the same way. One map
/// for each triangle gave a face that changes its grain along the edges of the triangles. All triangles of one
/// bent solid have one map here, its [`crate::rail::Way`]. The twin is `realize.py::_wall_maps`.
fn wall_sources(out: &Mesh, at: &mut [u32], map: impl Fn(u32) -> Texture) {
    let wall: Vec<usize> = (0..at.len()).filter(|&i| at[i] & OF_B != 0).collect();
    if wall.is_empty() || wall.len() == at.len() {
        return;
    }
    let corner = |v: u32| out.pos[v as usize];
    let normal = |i: usize| {
        let [a, b, c] = out.tris[i].map(corner);
        let n = cross3(sub3(b, a), sub3(c, a));
        let long = dot3(n, n).sqrt();
        n.map(|x| if long > 0.0 { x / long } else { 0.0 })
    };
    // `(triangle, triangle beside it, length of the edge)`, from each wall triangle
    let sides = Sides::of(&out.tris);
    let mut beside: Vec<(usize, usize, f64)> = Vec::new();
    for &i in &wall {
        for k in 0..3 {
            let (v, w) = (out.tris[i][k], out.tris[i][(k + 1) % 3]);
            let d = sub3(corner(v), corner(w));
            beside.extend(sides.on_edge(v, w).filter(|&o| o != i).map(|o| (i, o, dot3(d, d).sqrt())));
        }
    }
    // the flat faces of the wall
    let mut face: Vec<usize> = (0..at.len()).collect();
    fn root(face: &mut [usize], mut i: usize) -> usize {
        while face[i] != i {
            face[i] = face[face[i]];
            i = face[i];
        }
        i
    }
    for &(i, o, _) in &beside {
        if at[o] & OF_B != 0 && dot3(normal(i), normal(o)) > 1.0 - 1e-6 {
            let (i, o) = (root(&mut face, i), root(&mut face, o));
            face[i.max(o)] = i.min(o);
        }
    }
    // the maps, each one time, with a source that has it
    let mut maps: Vec<(Texture, u32)> = Vec::new();
    let mut of_source: HashMap<u32, usize> = HashMap::new();
    let mut map_of = |s: u32| {
        *of_source.entry(s).or_insert_with(|| {
            let m = map(s);
            let close = |a: &Mat4, b: &Mat4| a.m.iter().zip(b.m).all(|(x, y)| (x - y).abs() < ONE_MAP);
            let one = |e: &(Texture, u32)| match (&e.0, &m) {
                ((_, Some(a)), (_, Some(b))) => std::rc::Rc::ptr_eq(a, b) || a.near(b, ONE_MAP),
                ((a, None), (b, None)) => close(a, b),
                _ => false,
            };
            maps.iter().position(one).unwrap_or_else(|| {
                maps.push((m, s));
                maps.len() - 1
            })
        })
    };
    let mut known: Vec<Option<usize>> = at.iter().map(|&s| (s & OF_B == 0).then(|| map_of(s))).collect();
    loop {
        let mut rims: std::collections::BTreeMap<usize, std::collections::BTreeMap<usize, f64>> = Default::default();
        beside.retain(|&(i, _, _)| known[i].is_none());
        for &(i, o, long) in &beside {
            if let Some(m) = known[o] {
                *rims.entry(root(&mut face, i)).or_default().entry(m).or_default() += long;
            }
        }
        let picks: HashMap<usize, usize> = rims.into_iter().map(|(f, rim)| (f, longest(&rim, &maps))).collect();
        if picks.is_empty() {
            break;
        }
        for &i in &wall {
            if known[i].is_none() {
                known[i] = picks.get(&root(&mut face, i)).copied();
            }
        }
    }
    for i in wall {
        if let Some(m) = known[i] {
            at[i] = maps[m].1;
        }
    }
}

/// The map with the longest rim. Between equal rims it is the map nearest to the identity, thus the grain of a
/// piece that no combinator moved; then the lesser one, entry by entry. The choice does not read the order of the
/// triangles, so the two kernels agree.
fn longest(rim: &std::collections::BTreeMap<usize, f64>, maps: &[(Texture, u32)]) -> usize {
    let most = rim.values().copied().fold(0.0, f64::max);
    let key = |k: usize| {
        let (map, way) = &maps[k].0;
        let m = way.as_ref().map_or(map.m, |w| w.plain().m);
        let far: f64 = m.iter().zip(Mat4::IDENT.m).map(|(x, y)| (x - y).abs()).sum();
        // the last row is the same in each map
        let rounded = (0..4).flat_map(|c| (0..3).map(move |r| (r, c))).map(|(r, c)| (1e3 * m[4 * r + c]).round() as i64);
        std::iter::once((1e3 * far).round() as i64).chain(rounded).collect::<Vec<_>>()
    };
    let near = rim.iter().filter(|(_, &long)| long >= most * (1.0 - 1e-4)).map(|(&k, _)| k);
    near.min_by_key(|&k| key(k)).expect("a rim has a map")
}

/// The kernel's `a op b`, without the layers of the operands.
pub(crate) struct Cut {
    /// The mesh, and the source of each triangle ([`from_kernel`]). `None` is an empty result.
    pub(crate) made: Option<(Mesh, Vec<[u32; 2]>)>,
    /// Is a source of `a`, and one of `b`, exact for each mesh of the same shape? If not, it is
    /// for a mesh with one pair of layers only.
    exact: [bool; 2],
    /// The kernel got ids, so the cut holds for the layers that made them only.
    tagged: bool,
}

impl Cut {
    /// Is this the cut of `a` and `b`, two meshes of the shapes that made it?
    fn serves(&self, a: &Mesh, b: &Mesh) -> bool {
        let one_space = |m: &Mesh| m.tex.windows(2).all(|t| t[0] == t[1]);
        !self.tagged
            && [a, b].into_iter().zip(self.exact).all(|(m, exact)| exact || has_one_pair(m))
            && (!grain() || one_space(a) && one_space(b))
    }
}

fn solve(a: &Mesh, b: &Mesh, ty: OpType) -> Result<Cut, String> {
    let (oa, mut ob) = (to_kernel(a, "a")?, to_kernel(b, "b")?);
    if oa.id == ob.id {
        // `a op a`: the result must still tell the triangles of `b` from those of `a`
        ob = prepared(b, "b")?;
    }
    // The kernel joins two solids with separate boxes, and it numbers the faces again.
    let (ba, bb) = (oa.man.bounding_box(), ob.man.bounding_box());
    let numbered = !matches!(ty, OpType::Add) || ba.does_overlap_box(&bb);
    let exact = [numbered && oa.whole, numbered && ob.whole];
    let (a, b) = (Side::new(a, oa, numbered), Side::new(b, ob, numbered));
    let tagged = a.tagged.is_some() || b.tagged.is_some();
    let empty = Cut { made: None, exact: [true; 2], tagged: false };

    // Eager: `Manifold::boolean` resolves to a triangle mesh here, on this line.
    let res = a.man().boolean(b.man(), ty);
    match res.status() {
        Error::NoError => {}
        e => return Err(format!("kernel boolean failed: {}", e.to_str())),
    }
    if res.volume() == 0.0 {
        return Ok(empty);
    }
    let (mut out, src) = from_kernel(&res, &a, &b);
    if out.tris.is_empty() {
        return Ok(empty);
    }
    // the reference ends every `_boolean` with `_clean_coincident`, whose
    // last step is now `_recalc_preserve_cavities` (commit d068968). Same
    // here: the repair runs, and every signed island the repair flipped is
    // flipped back, so a cavity stays a cavity.
    recalc_preserve_cavities(&mut out);
    // An operand can now carry a crossing of the kernel's own making, so the
    // result proves its topology here, and not at the next boolean, which a last
    // step does not have.
    closed_and_oriented(&out)
        .map_err(|why| format!("the kernel returned an open surface ({why})"))?;
    out.mark_kernel_output();
    Ok(Cut { made: Some((out, src)), exact, tagged })
}

/// The n-ary fold order, stated once so no caller invents another.
///
/// `batch_boolean` is forbidden by the integration contract — the crate's is a
/// naive LEFT FOLD dressed as a batch, and the spike measured it 3.5× slower
/// than the sequential form on disjoint operands. This IS the sequential left
/// fold, written out, so the cost is visible and the association order is
/// fixed: `((m₀ ∪ m₁) ∪ m₂) ∪ …`, the same order the reference's `_join`
/// accumulates in.
pub fn fold_union(parts: &[Mesh]) -> Result<Option<Mesh>, String> {
    let mut acc: Option<Mesh> = None;
    for p in parts {
        acc = match acc {
            None => Some(p.clone()),
            Some(a) => boolean(&a, p, "union")?,
        };
    }
    Ok(acc)
}

/// `m` without its FINS: two triangles at one place that face opposite ways. The kernel makes fins
/// where edges of both operands meet in one plane, such as the turns of a coil, whose sections lie in
/// the same planes. The pair bounds nothing, so the surface stays closed without it, and with it each
/// of its edges has four faces.
fn without_fins(m: &Mesh) -> Mesh {
    // each triangle from its least vertex on, which keeps its side
    let turned = |t: &[u32; 3]| {
        let least = (0..3).min_by_key(|&k| t[k]).unwrap_or(0);
        [t[least], t[(least + 1) % 3], t[(least + 2) % 3]]
    };
    let mut open: HashMap<[u32; 3], Vec<usize>, Quick> = HashMap::default();
    let mut fin = vec![false; m.tris.len()];
    for (i, t) in m.tris.iter().enumerate() {
        let [a, b, c] = turned(t);
        if let Some(j) = open.get_mut(&[a, c, b]).and_then(Vec::pop) {
            (fin[i], fin[j]) = (true, true);
        } else {
            open.entry([a, b, c]).or_default().push(i);
        }
    }
    only(m, |i| !fin[i])
}

/// `m` without its SCRAPS: the closed surfaces that are thinner than the rounding of a position
/// (`realize.py::_drop_scraps`). Where two sections lie almost in one plane, the union leaves such a
/// sheet inside the solid. The mean thickness of a closed surface is `2·|volume| / area`.
fn without_scraps(m: &Mesh) -> Mesh {
    let mut root: Vec<usize> = (0..m.tris.len()).collect();
    let find = |root: &mut Vec<usize>, mut i: usize| {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    };
    let mut at: HashMap<[u32; 2], usize, Quick> = HashMap::default();
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let j = *at.entry([a.min(b), a.max(b)]).or_insert(i);
            let (i, j) = (find(&mut root, i), find(&mut root, j));
            root[i.max(j)] = i.min(j);
        }
    }
    // the volume and the area of each surface, from its first corner, so that a far place adds no noise
    let mut sums = vec![[0.0f64; 2]; m.tris.len()];
    for (i, t) in m.tris.iter().enumerate() {
        let r = find(&mut root, i);
        let o = m.pos[m.tris[r][0] as usize];
        let [a, b, c] = t.map(|v| sub3(m.pos[v as usize], o));
        let n = cross3(sub3(b, a), sub3(c, a));
        sums[r][0] += dot3(a, n) / 6.0;
        sums[r][1] += dot3(n, n).sqrt() / 2.0;
    }
    let size = m.pos.iter().flatten().fold(0.0f64, |s, x| s.max(x.abs()));
    only(m, |i| {
        let [volume, area] = sums[find(&mut root, i)];
        2.0 * volume.abs() > TOUCH_REL * size * area
    })
}

/// The triangles of `m` that `keep` names, with the vertices that they use.
fn only(m: &Mesh, mut keep: impl FnMut(usize) -> bool) -> Mesh {
    let mut out = Mesh::new();
    let mut id = vec![None; m.pos.len()];
    for (i, t) in m.tris.iter().enumerate() {
        if keep(i) {
            let t = t.map(|v| *id[v as usize].get_or_insert_with(|| out.vert(m.pos[v as usize])));
            out.tris.push(t);
        }
    }
    out
}

/// The union of the closed solids `parts`, with the positions alone. The fold of [`fold_union`] rounds
/// the sum to f32 after each step, and an edge that is shorter than that step tears the sum. Here the
/// sum stays in the f64 of the kernel, and it rounds one time.
pub(crate) fn union_in_kernel(parts: &[Mesh]) -> Result<Mesh, String> {
    let mut sum: Option<Manifold> = None;
    for p in parts {
        let man = &to_kernel(p, "a")?.man;
        let next = sum.map_or_else(|| man.clone(), |s| s.boolean(man, OpType::Add));
        match next.status() {
            Error::NoError => sum = Some(next),
            e => return Err(format!("kernel boolean failed: {}", e.to_str())),
        }
    }
    let g = sum.ok_or("a union of no solid")?.get_mesh_gl(-1);
    let mut out = Mesh::new();
    for p in g.vert_properties.chunks(g.num_prop as usize) {
        out.vert([p[0], p[1], p[2]].map(f64::from));
    }
    out.tris = g.tri_verts.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
    // one vertex at each place, unless two sheets touch at one (see [`gated`])
    let one = without_fins(&weld(&out));
    let (mut out, closed) = if closed_and_oriented(&one).is_ok() { (one, Ok(())) } else { gated(&out) };
    check_closed(&out, closed, "of a union")?;
    out = without_scraps(&out);
    out.mark_kernel_output();
    Ok(out)
}

// --------------------------------------------------------------------------- //
//  the planar leg                                                              //
// --------------------------------------------------------------------------- //

/// `(point, unit normal)` of a FLAT mesh — `None` when the mesh is not planar
/// (`realize.py::_mesh_plane`). The vertices are already world coordinates, so
/// this is the world plane the surface lies in.
pub fn mesh_plane(m: &Mesh) -> Option<(Vec3, Vec3)> {
    if m.tris.is_empty() {
        return None;
    }
    let mut n = [0.0f64; 3];
    for t in &m.tris {
        let (a, b, c) = (
            m.pos[t[0] as usize],
            m.pos[t[1] as usize],
            m.pos[t[2] as usize],
        );
        let fnrm = cross3(sub3(b, a), sub3(c, a));
        let len = dot3(fnrm, fnrm).sqrt();
        if len > 0.0 {
            for k in 0..3 {
                n[k] += fnrm[k] / len; // Blender's `polygon.normal` is UNIT
            }
        }
    }
    let len = dot3(n, n).sqrt();
    if len < 1e-9 {
        return None;
    }
    let n = [n[0] / len, n[1] / len, n[2] / len];
    let p0 = m.pos[0];
    if m.pos.iter().any(|v| dot3(sub3(*v, p0), n).abs() > 1e-4) {
        return None; // not flat → a real 3-D solid
    }
    Some((p0, n))
}

/// Are every vertex of `m` within the reference's 1e-4 of the plane?
fn on_plane(m: &Mesh, p0: Vec3, n: Vec3) -> bool {
    m.pos.iter().all(|v| dot3(sub3(*v, p0), n).abs() <= 1e-4)
}

/// The 2-D set operation for two COPLANAR flat surfaces — the route the type
/// system steers `disc ∖ disc : Surface{Planar}` to.
///
/// **The route taken, and why it is not the reference's.** `realize.py::
/// _planar_boolean` gives both operands a hair of thickness, runs the 3-D
/// EXACT solver in general position, bisects the result back at the plane and
/// re-fills the section. That dance exists to work around a 3-D solver that
/// cannot answer a coplanar question. This port does not need it: the kernel
/// ships `CrossSection`, an EXACT 2-D polygon boolean (clipper2), so the port
/// asks the 2-D question directly. The thickening, the bisect and the re-fill
/// all disappear, and with them the 0.02 slab thickness — a magic number whose
/// only job was to keep two faces off each other. The answer is the same SET:
/// the reference's slabs straddle the plane symmetrically, so its bisected
/// section IS the 2-D boolean of the two 2-D regions.
///
/// Returns `None` when the operands are not coplanar, which is the reference's
/// signal to fall through to the 3-D boolean.
pub fn planar_boolean(a: &Mesh, b: &Mesh, op: &str) -> Option<Result<Option<Mesh>, String>> {
    let (p0, n) = mesh_plane(a)?;
    if !on_plane(b, p0, n) {
        return None; // not coplanar → the 3-D boolean is the correct route
    }
    Some(planar_boolean_in(a, b, op, p0, n))
}

/// An orthonormal `(u, v)` basis of the plane with normal `n`. The choice is
/// deterministic and it does not matter which one it is: the 2-D boolean is
/// basis-independent, and the result maps straight back to the same 3-D points.
fn plane_basis(n: Vec3) -> (Vec3, Vec3) {
    let seed = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = cross3(seed, n);
    let len = dot3(u, u).sqrt();
    let u = [u[0] / len, u[1] / len, u[2] / len];
    (u, cross3(n, u))
}

/// The relative length under which two consecutive contour points of a 2-D
/// boolean count as ONE point. The f32 clipper puts the crossing of two edges
/// that meet at a vertex up to ~2e-6 of the contour's extent away from that
/// vertex (MEASURED: 9.5e-7 on a 0.65 extent, `sector ∖ disc` turned 240
/// degrees). A real feature of the corpus is four orders longer, and
/// `bevel::WIDTH_FLOOR` already makes a feature under 1e-4 meaningless.
const NOISE_EDGE: f64 = 1.0e-5;

/// Drop each contour point that lies within [`NOISE_EDGE`] of the previous kept
/// point, and each contour that keeps fewer than three points. The extent is the
/// bounding-box diagonal of ALL contours, so a hole and its host share one scale.
/// A boolean result with no noise edge comes back unchanged.
fn drop_noise_vertices(
    polys: Vec<Vec<manifold_rust::linalg::Vec2>>,
) -> Vec<Vec<manifold_rust::linalg::Vec2>> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in polys.iter().flatten() {
        lo = [lo[0].min(q.x), lo[1].min(q.y)];
        hi = [hi[0].max(q.x), hi[1].max(q.y)];
    }
    let eps = NOISE_EDGE * ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2)).sqrt();
    let close = |a: &manifold_rust::linalg::Vec2, b: &manifold_rust::linalg::Vec2| {
        ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt() < eps
    };
    polys
        .into_iter()
        .filter_map(|c| {
            let mut kept: Vec<manifold_rust::linalg::Vec2> = Vec::with_capacity(c.len());
            for q in c {
                if kept.last().is_none_or(|p| !close(p, &q)) {
                    kept.push(q);
                }
            }
            while kept.len() > 1 && close(&kept[0], &kept[kept.len() - 1]) {
                kept.pop();
            }
            (kept.len() >= 3).then_some(kept)
        })
        .collect()
}

/// Triangulate the region that `polys` bounds, holes and all, with the kernel's
/// own triangulator: the code the kernel caps an extrusion with. The indices
/// count the points of all contours in order.
///
/// The epsilon is negative on purpose. The triangulator reads a negative value
/// as "derive the tolerance from the extent of the contours", and the kernel's
/// own extrusion passes `-1.0`.
///
/// The fill is CHECKED, because a folded fill is a wrong surface that no volume
/// gate reports: the signed area of a folded pair cancels. `manifold-rust` 0.9.2
/// returned such a fill for a disc with three holes (RESEARCH, "`manifold-rust`
/// before 0.10.0 folds a face that has two or more holes"). A fill without a
/// fold has one winding, so its signed area equals its absolute area.
fn fill_contours(
    polys: &[Vec<manifold_rust::linalg::Vec2>],
) -> Result<Vec<manifold_rust::linalg::IVec3>, String> {
    let polys = polys.to_vec();
    let tris = manifold_rust::polygon::triangulate(&polys, -1.0, false);
    let flat: Vec<_> = polys.iter().flatten().collect();
    let (mut signed, mut absolute) = (0.0f64, 0.0f64);
    for t in &tris {
        let (a, b, c) = (flat[t.x as usize], flat[t.y as usize], flat[t.z as usize]);
        let area2 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        signed += area2;
        absolute += area2.abs();
    }
    if absolute > signed.abs() * (1.0 + 1e-6) {
        return Err("the fill of a planar region folds over itself".into());
    }
    Ok(tris)
}

fn planar_boolean_in(
    a: &Mesh,
    b: &Mesh,
    op: &str,
    p0: Vec3,
    n: Vec3,
) -> Result<Option<Mesh>, String> {
    use manifold_rust::cross_section::CrossSection;
    use manifold_rust::linalg::Vec2;

    let (u, v) = plane_basis(n);
    let to2d = |p: Vec3| {
        let d = sub3(p, p0);
        Vec2::new(quantize1(dot3(d, u)), quantize1(dot3(d, v)))
    };
    let contours = |m: &Mesh| -> Vec<Vec<Vec2>> {
        crate::mesh::boundary_loops(m)
            .into_iter()
            .map(|l| l.iter().map(|&i| to2d(m.pos[i])).collect())
            .collect()
    };
    let (ca, cb) = (contours(a), contours(b));
    if ca.is_empty() {
        return Ok(None);
    }
    let sa = CrossSection::new(ca);
    let sb = CrossSection::new(cb);
    let res = match op {
        "union" => sa.union(&sb),
        "diff" => sa.difference(&sb),
        "intersect" => sa.intersection(&sb),
        other => return Err(format!("unknown boolean op '{other}'")),
    };
    let polys = drop_noise_vertices(res.to_polygons());
    if polys.is_empty() {
        return Ok(None);
    }
    // Ear-clip the region, holes and all, with the kernel's own triangulator —
    // the same code the kernel uses to cap an extrusion.
    let tris = fill_contours(&polys)?;
    let mut flat: Vec<Vec3> = Vec::new();
    for c in &polys {
        for q in c {
            flat.push([
                p0[0] + u[0] * q.x + v[0] * q.y,
                p0[1] + u[1] * q.x + v[1] * q.y,
                p0[2] + u[2] * q.x + v[2] * q.y,
            ]);
        }
    }
    let mut out = Mesh::new();
    for p in &flat {
        out.vert(*p);
    }
    for t in &tris {
        let (i, j, k) = (t.x as usize, t.y as usize, t.z as usize);
        if i < flat.len() && j < flat.len() && k < flat.len() {
            out.tris.push([i as u32, j as u32, k as u32]);
        }
    }
    if out.tris.is_empty() {
        return Ok(None);
    }
    // the reference's re-fill runs `normal_update`; the section's normal is the
    // plane's, so force the winding to agree with `n`.
    let t0 = out.tris[0];
    let f = cross3(
        sub3(out.pos[t0[1] as usize], out.pos[t0[0] as usize]),
        sub3(out.pos[t0[2] as usize], out.pos[t0[0] as usize]),
    );
    if dot3(f, n) < 0.0 {
        out.flip();
    }
    // The 2-D route re-triangulates, so no output triangle has a source
    // triangle to copy, and the provenance stays UNSET for the node's stamp.
    // The texture map (R18) cannot stay unset: an output triangle takes the map
    // of the operand triangle that holds its centroid, `a` first.
    if !a.tex.is_empty() || !b.tex.is_empty() {
        let sources = [a, b].map(|m| {
            let at: Vec<Vec3> = m.pos.iter().map(|&p| to2d(p)).map(|q| [q.x, q.y, 0.0]).collect();
            let flat: Vec<[Vec3; 3]> = m.tris.iter().map(|t| t.map(|k| at[k as usize])).collect();
            (m, crate::shade::Tree::new(&flat), flat)
        });
        let maps: Vec<Mat4> = out
            .tris
            .iter()
            .map(|t| {
                let c = [0, 1, 2].iter().fold([0.0f64; 3], |acc, &k| {
                    let q = to2d(out.pos[t[k] as usize]);
                    [acc[0] + q.x / 3.0, acc[1] + q.y / 3.0, 0.0]
                });
                sources
                    .iter()
                    .find_map(|(m, tree, flat)| {
                        let mut first: Option<usize> = None;
                        tree.near(c, 0.0, &mut |i| {
                            if first.is_none_or(|f| i < f) && in_tri2(c, flat[i]) {
                                first = Some(i);
                            }
                        });
                        first.map(|i| m.tex_of(i))
                    })
                    .unwrap_or(Mat4::IDENT)
            })
            .collect();
        out.set_tex_maps(&maps);
    }
    out.field = both_fields(a, b, &out);
    Ok(Some(out))
}

/// What a cut of `a` and `b` knows about their smooth surfaces. A patch away from the result
/// `out` answers no point of it, and a chain of cuts with one large body would copy the
/// patches of that body again and again, so they stay behind. The margin is far more than the
/// tolerance of [`crate::shade::Reader`].
fn both_fields(a: &Mesh, b: &Mesh, out: &Mesh) -> crate::shade::NormalField {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &out.pos {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let margin = 1e-2 * (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max) + 1e-4;
    let near = |q: &&crate::shade::Patch| {
        (0..3).all(|k| {
            let [x, y, z] = q.p.map(|p| p[k]);
            x.max(y).max(z) >= lo[k] - margin && x.min(y).min(z) <= hi[k] + margin
        })
    };
    let patches = [a, b].into_iter().flat_map(|m| &m.field.patches).filter(near).copied();
    crate::shade::NormalField {
        patches: patches.collect(),
        rims: [&a.field.rims[..], &b.field.rims].concat(),
    }
}

/// Is `p` inside the triangle `v`, by `x` and `y`? Orientation-agnostic: the three edge
/// cross products agree in sign, a zero counting as either.
fn in_tri2(p: Vec3, v: [Vec3; 3]) -> bool {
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

/// The EXACT 2-D union of several XY contour sets, triangulated flat at `z = z0`
/// and wound +Z.
///
/// This is the same 2-D leg [`planar_boolean`] takes — `CrossSection` (clipper2)
/// for the set operation, the kernel's own ear-clipper for the fill — published
/// for the realizer's SAME-SLAB EXTRUSION recognition
/// (`realize::compose_same_slab_group`). A weld whose leaves are extrusions
/// along one axis over one span composes here, in 2-D, and extrudes ONCE, so
/// the degenerate coplanar seam between two overlapping leaves never reaches
/// the 3-D kernel (TECH_DEBT, the `fold_union` entry; RESEARCH, "The boolean
/// kernels guarantee topological validity, NOT crossing-freedom").
///
/// Each element of `contour_sets` is one leaf's boundary loops, already in world
/// XY. `None` when a leaf carries no loop, or the union is empty, or the fill
/// produces no triangle — every one of those falls the caller back to the 3-D
/// fold.
pub(crate) fn union_regions_xy(contour_sets: &[Vec<Vec<[f64; 2]>>], z0: f64) -> Option<Mesh> {
    use manifold_rust::cross_section::CrossSection;
    use manifold_rust::linalg::Vec2;

    let mut acc: Option<CrossSection> = None;
    for set in contour_sets {
        if set.is_empty() {
            return None;
        }
        let polys: Vec<Vec<Vec2>> = set
            .iter()
            .map(|l| l.iter().map(|p| Vec2::new(p[0], p[1])).collect())
            .collect();
        let cs = CrossSection::new(polys);
        acc = Some(match acc {
            None => cs,
            Some(a) => a.union(&cs),
        });
    }
    let polys = acc?.to_polygons();
    if polys.is_empty() {
        return None;
    }
    let tris = fill_contours(&polys).ok()?;
    if tris.is_empty() {
        return None;
    }
    let mut out = Mesh::new();
    for c in &polys {
        for q in c {
            out.vert([q.x, q.y, z0]);
        }
    }
    let n = out.pos.len();
    for t in &tris {
        let (i, j, k) = (t.x as usize, t.y as usize, t.z as usize);
        if i < n && j < n && k < n {
            out.tris.push([i as u32, j as u32, k as u32]);
        }
    }
    if out.tris.is_empty() {
        return None;
    }
    // The fill must wind +Z, so the caller's own winding test decides the slab
    // direction and nothing else does.
    let mut area = 0.0f64;
    for t in &out.tris {
        let (a, b, c) = (
            out.pos[t[0] as usize],
            out.pos[t[1] as usize],
            out.pos[t[2] as usize],
        );
        area += (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    }
    if area == 0.0 {
        return None;
    }
    if area < 0.0 {
        out.flip();
    }
    Some(out)
}

// --------------------------------------------------------------------------- //
//  convex cells — the `Fracture` dicer's pure-math half                        //
// --------------------------------------------------------------------------- //

/// A closed convex polytope: the box `[lo, hi]` clipped by each `(co, no)`
/// half-space, keeping the −normal side of every plane
/// (`realize.py::_convex_cell`).
///
/// The reference drives `bmesh.ops.bisect_plane` once per plane and caps the
/// open sections at the end. This port clips the polytope's FACE LOOPS with
/// Sutherland–Hodgman and caps the one new section per plane directly: a convex
/// body's section against a plane is a single convex loop, so the cap is the cut
/// points sorted by angle about their own centroid. No CSG kernel is involved —
/// cell construction is pure math on both sides.
pub fn convex_cell(lo: Vec3, hi: Vec3, planes: &[(Vec3, Vec3)]) -> Option<Mesh> {
    let mut faces: Vec<Vec<Vec3>> = vec![
        vec![
            [lo[0], lo[1], lo[2]],
            [lo[0], hi[1], lo[2]],
            [hi[0], hi[1], lo[2]],
            [hi[0], lo[1], lo[2]],
        ],
        vec![
            [lo[0], lo[1], hi[2]],
            [hi[0], lo[1], hi[2]],
            [hi[0], hi[1], hi[2]],
            [lo[0], hi[1], hi[2]],
        ],
        vec![
            [lo[0], lo[1], lo[2]],
            [hi[0], lo[1], lo[2]],
            [hi[0], lo[1], hi[2]],
            [lo[0], lo[1], hi[2]],
        ],
        vec![
            [hi[0], lo[1], lo[2]],
            [hi[0], hi[1], lo[2]],
            [hi[0], hi[1], hi[2]],
            [hi[0], lo[1], hi[2]],
        ],
        vec![
            [hi[0], hi[1], lo[2]],
            [lo[0], hi[1], lo[2]],
            [lo[0], hi[1], hi[2]],
            [hi[0], hi[1], hi[2]],
        ],
        vec![
            [lo[0], hi[1], lo[2]],
            [lo[0], lo[1], lo[2]],
            [lo[0], lo[1], hi[2]],
            [lo[0], hi[1], hi[2]],
        ],
    ];
    for &(co, no) in planes {
        let d = |p: Vec3| dot3(sub3(p, co), no); // > 0 is the DISCARDED side
        let mut kept: Vec<Vec<Vec3>> = Vec::with_capacity(faces.len() + 1);
        let mut cut: Vec<Vec3> = Vec::new();
        for f in &faces {
            let mut poly: Vec<Vec3> = Vec::with_capacity(f.len() + 2);
            for i in 0..f.len() {
                let (p, q) = (f[i], f[(i + 1) % f.len()]);
                let (dp, dq) = (d(p), d(q));
                if dp <= 0.0 {
                    poly.push(p);
                }
                if (dp < 0.0 && dq > 0.0) || (dp > 0.0 && dq < 0.0) {
                    // The other face at this edge runs from `q` to `p`. One direction for
                    // both gives one point, to the last bit (AF-389).
                    let ((a, da), (b, db)) = if p < q { ((p, dp), (q, dq)) } else { ((q, dq), (p, dp)) };
                    let s = da / (da - db);
                    let x: Vec3 = std::array::from_fn(|k| a[k] + s * (b[k] - a[k]));
                    poly.push(x);
                    cut.push(x);
                } else if dp == 0.0 {
                    cut.push(p);
                }
            }
            if poly.len() >= 3 {
                kept.push(poly);
            }
        }
        if kept.is_empty() {
            return None; // the plane cut the whole cell away
        }
        if let Some(cap) = cap_loop(&cut, no) {
            kept.push(cap);
        }
        faces = kept;
    }
    // The faces must SHARE their vertices, or the cell is a triangle soup with a
    // boundary edge everywhere and the kernel gate refuses it. Interning is by
    // exact position: a box corner and a cut point are the same f64 triple in every
    // face that holds them.
    //
    // Do NOT recalculate normals here. The clip preserves each face's outward
    // winding and the cap is wound about `+no`, which is the outward side of the
    // kept half; `Mesh::recalc_normals` on a soup treats every triangle as its
    // own component and flips half of them.
    let mut m = Mesh::new();
    let mut seen: HashMap<[u64; 3], u32> = HashMap::new();
    for f in &faces {
        let l: Vec<u32> = f
            .iter()
            .map(|&p| {
                *seen
                    .entry([p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
                    .or_insert_with(|| m.vert(p))
            })
            .collect();
        m.face(&l);
    }
    if m.tris.is_empty() {
        return None;
    }
    if operand_passes_gate(&m) {
        return Some(m);
    }
    // A plane that passes very near to a corner makes an edge that is too short for the
    // f32 of the kernel. The cell is convex, so the hull of its corners is the same cell,
    // and a hull is always closed.
    let corners: Vec<Vec3> = m.pos.iter().map(|p| quantize(*p)).collect();
    let hull = crate::hull::convex_hull(&corners);
    hull.is_solid().then(|| Mesh {
        tris: hull.faces.iter().map(|f| f.map(|i| i as u32)).collect(),
        pos: hull.verts,
        ..Mesh::new()
    })
}

/// The cap face of one convex section: the distinct cut points, sorted by angle
/// about their centroid in the cut plane, wound so the face normal is `+no`
/// (the outward side of the clipped body).
fn cap_loop(cut: &[Vec3], no: Vec3) -> Option<Vec<Vec3>> {
    let mut pts: Vec<Vec3> = Vec::new();
    for &p in cut {
        // Equal to the last bit, and not "near": the faces beside the cap keep both of two
        // near points, so a cap with one of them leaves an open edge.
        if !pts.contains(&p) {
            pts.push(p);
        }
    }
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len() as f64;
    let c = [
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
        pts.iter().map(|p| p[2]).sum::<f64>() / n,
    ];
    let (u, v) = plane_basis(no);
    pts.sort_by(|a, b| {
        let aa = libm::atan2(dot3(sub3(*a, c), v), dot3(sub3(*a, c), u));
        let bb = libm::atan2(dot3(sub3(*b, c), v), dot3(sub3(*b, c), u));
        aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
    });
    Some(pts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, PROV_UNSET};

    #[test]
    fn quantization_is_the_f32_grid() {
        // 0.1 is not an f32; the quantized value is the f32 nearest it.
        assert_eq!(quantize1(0.1), 0.1f32 as f64);
        assert_ne!(quantize1(0.1), 0.1);
        // an f32-representable value is a fixed point.
        assert_eq!(quantize1(0.5), 0.5);
    }

    /// The smallest operand that the weld alone cannot repair: a tetrahedron with a corner made of
    /// two vertices less than an f32 step apart, and a second one that touches it along an edge.
    /// [`quantized`] opens the short edge; [`weld`] closes it, and joins the two edges that touch.
    #[test]
    fn an_edge_shorter_than_an_f32_step_stays_closed_beside_a_touching_body() {
        let mut m = Mesh::new();
        let (a, b) = ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        for p in [a, b, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0 + 1e-12, 0.0, 0.0]] {
            m.vert(p);
        }
        for t in [[0, 3, 2], [0, 2, 4], [0, 4, 1], [2, 3, 4], [4, 3, 1], [0, 1, 3]] {
            m.push_tri(t, PROV_UNSET);
        }
        for p in [a, b, [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
            m.vert(p);
        }
        for t in [[5, 8, 7], [5, 7, 6], [7, 8, 6], [5, 6, 8]] {
            m.push_tri(t, PROV_UNSET);
        }
        closed_and_oriented(&m).unwrap();
        assert!(closed_and_oriented(&quantized(&m)).is_err());
        assert!(closed_and_oriented(&weld(&m)).is_err());
        let out = gated(&m).0;
        closed_and_oriented(&out).unwrap();
        assert_eq!(out.tris.len(), 8);
        assert!((out.signed_volume() - m.signed_volume()).abs() < 1e-9);
    }

    /// Two test provenance ids, in the band the kernel round-trips
    /// (`select::PROV_BAND`).
    const ID_A: u32 = crate::select::PROV_BAND | 11;
    const ID_B: u32 = crate::select::PROV_BAND | 22;

    /// The provenance id of each triangle, grouped by the id, with each group's
    /// triangle centres — the shape every provenance test below reads.
    fn prov_groups(m: &Mesh) -> HashMap<u32, Vec<Vec3>> {
        let mut out: HashMap<u32, Vec<Vec3>> = HashMap::new();
        for i in 0..m.tris.len() {
            let t = m.tris[i];
            let mut c = [0.0; 3];
            for &v in &t {
                let p = m.pos[v as usize];
                for k in 0..3 {
                    c[k] += p[k] / 3.0;
                }
            }
            out.entry(m.prov_of(i)).or_default().push(c);
        }
        out
    }

    #[test]
    fn a_union_carries_both_operands_provenance() {
        // Two boxes that overlap in x ∈ [0.5, 1]. Every face of the union comes
        // from one operand or the other, and the kernel's own face ids say which.
        let mut a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        a.stamp(ID_A);
        let mut b = bm_box([0.5, 0.0, 0.0], [1.5, 1.0, 1.0]);
        b.stamp(ID_B);
        let u = boolean(&a, &b, "union").unwrap().unwrap();
        assert_eq!(u.prov.len(), u.tris.len(), "one id per triangle");
        let g = prov_groups(&u);
        assert!(g.contains_key(&ID_A) && g.contains_key(&ID_B), "{:?}", g.keys());
        // `a`'s own face at x = 0 belongs to `a`; `b`'s at x = 1.5 belongs to `b`.
        for c in &g[&ID_A] {
            assert!(c[0] < 1.0 + 1e-6, "an `a` face at x={}", c[0]);
        }
        for c in &g[&ID_B] {
            assert!(c[0] > 0.5 - 1e-6, "a `b` face at x={}", c[0]);
        }
        assert!(!g.contains_key(&PROV_UNSET), "no unclaimed face: {:?}", g.keys());
    }

    #[test]
    fn a_subtraction_gives_the_cut_wall_to_the_cutter() {
        // `a` ∖ `b` opens a wall at x = 0.5. The wall lies in a face of the
        // CUTTER, so it carries the cutter's id — the same answer the
        // reference's stamped layer carries through Blender's boolean.
        let mut a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        a.stamp(ID_A);
        let mut b = bm_box([0.5, -1.0, -1.0], [2.0, 2.0, 2.0]);
        b.stamp(ID_B);
        let d = boolean(&a, &b, "diff").unwrap().unwrap();
        assert!((d.signed_volume() - 0.5).abs() < 1e-6);
        let g = prov_groups(&d);
        assert!(g.contains_key(&ID_B), "the cut wall is the cutter's: {:?}", g.keys());
        for c in &g[&ID_B] {
            assert!((c[0] - 0.5).abs() < 1e-6, "a cutter face off the wall: {c:?}");
        }
        for c in &g[&ID_A] {
            assert!(c[0] < 0.5 + 1e-6, "an `a` face past the wall: {c:?}");
        }
        assert!(!g.contains_key(&PROV_UNSET), "no unclaimed face: {:?}", g.keys());
    }

    #[test]
    fn an_untagged_operand_pair_keeps_the_empty_fast_path() {
        let a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = bm_box([0.5, 0.0, 0.0], [1.5, 1.0, 1.0]);
        let u = boolean(&a, &b, "union").unwrap().unwrap();
        assert!(u.prov.is_empty(), "no operand carried a layer, so neither does the result");
    }

    /// The store holds no layer: a second cut of the same shapes, with other ids and maps,
    /// gives the same mesh with the layers of ITS operands. The two solids of the union are
    /// apart, and there the kernel numbers the faces again.
    #[test]
    fn a_kept_cut_takes_the_layers_of_its_own_operands() {
        let part = |x: f64, id: u32, map: f64| {
            let mut m = bm_box([x, 0.0, 0.0], [x + 1.0, 1.0, 1.0]);
            m.set_prov((0..12).map(|i| crate::select::PROV_BAND + id + i / 6).collect());
            m.compose_tex(&Mat4::translate([map, 0.0, 0.0]));
            m
        };
        for (op, x) in [("union", 0.5), ("union", 3.0), ("diff", 0.5), ("intersect", 0.5)] {
            let cut = |id: u32, map: f64| boolean(&part(0.0, id, map), &part(x, id + 4, -map), op).unwrap().unwrap();
            let (first, second) = (cut(16, 1.0), cut(64, 2.0));
            assert_eq!((&first.pos, &first.tris), (&second.pos, &second.tris), "{op}");
            for i in 0..first.tris.len() {
                assert_eq!(first.prov_of(i) + 48, second.prov_of(i), "{op} {x}, triangle {i}");
                assert_eq!(2.0 * first.tex_of(i).m[3], second.tex_of(i).m[3], "{op} {x}, triangle {i}");
            }
            // the review does not read the store
            let measured = measuring(|| cut(64, 2.0));
            assert_eq!(measured, second, "{op} {x}");
        }
    }

    #[test]
    fn forced_evaluation_is_eager() {
        // Integration-contract item 2: the port needs the boolean RESOLVED at
        // the call, not deferred into a re-associating CSG tree. `boolean`
        // returns a mesh whose triangle count is already the RESULT's, which a
        // lazy node could not report.
        let a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = bm_box([0.5, 0.5, -1.0], [2.0, 2.0, 2.0]);
        let m = boolean(&a, &b, "diff").unwrap().unwrap();
        assert!(m.tris.len() > 12, "an L-solid needs more than a box's 12");
        assert!((m.signed_volume() - 0.75).abs() < 1e-6);
    }

    #[test]
    fn union_and_intersect_hold_their_volumes() {
        let a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = bm_box([0.5, 0.0, 0.0], [1.5, 1.0, 1.0]);
        let u = boolean(&a, &b, "union").unwrap().unwrap();
        assert!((u.signed_volume() - 1.5).abs() < 1e-6, "{}", u.signed_volume());
        let i = boolean(&a, &b, "intersect").unwrap().unwrap();
        assert!((i.signed_volume() - 0.5).abs() < 1e-6, "{}", i.signed_volume());
    }

    #[test]
    fn a_fully_cut_solid_reports_empty_through_volume() {
        let a = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = bm_box([-1.0, -1.0, -1.0], [2.0, 2.0, 2.0]);
        assert!(boolean(&a, &b, "diff").unwrap().is_none());
    }

    #[test]
    fn a_zero_thickness_operand_is_refused_before_the_kernel() {
        let flat = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        let solid = bm_box([0.0, 0.0, -1.0], [1.0, 1.0, 1.0]);
        let e = boolean(&flat, &solid, "diff").unwrap_err();
        assert!(e.contains("operand a"), "{e}");
    }

    #[test]
    fn an_open_surface_is_refused_before_the_kernel() {
        let mut open = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        open.tris.pop();
        let solid = bm_box([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
        let e = boolean(&open, &solid, "diff").unwrap_err();
        assert!(e.contains("not a closed oriented surface"), "{e}");
    }

    #[test]
    fn a_pinch_survives_the_gate_and_a_concatenation_still_welds() {
        // The `tower_crane::yellow_super` class. Two boxes that touch along ONE
        // edge: each box is closed in its OWN indices, so the concatenation is
        // closed too, but four vertex PAIRS share a position. `weld` merges the
        // pairs and doubles two directed edges; `gated` keeps the mesh's own
        // indices, so the pinch stays a pinch and the operand goes through.
        let mut pinch = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        pinch.extend(&bm_box([1.0, 1.0, 0.0], [2.0, 2.0, 1.0]));
        assert!(closed_and_oriented(&weld(&pinch)).is_err(), "the weld pinches");
        assert!(closed_and_oriented(&gated(&pinch).0).is_ok(), "the gate does not");

        // A mesh that is NOT index-shared where it must be still welds: drop the
        // second box's own copy of the shared corner and the concatenation has a
        // real boundary edge only the position merge can close.
        let mut soup = Mesh::new();
        let src = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        for t in &src.tris {
            let base = soup.pos.len() as u32;
            for &v in t {
                soup.vert(src.pos[v as usize]); // every triangle its own 3 verts
            }
            soup.tris.push([base, base + 1, base + 2]);
        }
        assert!(closed_and_oriented(&soup).is_err(), "a soup has only boundary");
        assert!(closed_and_oriented(&gated(&soup).0).is_ok(), "the weld closes it");
    }

    /// REGRESSION (2026-12-28). Provenance must survive a chain of unions. The
    /// kernel drops degenerate slivers when it imports an operand, and one
    /// dropped sliver once discarded the provenance of the WHOLE operand: 8 of
    /// the `finish (faces from …)` statements on the mast of `sensor_tower`
    /// painted nothing.
    #[test]
    fn a_dropped_sliver_does_not_discard_the_provenance_of_its_operand() {
        use crate::realize::bm_cone;
        let id = |k: u32| crate::select::PROV_BAND + 1 + k;
        let mut chains = 0;
        for k in 0..60u32 {
            // a round flange on a tapered octagonal shaft, at 60 heights
            let mut flange = bm_cone(0.609, 0.609, 0.037, 48);
            for p in flange.pos.iter_mut() {
                p[2] += 0.05 * k as f64 - 1.5;
            }
            flange.stamp(id(0));
            let mut shaft = bm_cone(0.5, 0.35, 4.0, 8);
            shaft.stamp(id(1));
            let mut next = bm_box([5.0, 5.0, 5.0], [6.0, 6.0, 6.0]);
            next.stamp(id(2));
            let welded = boolean(&flange, &shaft, "union").unwrap().unwrap();
            // the gate can refuse this operand (TECH_DEBT); that is not the subject
            let Ok(Some(m)) = boolean(&welded, &next, "union") else { continue };
            chains += 1;
            for q in 0..3 {
                assert!(
                    (0..m.tris.len()).any(|i| m.prov_of(i) == id(q)),
                    "height {k}: no triangle names operand {q}"
                );
            }
        }
        assert!(chains > 30, "only {chains} chains reached the second union");
    }

    /// A rod of radius `r` and length 1.5 through the shaft of
    /// [`a_long_weld_chain_builds_in_each_order`], in the general pose number `k`.
    fn tilted_rod(k: usize) -> Mesh {
        use crate::realize::bm_cone;
        let u = |j: usize| (((k * 7 + j) as f64) * 0.618_033_988_75).fract();
        let r = 0.03 + 0.05 * u(1);
        let mut m = bm_cone(r, r, 1.5, 48);
        let (t, y, z) = (0.4 + 1.1 * u(2), 6.0 * u(3) - 3.0, 2.0 * u(4) - 1.0);
        for p in m.pos.iter_mut() {
            let q = [libm::cos(t) * p[0] + libm::sin(t) * p[2], p[1], libm::cos(t) * p[2] - libm::sin(t) * p[0]];
            *p = [
                libm::cos(y) * q[0] - libm::sin(y) * q[1],
                libm::sin(y) * q[0] + libm::cos(y) * q[1],
                q[2] + z,
            ];
        }
        m
    }

    /// REGRESSION (2026-12-28). The kernel's own output can cross itself by about
    /// 1e-9. The strict test then refused it as the next operand, and one weld
    /// chain in four did not build. Each chain must build, must be closed, and
    /// must have one volume for two orders of the union.
    #[test]
    fn a_long_weld_chain_builds_in_each_order() {
        use crate::realize::bm_cone;
        let mut crossed = 0;
        for chain in 0..5 {
            let rods: Vec<Mesh> = (0..6).map(|i| tilted_rod(chain * 6 + i)).collect();
            let mut volumes = Vec::new();
            for order in [[0, 1, 2, 3, 4, 5], [4, 2, 0, 5, 1, 3]] {
                let mut acc = bm_cone(0.5, 0.35, 4.0, 8);
                for i in order {
                    acc = boolean(&acc, &rods[i], "union")
                        .unwrap_or_else(|e| panic!("chain {chain}, rod {i}: {e}"))
                        .unwrap();
                    assert!(closed_and_oriented(&acc).is_ok(), "chain {chain}, rod {i}");
                    crossed += usize::from(self_intersects(&acc));
                }
                volumes.push(acc.signed_volume());
            }
            assert!((volumes[0] - volumes[1]).abs() < 1e-5, "chain {chain}: {volumes:?}");
        }
        assert!(crossed > 0, "the fixture no longer holds the defect");
    }

    /// A build does not measure the crossings that the gate accepts, and a review
    /// does. The measurement changes no bit of the mesh.
    #[test]
    fn only_a_review_measures_the_accepted_crossings() {
        use crate::realize::bm_cone;
        let build = || {
            take_admitted_crossing();
            let mut out = Vec::new();
            for chain in 0..5 {
                let mut acc = bm_cone(0.5, 0.35, 4.0, 8);
                for i in 0..6 {
                    acc = boolean(&acc, &tilted_rod(chain * 6 + i), "union").unwrap().unwrap();
                }
                out.push(acc.fingerprint());
            }
            (out, take_admitted_crossing())
        };
        let (plain, none) = build();
        let (measured, some) = measuring(build);
        assert_eq!(plain, measured);
        assert!(none.is_none());
        assert!(some.is_some(), "the fixture no longer holds the defect");
        assert!(build().1.is_none(), "the measurement ends with the review");
    }

    /// The exemption belongs to the kernel's output alone. An edit after the
    /// boolean ends it, and a pose keeps it.
    #[test]
    fn an_edit_ends_the_exemption_of_a_kernel_output() {
        let a = bm_box([0.0; 3], [1.0; 3]);
        let b = bm_box([0.5; 3], [2.0; 3]);
        let mut m = boolean(&a, &b, "union").unwrap().unwrap();
        assert!(m.is_kernel_output());
        m.transform(&Mat4::IDENT);
        assert!(m.is_kernel_output(), "a pose keeps it");
        let mut moved = m.clone();
        moved.pos[0][0] += 0.25;
        assert!(!moved.is_kernel_output(), "a moved vertex ends it");
        // a concatenation that really crosses is still refused
        let mut joined = m.clone();
        joined.extend(&bm_box([0.25; 3], [1.5; 3]));
        assert!(!joined.is_kernel_output());
        assert!(boolean(&joined, &bm_box([-5.0; 3], [5.0; 3]), "intersect")
            .unwrap_err()
            .contains("self-intersects"));
    }

    /// The sum of the absolute areas of the triangles that lie in the plane
    /// `z = z0`, and the absolute value of the sum of their signed areas. The
    /// two agree when the face has no fold.
    fn face_areas(m: &Mesh, z0: f64) -> (f64, f64) {
        let (mut absolute, mut signed) = (0.0f64, 0.0f64);
        for t in &m.tris {
            let v = t.map(|i| m.pos[i as usize]);
            if v.iter().all(|p| (p[2] - z0).abs() < 1e-6) {
                let a = 0.5 * cross3(sub3(v[1], v[0]), sub3(v[2], v[0]))[2];
                absolute += a.abs();
                signed += a;
            }
        }
        (absolute, signed.abs())
    }

    /// REGRESSION (2026-12-28). A drilled plate must keep its holes open on both
    /// faces. `manifold-rust` 0.9.2 joined the holes of a face to its outline in
    /// contour order and not from right to left, so one face of this plate had
    /// 3.03 times its own area and covered the holes. The volume was correct.
    #[test]
    fn a_drilled_plate_has_no_folded_face() {
        use crate::realize::bm_cone;
        // one boolean cuts all 36 holes, so the kernel fills a face with 36 holes
        let mut drills = Mesh::new();
        for i in 0..36 {
            let mut drill = bm_cone(0.08, 0.08, 1.0, 12);
            for p in drill.pos.iter_mut() {
                p[0] += 0.3 * (i % 6) as f64 - 0.75;
                p[1] += 0.3 * (i / 6) as f64 - 0.75;
            }
            drills.extend(&drill);
        }
        let plate = bm_box([-1.0, -1.0, -0.05], [1.0, 1.0, 0.05]);
        let plate = boolean(&plate, &drills, "diff").unwrap().unwrap();
        let hole = 6.0 * 0.08 * 0.08 * libm::sin(std::f64::consts::TAU / 12.0);
        for z0 in [-0.05, 0.05] {
            let (absolute, signed) = face_areas(&plate, z0);
            assert!((signed - (4.0 - 36.0 * hole)).abs() < 1e-5, "z = {z0}: area {signed}");
            assert!((absolute - signed).abs() < 1e-5, "z = {z0}: {absolute} against {signed}");
        }
    }

    /// The same defect on the 2-D route: a flat region with a ring of holes.
    #[test]
    fn a_perforated_region_has_no_folded_fill() {
        use crate::realize::bm_disc;
        for holes in [2, 3, 5, 12, 24, 40] {
            let mut sheet = bm_disc(1.0, 48);
            for i in 0..holes {
                let a = std::f64::consts::TAU * i as f64 / holes as f64;
                let mut punch = bm_disc(0.04, 6);
                for p in punch.pos.iter_mut() {
                    p[0] += 0.7 * libm::cos(a);
                    p[1] += 0.7 * libm::sin(a);
                }
                sheet = planar_boolean(&sheet, &punch, "diff").unwrap().unwrap().unwrap();
            }
            let tau = std::f64::consts::TAU;
            let want = 24.0 * libm::sin(tau / 48.0) - 3.0 * 0.0016 * libm::sin(tau / 6.0) * holes as f64;
            let (absolute, signed) = face_areas(&sheet, 0.0);
            assert!((signed - want).abs() < 1e-5, "{holes} holes: area {signed}, want {want}");
            assert!((absolute - signed).abs() < 1e-5, "{holes} holes: {absolute} against {signed}");
        }
    }

    #[test]
    fn a_tangent_pair_is_not_a_self_intersection() {
        // the `fuel_depot` class: two solids that TOUCH on a face. The gate
        // rejects a CROSSING, never a touch, so this operand goes through.
        let mut m = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = bm_box([1.0, 0.0, 0.0], [2.0, 1.0, 1.0]);
        m.extend(&b);
        let w = weld(&m);
        assert!(!self_intersects(&w));
    }

    #[test]
    fn a_crossing_pair_is_a_self_intersection() {
        let mut m = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = bm_box([0.5, 0.5, 0.5], [2.0, 2.0, 2.0]);
        m.extend(&b);
        let w = weld(&m);
        assert!(self_intersects(&w));
        let solid = bm_box([-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]);
        assert!(boolean(&m, &solid, "intersect")
            .unwrap_err()
            .contains("self-intersects"));
    }

    #[test]
    fn the_planar_leg_is_a_two_dimensional_set_operation() {
        use crate::realize::bm_quad;
        let a = bm_quad(2.0, 2.0);
        let mut b = bm_quad(2.0, 2.0);
        for p in b.pos.iter_mut() {
            p[0] += 1.0;
        }
        let m = planar_boolean(&a, &b, "intersect").unwrap().unwrap().unwrap();
        // 1 × 2 overlap, still flat.
        let area: f64 = m
            .tris
            .iter()
            .map(|t| {
                let (x, y, z) = (
                    m.pos[t[0] as usize],
                    m.pos[t[1] as usize],
                    m.pos[t[2] as usize],
                );
                0.5 * dot3(cross3(sub3(y, x), sub3(z, x)), [0.0, 0.0, 1.0]).abs()
            })
            .sum();
        assert!((area - 2.0).abs() < 1e-5, "overlap area {area}");
        assert_eq!(m.signed_volume(), 0.0);
    }

    #[test]
    fn a_non_coplanar_pair_falls_through_to_the_three_d_route() {
        use crate::realize::bm_quad;
        let a = bm_quad(2.0, 2.0);
        let mut b = bm_quad(2.0, 2.0);
        for p in b.pos.iter_mut() {
            p[2] += 1.0;
        }
        assert!(planar_boolean(&a, &b, "union").is_none());
    }

    #[test]
    fn a_convex_cell_is_the_clipped_box() {
        // one plane through the middle, normal +X: the −X half survives.
        let c = convex_cell(
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 1.0],
            &[([1.0, 0.0, 0.0], [1.0, 0.0, 0.0])],
        )
        .unwrap();
        assert!((c.signed_volume() - 1.0).abs() < 1e-12, "{}", c.signed_volume());
        // and it must be a legal boolean operand: closed, wound outward.
        check_operand(&weld(&c), closed_and_oriented(&weld(&c)), "cell").unwrap();
    }

    #[test]
    fn a_voronoi_style_cell_is_a_legal_boolean_operand() {
        // three oblique bisectors, the shape the fracture dicer actually builds.
        let planes = [
            ([0.3, 0.1, 0.0], [0.6, 0.8, 0.0]),
            ([-0.2, 0.25, 0.1], [-0.5, 0.5, 0.6]),
            ([0.0, -0.3, -0.2], [0.1, -0.9, -0.4]),
        ];
        let c = convex_cell([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0], &planes).unwrap();
        check_operand(&weld(&c), closed_and_oriented(&weld(&c)), "cell").unwrap();
        assert!(c.signed_volume() > 0.0);
    }

    #[test]
    fn a_cell_cut_entirely_away_is_none() {
        assert!(convex_cell(
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            &[([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0])]
        )
        .is_none());
    }

    #[test]
    fn the_union_fold_is_sequential_and_left_associated() {
        let boxes: Vec<Mesh> = (0..3)
            .map(|i| bm_box([i as f64 * 0.5, 0.0, 0.0], [i as f64 * 0.5 + 1.0, 1.0, 1.0]))
            .collect();
        let m = fold_union(&boxes).unwrap().unwrap();
        assert!((m.signed_volume() - 2.0).abs() < 1e-6, "{}", m.signed_volume());
    }
}

#[cfg(test)]
mod cavity_tests {
    use super::*;
    use crate::realize::bm_box;

    /// A cube-in-cube shell: the outer island outward, the inner island
    /// wound INWARD — the two-island mesh `shell()` denotes.
    fn shell_cube() -> Mesh {
        let mut m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let mut inner = bm_box([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
        inner.flip();
        m.extend(&inner);
        m
    }

    #[test]
    fn union_keeps_an_operand_cavity_negative() {
        // ruling B's test: shell ∪ disjoint cube → the cavity island stays
        // NEGATIVE and the total is wall + cube, not wall + cavity + cube.
        let a = shell_cube();
        assert!((a.signed_volume() - 7.0).abs() < 1e-9);
        let b = bm_box([2.0, -0.2, -0.2], [2.4, 0.2, 0.2]); // volume 0.064
        let out = boolean(&a, &b, "union").unwrap().unwrap();
        let islands = tri_islands(&out);
        assert_eq!(islands.len(), 3, "outer + cavity + cube");
        let mut vols: Vec<f64> = islands.iter().map(|i| island_volume(&out, i)).collect();
        vols.sort_by(f64::total_cmp);
        assert!(vols[0] < 0.0, "the cavity island must stay negative: {vols:?}");
        assert!((vols[0] + 1.0).abs() < 1e-5, "cavity is the unit cube: {vols:?}");
        assert!((out.signed_volume() - 7.064).abs() < 1e-4, "{}", out.signed_volume());
    }

    #[test]
    fn subtract_created_cavity_stays_negative() {
        // a fully enclosed subtraction: the kernel's own (correct) inward
        // island must survive the repair pass.
        let big = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let small = bm_box([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
        let out = boolean(&big, &small, "diff").unwrap().unwrap();
        let islands = tri_islands(&out);
        assert_eq!(islands.len(), 2, "outer + cavity");
        let mut vols: Vec<f64> = islands.iter().map(|i| island_volume(&out, i)).collect();
        vols.sort_by(f64::total_cmp);
        assert!(vols[0] < 0.0, "the subtract cavity must be negative: {vols:?}");
        assert!((out.signed_volume() - 7.0).abs() < 1e-9, "{}", out.signed_volume());
    }
}

#[cfg(test)]
mod row_cost {
    use super::*;
    use crate::shade::{solidify_field, GIVEN};

    /// `n` flat 24-gons in a row, each with its outline and its texture map.
    fn row(n: usize) -> Mesh {
        let mut m = Mesh::new();
        for i in 0..n {
            let at = |k: u32| {
                let t = k as f64 * std::f64::consts::TAU / 24.0;
                ([0.3 * i as f64 + 0.1 * t.cos(), 0.1 * t.sin(), 0.0], [-t.sin(), t.cos(), 0.0])
            };
            let v0 = m.pos.len() as u32;
            (0..24).for_each(|k| {
                m.vert(at(k).0);
            });
            m.tris.extend((1..23).map(|k| [v0, v0 + k, v0 + k + 1]));
            for k in 0..24 {
                let ((a, ta), (b, tb)) = (at(k), at(k + 1));
                m.field.push_rim(a, b, (ta, tb));
            }
        }
        let maps = vec![Mat4::translate([1.0, 0.0, 0.0]); m.tris.len()];
        m.set_tex_maps(&maps);
        m
    }

    fn given(f: impl FnOnce()) -> usize {
        GIVEN.with(|g| g.set(0));
        f();
        GIVEN.with(|g| g.get())
    }

    /// Each search was a scan of all triangles or of all rims, so a table top with
    /// a border of 14 ornaments took 34 s. The test counts what the tree gives to a
    /// search, because a time is not stable on a slow runner. A scan makes the count 0.
    #[test]
    fn twice_the_row_is_about_twice_the_work() {
        let cut = |n: usize| {
            let (w, r) = (0.3 * n as f64, row(n));
            let mut plate = Mesh::new();
            for p in [[-0.2, -0.2, 0.0], [w, -0.2, 0.0], [w, 0.2, 0.0], [-0.2, 0.2, 0.0]] {
                plate.vert(p);
            }
            plate.tris = vec![[0, 1, 2], [0, 2, 3]];
            given(|| {
                let out = planar_boolean(&r, &plate, "union").unwrap().unwrap().unwrap();
                assert!(!out.tex.is_empty());
                let out = planar_boolean(&r, &plate, "intersect").unwrap().unwrap().unwrap();
                assert_eq!(out.tris.len(), r.tris.len());
            })
        };
        let wall = |n: usize| {
            let r = row(n);
            let mut out = Mesh::new();
            out.pos = r.pos.iter().map(|p| [p[0], p[1], 0.1]).chain(r.pos.iter().copied()).collect();
            given(|| solidify_field(&r, &mut out))
        };
        for (what, work) in [("cut", &cut as &dyn Fn(usize) -> usize), ("wall", &wall)] {
            let (one, two) = (work(40), work(80));
            assert!(one > 0, "{what}: the search does not use the tree");
            assert!(two as f64 <= 2.4 * one as f64, "{what}: {one} for 40, {two} for 80");
        }
    }
}
