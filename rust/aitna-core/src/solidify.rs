//! The solidify family — `Extrude` (and its `thicken` spelling), `Shell`, and
//! the OPEN-surface leg of `Offset`.
//!
//! This is Part 6 step 5 of the realizer port (plan
//! `agent-plans/2026-08-03-realizer-port.md`), first half: the mesh-local
//! MODIFIER algorithms that no CSG kernel supplies. The reference drives
//! Blender's SOLIDIFY modifier (`realize.py::_solidify`, `_shell`) and a
//! hand-written per-vertex pass (`realize.py::_surface_offset`).
//!
//! Ruling Q-b (`DECISIONS.md`, "Realizer port: five Part-7 rulings ratified")
//! forbids a port FROM Blender's source, which is GPL. So the rules below come
//! from BLACK-BOX MEASUREMENT of Blender 5.2 — a probe that builds a mesh,
//! applies the modifier, and reads the coordinates back. Each measured rule is
//! stated with the case that fixes it:
//!
//! * **The offset direction.** With `offset = 1.0` the result occupies the slab
//!   between the original surface and the surface displaced by `+t` along the
//!   vertex normal. Measured on a `[-1,1]²` quad in the XY plane, normal `+Z`,
//!   `t = 0.5`: the two shells land at `z = 0` and `z = 0.5`. A closed cube of
//!   side 2 with `t = 0.2` grows OUTWARD, to `±1.2` — a `shell` therefore adds
//!   a wall outside the original surface; it does not hollow the solid inward.
//! * **The winding.** The shell on the `+n̂` side keeps the input winding; the
//!   other shell is reversed. A NEGATIVE `t` swaps the two, which is one flip of
//!   the whole result.
//! * **The rim.** Each boundary edge `a → b` of the input, in its own face's
//!   loop direction, becomes the quad `[b⁺, a⁺, a⁰, b⁰]` (`⁺` = the displaced
//!   copy, `⁰` = the original).
//! * **The vertex normal** is the CORNER-ANGLE-weighted sum of the face
//!   normals. Measured against an irregular pyramid and a quad+triangle pair:
//!   area weighting and uniform weighting both miss by 1e-1, angle weighting
//!   matches to f32 rounding (8e-6).
//! * **Even thickness** (`use_even_offset`, which `_shell` sets and `_solidify`
//!   does not) scales each vertex's displacement by
//!   `s = Σ_c w_c / |n̂·f̂_c| ÷ Σ_c w_c`, over the mesh CORNERS `c` at that
//!   vertex, with the weight `w_c = |π − θ_c|` on the corner's interior angle
//!   `θ_c` — the TURN angle, not the interior angle. Fitted on an irregular
//!   pyramid and two triangles at a shared edge, where the interior-angle,
//!   area, uniform and inverse-angle weightings all miss by 1e-3 to 6e-2 and the
//!   turn-angle weighting reproduces every measured vertex to 6 decimal places.
//!
//! **What the triangulation costs.** The reference solidifies an n-gon mesh;
//! this port solidifies its triangulation ([`crate::realize::Mesh`] carries
//! triangles only). Two of the rules are INVARIANT under that, and one is not:
//!
//! * the boundary edge set is invariant — a triangulation diagonal is interior,
//!   so it is used by two triangles;
//! * the angle-weighted vertex normal is invariant for a PLANAR face — the
//!   triangles' normals equal the polygon's, and their corner angles at a vertex
//!   sum to the polygon's corner angle there;
//! * the even-thickness weight is NOT invariant — `π − θ` is not additive, so
//!   splitting one corner of angle `θ` into two of `θ₁ + θ₂ = θ` changes the
//!   weight from `π − θ` to `2π − θ`. Measured on `cyl(0.12, 0.3) |>
//!   shell(0.01)`, that is a FIRST-order error (1.8e-4 on a 0.13 radius), not a
//!   rounding one, because the cap is the face whose normal is furthest from
//!   the vertex normal and the fan multiplies its weight by the fan's triangle
//!   count. [`even_scales`] therefore merges the corners at a vertex BY PLANE
//!   before it weights them, which restores the n-gon angle exactly.
//!
//! All of this holds for planar faces. A NON-PLANAR quad has one normal in the
//! reference, and its two triangles have two. So the vertex normal reads the quad
//! itself ([`for_each_corner`]).
//!
//! The plane merge reconstructs the reference's face wherever the reference's
//! face IS a maximal planar region: every prim cap, every box side, every
//! extrusion wall, and every boolean result (the reference runs
//! `dissolve_limit` after each boolean, which merges its coplanar output faces
//! itself). It diverges where the reference SPLITS one plane into several
//! faces of its own — the `sector` prim's triangle fan is the corpus's one
//! example. That residual is inside the ε gate.

