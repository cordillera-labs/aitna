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
//! [`Mesh::signed_volume`]: crate::realize::Mesh::signed_volume

use crate::mat4::{Mat4, Vec3};
use crate::realize::Mesh;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error, MeshGL, OpType};
use std::collections::HashMap;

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
    let mut map: HashMap<[u32; 3], u32> = HashMap::new();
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
fn gated(m: &Mesh) -> Mesh {
    let q = quantized(m);
    if closed_and_oriented(&q).is_ok() {
        return q;
    }
    weld(m)
}

/// Why an operand cannot go to the kernel — the message the CLI reports and
/// `mesh_equiv` groups the SKIP under.
fn closed_and_oriented(m: &Mesh) -> Result<(), String> {
    // Every DIRECTED edge appears exactly once, and its reverse appears exactly
    // once: that is "closed" and "consistently wound" in one pass, with no
    // tolerance anywhere. A boundary edge (no reverse) or a doubled directed
    // edge (two faces wound the same way across it) both fail.
    let mut dir: HashMap<(u32, u32), i32> = HashMap::new();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *dir.entry((a, b)).or_insert(0) += 1;
        }
    }
    for (&(a, b), &n) in &dir {
        if n != 1 {
            return Err("a directed edge is used twice".into());
        }
        if dir.get(&(b, a)).copied().unwrap_or(0) != 1 {
            return Err("an edge has no opposite face".into());
        }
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
/// Broadphase is a uniform grid over triangle AABBs, so the cost is linear in
/// the triangle count for the meshes this corpus builds.
fn self_intersects(m: &Mesh) -> bool {
    let mut hit = false;
    each_crossing(m, &mut |_, _| {
        hit = true;
        true
    });
    hit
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
    // `each_crossing` walks a hash map, so its order changes from run to run, and the
    // rounding of a sum follows the order. The sorted terms have one sum.
    let mut depth = 0.0f64;
    let mut terms: Vec<f64> = Vec::new();
    each_crossing(m, &mut |d, area| {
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
fn each_crossing(m: &Mesh, visit: &mut dyn FnMut(f64, f64) -> bool) {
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
    let crosses = |(i, j): (usize, usize), visit: &mut dyn FnMut(f64, f64) -> bool| {
        let (p, q) = (tri(i), tri(j));
        tris_cross(p, q).is_some_and(|d| visit(d, area(p).min(area(q))))
    };
    // grid cell = the mean triangle AABB diagonal, so each triangle lands in a
    // handful of cells.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut span = 0.0f64;
    let boxes: Vec<([f64; 3], [f64; 3])> = (0..n)
        .map(|i| {
            let p = tri(i);
            let mut l = p[0];
            let mut h = p[0];
            for q in &p[1..] {
                for k in 0..3 {
                    l[k] = l[k].min(q[k]);
                    h[k] = h[k].max(q[k]);
                }
            }
            for k in 0..3 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(h[k]);
                span += h[k] - l[k];
            }
            (l, h)
        })
        .collect();
    let cell = (span / (3.0 * n as f64)).max(1e-9);
    let key = |p: [f64; 3]| {
        [
            ((p[0] - lo[0]) / cell).floor() as i64,
            ((p[1] - lo[1]) / cell).floor() as i64,
            ((p[2] - lo[2]) / cell).floor() as i64,
        ]
    };
    // a triangle spanning more than this many cells is binned by its whole AABB
    // corner span anyway; the guard keeps a sliver triangle from exploding the
    // grid.
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut tested: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for (i, &(l, h)) in boxes.iter().enumerate() {
        let (kl, kh) = (key(l), key(h));
        let cells = (kh[0] - kl[0] + 1) * (kh[1] - kl[1] + 1) * (kh[2] - kl[2] + 1);
        if cells > 4096 {
            // too coarse a grid for this triangle — compare it against all.
            for j in 0..n {
                if j != i && !share_vertex(m.tris[i], m.tris[j]) {
                    let pair = if i < j { (i, j) } else { (j, i) };
                    if !tested.insert(pair) {
                        continue;
                    }
                    if crosses(pair, &mut *visit) {
                        return;
                    }
                }
            }
            continue;
        }
        for x in kl[0]..=kh[0] {
            for y in kl[1]..=kh[1] {
                for z in kl[2]..=kh[2] {
                    grid.entry([x, y, z]).or_default().push(i);
                }
            }
        }
    }
    for bucket in grid.values() {
        for (ai, &i) in bucket.iter().enumerate() {
            for &j in &bucket[ai + 1..] {
                if share_vertex(m.tris[i], m.tris[j]) {
                    continue;
                }
                let (bi, bj) = (boxes[i], boxes[j]);
                if (0..3).any(|k| bi.1[k] < bj.0[k] || bj.1[k] < bi.0[k]) {
                    continue;
                }
                let pair = if i < j { (i, j) } else { (j, i) };
                if !tested.insert(pair) {
                    continue;
                }
                if crosses(pair, &mut *visit) {
                    return;
                }
            }
        }
    }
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
        if inside {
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

/// Does `m` cross itself? The exact proper-crossing predicate of
/// [`self_intersects`], published for the realizer's sweep refusal — a swept
/// skin that folds through itself is refused at the SWEEP, with the same
/// predicate the kernel would later apply to it as an operand.
pub(crate) fn self_crosses(m: &Mesh) -> bool {
    self_intersects(m)
}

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
    check_operand(&gated(m), "").is_ok()
}

/// The full input gate, on the WELDED mesh: closed, consistently wound,
/// non-degenerate in volume, and free of self-crossings.
fn check_operand(m: &Mesh, which: &str) -> Result<(), String> {
    check_closed(m, which)?;
    if self_intersects(m) {
        return Err(format!("boolean operand {which} self-intersects"));
    }
    Ok(())
}

/// The part of [`check_operand`] that each operand must pass: closed,
/// consistently wound, and not zero-thickness.
fn check_closed(m: &Mesh, which: &str) -> Result<(), String> {
    if m.tris.is_empty() {
        return Err(format!("boolean operand {which} has no triangles"));
    }
    closed_and_oriented(m).map_err(|why| {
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
fn to_kernel(m: &Mesh, which: &str) -> Result<Operand, String> {
    let w = gated(m);
    // The kernel's own output is exempt from the crossing test, and from that test
    // alone (DECISIONS, "The kernel's own output skips the crossing test").
    if m.is_kernel_output() {
        check_closed(&w, which)?;
        let measured = MEASURE.with(std::cell::Cell::get).then(|| crossing(&w));
        if let Some(c) = measured.flatten() {
            ADMITTED.with(|x| {
                if x.get().is_none_or(|old| old.depth < c.depth) {
                    x.set(Some(c));
                }
            });
        }
    } else {
        check_operand(&w, which)?;
    }
    let mesh = MeshGL {
        num_prop: 3,
        vert_properties: w
            .pos
            .iter()
            .flat_map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect(),
        tri_verts: w.tris.iter().flat_map(|t| [t[0], t[1], t[2]]).collect(),
        ..Default::default()
    };
    let man = Manifold::from_mesh_gl(&mesh);
    match man.status() {
        Error::NoError => {}
        e => {
            return Err(format!(
                "boolean operand {which} rejected by the kernel: {}",
                e.to_str()
            ))
        }
    }
    if w.prov.is_empty() {
        return Ok(Operand { man, tagged: false });
    }
    // The SECOND import carries the ids. See [`per_face_ids`] for why the port
    // pays for two imports rather than stamping its own per-triangle ids
    // straight in.
    let Some(face_id) = per_face_ids(&man, &w) else {
        return Ok(Operand { man, tagged: false });
    };
    let tagged = MeshGL { face_id, ..mesh };
    let man2 = Manifold::from_mesh_gl(&tagged);
    match man2.status() {
        Error::NoError => Ok(Operand {
            man: man2,
            tagged: true,
        }),
        _ => Ok(Operand { man, tagged: false }),
    }
}

/// One imported operand: the kernel handle, and whether it carried provenance in.
struct Operand {
    man: Manifold,
    tagged: bool,
}

/// The `face_id` to import each of `w`'s triangles with: the provenance id of
/// the KERNEL's own coplanar face that triangle belongs to.
///
/// **Why the id must be constant across a face.** `face_id` is not an inert
/// tag. `TriRef::same_face` compares it, and `edge_op::collapse_edge` refuses to
/// collapse an edge between two triangles that are not the same face
/// (`edge_op.rs:200-205`). Give two triangles of ONE face two different ids and
/// the kernel keeps degenerate geometry it would otherwise remove: MEASURED on
/// `assets/lib/u_joint.aitna::cardan__upper_fork`, a per-TRIANGLE id yields 1680
/// vertices where the untagged import yields 1656. An id that is constant across
/// each coplanar face leaves `same_face` exactly as it was, because two
/// triangles of one face agree on it and two triangles of different faces
/// already differ in `coplanar_id`.
///
/// The kernel's own faces are what the port must group by, not the port's
/// ([`crate::region::merge`] answers a nearby question with its own tolerance,
/// which is not the same answer). So the operand is imported ONCE untagged, its
/// `coplanar_id` per triangle is read back through `get_mesh_gl`, and the second
/// import carries one id per face. The pairing between a kernel triangle and a
/// port triangle is by QUANTIZED POSITION — the coordinates both sides hold, bit
/// for bit.
///
/// This is also the reference's own granularity: `aitna_prov` is a per-FACE
/// Blender attribute, so a per-face id is parity, not a compromise.
///
/// **A triangle without a partner keeps its own id.** On import the kernel
/// removes degenerate triangles, so an operand that is itself a boolean result
/// often has a few slivers with no kernel triangle. Such a sliver takes its own
/// provenance id, and every paired triangle takes the id of its face. The rule
/// was once all or nothing: ONE dropped sliver discarded the provenance of the
/// whole operand, and each `finish (faces from …)` on it then painted nothing.
/// `None` remains for a kernel mesh that carries no face ids at all.
fn per_face_ids(man: &Manifold, w: &Mesh) -> Option<Vec<u32>> {
    let g = man.get_mesh_gl(-1);
    let np = g.num_prop as usize;
    let num_tri = g.tri_verts.len() / 3;
    if g.face_id.len() != num_tri {
        return None;
    }
    let mut by_key: HashMap<[[u32; 3]; 3], usize> = HashMap::new();
    for (i, t) in w.tris.iter().enumerate() {
        let k = tri_key([
            pos_key(w.pos[t[0] as usize]),
            pos_key(w.pos[t[1] as usize]),
            pos_key(w.pos[t[2] as usize]),
        ]);
        // of two identical triangles the FIRST one pairs, by index
        by_key.entry(k).or_insert(i);
    }
    let vert = |v: u32| -> [u32; 3] {
        let o = v as usize * np;
        [
            f32_key(g.vert_properties[o]),
            f32_key(g.vert_properties[o + 1]),
            f32_key(g.vert_properties[o + 2]),
        ]
    };
    let mut out: Vec<u32> = (0..w.tris.len()).map(|i| w.prov_of(i)).collect();
    let mut face_prov: HashMap<u32, u32> = HashMap::new();
    for (j, t) in g.tri_verts.as_chunks::<3>().0.iter().enumerate() {
        let k = tri_key([vert(t[0]), vert(t[1]), vert(t[2])]);
        let Some(&i) = by_key.get(&k) else { continue };
        // FIRST triangle wins, by kernel triangle index: one coplanar face is
        // normally one node's work, and where two nodes DO contribute coplanar
        // triangles to one face the choice must still be deterministic.
        out[i] = *face_prov.entry(g.face_id[j]).or_insert(w.prov_of(i));
    }
    Some(out)
}

/// A triangle's position key, rotated so the smallest vertex key comes first.
/// The rotation is winding-preserving, so two triangles pair only when they are
/// the same triangle wound the same way.
fn tri_key(k: [[u32; 3]; 3]) -> [[u32; 3]; 3] {
    let s = (0..3).min_by_key(|&i| k[i]).unwrap_or(0);
    [k[s], k[(s + 1) % 3], k[(s + 2) % 3]]
}

/// A `Manifold` back to the port's mesh, with the kernel's per-triangle face id.
/// Reads the TRIANGLE LIST, never `is_empty()` — a coplanar intersection returns
/// a non-empty zero-volume shell, so `is_empty()` is not an emptiness test.
fn from_kernel(man: &Manifold) -> (Mesh, Vec<u32>) {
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
    for t in g.tri_verts.as_chunks::<3>().0 {
        out.tris.push([t[0], t[1], t[2]]);
    }
    (out, g.face_id)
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
    let mut owner: HashMap<[u32; 3], usize> = HashMap::new();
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
    let mut by_root: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        by_root.entry(r).or_default().push(i);
    }
    let mut islands: Vec<Vec<usize>> = by_root.into_values().collect();
    islands.sort_by_key(|isl| isl[0]);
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

/// The kernel id of each `(provenance id, texture map)` PAIR a boolean's
/// operands carry, and the way back from an id to its pair.
type PairBack = HashMap<u32, (u32, Mat4)>;

/// Copies of `a` and `b` whose provenance layer holds one kernel id per
/// `(provenance id, texture map)` pair, and no texture layer — so the pair
/// rides the ONE channel the kernel carries, `face_id`, through the same
/// [`gated`] and [`per_face_ids`] path the provenance id takes (R18). `None`
/// when neither operand has a texture layer: the provenance ids then go to the
/// kernel exactly as before, unchanged.
///
/// The id of a pair is the provenance id itself when that id occurs with ONE
/// map in this boolean, so a boolean with no placement below it sends the
/// kernel the same ids as before. A provenance id that occurs with two maps
/// (one node's triangles under two placements, say), and an UNSET id with a
/// non-identity map, take a fresh id in the [`crate::select::PROV_BAND`] that
/// no operand's provenance id uses, so [`crate::select::is_prov_id`] still
/// tells it from a kernel `coplanar_id`.
///
/// The first triangle of a kernel face still decides that face's id
/// ([`per_face_ids`]), so the pair is constant across a face, and `same_face`
/// in the kernel sees the same partition as before. The geometry does not
/// change.
fn pair_ids(a: &Mesh, b: &Mesh) -> Option<(Mesh, Mesh, PairBack)> {
    if a.tex.is_empty() && b.tex.is_empty() {
        return None;
    }
    type Key = (u32, [u64; 16]);
    let key = |m: &Mesh, i: usize| -> (Key, Mat4) {
        let t = m.tex_of(i);
        ((m.prov_of(i), t.m.map(f64::to_bits)), t)
    };
    // the distinct pairs, in triangle order over `a` then `b`
    let mut order: Vec<(Key, Mat4)> = Vec::new();
    let mut seen: std::collections::HashSet<Key> = std::collections::HashSet::new();
    let mut maps_of: HashMap<u32, usize> = HashMap::new();
    for m in [a, b] {
        for i in 0..m.tris.len() {
            let (k, t) = key(m, i);
            if seen.insert(k) {
                *maps_of.entry(k.0).or_insert(0) += 1;
                order.push((k, t));
            }
        }
    }
    let used: std::collections::HashSet<u32> = maps_of.keys().copied().collect();
    let mut next = crate::select::PROV_BAND;
    let mut id_of: HashMap<Key, u32> = HashMap::new();
    let mut back: PairBack = HashMap::new();
    for (k, t) in order {
        let (prov, _) = k;
        let id = if prov != crate::realize::PROV_UNSET && maps_of[&prov] == 1 {
            prov
        } else if prov == crate::realize::PROV_UNSET && t == Mat4::IDENT {
            crate::realize::PROV_UNSET
        } else {
            while used.contains(&next) || back.contains_key(&next) {
                next += 1;
            }
            next
        };
        id_of.insert(k, id);
        back.insert(id, (prov, t));
    }
    let relabel = |m: &Mesh| -> Mesh {
        let ids: Vec<u32> = (0..m.tris.len()).map(|i| id_of[&key(m, i).0]).collect();
        let mut out = Mesh {
            pos: m.pos.clone(),
            tris: m.tris.clone(),
            kernel_mark: m.kernel_mark, // the same positions and triangles
            ..Mesh::default()
        };
        if ids.iter().any(|&i| i != crate::realize::PROV_UNSET) {
            out.set_prov(ids);
        }
        out
    };
    Some((relabel(a), relabel(b), back))
}

/// ONE 3-D boolean, gated both sides, forced, and read back.
///
/// `Ok(None)` is an EMPTY result — the whole solid was cut away. Emptiness is
/// read from `volume()`, never from `is_empty()`; a zero-volume shell that the
/// kernel still reports as non-empty carries no solid and no gated metric.
pub fn boolean(a: &Mesh, b: &Mesh, op: &str) -> Result<Option<Mesh>, String> {
    let ty = op_type(op)?;
    // the texture layer rides the provenance channel as a pair (see
    // [`pair_ids`]); with no texture layer the operands go in as they are
    let paired = pair_ids(a, b);
    let (oa, ob) = match &paired {
        Some((x, y, _)) => (x, y),
        None => (a, b),
    };
    let ka = to_kernel(oa, "a")?;
    let kb = to_kernel(ob, "b")?;

    // Eager: `Manifold::boolean` resolves to a triangle mesh here, on this line.
    let res = ka.man.boolean(&kb.man, ty);
    match res.status() {
        Error::NoError => {}
        e => return Err(format!("kernel boolean failed: {}", e.to_str())),
    }
    if res.volume() == 0.0 {
        return Ok(None);
    }
    let (mut out, face_ids) = from_kernel(&res);
    if out.tris.is_empty() {
        return Ok(None);
    }
    // The provenance carry: an output triangle's face id is the port's own id
    // when the operand triangle behind it carried one, and the kernel's
    // `coplanar_id` when it did not. A value outside the provenance band is the
    // second case — a triangle the boolean itself minted — and it stays UNSET,
    // so the realizer's bottom-up stamp claims it for the boolean node, exactly
    // as `realize.py::_stamp_prov` does.
    if (ka.tagged || kb.tagged) && face_ids.len() == out.tris.len() {
        let carried: Vec<u32> = face_ids
            .iter()
            .map(|&f| {
                if crate::select::is_prov_id(f) {
                    f
                } else {
                    crate::realize::PROV_UNSET
                }
            })
            .collect();
        match &paired {
            None => out.set_prov(carried),
            Some((_, _, back)) => {
                // each kernel id back to its pair; an id outside the band, or
                // one no pair names, is a triangle no operand claimed
                let unset = (crate::realize::PROV_UNSET, Mat4::IDENT);
                let pairs: Vec<(u32, Mat4)> = carried
                    .iter()
                    .map(|f| back.get(f).cloned().unwrap_or_else(|| unset.clone()))
                    .collect();
                let prov: Vec<u32> = pairs.iter().map(|p| p.0).collect();
                if prov.iter().any(|&p| p != crate::realize::PROV_UNSET) {
                    out.set_prov(prov);
                }
                let maps: Vec<Mat4> = pairs.iter().map(|p| p.1.clone()).collect();
                out.set_tex_maps(&maps);
            }
        }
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
    out.field = both_fields(a, b);
    Ok(Some(out))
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
        crate::realize::boundary_loops_of(m)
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
    out.field = both_fields(a, b);
    Ok(Some(out))
}

/// The normal field of a boolean: the fields of both operands. A piece of a cut
/// face lies in the facet it came from, and `shade::corner_normals` finds it
/// there, so the kernel needs no new face id.
fn both_fields(a: &Mesh, b: &Mesh) -> crate::shade::NormalField {
    let mut f = a.field.clone();
    f.extend(&b.field);
    f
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
        assert!(closed_and_oriented(&gated(&pinch)).is_ok(), "the gate does not");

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
        assert!(closed_and_oriented(&gated(&soup)).is_ok(), "the weld closes it");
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
        check_operand(&weld(&c), "cell").unwrap();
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
        check_operand(&weld(&c), "cell").unwrap();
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
