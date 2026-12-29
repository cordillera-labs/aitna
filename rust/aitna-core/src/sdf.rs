//! The SDF trio — `weld … fillet:r`, `smoothmin`, and `offset` on a closed
//! Solid (plan `agent-plans/2026-08-03-realizer-port.md`, Part 6 step 6;
//! ruling Q-c).
//!
//! The reference (`aitna/bpy/realize.py`) builds each of the three as a
//! Blender geometry-node graph over OpenVDB narrow-band grids: mesh → SDF
//! grid, one or two grid operations, grid → mesh. This module is that
//! pipeline on the port's own dense grid, with `fast-surface-nets`
//! (MIT OR Apache-2.0) as the grid → mesh stage:
//!
//! * [`close`] — `weld … fillet:r` (`_sdf_close`, realize.py:1365). A
//!   morphological CLOSING: extract the isosurface at `+r` (the dilated
//!   solid), rebuild an SDF from that mesh, extract at `−r` (the erosion).
//!   The re-SDF between the two extractions is the operation itself: without
//!   it, `f − r` then `+ r` is the identity and no concave seam fills.
//! * [`smin`] — `smoothmin(a, b, k:)` (`_sdf_smin`, realize.py:1399). Two
//!   grids on ONE shared lattice, the per-voxel polynomial smooth-minimum
//!   `min(da,db) − h²k/4` with `h = max(k − |da−db|, 0)/k`, gated to the
//!   near field by `clamp((k − min)/k, 0, 1)` exactly as the reference's
//!   node graph computes it, then one extraction at 0.
//! * [`offset`] — `offset(x, d)` on a closed Solid (`_sdf_offset`,
//!   realize.py:764). One grid, one extraction at the isovalue `d`.
//!
//! Each op reproduces the reference's RESOLUTION choice (voxel size and band
//! width) so the two sides sample at comparable density:
//!
//! * close:  `voxel = max(r·0.35,  diag/150)`, `band = ⌊r/voxel⌋ + 4`
//! * smin:   `voxel = max(k·0.18,  diag/200)`, `band = ⌊3k/voxel⌋ + 8`
//! * offset: `voxel = max(|d|·0.3, diag/160)`, `band = ⌊|d|/voxel⌋ + 4`
//!
//! `diag` is the length of the mesh's AABB diagonal — Blender's
//! `obj.dimensions.length`.
//!
//! **Sign convention.** Negative INSIDE the solid, positive outside — the
//! standard mathematical convention, stated here once. Growing a solid by
//! `d > 0` therefore extracts the isosurface at `+d`, and shrinking extracts
//! at `−d`; both are the single rule "extract at isovalue `d`".
//!
//! **The sign computation is a per-column ray-cast WINDING NUMBER, not
//! parity.** One `+z` ray per `(x, y)` sample column crosses every triangle
//! whose projection covers the column; a crossing with the triangle normal's
//! `z > 0` counts `+1`, `z < 0` counts `−1`, and a sample is inside when the
//! sum of the crossings above it is positive. On a watertight manifold mesh
//! this equals ray parity. It is chosen over parity because a `Group` value
//! concatenates member meshes WITHOUT a boolean union, so an SDF operand can
//! be several overlapping closed shells: the winding sum reads their union
//! (the flood-fill sign OpenVDB's `meshToLevelSet` computes), where parity
//! would carve holes in the overlaps. It is chosen over the generalized
//! winding number because the corpus operands are closed and consistently
//! wound, and a ray sum costs one projection test per triangle per column.
//!
//! **Degenerate hits are re-cast deterministically.** A ray that hits a
//! triangle edge or vertex exactly (a 2-D edge function evaluates to exactly
//! `0.0`) makes the crossing count ambiguous. The column is then re-cast
//! from a jittered `(x, y)` position, walking the fixed offset table
//! [`JITTER`] — no randomness. If every attempt is degenerate (not observed;
//! it needs a surface feature exactly aligned with every offset), the last
//! attempt counts its strict crossings only. The largest jitter is
//! `2.3e-3 · voxel`, so a sign decided by a jittered ray can misplace the
//! surface by at most that much.
//!
//! **Where the output sits against the ε-gate.** Ruling Q-c places the trio
//! inside the gate with its own documented tolerance. The grid discretizes
//! at `voxel ≈ diag/150..200` and `fast-surface-nets` places each vertex at
//! the mean of its cell's edge crossings, so the extracted surface sits
//! within about half a voxel of the exact isosurface — a bound of order
//! `3e-3 · diag`, far outside `TOL_PROBE_REL = 1e-4 · diag`. Blender's
//! output carries the same class of error in a DIFFERENT discretization, so
//! the two sides agree to grid accuracy, not to gate accuracy. The gate run
//! measures the per-part deltas; the tolerance the trio gets is the
//! coordinator's ruling, not this module's.