use crate::mat4::Vec3;
use crate::realize::Mesh;

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn muls(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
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

/// The angle between two vectors, through `atan2(|a×b|, a·b)` — stable at both
/// ends of the range, where `acos` of a dot product is not.
fn angle_between(a: Vec3, b: Vec3) -> f64 {
    libm::atan2(norm(cross(a, b)), dot(a, b))
}

/// One triangle's unit normal.
fn tri_normal(m: &Mesh, t: [u32; 3]) -> Vec3 {
    let (a, b, c) = (
        m.pos[t[0] as usize],
        m.pos[t[1] as usize],
        m.pos[t[2] as usize],
    );
    unit(cross(sub(b, a), sub(c, a)))
}

/// The CORNER-ANGLE-weighted vertex normals — Blender's mesh vertex normal,
/// measured (see the module docstring).
pub fn vertex_normals(m: &Mesh) -> Vec<Vec3> {
    let mut acc = vec![[0.0f64; 3]; m.pos.len()];
    for_each_corner(m, |i, fnrm, ang| acc[i] = add(acc[i], muls(fnrm, ang)));
    acc.into_iter().map(unit).collect()
}

/// Call `f(vertex, face normal, corner angle)` for each corner of each face. A face is
/// a triangle, or a NON-PLANAR quad of [`Mesh::quads`]: its normal is the cross product
/// of its diagonals, which is what the reference reads. The two triangles of a planar
/// quad give the same sums, so it stays two triangles.
fn for_each_corner(m: &Mesh, mut f: impl FnMut(usize, Vec3, f64)) {
    let mut face = |lp: &[u32], fnrm: Vec3| {
        let n = lp.len();
        for (k, &v) in lp.iter().enumerate() {
            let p = m.pos[v as usize];
            let e0 = sub(m.pos[lp[(k + n - 1) % n] as usize], p);
            let e1 = sub(m.pos[lp[(k + 1) % n] as usize], p);
            f(v as usize, fnrm, angle_between(e0, e1));
        }
    };
    let mut quads = m.quads.iter().peekable();
    let mut i = 0;
    while i < m.tris.len() {
        while quads.next_if(|&&q| (q as usize) < i).is_some() {}
        if quads.next_if(|&&q| q as usize == i).is_some() {
            if let Some((lp, n)) = twisted_quad(m, i) {
                face(&lp, n);
                i += 2;
                continue;
            }
        }
        face(&m.tris[i], tri_normal(m, m.tris[i]));
        i += 1;
    }
}

/// The loop and the normal of the quad that the triangles `i` and `i + 1` split, or
/// `None` when it is planar.
fn twisted_quad(m: &Mesh, i: usize) -> Option<([u32; 4], Vec3)> {
    let (a, b) = (*m.tris.get(i)?, *m.tris.get(i + 1)?);
    if dot(tri_normal(m, a), tri_normal(m, b)) > 1.0 - 1e-12 {
        return None;
    }
    // the diagonal runs x → y in `a` and y → x in `b`
    let k = (0..3).find(|&k| !b.contains(&a[(k + 2) % 3]) && b.contains(&a[k]) && b.contains(&a[(k + 1) % 3]))?;
    let (x, y, z) = (a[k], a[(k + 1) % 3], a[(k + 2) % 3]);
    let w = *b.iter().find(|v| !a.contains(v))?;
    let p = |v: u32| m.pos[v as usize];
    Some(([x, w, y, z], unit(cross(sub(p(y), p(x)), sub(p(z), p(w))))))
}

/// The per-vertex EVEN-THICKNESS scale (see the module docstring for the
/// measurement that fixes the weight).
///
/// The corners at a vertex are first MERGED BY PLANE, which is what makes the
/// rule survive triangulation. The weight `|π − θ|` is not additive, so a cap
/// n-gon split into a fan of 46 triangles would contribute 46 weights of
/// `π − θᵢ` where the reference contributes ONE weight of `π − Σθᵢ` — and the
/// cap is exactly the face whose normal is furthest from the vertex normal, so
/// the error is first order. Merging is exact and needs no adjacency walk:
/// every corner at one vertex whose face normal is the same lies in the SAME
/// plane, because a plane through a point with a given normal is unique.
///
/// Measured on `cyl(0.12, 0.3) |> shell(0.01)`, 48 segments: the merged rule
/// reproduces the reference's `max|x| = 0.130037084` and `max|z| =
/// 0.159639627` to 1e-7 (f32 storage), the unmerged one misses by 1.8e-4.
fn even_scales(m: &Mesh, vn: &[Vec3]) -> Vec<f64> {
    // (face normal, summed corner angle) per plane, per vertex.
    let mut planes: Vec<Vec<(Vec3, f64)>> = vec![Vec::new(); m.pos.len()];
    for_each_corner(m, |i, fnrm, ang| {
        match planes[i].iter_mut().find(|(n, _)| dot(*n, fnrm) > 1.0 - 1e-9) {
            Some(slot) => slot.1 += ang,
            None => planes[i].push((fnrm, ang)),
        }
    });
    planes
        .iter()
        .enumerate()
        .map(|(i, corners)| {
            let (mut num, mut den) = (0.0, 0.0);
            for (fnrm, ang) in corners {
                // `|π − θ|`, never a negative weight: the reference reads the
                // TURN between the two edge directions, which is `θ − π` at a
                // reflex corner of a merged planar region.
                let w = (core::f64::consts::PI - ang).abs();
                let d = dot(vn[i], *fnrm).abs();
                // Blender's `shell_v3v3_normalized_to_dist` guards a
                // perpendicular pair with 1.0 rather than dividing by ~0; the
                // same guard keeps a degenerate corner from moving a vertex to
                // infinity.
                num += w * if d < 1e-6 { 1.0 } else { 1.0 / d };
                den += w;
            }
            if den > 0.0 {
                num / den
            } else {
                1.0
            }
        })
        .collect()
}

/// The boundary edges of a triangle mesh — those used by exactly ONE triangle —
/// each in its own triangle's loop direction.
pub(crate) fn boundary_edges(m: &Mesh) -> Vec<(u32, u32)> {
    use std::collections::HashMap;
    let mut seen: HashMap<(u32, u32), (i32, (u32, u32))> = HashMap::new();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            let e = seen.entry(key).or_insert((0, (a, b)));
            e.0 += 1;
        }
    }
    let mut out: Vec<(u32, u32)> = seen
        .into_iter()
        .filter(|(_, (n, _))| *n == 1)
        .map(|(_, (_, ab))| ab)
        .collect();
    // one deterministic order, whatever the hash map's iteration order is.
    out.sort_unstable();
    out
}

