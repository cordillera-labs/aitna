//! `Geo::Bridge` — the zero-DOF auto-face loft between two built solids.
//!
//! `realize.py::_bridge` merges both solids into one `bmesh`, picks the NEAREST
//! USABLE FLAT FACE of each by centroid distance, deletes those two faces and
//! bridges the two boundary loops the deletion opens. `_usable_in` reads
//! Blender's own face arity — the n-gon caps (`> 4` verts), or every face when
//! the solid is all-quad — which a triangle soup does not carry. `region::merge`
//! recovers exactly those faces, so the pick is the same pick.
//!
//! The face selection is automatic, so the linkage adds no tunable DOF: only
//! the two poses drive it.

use crate::mat4::Vec3;
use crate::realize::Mesh;
use crate::region::{self, Region, Regions};

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm2(v: Vec3) -> f64 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

/// `realize.py::_usable_in` — the flat bounded faces a bridge may attach to.
fn usable(r: &Regions) -> Vec<usize> {
    let caps: Vec<usize> = (0..r.regions.len())
        .filter(|&i| r.regions[i].loops.iter().map(|l| l.len()).sum::<usize>() > 4)
        .collect();
    if caps.is_empty() {
        (0..r.regions.len()).collect()
    } else {
        caps
    }
}

fn centroid(r: &Regions, g: &Region) -> Vec3 {
    let mut c = [0.0, 0.0, 0.0];
    let mut n = 0.0;
    for lp in &g.loops {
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

/// Copy every triangle of `r` EXCEPT the region `skip`, into `out`. `src` is the
/// mesh `r` decomposes, and each copied triangle carries its provenance.
fn copy_without(out: &mut Mesh, r: &Regions, src: &Mesh, skip: usize) -> Vec<u32> {
    let base = out.pos.len() as u32;
    out.pos.extend_from_slice(&r.pos);
    for (i, t) in r.tris.iter().enumerate() {
        if r.of_tri[i] as usize == skip {
            continue;
        }
        out.push_tri_from([t[0] + base, t[1] + base, t[2] + base], src, r.src[i] as usize);
    }
    r.regions[skip].loops.first().map_or(Vec::new(), |lp| {
        lp.iter().map(|&v| v + base).collect()
    })
}

/// Bridge two closed solids into ONE watertight solid.
pub fn bridge(a: &Mesh, b: &Mesh) -> Mesh {
    let ra = region::merge(a);
    let rb = region::merge(b);
    let (ua, ub) = (usable(&ra), usable(&rb));
    let mut out = Mesh::new();
    out.field.extend(&a.field);
    out.field.extend(&b.field);
    if ua.is_empty() || ub.is_empty() {
        out.field = Default::default();
        out.extend(a);
        out.extend(b);
        out.recalc_normals();
        return out;
    }
    // the nearest usable-face pair by centroid distance, first-wins on a tie —
    // the reference's strict `<` over its own face order, which `region::merge`
    // reproduces (seed area first, then triangle index).
    let mut best = (f64::INFINITY, ua[0], ub[0]);
    for &i in &ua {
        let ca = centroid(&ra, &ra.regions[i]);
        for &j in &ub {
            let d = norm2(sub(ca, centroid(&rb, &rb.regions[j])));
            if d < best.0 {
                best = (d, i, j);
            }
        }
    }
    let la = copy_without(&mut out, &ra, a, best.1);
    let lb = copy_without(&mut out, &rb, b, best.2);
    let first = out.tris.len();
    stitch(&mut out, &la, &lb);
    out.recalc_normals();
    // the band joins two loops of mesh vertices, and their curves are not known
    crate::shade::crease(&mut out, first);
    out
}

/// Join two open boundary loops with a band of quads — the port of
/// `bmesh.ops.bridge_loops` for the equal-length loops a bridge opens.
///
/// The pairing is the rotation and the direction that minimise the total
/// squared distance between paired vertices, which is what makes a bridge
/// between two lathed caps come back untwisted. Loops of unequal length walk
/// both rims proportionally instead.
fn stitch(out: &mut Mesh, la: &[u32], lb: &[u32]) {
    if la.len() < 3 || lb.len() < 3 {
        return;
    }
    let n = la.len();
    let m = lb.len();
    let cost = |off: usize, rev: bool| -> f64 {
        let mut s = 0.0;
        for (k, &va) in la.iter().enumerate() {
            let j = (k * m) / n;
            let idx = if rev {
                (off + m - j % m) % m
            } else {
                (off + j) % m
            };
            s += norm2(sub(out.pos[va as usize], out.pos[lb[idx] as usize]));
        }
        s
    };
    // The DIRECTION is fixed by orientation, not by distance. Each loop comes
    // back wound with the DELETED cap's interior on its left, so the band must
    // traverse loop `a` forward and loop `b` backward for the two rims to keep
    // the windings the side walls already carry. Choosing the direction by
    // distance instead flips one drum and the solid's volume cancels to zero.
    let rev = true;
    let mut best = (f64::INFINITY, 0usize);
    for off in 0..m {
        let c = cost(off, rev);
        if c < best.0 {
            best = (c, off);
        }
    }
    let (_, off) = best;
    let map = |k: usize| -> u32 {
        let j = (k * m) / n;
        let idx = if rev {
            (off + m - j % m) % m
        } else {
            (off + j) % m
        };
        lb[idx]
    };
    for k in 0..n {
        let k1 = (k + 1) % n;
        let (a0, a1) = (la[k], la[k1]);
        let (b0, b1) = (map(k), map(k1));
        if b0 == b1 {
            if a0 != a1 && a0 != b0 && a1 != b0 {
                out.tris.push([a0, a1, b0]);
            }
        } else {
            out.face(&[a0, a1, b1, b0]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::bm_cone;

    /// Each drum's kept triangles carry that drum's provenance; the band the
    /// bridge lays between the two rims is its own work and stays unclaimed.
    #[test]
    fn the_two_drums_keep_their_provenance_through_the_bridge() {
        let mut a = bm_cone(0.35, 0.35, 0.8, 16);
        a.stamp(0x4000_0001);
        let mut b = bm_cone(0.35, 0.35, 0.8, 16);
        for p in b.pos.iter_mut() {
            p[0] += 1.2;
        }
        b.stamp(0x4000_0002);
        let m = bridge(&a, &b);
        let count = |id: u32| (0..m.tris.len()).filter(|&i| m.prov_of(i) == id).count();
        assert!(count(0x4000_0001) > 0 && count(0x4000_0002) > 0);
        assert_eq!(
            count(0x4000_0001),
            count(0x4000_0002),
            "the two drums are the same shape, so they keep the same count"
        );
        assert!(
            count(crate::realize::PROV_UNSET) > 0,
            "the band is the bridge's own"
        );
    }

    #[test]
    fn two_drums_bridge_into_one_solid() {
        // MEASURED against the committed golden for `tank_bridge::crossover`:
        // 192 verts and 380 triangles, volume 0.613995188 — EXACTLY the two
        // drums. The nearest usable cap pair there is coplanar, so the band the
        // bridge lays between the two rims is flat and encloses nothing. The
        // triangle budget confirms the construction: 2 x 188 drum triangles,
        // minus the two deleted 48-gon caps (2 x 46), plus 48 band quads.
        let a = bm_cone(0.35, 0.35, 0.8, 48);
        let mut b = bm_cone(0.35, 0.35, 0.8, 48);
        for p in b.pos.iter_mut() {
            p[0] += 1.2;
        }
        let m = bridge(&a, &b);
        let r = region::merge(&m);
        let mut count: std::collections::HashMap<(u32, u32), i32> = Default::default();
        for t in &r.tris {
            for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let k = if x < y { (x, y) } else { (y, x) };
                *count.entry(k).or_default() += 1;
            }
        }
        assert!(count.values().all(|&c| c == 2), "the bridge is not watertight");
        assert_eq!(r.pos.len(), 192);
        assert_eq!(r.tris.len(), 380);
        assert!((m.signed_volume() - 0.613995188).abs() < 1e-6);
    }

    #[test]
    fn offset_pads_bridge_into_a_cone() {
        // MEASURED against `geo_ops_probe::neck`: pads of radius 0.1 and 0.06,
        // 0.04 thick, 0.5 apart — volume 0.0111187413, the two pads plus the
        // frustum between their FACING caps.
        let a = bm_cone(0.1, 0.1, 0.04, 48);
        let mut b = bm_cone(0.06, 0.06, 0.04, 48);
        for p in b.pos.iter_mut() {
            p[2] += 0.5;
        }
        let m = bridge(&a, &b);
        assert!((m.signed_volume() - 0.0111187413).abs() < 1e-6);
    }
}