use crate::mat4::Vec3;
use crate::realize::Mesh;
use fast_surface_nets::ndshape::RuntimeShape;
use fast_surface_nets::{surface_nets, SurfaceNetsBuffer};

// ------------------------------------------------------------- small vector --

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn muls(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn len2(a: Vec3) -> f64 {
    dot(a, a)
}

/// The mesh AABB, `None` for an empty mesh.
fn aabb(m: &Mesh) -> Option<(Vec3, Vec3)> {
    let mut it = m.pos.iter();
    let first = *it.next()?;
    let (mut lo, mut hi) = (first, first);
    for p in it {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Some((lo, hi))
}

/// The AABB diagonal length — Blender's `obj.dimensions.length`.
fn diag_len(m: &Mesh) -> f64 {
    match aabb(m) {
        Some((lo, hi)) => len2(sub(hi, lo)).sqrt(),
        None => 0.0,
    }
}

/// Squared distance from point `p` to triangle `abc` (Ericson, *Real-Time
/// Collision Detection* §5.1.5 — closest point by Voronoi region). A
/// zero-area triangle falls back to the nearest vertex or edge, which the
/// region tests already cover; the final barycentric division is guarded so
/// a degenerate denominator cannot produce a non-finite distance.
fn tri_dist_sq(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return len2(ap); // vertex a
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return len2(bp); // vertex b
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return len2(sub(ap, muls(ab, v))); // edge ab
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return len2(cp); // vertex c
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return len2(sub(ap, muls(ac, w))); // edge ac
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return len2(sub(bp, muls(sub(c, b), w))); // edge bc
    }
    let denom = va + vb + vc;
    if denom <= 0.0 || !denom.is_finite() {
        // degenerate triangle whose region tests all fell through
        return len2(ap).min(len2(bp)).min(len2(cp));
    }
    let v = vb / denom;
    let w = vc / denom;
    let q = [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ];
    len2(sub(p, q))
}

// -------------------------------------------------------------------- grid --

/// The deterministic re-cast offsets for a degenerate ray hit, in units of
/// one voxel. The values are arbitrary but FIXED: incommensurate fractions
/// so no lattice-aligned feature stays degenerate across attempts.
const JITTER: [(f64, f64); 4] = [
    (0.0, 0.0),
    (1.7e-5, 3.1e-5),
    (-2.9e-4, 1.3e-4),
    (2.3e-3, -1.9e-3),
];

/// A dense signed-distance grid on a world-axis-aligned lattice.
///
/// The lattice sits at integer multiples of `voxel` (the alignment an
/// OpenVDB grid uses), so two grids built with the same voxel size share
/// one lattice — [`smin`] depends on that. Sample `(x, y, z)` is at world
/// `origin + (x, y, z)·voxel`; the linear index runs x-fastest, the order
/// `ndshape::RuntimeShape` linearizes in. Values are clamped to `±cap`
/// (`cap = band·voxel`), the dense analogue of the reference's narrow band
/// with a positive background.
struct Grid {
    origin: Vec3,
    voxel: f64,
    dims: [u32; 3],
    cap: f64,
    /// Signed distance per sample, negative inside.
    data: Vec<f64>,
}

impl Grid {
    /// Sample the signed distance of `m` over its AABB grown by
    /// `(band + 2)` voxels per side. The two extra voxels keep the outer
    /// sample layer strictly outside any isovalue in `±cap`.
    fn from_mesh(m: &Mesh, voxel: f64, band: i64) -> Grid {
        let (lo, hi) = aabb(m).unwrap_or(([0.0; 3], [0.0; 3]));
        Grid::from_mesh_on(m, lo, hi, voxel, band)
    }

    /// As [`Grid::from_mesh`], over an explicit AABB (shared-lattice builds).
    fn from_mesh_on(m: &Mesh, lo: Vec3, hi: Vec3, voxel: f64, band: i64) -> Grid {
        let cap = band as f64 * voxel;
        let pad = cap + 2.0 * voxel;
        let mut i0 = [0i64; 3];
        let mut dims = [0u32; 3];
        for k in 0..3 {
            i0[k] = ((lo[k] - pad) / voxel).floor() as i64;
            let i1 = ((hi[k] + pad) / voxel).ceil() as i64;
            dims[k] = (i1 - i0[k] + 1) as u32;
        }
        let origin = [
            i0[0] as f64 * voxel,
            i0[1] as f64 * voxel,
            i0[2] as f64 * voxel,
        ];
        let (nx, ny, nz) = (dims[0] as usize, dims[1] as usize, dims[2] as usize);
        let mut g = Grid {
            origin,
            voxel,
            dims,
            cap,
            data: vec![cap; nx * ny * nz],
        };

        let tris: Vec<[Vec3; 3]> = m
            .tris
            .iter()
            .map(|t| {
                [
                    m.pos[t[0] as usize],
                    m.pos[t[1] as usize],
                    m.pos[t[2] as usize],
                ]
            })
            .collect();

        g.scatter_distances(&tris);
        g.sign_by_winding(&tris);
        g
    }

    /// The unsigned near-field: for every triangle, visit the samples inside
    /// its AABB grown by `cap + voxel` and keep the minimum exact
    /// point-triangle distance. A sample no triangle visits stays at the
    /// background `cap`. Minimum is order-independent, so the pass is
    /// deterministic in one thread with no tie-break.
    fn scatter_distances(&mut self, tris: &[[Vec3; 3]]) {
        let (nx, ny) = (self.dims[0] as usize, self.dims[1] as usize);
        let reach = self.cap + self.voxel;
        for t in tris {
            let mut tlo = t[0];
            let mut thi = t[0];
            for p in &t[1..] {
                for k in 0..3 {
                    tlo[k] = tlo[k].min(p[k]);
                    thi[k] = thi[k].max(p[k]);
                }
            }
            let mut c0 = [0usize; 3];
            let mut c1 = [0usize; 3];
            for k in 0..3 {
                let a = ((tlo[k] - reach - self.origin[k]) / self.voxel).floor() as i64;
                let b = ((thi[k] + reach - self.origin[k]) / self.voxel).ceil() as i64;
                c0[k] = a.clamp(0, self.dims[k] as i64 - 1) as usize;
                c1[k] = b.clamp(0, self.dims[k] as i64 - 1) as usize;
            }
            for iz in c0[2]..=c1[2] {
                let z = self.origin[2] + iz as f64 * self.voxel;
                for iy in c0[1]..=c1[1] {
                    let y = self.origin[1] + iy as f64 * self.voxel;
                    let row = (iz * ny + iy) * nx;
                    for ix in c0[0]..=c1[0] {
                        let x = self.origin[0] + ix as f64 * self.voxel;
                        let d2 = tri_dist_sq([x, y, z], t[0], t[1], t[2]);
                        let slot = &mut self.data[row + ix];
                        if d2 < *slot * *slot {
                            *slot = d2.sqrt();
                        }
                    }
                }
            }
        }
    }

    /// Negate the samples inside the solid. One `+z` ray per `(x, y)`
    /// column; the module docstring states the winding rule and the
    /// deterministic re-cast. Triangles are binned per column by their
    /// projected AABB (one cell of margin covers every jitter offset).
    fn sign_by_winding(&mut self, tris: &[[Vec3; 3]]) {
        let (nx, ny, nz) = (
            self.dims[0] as usize,
            self.dims[1] as usize,
            self.dims[2] as usize,
        );
        // bin triangle indices per column
        let mut cols: Vec<Vec<u32>> = vec![Vec::new(); nx * ny];
        for (ti, t) in tris.iter().enumerate() {
            let (mut lo, mut hi) = ((t[0][0], t[0][1]), (t[0][0], t[0][1]));
            for p in &t[1..] {
                lo = (lo.0.min(p[0]), lo.1.min(p[1]));
                hi = (hi.0.max(p[0]), hi.1.max(p[1]));
            }
            let x0 = (((lo.0 - self.origin[0]) / self.voxel).floor() as i64 - 1)
                .clamp(0, nx as i64 - 1) as usize;
            let x1 = (((hi.0 - self.origin[0]) / self.voxel).ceil() as i64 + 1)
                .clamp(0, nx as i64 - 1) as usize;
            let y0 = (((lo.1 - self.origin[1]) / self.voxel).floor() as i64 - 1)
                .clamp(0, ny as i64 - 1) as usize;
            let y1 = (((hi.1 - self.origin[1]) / self.voxel).ceil() as i64 + 1)
                .clamp(0, ny as i64 - 1) as usize;
            for iy in y0..=y1 {
                for ix in x0..=x1 {
                    cols[iy * nx + ix].push(ti as u32);
                }
            }
        }

        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for iy in 0..ny {
            for ix in 0..nx {
                let bucket = &cols[iy * nx + ix];
                if bucket.is_empty() {
                    continue;
                }
                let cx = self.origin[0] + ix as f64 * self.voxel;
                let cy = self.origin[1] + iy as f64 * self.voxel;
                for (ji, (jx, jy)) in JITTER.iter().enumerate() {
                    let px = cx + jx * self.voxel;
                    let py = cy + jy * self.voxel;
                    crossings.clear();
                    let mut degenerate = false;
                    for &ti in bucket {
                        let t = &tris[ti as usize];
                        match column_crossing(t, px, py) {
                            Crossing::Miss => {}
                            Crossing::Hit(z, orient) => crossings.push((z, orient)),
                            Crossing::Degenerate => {
                                degenerate = true;
                                break;
                            }
                        }
                    }
                    if degenerate && ji + 1 < JITTER.len() {
                        continue; // re-cast from the next fixed offset
                    }
                    // last attempt keeps its strict crossings (docstring rule)
                    crossings.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    for iz in 0..nz {
                        let z = self.origin[2] + iz as f64 * self.voxel;
                        let w: i32 =
                            crossings.iter().filter(|c| c.0 > z).map(|c| c.1).sum();
                        if w > 0 {
                            let i = (iz * ny + iy) * nx + ix;
                            self.data[i] = -self.data[i];
                        }
                    }
                    break;
                }
            }
        }
    }

    /// Extract the isosurface at `iso` with `fast-surface-nets` and map it
    /// back to world coordinates. The result is closed (the padded outer
    /// layers never cross any `|iso| < cap`) and oriented outward by
    /// [`Mesh::orient_outward`]. Empty when the isosurface is empty — a
    /// shrink that consumed the whole solid.
    ///
    /// The extract DROPS the per-triangle provenance layer, and it must: a
    /// marching-cubes triangle has no source triangle behind it, only a field
    /// value. The realizer's bottom-up stamp then claims every triangle for the
    /// node that healed the mesh — the same answer the reference's remesh gives
    /// (`realize.py::_stamp_prov`, "remesh drops it — those faces re-stamp to
    /// the healing node's id").
    fn extract(&self, iso: f64) -> Mesh {
        let samples: Vec<f32> = self.data.iter().map(|d| (d - iso) as f32).collect();
        let shape = RuntimeShape::<u32, 3>::new(self.dims);
        let mut buf = SurfaceNetsBuffer::default();
        surface_nets(
            &samples,
            &shape,
            [0; 3],
            [self.dims[0] - 1, self.dims[1] - 1, self.dims[2] - 1],
            &mut buf,
        );
        let mut m = Mesh::new();
        for p in &buf.positions {
            m.vert([
                self.origin[0] + p[0] as f64 * self.voxel,
                self.origin[1] + p[1] as f64 * self.voxel,
                self.origin[2] + p[2] as f64 * self.voxel,
            ]);
        }
        for t in buf.indices.as_chunks::<3>().0 {
            m.tris.push([t[0], t[1], t[2]]);
        }
        m.orient_outward();
        m
    }
}

/// One column ray against one triangle.
enum Crossing {
    Miss,
    /// crossing height and winding contribution (`+1` when the triangle
    /// normal's z-component is positive)
    Hit(f64, i32),
    /// the ray meets an edge or vertex exactly — re-cast
    Degenerate,
}

/// Does the `+z` ray at `(px, py)` cross triangle `t`? The 2-D edge
/// functions `e_i` are signed areas in the xy projection: all strictly
/// positive or all strictly negative is a crossing (their sum's sign is the
/// sign of the triangle normal's z). Any `e_i == 0.0` while the others do
/// not already exclude the point is an exact edge or vertex hit —
/// degenerate. A triangle seen edge-on (zero projected area) can only flag
/// as degenerate, never as a crossing.
fn column_crossing(t: &[Vec3; 3], px: f64, py: f64) -> Crossing {
    let e = |a: Vec3, b: Vec3| (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0]);
    let e0 = e(t[0], t[1]);
    let e1 = e(t[1], t[2]);
    let e2 = e(t[2], t[0]);
    let pos = (e0 > 0.0) as u32 + (e1 > 0.0) as u32 + (e2 > 0.0) as u32;
    let neg = (e0 < 0.0) as u32 + (e1 < 0.0) as u32 + (e2 < 0.0) as u32;
    if pos == 3 || neg == 3 {
        // strict interior: the plane crossing height
        let u = sub(t[1], t[0]);
        let v = sub(t[2], t[0]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        // n[2] != 0: the projected area e0+e1+e2 = n[2] is nonzero here
        let z = t[0][2] + ((t[0][0] - px) * n[0] + (t[0][1] - py) * n[1]) / n[2];
        return Crossing::Hit(z, if n[2] > 0.0 { 1 } else { -1 });
    }
    if pos > 0 && neg > 0 {
        return Crossing::Miss; // strictly outside, zeros irrelevant
    }
    if pos + neg < 3 {
        return Crossing::Degenerate; // on an edge, a vertex, or edge-on
    }
    Crossing::Miss
}

// --------------------------------------------------------------- the trio --

/// `weld … fillet:r` — morphological closing by `r` (`_sdf_close`,
/// realize.py:1365): a rolling-ball fillet of the union's concave seams,
/// NOT a smooth-minimum. Returns a clone unchanged when `r` or the mesh
/// extent is not positive, as the reference does.
pub fn close(m: &Mesh, r: f64) -> Mesh {
    let _t = crate::timings::span(crate::timings::Stage::Sdf);
    let diag = diag_len(m);
    if r <= 0.0 || diag <= 0.0 {
        return m.clone();
    }
    let voxel = (r * 0.35).max(diag / 150.0);
    let band = (r / voxel) as i64 + 4;
    let dilated = Grid::from_mesh(m, voxel, band).extract(r);
    if dilated.tris.is_empty() {
        return dilated;
    }
    Grid::from_mesh(&dilated, voxel, band).extract(-r)
}

/// `smoothmin(a, b, k:)` — the per-voxel polynomial smooth-minimum
/// (`_sdf_smin`, realize.py:1399). The caller handles `k <= 0` (the
/// reference joins the operands without an SDF pass).
pub fn smin(a: &Mesh, b: &Mesh, k: f64) -> Mesh {
    let _t = crate::timings::span(crate::timings::Stage::Sdf);
    let diag = diag_len(a).max(diag_len(b)).max(1e-4);
    let voxel = (k * 0.18).max(diag / 200.0);
    let band = (3.0 * k / voxel) as i64 + 8;
    // one lattice over the union of the two AABBs
    let (alo, ahi) = match aabb(a) {
        Some(bb) => bb,
        None => return b.clone(),
    };
    let (blo, bhi) = match aabb(b) {
        Some(bb) => bb,
        None => return a.clone(),
    };
    let lo = [
        alo[0].min(blo[0]),
        alo[1].min(blo[1]),
        alo[2].min(blo[2]),
    ];
    let hi = [
        ahi[0].max(bhi[0]),
        ahi[1].max(bhi[1]),
        ahi[2].max(bhi[2]),
    ];
    let ga = Grid::from_mesh_on(a, lo, hi, voxel, band);
    let mut gb = Grid::from_mesh_on(b, lo, hi, voxel, band);
    debug_assert_eq!(ga.dims, gb.dims);
    for (da, db_slot) in ga.data.iter().zip(gb.data.iter_mut()) {
        let da = *da;
        let db = *db_slot;
        let minab = da.min(db);
        let h = ((k - (da - db).abs()).max(0.0)) / k;
        let corr = h * h * k * 0.25;
        let gate = ((k - minab) / k).clamp(0.0, 1.0);
        *db_slot = minab - corr * gate;
    }
    gb.extract(0.0)
}

/// `offset(x, d)` on a closed Solid (`_sdf_offset`, realize.py:764) — grow
/// (`d > 0`) or shrink (`d < 0`) by extracting the isosurface at `d`. The
/// caller guards `|d| < 1e-9`; an empty result is a shrink that consumed
/// the solid.
pub fn offset(m: &Mesh, d: f64) -> Mesh {
    let _t = crate::timings::span(crate::timings::Stage::Sdf);
    let mut diag = diag_len(m);
    if diag <= 0.0 {
        diag = 1.0; // the reference's `or 1.0`
    }
    let voxel = (d.abs() * 0.3).max(diag / 160.0);
    let band = (d.abs() / voxel) as i64 + 4;
    Grid::from_mesh(m, voxel, band).extract(d)
}

// ------------------------------------------------------------------ tests --

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_sphere};

    fn volume(m: &Mesh) -> f64 {
        m.signed_volume()
    }

    #[test]
    fn grid_signs_a_cube() {
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let g = Grid::from_mesh(&m, 0.25, 4);
        // world (0,0,0) is a lattice point; it must sample negative (inside)
        let idx = |p: f64, k: usize| ((p - g.origin[k]) / g.voxel).round() as usize;
        let at = |x: f64, y: f64, z: f64| {
            g.data[(idx(z, 2) * g.dims[1] as usize + idx(y, 1)) * g.dims[0] as usize
                + idx(x, 0)]
        };
        assert!(at(0.0, 0.0, 0.0) < 0.0, "centre must be inside");
        assert!((at(0.0, 0.0, 0.0) + 1.0).abs() < 1e-9, "centre depth is 1");
        assert!((at(1.5, 0.0, 0.0) - 0.5).abs() < 1e-9, "outside face by 0.5");
    }

    #[test]
    fn winding_reads_overlapping_shells_as_their_union() {
        // two overlapping unit cubes, concatenated WITHOUT a boolean union
        let mut m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        m.extend(&bm_box([0.0, -1.0, -1.0], [2.0, 1.0, 1.0]));
        let g = Grid::from_mesh(&m, 0.25, 4);
        let idx = |p: f64, k: usize| ((p - g.origin[k]) / g.voxel).round() as usize;
        let at = |x: f64, y: f64, z: f64| {
            g.data[(idx(z, 2) * g.dims[1] as usize + idx(y, 1)) * g.dims[0] as usize
                + idx(x, 0)]
        };
        // inside the overlap: parity would say OUTSIDE; winding says inside
        assert!(at(0.5, 0.0, 0.0) < 0.0, "overlap must read inside");
        // the buried wall still bounds the magnitude, not the sign
        assert!(at(1.5, 0.0, 0.0) < 0.0, "second cube's interior is inside");
    }

    #[test]
    fn extract_is_closed_outward_and_near_the_surface() {
        let m = bm_sphere(1.0);
        let g = Grid::from_mesh(&m, 0.1, 4);
        let out = g.extract(0.0);
        assert!(!out.tris.is_empty());
        // outward: positive volume, close to the sampled sphere's
        let v = volume(&out);
        let v_in = volume(&m);
        assert!(v > 0.0);
        assert!((v - v_in).abs() / v_in < 0.05, "v={v} v_in={v_in}");
        // closed: every edge shared by exactly two triangles
        let mut edges = std::collections::HashMap::new();
        for t in &out.tris {
            for e in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let k = (e.0.min(e.1), e.0.max(e.1));
                *edges.entry(k).or_insert(0u32) += 1;
            }
        }
        assert!(edges.values().all(|&c| c == 2), "boundary edge in extract");
    }

    #[test]
    fn offset_grows_a_sphere_by_d() {
        let m = bm_sphere(1.0);
        let out = offset(&m, 0.3);
        let (lo, hi) = aabb(&out).unwrap();
        for k in 0..3 {
            assert!((hi[k] - 1.3).abs() < 0.05, "hi[{k}]={}", hi[k]);
            assert!((lo[k] + 1.3).abs() < 0.05, "lo[{k}]={}", lo[k]);
        }
        // shrink comes back near the original
        let back = offset(&out, -0.3);
        let (lo2, hi2) = aabb(&back).unwrap();
        for k in 0..3 {
            assert!((hi2[k] - 1.0).abs() < 0.08, "hi2[{k}]={}", hi2[k]);
            assert!((lo2[k] + 1.0).abs() < 0.08, "lo2[{k}]={}", lo2[k]);
        }
    }

    #[test]
    fn offset_shrink_can_consume_the_solid() {
        let m = bm_box([-0.1, -0.1, -0.1], [0.1, 0.1, 0.1]);
        let out = offset(&m, -0.2);
        assert!(out.tris.is_empty());
    }

    #[test]
    fn close_fills_a_narrow_slot_and_keeps_convex_faces() {
        // a box with a slot narrower than the ball diameter: closing must
        // fill the slot (the ball cannot enter it), and the outer faces —
        // convex — must stay put to a voxel of grid drift.
        let mut m = crate::csg::boolean(
            &bm_box([0.0, 0.0, 0.0], [2.0, 1.0, 1.0]),
            &bm_box([0.9, -0.1, 0.5], [1.1, 1.1, 1.1]),
            "diff",
        )
        .unwrap()
        .unwrap();
        m.recalc_normals();
        let v0 = volume(&m);
        let out = close(&m, 0.2);
        let v1 = volume(&out);
        // the slot holds 0.2·1·0.5 = 0.1 of volume; the grid's half-voxel
        // bias is an order smaller
        assert!(v1 > v0 + 0.05, "closing must fill the slot: {v0} -> {v1}");
        // probe the sign at the slot's centre on a fresh fine grid
        let probe = Grid::from_mesh(&out, 0.02, 4);
        let idx = |p: f64, k: usize| ((p - probe.origin[k]) / probe.voxel).round() as usize;
        let at = |x: f64, y: f64, z: f64| {
            probe.data[(idx(z, 2) * probe.dims[1] as usize + idx(y, 1))
                * probe.dims[0] as usize
                + idx(x, 0)]
        };
        assert!(at(1.0, 0.5, 0.75) < 0.0, "slot centre must fill: {}", at(1.0, 0.5, 0.75));
        // a convex corner does not balloon past 1.5 voxels of drift
        let vox = (0.2f64 * 0.35).max(6.0f64.sqrt() / 150.0);
        let (lo, hi) = aabb(&out).unwrap();
        for (k, l) in lo.iter().enumerate() {
            assert!(*l > -1.5 * vox, "lo[{k}]={l}");
        }
        assert!((hi[0] - 2.0).abs() < 1.5 * vox, "hi[0]={}", hi[0]);
        assert!((hi[2] - 1.0).abs() < 1.5 * vox, "hi[2]={}", hi[2]);
    }

    #[test]
    fn smin_bridges_where_a_hard_union_necks() {
        // two touching spheres: the smooth minimum bulges the waist
        let mut a = bm_sphere(0.5);
        a.transform(&crate::mat4::Mat4::translate([-0.45, 0.0, 0.0]));
        let mut b = bm_sphere(0.5);
        b.transform(&crate::mat4::Mat4::translate([0.45, 0.0, 0.0]));
        let hard = crate::csg::boolean(&a, &b, "union").unwrap().unwrap();
        let out = smin(&a, &b, 0.2);
        assert!(!out.tris.is_empty());
        assert!(
            volume(&out) > volume(&hard),
            "smin must add neck volume: {} vs {}",
            volume(&out),
            volume(&hard)
        );
    }

    #[test]
    fn degenerate_column_recasts_deterministically() {
        // a cube whose vertices sit EXACTLY on lattice points: every column
        // through an edge hits it exactly, so the re-cast path runs. The
        // signs must still come out watertight-consistent.
        let m = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let g1 = Grid::from_mesh(&m, 0.25, 4);
        let g2 = Grid::from_mesh(&m, 0.25, 4);
        assert_eq!(g1.data, g2.data, "sign pass must be deterministic");
        // the interior lattice points must read inside despite every face,
        // edge and vertex sitting exactly on lattice columns
        let idx = |p: f64, k: usize| ((p - g1.origin[k]) / g1.voxel).round() as usize;
        let at = |x: f64, y: f64, z: f64| {
            g1.data[(idx(z, 2) * g1.dims[1] as usize + idx(y, 1)) * g1.dims[0] as usize
                + idx(x, 0)]
        };
        assert!(at(0.5, 0.5, 0.5) < 0.0, "centre must be inside");
        assert!(at(0.25, 0.25, 0.25) < 0.0, "corner-adjacent sample must be inside");
        let out = g1.extract(0.0);
        assert!(volume(&out) > 0.3, "cube survived extraction: vol {}", volume(&out));
    }
}