/// True when the mesh has a boundary edge — an OPEN Surface rather than a
/// watertight Solid (`realize.py::_is_open_mesh`).
pub fn is_open(m: &Mesh) -> bool {
    !m.tris.is_empty() && !boundary_edges(m).is_empty()
}

/// The SOLIDIFY sweep: the slab between the surface and its offset by `t` along
/// the vertex normals, closed by a rim on every boundary edge.
///
/// `even` selects the reference's two settings: `_solidify` (an `extrude` /
/// `thicken`) leaves `use_even_offset` off, `_shell` turns it on.
///
/// A `t` of zero returns the input unchanged: the modifier would emit two
/// coincident shells, which carry no volume and no gated metric.
pub fn solidify(m: &Mesh, t: f64, even: bool) -> Mesh {
    if m.tris.is_empty() || t == 0.0 {
        return m.clone();
    }
    let vn = vertex_normals(m);
    let scale = if even {
        even_scales(m, &vn)
    } else {
        vec![1.0; m.pos.len()]
    };
    let n = m.pos.len() as u32;
    let mut out = Mesh::new();
    // the displaced shell first, then the original — the two index blocks the
    // rim quads below join.
    for (i, p) in m.pos.iter().enumerate() {
        out.vert(add(*p, muls(vn[i], t * scale[i])));
    }
    for p in &m.pos {
        out.vert(*p);
    }
    // Each shell is a COPY of an input triangle, so it carries that triangle's
    // provenance. The RIM is the solidify node's own construction: it stays
    // UNSET, and the realizer's bottom-up stamp claims it for the node — the
    // rule `realize.py::_stamp_prov` states for a combinator. A shell copy
    // also carries the texture map of its input triangle; the rim takes the map
    // of the shell it stands on (`Mesh::tex_fill_unclaimed`, in the realizer).
    for (i, t3) in m.tris.iter().enumerate() {
        out.push_tri_from(*t3, m, i);
        out.push_tri_from([t3[0] + n, t3[2] + n, t3[1] + n], m, i);
    }
    for (a, b) in boundary_edges(m) {
        out.face(&[b, a, a + n, b + n]);
    }
    if t < 0.0 {
        out.flip();
    }
    out
}

/// Offset an OPEN surface by `d`, KEEPING it one sheet
/// (`realize.py::_surface_offset`).
///
/// Two regimes, by curvature, exactly as the reference splits them:
///
/// * a FLAT region takes a 2-D CONTOUR offset — every boundary vertex moves
///   in-plane along its outward bisector, and the interior stays put;
/// * a CURVED sheet takes a PARALLEL SURFACE — every vertex rides its own
///   vertex normal by `d`.
///
/// The reference's flat test is `all(n·n₀ > 0.999)` over the FACE normals, and
/// the port keeps that number: it is the reference's threshold, not a tolerance
/// this port is free to choose.
pub fn surface_offset(m: &Mesh, d: f64) -> Mesh {
    let mut out = m.clone();
    if m.tris.is_empty() || d.abs() < 1e-9 {
        return out;
    }
    let fns: Vec<Vec3> = m.tris.iter().map(|&t| tri_normal(m, t)).collect();
    let flat = !fns.is_empty() && fns.iter().all(|n| dot(*n, fns[0]) > 0.999);
    if flat {
        let pn = unit(fns[0]);
        // the boundary neighbours of each boundary vertex, in one deterministic
        // order (the reference walks `v.link_edges`, which is its own order; the
        // sum is normalized afterwards, so the order costs at most rounding).
        let mut nbr: Vec<Vec<u32>> = vec![Vec::new(); m.pos.len()];
        for (a, b) in boundary_edges(m) {
            nbr[a as usize].push(b);
            nbr[b as usize].push(a);
        }
        for (i, ns) in nbr.iter().enumerate() {
            if ns.is_empty() {
                continue; // an interior vertex stays put (a contour offset)
            }
            let mut acc = [0.0f64; 3];
            let mut ns = ns.clone();
            ns.sort_unstable();
            for j in ns {
                acc = add(acc, unit(sub(m.pos[i], m.pos[j as usize]))); // away
            }
            acc = sub(acc, muls(pn, dot(acc, pn))); // project into the plane
            if norm(acc) > 1e-9 {
                out.pos[i] = add(m.pos[i], muls(unit(acc), d));
            }
        }
    } else {
        for (i, n) in vertex_normals(m).iter().enumerate() {
            if norm(*n) > 1e-9 {
                out.pos[i] = add(m.pos[i], muls(*n, d));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_disc, bm_quad, bm_sphere};

    fn bbox(m: &Mesh) -> ([f64; 3], [f64; 3]) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &m.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    /// The measured quad case: `t = 0.5`, `offset = 1` puts the slab between
    /// `z = 0` and `z = +0.5`, wound outward (a POSITIVE divergence volume).
    #[test]
    fn a_quad_extrudes_along_its_normal() {
        let m = solidify(&bm_quad(2.0, 2.0), 0.5, false);
        let (lo, hi) = bbox(&m);
        assert!((lo[2] - 0.0).abs() < 1e-12 && (hi[2] - 0.5).abs() < 1e-12);
        assert!((m.signed_volume() - 2.0).abs() < 1e-12, "{}", m.signed_volume());
    }

    /// A NEGATIVE height puts the slab on the other side and keeps the winding
    /// outward — the measured `t = -0.5` case.
    #[test]
    fn a_negative_height_extrudes_the_other_way() {
        let m = solidify(&bm_quad(2.0, 2.0), -0.5, false);
        let (lo, hi) = bbox(&m);
        assert!((lo[2] + 0.5).abs() < 1e-12 && hi[2].abs() < 1e-12);
        assert!((m.signed_volume() - 2.0).abs() < 1e-12, "{}", m.signed_volume());
    }

    /// A closed cube shells OUTWARD, and even thickness puts the outer surface
    /// at exactly `1 + t` — the measured `±1.2` case. Without even thickness the
    /// corner rides its own normal and lands at `1 + t/√3`.
    #[test]
    fn a_cube_shells_outward_and_even_thickness_squares_the_corner() {
        let cube = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let even = solidify(&cube, 0.2, true);
        let (_, hi) = bbox(&even);
        assert!((hi[0] - 1.2).abs() < 1e-9, "{:?}", hi);
        let simple = solidify(&cube, 0.2, false);
        let (_, hi2) = bbox(&simple);
        assert!((hi2[0] - (1.0 + 0.2 / 3.0f64.sqrt())).abs() < 1e-9, "{:?}", hi2);
        // the shell is a closed body with a cavity: outer minus inner.
        assert!((even.signed_volume() - (2.4f64.powi(3) - 8.0)).abs() < 1e-9);
    }

    /// A shelled sphere keeps two components' worth of surface but ONE body,
    /// and its volume is the wall's.
    #[test]
    fn a_sphere_shell_has_the_wall_volume() {
        let s = bm_sphere(1.0);
        let inner = s.signed_volume();
        let shell = solidify(&s, 0.1, true);
        assert!(shell.signed_volume() > 0.0);
        // the wall is thinner than a 1.1-radius ball minus the original.
        let outer_max = 4.0 / 3.0 * core::f64::consts::PI * 1.1f64.powi(3);
        let v = shell.signed_volume();
        assert!(v > 0.0 && v < outer_max - inner * 0.9, "{v}");
    }

    /// A disc is closed by a rim, so the extrusion is watertight: every edge is
    /// used by exactly two triangles.
    #[test]
    fn the_rim_closes_an_extruded_disc() {
        let m = solidify(&bm_disc(1.0, 32), 0.4, false);
        assert!(!is_open(&m));
        assert!(m.signed_volume() > 0.0);
    }

    /// Both shells are COPIES of the input triangles, so each carries the
    /// source triangle's provenance; the RIM is the solidify's own work and
    /// stays unclaimed for the node's bottom-up stamp.
    #[test]
    fn the_shells_carry_provenance_and_the_rim_does_not() {
        let mut q = bm_quad(2.0, 2.0);
        let id = 0x4000_0007;
        q.stamp(id);
        let n = q.tris.len();
        let m = solidify(&q, 0.5, false);
        let claimed = (0..m.tris.len()).filter(|&i| m.prov_of(i) == id).count();
        assert_eq!(claimed, 2 * n, "one displaced and one original shell");
        assert!(
            m.tris.len() > 2 * n,
            "the rim adds triangles, and they are unclaimed"
        );
        assert!((2 * n..m.tris.len()).all(|i| m.prov_of(i) == crate::realize::PROV_UNSET));
    }

    /// The flat leg of `offset` grows the OUTLINE and leaves the interior.
    #[test]
    fn a_flat_offset_moves_only_the_boundary() {
        let q = bm_quad(2.0, 2.0);
        let m = surface_offset(&q, 0.5);
        let (lo, hi) = bbox(&m);
        // each corner rides its own 45° bisector: ±(1 + 0.5/√2).
        let want = 1.0 + 0.5 / 2.0f64.sqrt();
        assert!((hi[0] - want).abs() < 1e-12 && (lo[0] + want).abs() < 1e-12);
        assert!(hi[2].abs() < 1e-12 && lo[2].abs() < 1e-12);
    }

    /// The curved leg rides the vertex normals — a sphere's open cap offsets to
    /// a bigger sphere's cap.
    #[test]
    fn a_curved_offset_rides_the_vertex_normal() {
        let mut cap = Mesh::new();
        let s = bm_sphere(1.0);
        for p in &s.pos {
            cap.vert(*p);
        }
        for t in s.tris.iter().filter(|t| {
            t.iter().all(|&i| s.pos[i as usize][2] > 0.3)
        }) {
            cap.tris.push(*t);
        }
        let m = surface_offset(&cap, 0.25);
        for (i, p) in m.pos.iter().enumerate() {
            if cap.tris.iter().any(|t| t.contains(&(i as u32))) {
                let r = norm(*p);
                assert!(r > 1.2 && r < 1.26, "r={r}");
            }
        }
    }
}
