//! `Geo::Bevel` — a chamfer or a round on a solid's face edges.
//!
//! Ruling Q-b (`DECISIONS.md`) requires this from FIRST PRINCIPLES, against the
//! reference's OBSERVABLE behavior, never from Blender's GPL source. Every rule
//! below is a black-box measurement of Blender 5.2 (the same discipline
//! `solidify.rs` documents); the measurement that fixes each rule is named
//! beside it.
//!
//! # What Aitna owes
//!
//! `realize.py::_bevel` sets width (floored at 1e-4), segments, and
//! `limit_method = "ANGLE"` at 40°. `_bevel_selective` sets `offset_type =
//! "OFFSET"`, `profile = 0.5`, `clamp_overlap`, and resolves its edges by a
//! 5-decimal position key. So the
//! whole surface is: pick edges, offset by `width`, cut `segments` steps across.
//!
//! # The construction
//!
//! MEASURED (a size-2 cube, width 0.2, segments 1): 24 verts, 26 faces — 6
//! shrunk squares, 12 chamfer quads, 8 corner triangles, the corner triangle at
//! `(1,1,1)` being `(0.8,0.8,1) (0.8,1,0.8) (1,0.8,0.8)`. That measurement
//! REFUTES the cutter-CSG premise the plan carried (`agent-plans/
//! 2026-08-03-realizer-port.md` Part 5a, "corner miters … fall out of the exact
//! boolean"): subtracting one half-space wedge per edge leaves the three
//! chamfer planes meeting at a POINT, `((2−w)/2, ·, ·)`, not at that triangle.
//! The two differ by `0.87·w` at every corner — three orders over the ε gate's
//! probe tolerance. See RESEARCH, "Blender's bevel corner is a mitre, not a
//! half-space intersection".
//!
//! So the port builds the bevel the way the measurement describes it, with no
//! kernel in the loop:
//!
//! 1. **Regions.** `region::merge` recovers the planar faces the reference
//!    holds as n-gons.
//! 2. **Edge pick.** Global: every face edge whose region-normal angle exceeds
//!    40°. Selective: the named edges only, by 5-decimal position key.
//! 3. **Corner points.** At each (region, boundary vertex) with next-edge
//!    direction `â`, prev-edge direction `b̂` and region normal `n`, the point
//!    at perpendicular distance `w` inside BOTH beveled boundary lines is
//!
//! ```text
//! X = V + (w / S) · (â·[prev beveled] + b̂·[next beveled]),   S = n · (â × b̂)
//! ```
//!
//!    — `S` is the sine of the corner's interior angle, signed by the loop's
//!    own winding, so a reflex corner solves with no special case. Verified
//!    against the measured cube corner, the measured 8-gon cylinder rim
//!    (`(0.923463, 0.184776, 0.8)` for `w = 0.2`, reproduced exactly) and the
//!    measured concave L-notch.
//! 4. **Face.** Each region re-emits its OWN triangles with the corner points
//!    substituted, because substitution moves exactly the boundary and keeps
//!    every other incidence. A region with a HOLE can break that: its outer
//!    boundary moves in while its hole boundary moves out, so a triangle that
//!    spanned the gap between them can end up over the enlarged hole. The port
//!    therefore CHECKS each multi-loop region for an interior edge that crosses
//!    its own offset boundary, and re-triangulates that region from the offset
//!    loops where one does. The repair keeps the polygon, so it keeps the
//!    volume: a planar face contributes `d/3` times its SIGNED area to the
//!    divergence volume, and a signed area depends on the boundary alone.
//! 5. **Chamfer.** One strip per beveled edge, between the two regions' corner
//!    points at each end.
//! 6. **Corner.** One polygon per beveled vertex, through the corner points of
//!    the regions around it, in the rotational order the edge-region cycle
//!    gives.
//!
//! # Rounds (`segments > 1`)
//!
//! MEASURED (the same cube, width 0.2, segments 4): the edge profile is a
//! CIRCULAR ARC of radius `w` about the corner incentre, sampled at EQUAL
//! angles — `(0.876537, 0.984776)` is exactly 0.2 from `(0.8, 0.8)` at 67.5°.
//! The corner patch lies on the SPHERE of radius `w` about the vertex incentre:
//! `(0.91547, 0.91547, 0.91547)` and `(0.931251, 0.931251, 0.874474)` are both
//! exactly 0.2 from `(0.8, 0.8, 0.8)`. The port reproduces both surfaces. A corner
//! where outer and inner edges meet lies on no sphere; [`Patch`] makes its surface.

mod ball;
mod flat;
mod seam;
mod sheet;

use crate::mat4::Vec3;
use crate::mesh::Mesh;
use crate::region::{self, Regions};
use std::collections::{HashMap, HashSet};

/// The reference's `limit_method = "ANGLE"` at 40°, in radians
/// (`realize.py::_bevel`).
pub(crate) const ANGLE_LIMIT: f64 = 40.0 * core::f64::consts::PI / 180.0;

/// The reference floors the modifier width here (`max(1e-4, width)`).
const WIDTH_FLOOR: f64 = 1.0e-4;

/// Below this |sin(interior angle)| the two boundary lines at a corner are
/// parallel and their offsets do not meet; the corner falls back to a straight
/// inset. 1e-9 is far under any corner a lathe or a boolean produces.
const SIN_FLOOR: f64 = 1.0e-9;

/// The sine of a corner that is a point INSIDE a straight edge. A plane that cuts a curved solid
/// leaves such points: two edges of one facet lie on one line, up to the rounding of the
/// kernel. The sine and the sum of the two directions are then both rounding, and their ratio put
/// a corner 0.6 m outside the solid. The straight inset differs from the true mitre by less than
/// `STRAIGHT² / 8` of the width.
const STRAIGHT: f64 = 1e-3;

/// A region normal counts as AXIS-ALIGNED when one component reaches this.
///
/// `1 − 1e-12` is 1.4e-6 rad off the axis — four orders under the 40° edge
/// limit and under any facet angle a lathe at 48 segments produces (0.13 rad),
/// so no genuinely oblique face can reach it. The tolerance decides only
/// whether the port applies the EXACT flat-interior rule below; it never moves
/// a point that the rule does not apply to.
const AXIS_COS: f64 = 1.0 - 1.0e-12;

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

/// The reference's selector key: a coordinate rounded to 5 decimals
/// (`realize.py::_bevel_selective`).
fn key5(p: Vec3) -> [i64; 3] {
    let r = |x: f64| libm::round(x * 1.0e5) as i64;
    [r(p[0]), r(p[1]), r(p[2])]
}

/// One boundary corner of one region.
struct Corner {
    region: u32,
    v: u32,
    prev: u32,
    next: u32,
    /// The corner point after the offset.
    pt: Vec3,
    /// The normal of the face there.
    n: Vec3,
    /// The prev edge `(prev, v)` is beveled.
    bev_prev: bool,
    /// The next edge `(v, next)` is beveled.
    bev_next: bool,
}

/// Bevel a closed solid.
///
/// `sel` is `None` for a global bevel (every face edge over the 40° limit) and
/// `Some(segments)` for the selective form, where each entry is one world-space
/// edge of an `Edges` value.
///
/// With `flat`, each of the `segments` cuts is a flat face with sharp edges. Without it the
/// cuts are samples of an arc.
///
/// `owners` names the operand that owns each new face; without it the new faces stay
/// unclaimed.
///
/// `ends` are the ends of a cut that is only a part of an edge, each with a point behind it
/// on the cut. Past such an end the cut has a plain stop: a flat facet as long as the cut is
/// wide goes up to the edge. (MEASURED: `bmesh.ops.bevel` does this at a vertex inside a
/// straight edge.)
#[allow(clippy::too_many_arguments)]
pub fn bevel(
    m: &Mesh,
    width: f64,
    segments: i64,
    flat: bool,
    sel: Option<&[(Vec3, Vec3)]>,
    ends: &[(Vec3, Vec3)],
    owners: Option<&crate::select::Owners>,
) -> Result<Mesh, String> {
    let take = || (NARROW_CUT.with(|c| c.take()), WIDE_CUT.with(|c| c.take()), MISSED.with(|c| c.get()), FOLD.with(|c| c.take()));
    let was = take();
    let at_width = |way: Way, w: f64| {
        MISSED.with(|c| c.set(was.2));
        let out = cut(m, w, segments, flat, sel, ends, owners, way);
        (out, take())
    };
    let run = |way: Way| at_width(way, width);
    let left = |r: &(Result<Option<Mesh>, String>, Said)| match r.0 {
        Ok(Some(_)) => r.1 .0.map_or(1.0, |c| c.built / c.asked),
        _ => 0.0,
    };
    // the wider one of the two ways with balls
    let with_balls = || {
        let first = run(Way::Balls);
        let second = if left(&first) < 1.0 { Some(run(Way::FacetBalls)) } else { None };
        match second {
            Some(second) if left(&second) > left(&first) => second,
            _ => first,
        }
    };
    let (mut out, mut now) = run(Way::Facets);
    // where inside and outside edges meet, the inside ones are filled first
    if MIXED.with(|c| c.take()) && ends.is_empty() {
        PLAIN.with(|c| c.set(now.0.is_none() && now.1.is_none() && now.3.is_none()));
        let first = with_balls();
        PLAIN.with(|c| c.set(false));
        let whole = first.1 .0.is_none_or(|c| c.built >= TOLD * c.asked);
        if matches!(first.0, Ok(Some(_))) && whole {
            (out, now) = first;
        }
    }
    if now.0.is_some() || now.1.is_some() || now.3.is_some() {
        // a facet of a curve can be in the way: cut the wall and not its facets
        let (wide, facet) = (now.1.is_some() || now.3.is_some(), now.0.is_some_and(|c| c.facet));
        // the old cut keeps its result where it has the whole width
        let joined = if wide || facet { None } else { Some(run(Way::Joined)) };
        let done = joined.as_ref().is_some_and(|j| j.1 .0.is_none() && j.1 .1.is_none() && j.1 .3.is_none());
        let none = (Ok(None), (None, None, was.2, None));
        let new = ends.is_empty() && !done;
        // first with the full radius over each rim (AF-482); a chamfer has no ball
        let balls = if new && segments > 1 { with_balls() } else { none.clone() };
        let sheets = if left(&balls) == 1.0 || !new { balls.clone() } else { run(Way::Sheets) };
        // the outlines fit, and a strip can fold: then the largest width with no fold (AF-501)
        let mut sheets = match sheets.1 .3 {
            Some(at) => widest_flat(width, sheets.1 .0.map_or(width, |c| c.built), at, |w| at_width(Way::Sheets, w)),
            None => sheets,
        };
        if left(&balls) > 0.0 && left(&balls) >= left(&sheets) {
            sheets = balls;
        }
        let fits = matches!(sheets.0, Ok(Some(_)));
        // the old cut knows where it folds a face
        if let (Some(cut), Some(at)) = (&mut sheets.1 .0, now.1.and_then(|c| c.at)) {
            if cut.at[0].is_nan() {
                (cut.at, cut.long) = (at, 0.0);
            }
        }
        (out, now) = if fits && sheets.1 .0.is_none() {
            sheets
        } else {
            let joined = joined.unwrap_or_else(|| run(Way::Joined));
            // where a straight edge is the limit, the two cuts can differ by a rounding only
            let part = if facet { 1.0 } else { TOLD };
            let wider = joined.1 .1.is_some()
                || joined.1 .3.is_some()
                || joined.1 .0.zip(sheets.1 .0).is_some_and(|(j, s)| s.built * part >= j.built);
            if fits && wider { sheets } else { joined }
        };
        // no width is free of the fold: the cut stays, and the message gives the place
        if let (None, None, Some(at)) = (&now.0, &now.1, now.3) {
            now.1 = Some(WideCut { asked: width, fits: 1e-3 * width, at: Some(at) });
        }
    }
    let out = out?;
    NARROW_CUT.with(|c| c.set(was.0));
    WIDE_CUT.with(|c| c.set(was.1));
    MISSED.with(|c| c.set(now.2));
    if let Some(c) = now.0 {
        note_narrow_cut(c);
    }
    if let Some(c) = now.1.filter(|n| WIDE_CUT.with(|c| c.get().is_none_or(|o| n.fits < o.fits))) {
        WIDE_CUT.with(|w| w.set(Some(c)));
    }
    Ok(out.unwrap_or_else(|| m.clone()))
}

/// What [`cut`] says of itself: the limits, the edges that are missing, and the place of a fold.
type Said = (Option<NarrowCut>, Option<WideCut>, (usize, usize), Option<Vec3>);

/// The widest cut below `wide` that folds at no place and stays in the box of the solid, with the limit for its message. `at` is the
/// place of the fold at the width `wide`, and `asked` is the width of the source.
fn widest_flat(asked: f64, wide: f64, at: Vec3, run: impl Fn(f64) -> (Result<Option<Mesh>, String>, Said)) -> (Result<Option<Mesh>, String>, Said) {
    let (mut lo, mut hi, mut at, mut best) = (wide, wide, at, None);
    for _ in 0..44 {
        let x = match best {
            None if 0.8 * hi < 1e-3 * asked => break,
            None => 0.8 * hi,
            Some(_) if hi - lo < 2e-2 * hi => break,
            Some(_) => 0.5 * (lo + hi),
        };
        let got = run(x);
        match got.1 .3 {
            None if matches!(got.0, Ok(Some(_))) => (lo, best) = (got.1 .0.map_or(x, |c| c.built), Some(got)),
            fold => (hi, at) = (x, fold.unwrap_or(at)),
        }
    }
    match best {
        Some((out, mut said)) => {
            said.0 = Some(NarrowCut { asked, built: lo, facet: false, at, long: 0.0 });
            (out, said)
        }
        None => (Ok(None), (None, None, (0, 0), None)),
    }
}

/// A cut must leave a closed solid closed, or no boolean and no fill of it is right.
const OPENED: &str = "a `bevel` or a `round` cannot close the solid again after this cut: its \
     corners do not fit. Make the `radius:` smaller, or select the edges with `edges(…)` and \
     leave out the ones at that corner";

/// The ratio of the two tangents of an arc from which no circle stands for it: [`arc_point`].
const UNEVEN: f64 = 1.5;

/// The cosine of 178.2°: two faces that lie double.
const DOUBLE: f64 = -0.9995;

/// How [`cut`] moves the outline of a face.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// The outline of each flat facet. The cut can come out narrower than its source says.
    Facets,
    /// [`Way::Facets`], after [`join_facets`] where that gives the whole width.
    Joined,
    /// [`Way::Joined`], and `None` when the solid has no room for the width.
    WholeWidth,
    /// The outline of each face of the shape ([`sheet`]), and `None` when it does not fit.
    Sheets,
    /// [`Way::Sheets`] with each crease that a fill runs into and with the balls of the corners, and
    /// `None` when there is no such corner.
    Balls,
    /// The same with each facet of a curve as a face of its own: the corners of flat faces can have
    /// their balls where a curved wall has no outline that fits.
    FacetBalls,
}

/// [`bevel`], in one [`Way`].
#[allow(clippy::too_many_arguments)]
fn cut(
    m: &Mesh,
    width: f64,
    segments: i64,
    flat: bool,
    sel: Option<&[(Vec3, Vec3)]>,
    ends: &[(Vec3, Vec3)],
    owners: Option<&crate::select::Owners>,
    way: Way,
) -> Result<Option<Mesh>, String> {
    let whole_width = matches!(way, Way::WholeWidth | Way::Sheets | Way::Balls | Way::FacetBalls);
    let whole = m;
    let segs = segments.max(1) as usize;
    let w = if sel.is_some() {
        width
    } else {
        width.max(WIDTH_FLOOR)
    };
    if w <= 0.0 {
        return Ok(Some(m.clone()));
    }
    let welded = drop_noise_edges(m, false);
    let m = welded.as_ref().unwrap_or(m);
    let on_sheets = matches!(way, Way::Sheets | Way::Balls | Way::FacetBalls);
    let with_balls = matches!(way, Way::Balls | Way::FacetBalls);
    let flipped = if on_sheets { flip_needles(m) } else { None };
    let m = flipped.as_ref().unwrap_or(m);
    let (mut split, mut w, mut inner) = (None, w, Vec::new());
    for &(p, back) in ends {
        if let Some((p, far)) = end_on_edge(m, p, back) {
            let dir = unit(sub(far, p));
            let mut room = norm(sub(far, p)); // the stop must fit on the edge
            for &(q, back) in &inner {
                // and beside the stop of another cut of the same edge
                let gap = norm(sub(q, p));
                if dot(dir, back) < -0.999 && norm(sub(q, add(p, muls(dir, gap)))) <= 1e-6 * extent(m) {
                    room = room.min(gap / 2.0);
                }
            }
            w = w.min(0.999 * room);
            inner.push((p, dir));
        }
    }
    let mut stops: HashMap<[[i64; 3]; 2], ()> = HashMap::new();
    for &(p, dir) in &inner {
        let tip = add(p, muls(dir, w));
        for q in [p, tip] {
            split = Some(split_at(split.as_ref().unwrap_or(m), q));
        }
        let (a, b) = (key5(p), key5(tip));
        stops.insert(if a <= b { [a, b] } else { [b, a] }, ());
    }
    let m = split.as_ref().unwrap_or(m);
    let r = region::merge(m);
    if r.tris.is_empty() {
        return Ok(Some(m.clone()));
    }

    // ---------------------------------------------------------------- pick
    let mut face_edges = r.face_edges();
    let mut beveled: HashMap<(u32, u32), ()> = HashMap::new();
    let mut soft: Vec<(u32, u32)> = Vec::new();
    match sel {
        None => {
            for e in &face_edges {
                if e.angle > ANGLE_LIMIT {
                    beveled.insert((e.a, e.b), ());
                }
            }
            seam::whole(m, &r, &face_edges, &mut beveled);
            if way == Way::Balls {
                soft = seam::creases(m, &r, &face_edges, &beveled);
                beveled.extend(soft.iter().map(|e| (*e, ())));
            }
        }
        Some(named) => {
            let mut want: HashMap<[[i64; 3]; 2], ()> = HashMap::new();
            // The range of a part is read in the frame of the solid and posed after that, so
            // its points are a rounding away from the vertices, and a rounded key can miss
            // them.
            let at = |p: Vec3| match ends.is_empty() {
                true => p,
                false => {
                    let far = |q: &Vec3| norm(sub(*q, p));
                    r.pos.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(p)
                }
            };
            for (p, q) in named {
                let (kp, kq) = (key5(at(*p)), key5(at(*q)));
                want.insert(if kp <= kq { [kp, kq] } else { [kq, kp] }, ());
            }
            let asked: Vec<_> = want.keys().copied().collect();
            let mut found: HashMap<[[i64; 3]; 2], ()> = HashMap::new();
            want.extend(stops.keys().map(|k| (*k, ())));
            for e in &face_edges {
                let kp = key5(r.pos[e.a as usize]);
                let kq = key5(r.pos[e.b as usize]);
                let k = if kp <= kq { [kp, kq] } else { [kq, kp] };
                if want.contains_key(&k) {
                    beveled.insert((e.a, e.b), ());
                    found.insert(k, ());
                }
            }
            let missed = asked.iter().filter(|k| !found.contains_key(*k)).count();
            if missed > 0 {
                MISSED.with(|c| c.set(c.get().max((missed, asked.len()))));
            }
        }
    }
    if beveled.is_empty() {
        return Ok(Some(m.clone()));
    }
    let ekey = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
    let is_bev = |a: u32, b: u32| beveled.contains_key(&ekey(a, b));

    // ---------------------------------------------------------- the sheets
    let mut sheets: Option<(sheet::Sheets, sheet::Offset)> = None;
    if on_sheets {
        let Some(mut s) = sheet::join(&r, &face_edges, &beveled, way == Way::FacetBalls) else { return Ok(None) };
        let size = extent(m);
        if with_balls {
            match s.corners(&r, &beveled, &soft, PLAIN.with(|c| c.get()), size) {
                Some(all) if !all.is_empty() => s.corners = all,
                _ => return Ok(None),
            }
        }
        let Some((off, low)) = sheet::widest(&r, &s, &beveled, w, segs, size) else { return Ok(None) };
        if let Some(low) = low {
            let (a, b) = low.at.unwrap_or(([f64::NAN; 3], [f64::NAN; 3]));
            let (at, long) = (muls(add(a, b), 0.5), norm(sub(b, a)));
            note_narrow_cut(NarrowCut { asked: width, built: low.built, facet: false, at, long });
            w = low.built;
        }
        face_edges.retain(|e| beveled.contains_key(&(e.a, e.b)));
        sheets = Some((s, off));
    }

    // -------------------------------------------------------- corner points
    let mut corners = match &sheets {
        None => corner_points(&r, &beveled, w),
        Some((s, off)) => {
            let mut all = Vec::new();
            for lp in s.loops.iter().flatten() {
                for (k, &v) in lp.iter().enumerate() {
                    let (prev, next) = (lp[(k + lp.len() - 1) % lp.len()], lp[(k + 1) % lp.len()]);
                    // the new point names the corner, because one sheet can have two at one vertex
                    let id = off.at[&(prev, v)];
                    let node = &off.nodes[id];
                    let (bev_prev, bev_next) = (is_bev(prev, v), is_bev(v, next));
                    all.push(Corner { region: id as u32, v, prev, next, pt: node.pos, n: node.n, bev_prev, bev_next });
                }
            }
            all
        }
    };

    // ------------------------------------------------------------- the clamp
    // `use_clamp_overlap` is ON in both reference paths, and it is GLOBAL:
    // MEASURED (Blender 5.2) on a 2-cube unioned with a 0.2-thick slab at
    // width 0.3, EVERY offset comes back 0.1 — the thin slab's limit, applied
    // to the fat cube's edges too. A 2-cube alone at 0.3 keeps 0.3.
    //
    // The limit is the offset at which some face's boundary edge collapses.
    // The corner point is LINEAR in the width, so each boundary edge shrinks at
    // a fixed rate `k` — the two end corner points' displacement along the edge
    // — and the edge dies at `L / k`. MEASURED: a 2-cube clamps to 1.0 (`2/2`),
    // a 0.18 x 0.06 x 0.008 bar to 0.004 (`0.008/2`), a 48-gon cap to its
    // apothem, and a lathe's side quad imposes nothing because its unbeveled
    // vertical edges move the corner PERPENDICULAR to the rim edge.
    if sheets.is_none() {
        let mut lim = f64::INFINITY;
        let on_curve: HashMap<(u32, u32), ()> =
            face_edges.iter().filter(|e| e.angle <= ANGLE_LIMIT).map(|e| ((e.a, e.b), ())).collect();
        // under `w`: the limit, if it is one of a facet, and the ends of the edge
        let mut limits: Vec<(f64, bool, Vec3, Vec3)> = Vec::new();
        let mut joins: Vec<(Vec3, Vec3)> = Vec::new(); // the smooth end of such a facet, and the other
        let mut pt: HashMap<(u32, u32), Vec3> = HashMap::new();
        for c in &corners {
            pt.insert((c.region, c.v), c.pt);
        }
        for (rid, reg) in r.regions.iter().enumerate() {
            for lp in &reg.loops {
                let l = lp.len();
                for k in 0..l {
                    let (v0, v1) = (lp[k], lp[(k + 1) % l]);
                    let (a, b) = (r.pos[v0 as usize], r.pos[v1 as usize]);
                    let len = norm(sub(b, a));
                    if len < 1.0e-15 {
                        continue;
                    }
                    let dir = muls(sub(b, a), 1.0 / len);
                    let p0 = pt.get(&(rid as u32, v0)).copied().unwrap_or(a);
                    let p1 = pt.get(&(rid as u32, v1)).copied().unwrap_or(b);
                    let rate = (dot(sub(p0, a), dir) - dot(sub(p1, b), dir)) / w;
                    if rate > 1.0e-12 {
                        let at = len / rate;
                        lim = lim.min(at);
                        if at < w * TOLD {
                            let corner = |i: usize| {
                                let p = r.pos[lp[i % l] as usize];
                                let q = pt.get(&(rid as u32, lp[i % l])).copied().unwrap_or(p);
                                (p, add(p, muls(sub(q, p), at / w)))
                            };
                            let now: Vec<(Vec3, Vec3)> = (0..l).map(corner).collect();
                            // the step is one facet of a curved wall, and the wall goes on
                            let wall = [k + l - 1, k + 1]
                                .map(|i| on_curve.contains_key(&ekey(lp[i % l], lp[(i + 1) % l])));
                            let turn = stops_at_a_facet(&now, k, reg.normal);
                            match [wall[0] || turn[0], wall[1] || turn[1]] {
                                [true, false] => joins.push((a, b)),
                                [false, true] => joins.push((b, a)),
                                // a crease between two curves: a join there makes both coarse
                                _ => {}
                            }
                            limits.push((at, wall != [false; 2] || turn != [false; 2], a, b));
                        }
                    }
                }
            }
        }
        if matches!(way, Way::Joined | Way::WholeWidth) && ends.is_empty() {
            if let Some((m, sel)) = join_facets(m, &joins, sel, 2.0 * w) {
                let (wide, missed) = (WIDE_CUT.with(|c| c.get()), MISSED.with(|c| c.get()));
                let past = cut(&m, width, segments, flat, sel.as_deref(), ends, owners, Way::WholeWidth)?;
                if past.is_some() {
                    return Ok(past);
                }
                WIDE_CUT.with(|c| c.set(wide));
                MISSED.with(|c| c.set(missed));
            }
        }
        if whole_width && lim < w * (1.0 - 1e-9) {
            return Ok(None);
        }
        let mut least = limits.iter().filter(|(at, ..)| *at <= lim * (1.0 + 1e-5)).peekable();
        if least.peek().is_some() {
            let least: Vec<_> = least.collect();
            let q = |x: f64| libm::rint(x * 1e4) as i64;
            let edge = least.iter().map(|(_, _, a, b)| (muls(add(*a, *b), 0.5), norm(sub(*b, *a))));
            let (at, long) = edge.min_by_key(|(at, _)| at.map(q)).expect("a limit");
            let facet = least.iter().all(|l| l.1);
            note_narrow_cut(NarrowCut { asked: width, built: lim, facet, at, long });
        }
        if !inner.is_empty() && lim < w * (1.0 - 1e-9) {
            // a stop is as long as the cut is wide, so its tip moves too
            return cut(whole, lim, segments, flat, sel, ends, owners, Way::Facets);
        }
        if lim < w {
            w = lim;
            corners = corner_points(&r, &beveled, w);
        }
    }

    // ------------------------------------------------- the rotational cycles
    // Around a vertex the regions form a cycle: leave a corner by its NEXT
    // edge, and the region on the other side meets the vertex with that same
    // vertex as its PREV.
    let mut by_prev: HashMap<(u32, u32), usize> = HashMap::new();
    let mut by_v: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, c) in corners.iter().enumerate() {
        by_prev.entry((c.v, c.prev)).or_insert(i);
        by_v.entry(c.v).or_default().push(i);
    }
    let mut vs: Vec<u32> = by_v.keys().copied().collect();
    vs.sort_unstable();
    let mut cycles: Vec<Vec<usize>> = Vec::new();
    for v in &vs {
        let idxs = &by_v[v];
        if !idxs.iter().any(|&i| corners[i].bev_prev || corners[i].bev_next) {
            continue;
        }
        let start = *idxs.iter().min().unwrap();
        let mut cyc = vec![start];
        let mut cur = start;
        let mut closed = false;
        while cyc.len() <= idxs.len() {
            let nxt = match by_prev.get(&(*v, corners[cur].next)) {
                Some(&i) => i,
                None => break,
            };
            if nxt == start {
                closed = true;
                break;
            }
            cyc.push(nxt);
            cur = nxt;
        }
        if closed && cyc.len() >= 2 {
            cycles.push(cyc);
        }
    }

    // ---------------------------------------------------- the stop points
    // On an UNBEVELED edge of a beveled vertex the two adjacent regions each
    // stop somewhere along that edge; the hole runs to the FARTHER of the two,
    // and the nearer region extends to it. That single point is what keeps the
    // terminating bevel watertight — MEASURED on the selective cube, where the
    // top face comes back as an OCTAGON through exactly these points and
    // Blender emits no corner face at all.
    let mut stop: HashMap<((u32, u32), u32), Vec3> = HashMap::new();
    for c in &corners {
        for (other, on_edge) in [(c.prev, !c.bev_prev), (c.next, !c.bev_next)] {
            if !on_edge {
                continue;
            }
            let k = (ekey(c.v, other), c.v);
            let d = norm(sub(c.pt, r.pos[c.v as usize]));
            let keep = match stop.get(&k) {
                Some(q) => d > norm(sub(*q, r.pos[c.v as usize])),
                None => true,
            };
            if keep {
                stop.insert(k, c.pt);
            }
        }
    }

    // ------------------------------------------------------------ the chains
    // What each region's boundary does at a beveled vertex:
    //   both edges beveled  -> its own corner point
    //   one edge beveled    -> the stop point on the OTHER, unbeveled edge
    //   neither beveled     -> both stop points, a chord across the corner
    let mut chain: HashMap<(u32, u32), Vec<Vec3>> = HashMap::new();
    for c in &corners {
        let sp = |o: u32| stop.get(&(ekey(c.v, o), c.v)).copied().unwrap_or(c.pt);
        let ch = match (c.bev_prev, c.bev_next) {
            (true, true) => vec![c.pt],
            (true, false) => vec![sp(c.next)],
            (false, true) => vec![sp(c.prev)],
            (false, false) => {
                let (a, b) = (sp(c.prev), sp(c.next));
                if a == b {
                    vec![a]
                } else {
                    vec![a, b]
                }
            }
        };
        // a sheet has its own stops, and a chord where a cut ends at it
        let ch = match &sheets {
            None => ch,
            Some((_, off)) => match off.chord.get(&(c.prev, c.v)) {
                Some(i) => vec![c.pt, off.nodes[*i.last().expect("a corner")].pos],
                None => vec![c.pt],
            },
        };
        chain.insert((c.region, c.v), ch);
    }

    // ------------------------------------------------------------ emit
    let mut out = Mesh::new();
    let mut base: HashMap<u32, u32> = HashMap::new();
    let mut moved: HashMap<(u32, u32), u32> = HashMap::new();
    let mut tail: HashMap<(u32, u32), u32> = HashMap::new();
    // Two regions at one vertex can land on the SAME corner point — a lathe's
    // two side facets both stop `w` down the shared vertical edge. They must
    // share ONE output vertex, or the strips that meet there are stitched to
    // coincident-but-distinct indices and the mesh is not edge-manifold.
    let mut byp: HashMap<(u32, [u64; 3]), u32> = HashMap::new();
    if let Some((_, off)) = &sheets {
        out.pos = off.nodes.iter().map(|n| n.pos).collect();
        moved = corners.iter().map(|c| ((c.region, c.v), c.region)).collect();
        for (f, ts) in &off.faces {
            let src = r.dominant_src(m, *f as usize);
            let prov = r.dominant_prov(m, *f as usize);
            for t in ts {
                match src {
                    Some(i) => out.push_tri_from(*t, m, i),
                    None => out.push_tri(*t, prov),
                }
            }
        }
    }
    for c in &corners {
        let ch = &chain[&(c.region, c.v)];
        if ch[0] == r.pos[c.v as usize] || moved.contains_key(&(c.region, c.v)) {
            continue;
        }
        let k = (c.v, bits(ch[0]));
        let idx = *byp.entry(k).or_insert_with(|| {
            out.pos.push(ch[0]);
            (out.pos.len() - 1) as u32
        });
        moved.insert((c.region, c.v), idx);
    }
    macro_rules! at {
        ($rid:expr, $v:expr) => {{
            let (rid, v) = ($rid, $v);
            match moved.get(&(rid, v)) {
                Some(&i) => i,
                None => *base.entry(v).or_insert_with(|| {
                    out.pos.push(r.pos[v as usize]);
                    (out.pos.len() - 1) as u32
                }),
            }
        }};
    }
    // the second point of a two-point chain gets its own index
    for c in &corners {
        let ch = chain[&(c.region, c.v)].clone();
        if let Some(i) = sheets.as_ref().and_then(|(_, off)| off.chord.get(&(c.prev, c.v))) {
            tail.insert((c.region, c.v), *i.last().expect("a corner") as u32);
        } else if ch.len() == 2 {
            let k = (c.v, bits(ch[1]));
            let idx = *byp.entry(k).or_insert_with(|| {
                out.pos.push(ch[1]);
                (out.pos.len() - 1) as u32
            });
            tail.insert((c.region, c.v), idx);
        }
    }

    // The region's own triangles, with the chain's FIRST point substituted for
    // the vertex. A two-point chain also needs the ear between the two points
    // and the next loop vertex, which restores exactly the area the chord cut.
    //
    // The substitution keeps the input's triangulation, and that triangulation
    // is only still VALID when it tiles the offset face exactly. A region with
    // a HOLE can break it: the outer boundary moves in, the hole boundary moves
    // out, and a triangle that spanned the gap between them now covers part of
    // the enlarged hole. `mounted_bracket::column` is the corpus case — the
    // bolt's underside is a hexagon with the shank's rim as a hole, and the
    // kernel's annulus triangulation carries an ear across three hexagon
    // corners whose chord clears the rim by 0.005 before the bevel and by
    // nothing after it. The doubled sheet then crosses the hole's own chamfer
    // strip and the operand gate refuses the part.
    //
    // So the port CHECKS the substitution and repairs it where it fails. The
    // check is a CROSSING test, not an area test: a signed area is a functional
    // of the boundary alone (the interior edges cancel in pairs), so moving the
    // vertices of a fixed triangulation NEVER changes the sum, and the overlap
    // above balances an equal gap exactly. What does change is incidence — an
    // interior edge that crosses a boundary edge. Where one does, the region is
    // re-triangulated from its offset boundary loops, which emits the same
    // planar polygon and therefore the same volume, the same surface and the
    // same boundary edges.
    //
    // A cut that stops inside an edge breaks it too: the outline goes in at the stop, across
    // the triangles that met on the edge.
    //
    // So does an inner corner of ONE outline, as on the side of an L-bracket: it moves
    // into the face, across the triangles that met there (AF-424). A union can also leave a
    // point INSIDE a face. That point stays, and the outline can go past it. Any other
    // outline stays convex, so each of its triangles stays inside, and it needs no check.
    // The check is quadratic in the size of the region.
    let facets = if sheets.is_none() { &r.regions[..] } else { &[] };
    for (rid, reg) in facets.iter().enumerate() {
        let dom = r.dominant_prov(m, rid);
        // the source triangle a rebuilt face copies its id and its texture map
        // from; `None` only for an empty region, which emits nothing
        let dom_src = r.dominant_src(m, rid);
        let push_dom = |out: &mut Mesh, t: [u32; 3]| match dom_src {
            Some(s) => out.push_tri_from(t, m, s),
            None => out.push_tri(t, dom),
        };
        let rid = rid as u32;
        let n = reg.normal;
        let sub_pt = |v: u32| match chain.get(&(rid, v)) {
            Some(c) => c[0],
            None => r.pos[v as usize],
        };
        let mut crossed = false;
        if let [lp] = &reg.loops[..] {
            let of = |v: &u32| (r.pos[*v as usize], &chain[&(rid, *v)]);
            if lp.iter().map(of).any(|(p, ch)| ch.iter().any(|q| *q != p)) {
                let new = vec![lp.iter().flat_map(|v| of(v).1.clone()).collect::<Vec<_>>()];
                let old = vec![lp.iter().flat_map(|v| vec![of(v).0; of(v).1.len()]).collect::<Vec<_>>()];
                if !boundary_is_simple(&new, n) && boundary_is_simple(&old, n) {
                    let fits = largest_simple(&old, &new, n);
                    let at = first_to_cross(&old[0], &new[0], fits + 1e-4, n);
                    note_wide_cut(WideCut { asked: width, fits: w * fits, at }, w);
                }
            }
        }
        let rim: std::collections::HashSet<u32> = reg.loops.iter().flatten().copied().collect();
        let point_inside = reg.tris.iter().flat_map(|&t| r.tris[t as usize]).any(|v| !rim.contains(&v));
        let inner_corner = |lp: &Vec<u32>| {
            let at = |k: usize| r.pos[lp[k % lp.len()] as usize];
            (0..lp.len()).any(|k| {
                let (a, b) = (sub(at(k + 1), at(k)), sub(at(k + 2), at(k + 1)));
                dot(n, cross(a, b)) < -STRAIGHT * norm(a) * norm(b)
            })
        };
        if reg.loops.len() > 1 || !inner.is_empty() || point_inside || reg.loops.iter().any(inner_corner) {
            let mut faces: Vec<[Vec3; 3]> = Vec::with_capacity(reg.tris.len());
            for &ti in &reg.tris {
                let t = r.tris[ti as usize];
                faces.push([sub_pt(t[0]), sub_pt(t[1]), sub_pt(t[2])]);
            }
            let mut bounds: Vec<Vec<Vec3>> = Vec::with_capacity(reg.loops.len());
            for lp in &reg.loops {
                let l = lp.len();
                let mut pts: Vec<Vec3> = Vec::with_capacity(l);
                for k in 0..l {
                    let ch = &chain[&(rid, lp[k])];
                    pts.extend_from_slice(ch);
                    if ch.len() == 2 {
                        // the ear the chord cut, which the tail pass emits
                        faces.push([ch[0], ch[1], sub_pt(lp[(k + 1) % l])]);
                    }
                }
                bounds.push(pts);
            }
            // Repair only where there IS a face to rebuild. When the offset
            // loops cross EACH OTHER the annulus has turned itself inside out
            // and no polygon exists — `maintenance_gantry::upper__arm__boom`
            // has a 0.03-wide wall between its outer boundary and its hole and
            // a 0.02 offset, so the two boundaries pass through one another by
            // 0.01. The reference's own output there is within the ε gate of
            // the substituted mesh, and that part PASSES; rebuilding it from a
            // boundary that does not bound would replace a passing face with a
            // hole.
            let simple = boundary_is_simple(&bounds, n);
            crossed = simple && substitution_crosses(&faces, &bounds, n);
            if !simple && reg.loops.len() > 1 {
                let old: Vec<Vec<Vec3>> = reg
                    .loops
                    .iter()
                    .map(|lp| {
                        let of = |v: &u32| vec![r.pos[*v as usize]; chain[&(rid, *v)].len()];
                        lp.iter().flat_map(of).collect()
                    })
                    .collect();
                let fits = w * largest_simple(&old, &bounds, n);
                note_wide_cut(WideCut { asked: width, fits, at: None }, w);
            }
        }
        if crossed {
            let mut loops: Vec<Vec<u32>> = Vec::with_capacity(reg.loops.len());
            for lp in &reg.loops {
                let mut idx: Vec<u32> = Vec::with_capacity(lp.len());
                for &v in lp {
                    idx.push(at!(rid, v));
                    if let Some(&t1) = tail.get(&(rid, v)) {
                        idx.push(t1);
                    }
                }
                loops.push(idx);
            }
            if let Some(ts) = triangulate_face(&out.pos, &loops, n) {
                // A REBUILT face has no per-triangle source to carry, so it
                // takes the region's dominant provenance id — the id the face
                // itself carries.
                for t in ts {
                    push_dom(&mut out, t);
                }
                continue;
            }
        }
        for &ti in &reg.tris {
            let t = r.tris[ti as usize];
            let a = at!(rid, t[0]);
            let b = at!(rid, t[1]);
            let c = at!(rid, t[2]);
            if a != b && b != c && c != a {
                // the inset copy of an input triangle keeps that triangle's
                // provenance: the bevel MOVES a face, it does not mint one.
                out.push_tri_from([a, b, c], m, r.src[ti as usize] as usize);
            }
        }
        for lp in &reg.loops {
            let l = lp.len();
            for k in 0..l {
                let v = lp[k];
                let nx = lp[(k + 1) % l];
                if let Some(&t1) = tail.get(&(rid, v)) {
                    let t0 = at!(rid, v);
                    let t2 = at!(rid, nx);
                    if t0 != t1 && t1 != t2 && t0 != t2 {
                        // the ear the chord cut belongs to the same face.
                        push_dom(&mut out, [t0, t1, t2]);
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------- the rings
    // The profile ring lives at a VERTEX, not at an edge end.
    //
    // MEASURED (Blender 5.2, 48-gon cylinder r 0.055 h 0.04, width 0.018,
    // segments 4): 480 verts, 434 faces, volume 0.000330601. 434 = 48 side
    // quads + 2 caps + 96 rim edges x 4 chamfer quads, and NO corner face at
    // all; 480 = 48 cap-ring + 48 side-ring + 48 x 3 arc samples, per rim. So
    // the rounded rim is a torus band of FIVE 48-gon rings, and the two rim
    // edges meeting at a rim vertex SHARE one arc column there.
    //
    // The port reproduces that: at a vertex whose hole boundary is a two-gon —
    // two beveled edges whose arcs run between the SAME pair of stop points —
    // the two edges share one ring, built from the MEAN normal of the regions
    // on each side of it, which is the meridian plane the torus needs. Giving
    // each edge its own arc instead lands a 7x triangle budget and a corner
    // sliver at every rim vertex.
    // the normal of a face at a corner, and beside a directed edge of its outline
    let mut corner_n: HashMap<(u32, u32), Vec3> = corners.iter().map(|c| ((c.region, c.v), c.n)).collect();
    // the second corner of an outline at one old point has a name of its own too
    let mut second: HashMap<(u32, u32), u32> = HashMap::new();
    if let Some((_, off)) = &sheets {
        for c in &corners {
            if let Some(&i) = off.chord.get(&(c.prev, c.v)).and_then(|w| w.last()) {
                second.insert((c.region, c.v), i as u32);
                moved.insert((i as u32, c.v), i as u32);
                chain.insert((i as u32, c.v), vec![off.nodes[i].pos]);
                corner_n.insert((i as u32, c.v), off.nodes[i].n);
            }
        }
    }
    let corner_n = corner_n;
    let edge_n = |g: u32, a: u32, b: u32| match &sheets {
        None => r.regions[g as usize].normal,
        Some((s, _)) => s.edge_normal((a, b)).unwrap_or_else(|| corner_n[&(g, a)]),
    };
    // the corners at the end `v` of an edge, on its two sides
    let next_at: HashMap<(u32, u32), u32> =
        corners.iter().map(|c| ((c.v, c.next), *second.get(&(c.region, c.v)).unwrap_or(&c.region))).collect();
    let corners_of = |e: &region::FaceEdge, v: u32| match &sheets {
        None => (e.r0, e.r1),
        Some((_, off)) if v == e.a => (next_at[&(e.a, e.b)], off.at[&(e.b, e.a)] as u32),
        Some((_, off)) => (off.at[&(e.a, e.b)] as u32, next_at[&(e.b, e.a)]),
    };
    let mut rings: HashMap<((u32, u32), u32), Vec<u32>> = HashMap::new();
    // where steps of a curve vanish beside a pivot, some points of the solid share a ring
    let mut shared: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut used: HashMap<u32, HashSet<u32>> = HashMap::new();
    let balls = sheets.as_ref().filter(|(s, _)| !s.corners.soft.is_empty());
    if balls.is_some() {
        for c in corners.iter().filter(|c| cycles.iter().any(|k| corners[k[0]].v == c.v)) {
            [Some(&c.region), second.get(&(c.region, c.v))].into_iter().flatten().for_each(|i| {
                used.entry(*i).or_default().insert(c.v);
            });
        }
    }
    let many = |i: &u32| used.get(i).is_some_and(|v| v.len() > 1);
    // the points of the solid that have the same two new corners beside a cut
    let mut points: HashMap<(u32, u32), HashSet<u32>> = HashMap::new();
    for cyc in cycles.iter().filter(|_| sheets.is_some()) {
        for (k, &ci) in cyc.iter().enumerate() {
            let (c, after) = (&corners[ci], &corners[cyc[(k + 1) % cyc.len()]]);
            if is_bev(c.v, c.next) {
                let i = *second.get(&(c.region, c.v)).unwrap_or(&c.region);
                points.entry((i.min(after.region), i.max(after.region))).or_default().insert(c.v);
            }
        }
    }
    let common = |i: u32, j: u32| many(&i) || many(&j) || points.get(&(i.min(j), i.max(j))).is_some_and(|v| v.len() > 1);
    let mut merged: HashMap<u32, ()> = HashMap::new();
    for cyc in &cycles {
        let v = corners[cyc[0]].v;
        let n = cyc.len();
        let gaps: Vec<usize> = (0..n)
            .filter(|&k| is_bev(v, corners[cyc[k]].next))
            .collect();
        let two = |ci: &usize| corners[*ci].region != *second.get(&(corners[*ci].region, v)).unwrap_or(&corners[*ci].region);
        if gaps.len() != 2 || cyc.iter().any(two) {
            continue;
        }
        // the two runs of regions between the gaps, and their end points
        let (g0, g1) = (gaps[0], gaps[1]);
        let ends = |g: usize| -> (Vec3, Vec3) {
            let a = *chain[&(corners[cyc[g]].region, v)].last().unwrap();
            let b = chain[&(corners[cyc[(g + 1) % n]].region, v)][0];
            (a, b)
        };
        let (a0, b0) = ends(g0);
        let (a1, b1) = ends(g1);
        // a two-gon: gap 0 runs a0 -> b0 and gap 1 runs a1 -> b1 backwards
        if !(a0 == b1 && b0 == a1) {
            continue;
        }
        let run = |from: usize, to: usize| -> Vec3 {
            let mut acc = [0.0, 0.0, 0.0];
            let mut k = from;
            loop {
                acc = add(acc, corners[cyc[k]].n);
                if k == to {
                    break;
                }
                k = (k + 1) % n;
            }
            unit(acc)
        };
        let ns = run((g1 + 1) % n, g0);
        let ne = run((g0 + 1) % n, g1);
        let i_s = at!(corners[cyc[g0]].region, v);
        let i_e = at!(corners[cyc[(g0 + 1) % n]].region, v);
        // each edge from `v`: its direction, and the normals of its two faces from a0 to b0
        let edge = |g: usize| {
            let q = corners[cyc[g]].next;
            let (one, other) = (corners[cyc[g % n]].region, corners[cyc[(g + 1) % n]].region);
            (unit(sub(r.pos[q as usize], r.pos[v as usize])), edge_n(one, v, q), edge_n(other, q, v))
        };
        let ((d0, n00, n01), (d1, n11, n10)) = (edge(g0), edge(g1));
        let sides = [(d0, n00, n01), (d1, n10, n11)];
        let mut ring = vec![i_s];
        let share = common(i_s, i_e);
        let got = shared.get(&(i_s.min(i_e), i_s.max(i_e))).filter(|_| share);
        if let Some(got) = got {
            ring = if got[0] == i_s { got.clone() } else { got.iter().rev().copied().collect() };
            ring.pop();
        }
        for k in ring.len()..segs {
            let t = k as f64 / segs as f64;
            if share {
                out.pos.push(arc_point(a0, b0, corner_n[&(i_s, v)], corner_n[&(i_e, v)], t));
                ring.push((out.pos.len() - 1) as u32);
                continue;
            }
            let p = mitre_point(a0, b0, r.pos[v as usize], &sides, t)
                .unwrap_or_else(|| arc_point(a0, b0, ns, ne, t));
            out.pos.push(p);
            ring.push((out.pos.len() - 1) as u32);
        }
        ring.push(i_e);
        if share {
            shared.insert((i_s.min(i_e), i_s.max(i_e)), ring.clone());
        }
        let e0 = ekey(v, corners[cyc[g0]].next);
        let e1 = ekey(v, corners[cyc[g1]].next);
        let rev: Vec<u32> = ring.iter().rev().copied().collect();
        rings.insert((e0, v), ring);
        rings.insert((e1, v), rev);
        merged.insert(v, ());
    }

    // The ids of the faces on each side of an edge, and around a vertex. An edge of a
    // region can lie on one triangle only, so the ids come from the triangles: two
    // operands with coplanar faces share one region.
    let mut side: HashMap<(u32, u32), u32> = HashMap::new();
    let mut round_v: HashMap<u32, Vec<u32>> = HashMap::new();
    for (t, &i) in r.tris.iter().zip(&r.src) {
        let id = m.prov_of(i as usize);
        for k in 0..3 {
            side.insert((t[k], t[(k + 1) % 3]), id);
            round_v.entry(t[k]).or_default().push(id);
        }
    }
    let mut claims: Vec<(usize, u32)> = Vec::new(); // (first triangle, id) of each new face

    let first_new = out.tris.len();
    let mut strips: Vec<crate::shade::Strip> = Vec::new();
    for e in &face_edges {
        if !beveled.contains_key(&(e.a, e.b)) {
            continue;
        }
        let (n0, n1) = (edge_n(e.r0, e.a, e.b), edge_n(e.r1, e.b, e.a));
        for &v in &[e.a, e.b] {
            let (g0, g1) = corners_of(e, v);
            let i0 = at!(g0, v);
            let i1 = at!(g1, v);
            if let Some(ring) = rings.get(&((e.a, e.b), v)) {
                // a shared ring: orient it r0 -> r1 for this edge
                if out.pos[ring[0] as usize] == out.pos[i0 as usize] {
                    continue;
                }
                let rev: Vec<u32> = ring.iter().rev().copied().collect();
                rings.insert(((e.a, e.b), v), rev);
                continue;
            }
            let p0 = chain[&(g0, v)][0];
            let p1 = chain[&(g1, v)][0];
            let mut ring = vec![i0];
            if i0 == i1 {
                // the tip of a stop: every line of the strip ends in one point
                rings.insert(((e.a, e.b), v), vec![i0; segs + 1]);
                continue;
            }
            // a crease beside the edge of a tower goes round the ball of that edge
            let level = sheets.as_ref().and_then(|(s, off)| {
                let t = s.corners.towers.get(&v)?;
                let q = if v == e.a { e.b } else { e.a };
                let k = [(0, t.base[0]), (segs, t.base[2])].iter().find(|x| x.1 == q)?.0;
                Some(off.rows.towers[&v].iter().map(|row| row[k].0).collect::<Vec<Vec3>>())
            });
            if let Some(mut level) = level {
                if norm(sub(p0, level[segs])) < norm(sub(p0, level[0])) {
                    level.reverse();
                }
                for p in &level[1..segs] {
                    out.pos.push(*p);
                    ring.push((out.pos.len() - 1) as u32);
                }
                ring.push(i1);
                rings.insert(((e.a, e.b), v), ring);
                continue;
            }
            if let Some(got) = shared.get(&(i0.min(i1), i0.max(i1))) {
                let got = if got[0] == i0 { got.clone() } else { got.iter().rev().copied().collect() };
                rings.insert(((e.a, e.b), v), got);
                continue;
            }
            for k in 1..segs {
                let p = arc_point(p0, p1, corner_n[&(g0, v)], corner_n[&(g1, v)], k as f64 / segs as f64);
                out.pos.push(p);
                ring.push((out.pos.len() - 1) as u32);
            }
            ring.push(i1);
            if common(i0, i1) {
                shared.insert((i0.min(i1), i0.max(i1)), ring.clone());
            }
            rings.insert(((e.a, e.b), v), ring);
        }
        let ra = rings[&((e.a, e.b), e.a)].clone();
        let rb = rings[&((e.a, e.b), e.b)].clone();
        let first = out.tris.len();
        if let Some(o) = owners {
            let ids = [(e.a, e.b), (e.b, e.a)].into_iter().filter_map(|k| side.get(&k).copied());
            claims.push((first, o.made(ids)));
        }
        let l = ra.len() - 1;
        // where the outline goes over the lines of a curved wall, the strip has a point too
        let over = |a: u32, b: u32| -> Vec<u32> {
            let got = sheets.as_ref().and_then(|(_, off)| off.over.get(&(a, b)));
            got.map_or(Vec::new(), |ids| ids.iter().map(|i| *i as u32).collect())
        };
        let (first_side, last_side) = (over(e.a, e.b), over(e.b, e.a));
        let mut fans = Vec::new();
        for k in 0..l {
            // WINDING, verified on the measured cube: `r0` traverses a -> b with
            // its interior on the left, so the strip runs r1-side first.
            let low = if k == 0 { &first_side[..] } else { &[] };
            let high = if k == l - 1 { &last_side[..] } else { &[] };
            if low.is_empty() && high.is_empty() {
                emit_poly(&mut out, &[ra[k + 1], rb[k + 1], rb[k], ra[k]]);
                continue;
            }
            // both sides from `b` to `a`
            let near: Vec<u32> = [&[rb[k]][..], &low.iter().rev().copied().collect::<Vec<_>>(), &[ra[k]]].concat();
            let far: Vec<u32> = [&[rb[k + 1]][..], high, &[ra[k + 1]]].concat();
            fans.extend(emit_band(&mut out, &near, &far).into_iter().map(|(t, p)| (k, t, p)));
        }
        if ra[0] == ra[l] || rb[0] == rb[l] {
            continue; // a stop is no band, so its facets are shaded as a corner is
        }
        strips.push(crate::shade::Strip {
            tris: first..out.tris.len(),
            loop_: [ra[l], rb[l], rb[0], ra[0]],
            cuts: (0..l).map(|k| [ra[k + 1], rb[k + 1], rb[k], ra[k]]).collect(),
            fans,
            n0,
            n1,
        });
    }

    // The corner fill: the closed walk of every region's chain and, across a
    // beveled edge, that edge's ring. A terminating bevel and a rim vertex both
    // collapse this walk to two points and emit nothing, which is what Blender
    // does.
    let mut known: HashMap<usize, [Vec3; 3]> = HashMap::new(); // the normals of the faces of a ball
    for cyc in &cycles {
        let v = corners[cyc[0]].v;
        if merged.contains_key(&v) {
            continue;
        }
        if let Some((s, off)) = sheets.as_ref().filter(|(s, _)| s.corners.has(v)) {
            if let Some(o) = owners {
                claims.push((out.tris.len(), o.made(round_v[&v].iter().copied())));
            }
            let work = ball::Work { s, off, rings: &rings, segs, size: extent(m) };
            match work.fill(&mut out, v) {
                Some(n) => known.extend(n),
                None => return Ok(None),
            }
            continue;
        }
        let mut lp: Vec<u32> = Vec::new();
        let mut planes: Vec<(Vec3, f64)> = Vec::new();
        for &ci in cyc.iter() {
            let c = &corners[ci];
            planes.push((c.n, if sheets.is_some() { dot(c.n, c.pt) } else { r.regions[c.region as usize].d }));
            push_unique(&mut lp, at!(c.region, v));
            let between = sheets.as_ref().and_then(|(_, off)| off.chord.get(&(c.prev, c.v)));
            between.into_iter().flatten().for_each(|&i| push_unique(&mut lp, i as u32));
            if let Some(&t1) = tail.get(&(c.region, v)) {
                push_unique(&mut lp, t1);
            }
            if let Some(ring) = rings.get(&(ekey(v, c.next), v)) {
                let ring = ring.clone();
                let head = tail.get(&(c.region, v)).copied().unwrap_or(at!(c.region, v));
                let mid: Vec<u32> = if out.pos[ring[0] as usize] == out.pos[head as usize] {
                    ring[1..ring.len() - 1].to_vec()
                } else {
                    ring[1..ring.len() - 1].iter().rev().copied().collect()
                };
                for x in mid {
                    push_unique(&mut lp, x);
                }
            }
        }
        if lp.len() > 2 && lp.first() == lp.last() {
            lp.pop();
        }
        if lp.len() < 3 {
            continue;
        }
        // The walk goes from region to region over the NEXT edge of each corner, so it goes
        // round the vertex clockwise, seen from outside, and the face that fills the hole goes
        // the other way. The mean normal of the regions does not say it: where ONE cut ends at
        // a corner that sticks out, that face looks against it (AF-469).
        lp.reverse();
        if let Some(o) = owners {
            claims.push((out.tris.len(), o.made(round_v[&v].iter().copied())));
        }
        // where a cut ends at an edge that stays sharp, the fill is the flat end of the cut
        let ends_here = sheets.as_ref().is_some_and(|(_, off)| cyc.iter().any(|&ci| off.chord.contains_key(&(corners[ci].prev, v))));
        if ends_here {
            let mut lp = lp.clone();
            lp.dedup_by(|a, b| out.pos[*a as usize] == out.pos[*b as usize]);
            if out.pos[lp[0] as usize] == out.pos[lp[lp.len() - 1] as usize] {
                lp.pop();
            }
            if lp.len() < 3 {
                continue;
            }
            let pts: Vec<Vec3> = lp.iter().map(|&i| out.pos[i as usize]).collect();
            let turn = (1..pts.len() - 1).map(|k| cross(sub(pts[k], pts[0]), sub(pts[k + 1], pts[0])));
            let n = unit(turn.fold([0.0; 3], add));
            let fill = if boundary_is_simple(&[pts], n) { triangulate_face(&out.pos, &[lp], n) } else { None };
            if let Some(fill) = fill {
                out.tris.extend(fill);
                continue;
            }
        }
        if segs > 1 {
            // all the edges are cut: the ring is one arc of `segs` steps for each of them
            let tips: Vec<(u32, Vec3)> = cyc
                .iter()
                .map(|&ci| (at!(corners[ci].region, v), corners[ci].n))
                .collect();
            let tip = |i: &u32| tips.iter().find(|t| t.0 == *i);
            let whole = lp.len() == cyc.len() * segs;
            if whole {
                let first = lp.iter().position(|i| tip(i).is_some()).unwrap_or(0);
                lp.rotate_left(first);
            }
            // the corner point where each arc starts, and the normal there
            let starts: Option<Vec<(Vec3, Vec3)>> =
                lp.iter().step_by(segs).map(|i| tip(i).map(|t| (out.pos[*i as usize], t.1))).collect();
            let starts = starts.filter(|_| whole);
            emit_round_corner(&mut out, &lp, &planes, w, segs, starts.as_deref(), r.pos[v as usize]);
        } else {
            out.face(&lp);
        }
    }

    // NO `recalc_normals` here. It orients every CONNECTED COMPONENT outward by
    // its own divergence volume, which would invert a CAVITY — a shelled
    // solid's inner skin has to stay wound INWARD so that it subtracts. Every
    // face this module emits is already wound explicitly: a region's triangles
    // inherit the input's winding through the substitution, and the strips and
    // the corner fills take their side from the walk around the vertex. The whole
    // corpus grades identically either way, so this is an invariant held on
    // purpose rather than a measured fix; `scan_pylon_cluster::dish` is a
    // shelled solid whose cavity survives the bevel unchanged.
    crate::shade::bevel_field(m, &mut out, first_new, &strips, flat || segs == 1, &known);
    if !claims.is_empty() {
        let mut prov: Vec<u32> = (0..out.tris.len()).map(|i| out.prov_of(i)).collect();
        let ends = claims.iter().skip(1).map(|c| c.0).chain([prov.len()]);
        for (&(from, id), to) in claims.iter().zip(ends) {
            prov[from..to].fill(id);
        }
        out.set_prov(prov);
    }
    // the walls on both sides of an edge that stays have the same point on it, under two names
    if let Some((_, off)) = sheets.as_ref().filter(|(s, _)| !s.ends.is_empty() || !s.corners.soft.is_empty()) {
        let mut first: HashMap<[u64; 3], u32> = HashMap::new();
        let same: Vec<u32> = (0..off.nodes.len() as u32).map(|i| *first.entry(bits(out.pos[i as usize])).or_insert(i)).collect();
        out.tris.iter_mut().flatten().for_each(|v| *v = *same.get(*v as usize).unwrap_or(v));
    }
    // Two cuts that meet in the middle of a wall leave a face with no width. Its points go
    // together, or the rounding of a later turn makes its triangles cross (AF-424).
    let mut first_new = first_new;
    if let Some((joined, first)) = join_noise_edges(&out, true, first_new).filter(|j| is_closed(&j.0) || !is_closed(&out)) {
        (out, first_new) = (joined, first);
    }
    if let Some((once, first)) = flat::once(&out, first_new, extent(m)) {
        (out, first_new) = (once, first);
    }
    // All edges beside a ball have a cut. Each other cut can end at a sharp edge of the solid, and
    // that edge is no fold.
    let limit = if with_balls { -0.1 } else { DOUBLE };
    if let Some(at) = ball::folded(&out, first_new, extent(m), limit).or_else(|| ball::outside(&out, m, extent(m))) {
        if with_balls {
            return Ok(None);
        }
        FOLD.with(|c| c.set(Some(at)));
    }
    if is_closed(whole) && !is_closed(&out) {
        return if whole_width { Ok(None) } else { Err(OPENED.into()) };
    }
    Ok(Some(out))
}

/// True when each edge of `m` has one triangle on each side.
fn is_closed(m: &Mesh) -> bool {
    let mut open: HashMap<([u64; 3], [u64; 3]), i32> = HashMap::new();
    for t in &m.tris {
        let p = t.map(|v| bits(m.pos[v as usize]));
        for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            *open.entry((a, b)).or_default() += 1;
            *open.entry((b, a)).or_default() -= 1;
        }
    }
    open.values().all(|n| *n == 0)
}

/// The inner point `p` of an edge of `m`, moved onto that edge exactly, and the end of the
/// edge past it, seen from `back`. `None` when `p` is a vertex already.
///
/// A vertex of a boolean is an f32, and `p` is not, so `p` is a rounding off the edge. That
/// bends the edge, and the offset of a corner on a line that is almost straight goes far.
fn end_on_edge(m: &Mesh, p: Vec3, back: Vec3) -> Option<(Vec3, Vec3)> {
    let near = 1e-6 * extent(m);
    if m.pos.iter().any(|q| norm(sub(*q, p)) <= near) {
        return None;
    }
    let dir = unit(sub(p, back));
    m.tris
        .iter()
        .flat_map(|t| (0..3).map(|k| [t[k], t[(k + 1) % 3]].map(|v| m.pos[v as usize])))
        .find(|&[a, b]| on_edge(a, b, p, near))
        .map(|[a, b]| {
            let (d, far) = (sub(b, a), if dot(sub(b, p), dir) > 0.0 { b } else { a });
            (add(a, muls(d, dot(sub(p, a), d) / dot(d, d))), far)
        })
}

/// Is `p` inside the segment `a`–`b`?
fn on_edge(a: Vec3, b: Vec3, p: Vec3, near: f64) -> bool {
    let (d, q) = (sub(b, a), sub(p, a));
    let t = dot(q, d) / dot(d, d);
    t > 0.0 && t < 1.0 && norm(sub(q, muls(d, t))) <= near
}

/// `m` with a vertex at `p` on each triangle edge that goes through it.
fn split_at(m: &Mesh, p: Vec3) -> Mesh {
    let near = 1e-6 * extent(m);
    let mut out = Mesh::new();
    out.pos = m.pos.clone();
    out.field = m.field.clone();
    let v = out.pos.len() as u32;
    out.pos.push(p);
    for (i, t) in m.tris.iter().enumerate() {
        let hit = (0..3).find(|&k| {
            on_edge(m.pos[t[k] as usize], m.pos[t[(k + 1) % 3] as usize], p, near)
        });
        match hit {
            Some(k) => {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                out.push_tri_from([a, v, c], m, i);
                out.push_tri_from([v, b, c], m, i);
            }
            None => out.push_tri_from(*t, m, i),
        }
    }
    out
}

/// The diagonal of the box of `m`.
fn extent(m: &Mesh) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    norm(sub(hi, lo))
}

/// An edge of a boolean result that is shorter than this part of the box diagonal is the
/// rounding of the kernel. `csg::drop_noise_vertices` holds the 2-D twin.
const NOISE_EDGE: f64 = 1e-6;

/// `m` with the two ends of each noise edge joined, or `None` when it has no such edge.
/// `equal`: an edge between two vertices at one position counts too.
///
/// A boolean can put two points 1e-9 apart where three faces meet. The clamp is the
/// smallest `length / rate` over all edges, so one such edge took the bevel of all of
/// `octopod_strider`'s leg away. The direction of the edge is noise too, so the corners at
/// its ends would move by a random amount: the points must go, not the limit alone.
fn drop_noise_edges(m: &Mesh, equal: bool) -> Option<Mesh> {
    join_noise_edges(m, equal, 0).map(|j| j.0)
}

/// [`drop_noise_edges`], and the number of triangles that are left of the `first` ones.
fn join_noise_edges(m: &Mesh, equal: bool, first: usize) -> Option<(Mesh, usize)> {
    let eps = NOISE_EDGE * extent(m);
    let mut to: Vec<u32> = (0..m.pos.len() as u32).collect();
    fn root(to: &[u32], mut i: u32) -> u32 {
        while to[i as usize] != i {
            i = to[i as usize];
        }
        i
    }
    let mut found = false;
    for t in &m.tris {
        for k in 0..3 {
            let (a, b) = (root(&to, t[k]), root(&to, t[(k + 1) % 3]));
            let d = norm(sub(m.pos[a as usize], m.pos[b as usize]));
            // in the input, two vertices at ONE position are the exact weld of `region::merge`
            if a != b && d <= eps {
                to[a.max(b) as usize] = a.min(b);
                found |= equal || d > 0.0;
            }
        }
    }
    if !found {
        return None;
    }
    let mut out = Mesh::new();
    out.pos = m.pos.clone();
    out.field = m.field.clone();
    let mut left = 0;
    for (i, t) in m.tris.iter().enumerate() {
        let t = t.map(|v| root(&to, v));
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            out.push_tri_from(t, m, i);
            left += (i < first) as usize;
        }
    }
    Some((out, left))
}

/// `m` without its needles, or `None` when it has none. A needle is a triangle whose third point
/// lies on its longest edge, to the rounding of the kernel ([`NOISE_EDGE`]). Its normal is noise,
/// so each of its edges can look sharp. The neighbour over the longest edge takes the point.
pub(crate) fn flip_needles(m: &Mesh) -> Option<Mesh> {
    let (eps, len) = (NOISE_EDGE * extent(m), |a: u32, b: u32| norm(sub(m.pos[a as usize], m.pos[b as usize])));
    // the corner opposite the longest edge, where it lies between the ends of that edge
    let needle = |t: &[u32; 3]| {
        let k = (0..3).max_by(|&i, &j| len(t[(i + 1) % 3], t[(i + 2) % 3]).total_cmp(&len(t[(j + 1) % 3], t[(j + 2) % 3])))?;
        let [a, b, c] = [t[(k + 1) % 3], t[(k + 2) % 3], t[k]].map(|v| m.pos[v as usize]);
        let (d, l) = (unit(sub(b, a)), norm(sub(b, a)));
        let along = dot(sub(c, a), d);
        (norm(cross(d, sub(c, a))) <= eps && along > 0.0 && along < l).then_some(k)
    };
    let mut tris: Vec<([u32; 3], usize)> = m.tris.iter().copied().zip(0..).collect();
    let mut found = false;
    // a needle can lie on a needle, so go on until no one is left
    for _ in 0..64 {
        let side: HashMap<(u32, u32), usize> =
            tris.iter().enumerate().flat_map(|(i, (t, _))| (0..3).map(move |k| ((t[k], t[(k + 1) % 3]), i))).collect();
        let (mut busy, mut more) = (vec![false; tris.len()], false);
        for i in 0..tris.len() {
            let t = tris[i].0;
            let Some(k) = needle(&t).filter(|_| !busy[i]) else { continue };
            let (a, b, c) = (t[(k + 1) % 3], t[(k + 2) % 3], t[k]);
            let Some(&j) = side.get(&(b, a)).filter(|&&j| !busy[j] && needle(&tris[j].0).is_none()) else { continue };
            let u = tris[j].0;
            let far = u[(0..3).find(|&x| u[x] != a && u[x] != b)?];
            if side.contains_key(&(far, c)) || side.contains_key(&(c, far)) {
                continue;
            }
            // `b → a → far` becomes `b → c → far` and `c → a → far`
            (tris[i], tris[j]) = (([b, c, far], tris[j].1), ([c, a, far], tris[j].1));
            (busy[i], busy[j], more, found) = (true, true, true, true);
        }
        if !more {
            break;
        }
    }
    let mut out = Mesh::new();
    out.pos = m.pos.clone();
    out.field = m.field.clone();
    for (t, i) in tris {
        out.push_tri_from(t, m, i);
    }
    found.then_some(out)
}

thread_local! {
    /// The worst cut that folds a face since the last [`take_wide_cut`].
    static WIDE_CUT: std::cell::Cell<Option<WideCut>> = const { std::cell::Cell::new(None) };
}

/// A cut that is wider than a wall between two edges of one face, so the face folds.
#[derive(Clone, Copy)]
pub(crate) struct WideCut {
    pub asked: f64,
    /// The largest width that fits.
    pub fits: f64,
    /// The corner that goes through an edge of its own outline, in the frame of the part.
    /// `None` when the cut goes through a hole.
    pub at: Option<Vec3>,
}

thread_local! {
    /// `(edges that the solid does not have, edges that the selector names)` of the worst
    /// selective cut since the last [`take_missed`].
    static MISSED: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

thread_local! {
    /// The cut that lost the largest part of its width since the last [`take_narrow_cut`].
    static NARROW_CUT: std::cell::Cell<Option<NarrowCut>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// The plain cut of this solid has its whole width.
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// A corner of the last [`cut`] has inside and outside edges, and no ball.
    static MIXED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The place where the last [`cut`] leaves a face that lies back on the next one.
    static FOLD: std::cell::Cell<Option<Vec3>> = const { std::cell::Cell::new(None) };
}

/// A cut that is built narrower than its source says.
#[derive(Clone, Copy)]
pub(crate) struct NarrowCut {
    pub asked: f64,
    pub built: f64,
    /// The edge that sets the limit is a facet of a curve.
    pub facet: bool,
    /// The middle of that edge, in the frame of the part, and its length. The length is 0 where a
    /// wall has no room, and `at` is not a number when the place is not known.
    pub at: Vec3,
    pub long: f64,
}

/// A cut that keeps this part of its width, or more, says nothing: `W-CUT-NARROW`.
const TOLD: f64 = 0.98;

/// Take, and clear, the worst cut of this thread that the clamp made narrower than its source
/// says. `W-CUT-NARROW` reads it for each part.
pub(crate) fn take_narrow_cut() -> Option<NarrowCut> {
    NARROW_CUT.with(std::cell::Cell::take)
}

fn note_narrow_cut(cut: NarrowCut) {
    let left = |n: NarrowCut| n.built / n.asked;
    if NARROW_CUT.with(|c| c.get().is_none_or(|n| left(cut) < left(n))) {
        NARROW_CUT.with(|c| c.set(Some(cut)));
    }
}

/// True when the step `k` of an outline is a facet of a curve and the face can take a wider
/// cut: the outline turns by less than the angle limit at one end of the step, and it still has
/// an area where the step vanishes. `at` holds each corner before the cut and at that width.
fn stops_at_a_facet(at: &[(Vec3, Vec3)], k: usize, n: Vec3) -> [bool; 2] {
    let l = at.len();
    let step = |i: usize| unit(sub(at[(i + 1) % l].0, at[i % l].0));
    let smooth = |i: usize| dot(step(i), step(i + 1)) > libm::cos(ANGLE_LIMIT);
    let area = |of: fn(&(Vec3, Vec3)) -> Vec3| {
        let o = of(&at[0]);
        (1..l).map(|i| dot(n, cross(sub(of(&at[i]), o), sub(of(&at[(i + 1) % l]), o)))).sum::<f64>().abs()
    };
    if area(|p| p.1) > 1e-4 * area(|p| p.0) { [smooth(k + l - 1), smooth(k)] } else { [false; 2] }
}

/// `m` and `sel` with the first point of each of `joins` put on the second, or `None` when no
/// point can move. The cut takes the surface between the two points away, so the facet beside
/// it can start at the corner. A point stays when it is farther than `far` away, when a triangle
/// beside it would turn by more than a facet of a curve does, or when the solid would lose its
/// form there.
#[allow(clippy::type_complexity)]
fn join_facets(
    m: &Mesh,
    joins: &[(Vec3, Vec3)],
    sel: Option<&[(Vec3, Vec3)]>,
    far: f64,
) -> Option<(Mesh, Option<Vec<(Vec3, Vec3)>>)> {
    if joins.is_empty() {
        return None;
    }
    let mut first: HashMap<[u64; 3], u32> = HashMap::new();
    let ids: Vec<u32> =
        m.pos.iter().enumerate().map(|(i, p)| *first.entry(bits(*p)).or_insert(i as u32)).collect();
    let mut tris: Vec<Option<[u32; 3]>> =
        m.tris.iter().map(|t| Some(t.map(|v| ids[v as usize]))).collect();
    let mut of: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for v in t.iter().flatten() {
            of.entry(*v).or_default().push(i);
        }
    }
    let normal = |t: [u32; 3]| {
        let [a, b, c] = t.map(|v| m.pos[v as usize]);
        cross(sub(b, a), sub(c, a))
    };
    let mut moved: HashMap<u32, u32> = HashMap::new();
    let mut busy: HashMap<u32, ()> = HashMap::new();
    // the shortest first, and then by place, so that both kernels take the same ones
    let place = |j: &(Vec3, Vec3)| {
        let q = |x: f64| libm::rint(x * 1e6) as i64;
        (q(norm(sub(j.0, j.1))), j.0.map(q), j.1.map(q))
    };
    let mut joins = joins.to_vec();
    joins.sort_by_key(place);
    for (from, onto) in &joins {
        let (Some(&v), Some(&c)) = (first.get(&bits(*from)), first.get(&bits(*onto))) else { continue };
        if v == c || norm(sub(*from, *onto)) > far || busy.contains_key(&v) || busy.contains_key(&c) {
            continue;
        }
        let around = |x: u32| -> std::collections::BTreeSet<u32> {
            of[&x].iter().filter_map(|&i| tris[i]).flatten().filter(|&q| q != x).collect()
        };
        let common: Vec<u32> = around(v).intersection(&around(c)).copied().collect();
        let gone = of[&v].iter().filter(|&&i| tris[i].is_some_and(|t| t.contains(&c))).count();
        let holds = of[&v].iter().filter_map(|&i| tris[i]).filter(|t| !t.contains(&c)).all(|t| {
            let (old, new) = (normal(t), normal(t.map(|q| if q == v { c } else { q })));
            norm(new) > 1e-9 * norm(old) && dot(unit(old), unit(new)) > libm::cos(FACET_TURN)
        });
        if gone != 2 || common.len() != 2 || !holds {
            continue;
        }
        for i in of[&v].clone() {
            let t = tris[i].map(|t| t.map(|q| if q == v { c } else { q }));
            tris[i] = t.filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]);
            if tris[i].is_some() {
                of.get_mut(&c).unwrap().push(i);
            }
        }
        busy.extend([(v, ()), (c, ())]);
        moved.insert(v, c);
    }
    if moved.is_empty() {
        return None;
    }
    let mut out = Mesh::new();
    out.pos = m.pos.clone();
    out.field = m.field.clone();
    for (i, t) in tris.iter().enumerate() {
        if let Some(t) = t {
            out.push_tri_from(*t, m, i);
        }
    }
    let near: HashMap<[i64; 3], Vec3> =
        moved.iter().map(|(v, c)| (key5(m.pos[*v as usize]), m.pos[*c as usize])).collect();
    let on = |p: Vec3| near.get(&key5(p)).copied().unwrap_or(p);
    let sel = sel.map(|s| s.iter().map(|(p, q)| (on(*p), on(*q))).filter(|(p, q)| p != q).collect());
    Some((out, sel))
}

/// The largest turn of a triangle that [`join_facets`] allows: about two facets of a cylinder.
const FACET_TURN: f64 = 15.5 * core::f64::consts::PI / 180.0;

/// Take, and clear, the count of the selected edges that a cut of this thread did not find.
/// `W-CUT-MISS` reads it for each part.
pub(crate) fn take_missed() -> Option<(usize, usize)> {
    Some(MISSED.with(std::cell::Cell::take)).filter(|m| m.0 > 0)
}

/// Take, and clear, the worst cut of this thread that is wider than the wall between an edge
/// and a hole. `W-CUT-WIDE` reads it for each part.
pub(crate) fn take_wide_cut() -> Option<WideCut> {
    WIDE_CUT.with(std::cell::Cell::take)
}

/// `w` is the width that the clamp left of the width that the author wrote.
fn note_wide_cut(cut: WideCut, w: f64) {
    // a cut exactly as wide as the wall is a rounding away from a crossing
    if cut.fits < w * (1.0 - 1e-3) && WIDE_CUT.with(|c| c.get().is_none_or(|o| cut.fits < o.fits)) {
        WIDE_CUT.with(|c| c.set(Some(cut)));
    }
}

/// The corner of the outline `old` that goes through an edge of the outline first, on the way to
/// `new`. The outline crosses itself at the part `t` of the way.
fn first_to_cross(old: &[Vec3], new: &[Vec3], t: f64, n: Vec3) -> Option<Vec3> {
    let (bu, bv) = plane_basis(n);
    let l = old.len();
    let mid: Vec<[f64; 2]> = (0..l)
        .map(|i| add(old[i], muls(sub(new[i], old[i]), t)))
        .map(|p| [dot(p, bu), dot(p, bv)])
        .collect();
    let mut best: Option<(f64, Vec3)> = None;
    for i in 0..l {
        for j in i + 1..l {
            let (i1, j1) = ((i + 1) % l, (j + 1) % l);
            if !segs_cross(mid[i], mid[i1], mid[j], mid[j1]) {
                continue;
            }
            for (p, a, b) in [(i, j, j1), (i1, j, j1), (j, i, i1), (j1, i, i1)] {
                let far = seg2(mid[a], mid[b], mid[p]).abs() / libm::hypot(mid[b][0] - mid[a][0], mid[b][1] - mid[a][1]);
                if old[p] != new[p] && best.is_none_or(|(d, _)| far < d) {
                    best = Some((far, old[p]));
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// The largest `t` in `[0, 1]` for which the outlines `old + t (new − old)` do not cross. An
/// outline moves in proportion to the width of the cut, so `t` times the width is the largest
/// cut that fits.
fn largest_simple(old: &[Vec<Vec3>], new: &[Vec<Vec3>], n: Vec3) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..24 {
        let t = 0.5 * (lo + hi);
        let at = |(o, w): (&Vec<Vec3>, &Vec<Vec3>)| {
            o.iter().zip(w).map(|(p, q)| add(*p, muls(sub(*q, *p), t))).collect()
        };
        let mid: Vec<Vec<Vec3>> = old.iter().zip(new).map(at).collect();
        if boundary_is_simple(&mid, n) {
            lo = t;
        } else {
            hi = t;
        }
    }
    lo
}

/// True when the offset boundary loops still BOUND a face — no two of their
/// edges cross.
///
/// The offset can drive one loop through another: a narrow wall between an
/// outer boundary and a hole closes at half its width, and beyond that the
/// annulus is inside out. There is no polygon to re-triangulate then, so the
/// caller leaves the region alone.
fn boundary_is_simple(bounds: &[Vec<Vec3>], n: Vec3) -> bool {
    let (bu, bv) = plane_basis(n);
    let to2 = |p: Vec3| [dot(p, bu), dot(p, bv)];
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for lp in bounds {
        for k in 0..lp.len() {
            segs.push((to2(lp[k]), to2(lp[(k + 1) % lp.len()])));
        }
    }
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            if segs_cross(segs[i].0, segs[i].1, segs[j].0, segs[j].1) {
                return false;
            }
        }
    }
    true
}

/// True when an edge of the substituted triangulation `faces` properly crosses
/// an edge of the face's own offset boundary `bounds`.
///
/// A valid triangulation of a polygon has every interior edge inside it, so one
/// proper crossing is enough to condemn the whole region. The test is strict:
/// a shared end point and a touch are not crossings, so the boundary edges the
/// triangles carry themselves never report.
fn substitution_crosses(faces: &[[Vec3; 3]], bounds: &[Vec<Vec3>], n: Vec3) -> bool {
    let (bu, bv) = plane_basis(n);
    let to2 = |p: Vec3| [dot(p, bu), dot(p, bv)];
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for lp in bounds {
        for k in 0..lp.len() {
            segs.push((to2(lp[k]), to2(lp[(k + 1) % lp.len()])));
        }
    }
    for t in faces {
        let p = [to2(t[0]), to2(t[1]), to2(t[2])];
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let (lo, hi) = (
                [a[0].min(b[0]), a[1].min(b[1])],
                [a[0].max(b[0]), a[1].max(b[1])],
            );
            for (c, d) in &segs {
                if c[0].min(d[0]) > hi[0]
                    || c[0].max(d[0]) < lo[0]
                    || c[1].min(d[1]) > hi[1]
                    || c[1].max(d[1]) < lo[1]
                {
                    continue;
                }
                if segs_cross(a, b, *c, *d) {
                    return true;
                }
            }
        }
    }
    false
}

/// An orthonormal pair spanning the plane of `n`, with `u × v = n`.
fn plane_basis(n: Vec3) -> (Vec3, Vec3) {
    let ax = if n[0].abs() <= n[1].abs() && n[0].abs() <= n[2].abs() {
        [1.0, 0.0, 0.0]
    } else if n[1].abs() <= n[2].abs() {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let u = unit(cross(n, ax));
    (u, cross(n, u))
}

fn seg2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Do the two segments cross PROPERLY — each strictly separating the other's
/// two ends? A shared end point and a touch are not crossings.
fn segs_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let (s1, s2) = (seg2(a, b, c), seg2(a, b, d));
    let (s3, s4) = (seg2(c, d, a), seg2(c, d, b));
    ((s1 > 0.0) != (s2 > 0.0))
        && (s1 != 0.0 && s2 != 0.0)
        && ((s3 > 0.0) != (s4 > 0.0))
        && (s3 != 0.0 && s4 != 0.0)
}

/// The even-odd winding test — true when `p` is inside the polygon `poly`.
fn inside2(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut inside = false;
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x > p[0] {
                inside = !inside;
            }
        }
    }
    inside
}

/// Re-triangulate one planar face from its BOUNDARY LOOPS, given as output
/// vertex indices wound with the face's interior on the left seen from `n`.
///
/// The bevel needs this only where the input's own triangulation stops tiling
/// the offset face (see the caller). Holes are bridged into their containing
/// outer loop, then the merged simple polygon is ear-clipped. The result uses
/// every boundary edge exactly once and adds no vertex, so the face keeps its
/// area, its plane and its incidences with the chamfer strips around it.
///
/// `None` when the polygon does not come apart into ears — a bridge that no
/// vertex pair can carry, or a ring the clip cannot finish. The caller then
/// keeps the substituted triangulation, because a PARTIAL face is a hole in
/// the solid and a stale triangulation is not.
fn triangulate_face(pos: &[Vec3], loops: &[Vec<u32>], n: Vec3) -> Option<Vec<[u32; 3]>> {
    let (bu, bv) = plane_basis(n);
    let to2 = |i: u32| -> [f64; 2] {
        let p = pos[i as usize];
        [dot(p, bu), dot(p, bv)]
    };
    let mut outers: Vec<Vec<u32>> = Vec::new();
    let mut holes: Vec<Vec<u32>> = Vec::new();
    for lp in loops {
        if lp.len() < 3 {
            continue;
        }
        let pts: Vec<[f64; 2]> = lp.iter().map(|&i| to2(i)).collect();
        let mut a = 0.0;
        for k in 0..pts.len() {
            let (p, q) = (pts[k], pts[(k + 1) % pts.len()]);
            a += p[0] * q[1] - q[0] * p[1];
        }
        if a > 0.0 {
            outers.push(lp.clone());
        } else if a < 0.0 {
            holes.push(lp.clone());
        }
    }
    let mut out: Vec<[u32; 3]> = Vec::new();
    // Assign each hole to the SMALLEST outer loop that contains it. A region is
    // edge-connected, so one outer loop is the rule; a pinched region can carry
    // more than one, and then the assignment decides which polygon the hole
    // belongs to.
    for (oi, outer) in outers.iter().enumerate() {
        let opts: Vec<[f64; 2]> = outer.iter().map(|&i| to2(i)).collect();
        let mine: Vec<Vec<u32>> = holes
            .iter()
            .filter(|h| {
                let p = to2(h[0]);
                if !inside2(&opts, p) {
                    return false;
                }
                // the smallest container wins
                !outers.iter().enumerate().any(|(oj, other)| {
                    oj != oi && {
                        let q: Vec<[f64; 2]> = other.iter().map(|&i| to2(i)).collect();
                        inside2(&q, p) && inside2(&opts, to2(other[0]))
                    }
                })
            })
            .cloned()
            .collect();
        out.extend(triangulate_simple(outer, &mine, &to2)?);
    }
    Some(out)
}

/// Bridge `holes` into `outer` and ear-clip the result.
fn triangulate_simple(
    outer: &[u32],
    holes: &[Vec<u32>],
    to2: &dyn Fn(u32) -> [f64; 2],
) -> Option<Vec<[u32; 3]>> {
    let mut poly: Vec<u32> = outer.to_vec();
    let mut left: Vec<Vec<u32>> = holes.to_vec();
    while !left.is_empty() {
        // the hole whose bridge is shortest goes in first
        let mut best: Option<(f64, usize, usize, usize)> = None;
        for (hi, h) in left.iter().enumerate() {
            for (j, &hv) in h.iter().enumerate() {
                let q = to2(hv);
                for (i, &pv) in poly.iter().enumerate() {
                    let p = to2(pv);
                    let d = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
                    if best.map(|(bd, ..)| d < bd).unwrap_or(true)
                        && bridge_ok(&poly, &left, hi, i, j, to2)
                    {
                        best = Some((d, hi, i, j));
                    }
                }
            }
        }
        // No bridge is visible. Splicing a crossing one would emit a face
        // that covers its own hole, so the repair refuses instead.
        let (_, hi, i, j) = best?;
        let h = left.remove(hi);
        let mut spliced: Vec<u32> = poly[..=i].to_vec();
        for k in 0..h.len() {
            spliced.push(h[(j + k) % h.len()]);
        }
        spliced.push(h[j]);
        spliced.extend_from_slice(&poly[i..]);
        poly = spliced;
    }
    if poly.len() < 3 {
        return None;
    }
    ear_clip(&poly, to2)
}

/// True when the segment from `poly[i]` to `holes[hi][j]` crosses no boundary
/// edge and runs through the material.
fn bridge_ok(
    poly: &[u32],
    holes: &[Vec<u32>],
    hi: usize,
    i: usize,
    j: usize,
    to2: &dyn Fn(u32) -> [f64; 2],
) -> bool {
    let a = to2(poly[i]);
    let b = to2(holes[hi][j]);
    if a == b {
        return false;
    }
    for k in 0..poly.len() {
        if segs_cross(a, b, to2(poly[k]), to2(poly[(k + 1) % poly.len()])) {
            return false;
        }
    }
    for h in holes {
        for k in 0..h.len() {
            if segs_cross(a, b, to2(h[k]), to2(h[(k + 1) % h.len()])) {
                return false;
            }
        }
    }
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let op: Vec<[f64; 2]> = poly.iter().map(|&v| to2(v)).collect();
    if !inside2(&op, mid) {
        return false;
    }
    for h in holes {
        let hp: Vec<[f64; 2]> = h.iter().map(|&v| to2(v)).collect();
        if inside2(&hp, mid) {
            return false;
        }
    }
    true
}

/// Ear-clip a simple polygon, wound counter-clockwise in the 2D basis.
///
/// A union leaves points inside the straight edges of a face. An ear whose new side goes
/// through such a point leaves a rest that folds. So a result that does not tile the polygon
/// is made again, and each ear then stays off all other points (AF-424).
fn ear_clip(poly: &[u32], to2: &dyn Fn(u32) -> [f64; 2]) -> Option<Vec<[u32; 3]>> {
    let twice = |t: &[u32; 3]| seg2(to2(t[0]), to2(t[1]), to2(t[2]));
    let o = to2(poly[0]);
    let whole: f64 = (1..poly.len()).map(|k| seg2(o, to2(poly[k]), to2(poly[(k + 1) % poly.len()]))).sum();
    let tiles = |ts: &Vec<[u32; 3]>| ts.iter().map(|t| twice(t).abs()).sum::<f64>() <= whole * (1.0 + 1e-6);
    let first = clip_ears(poly, to2, false);
    if first.as_ref().is_some_and(&tiles) {
        return first;
    }
    clip_ears(poly, to2, true).filter(tiles).or(first)
}

/// Is `p` on the segment from `a` to `b`, up to a rounding?
fn on_side(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long2 = d[0] * d[0] + d[1] * d[1];
    let at = d[0] * (p[0] - a[0]) + d[1] * (p[1] - a[1]);
    at > 0.0 && at < long2 && seg2(a, b, p).abs() <= 1e-6 * long2
}

/// The ears of `poly`. With `off`, no ear has another point on its new side.
fn clip_ears(poly: &[u32], to2: &dyn Fn(u32) -> [f64; 2], off: bool) -> Option<Vec<[u32; 3]>> {
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let pts: Vec<[f64; 2]> = poly.iter().map(|&v| to2(v)).collect();
    let mut out: Vec<[u32; 3]> = Vec::new();
    while idx.len() > 3 {
        let n = idx.len();
        let mut cut: Option<usize> = None;
        for k in 0..n {
            let (ia, ib, ic) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if seg2(a, b, c) <= 0.0 {
                continue; // reflex or straight, never an ear
            }
            let clear = idx.iter().all(|&m| {
                if m == ia || m == ib || m == ic {
                    return true;
                }
                let p = pts[m];
                if p == a || p == b || p == c {
                    return true;
                }
                !(seg2(a, b, p) > 0.0 && seg2(b, c, p) > 0.0 && seg2(c, a, p) > 0.0)
                    && !(off && on_side(c, a, p))
            });
            if clear {
                cut = Some(k);
                break;
            }
        }
        // No ear at all — the ring is not a simple polygon in this plane, and
        // any fill from here would be a guess.
        let k = cut?;
        let (ia, ib, ic) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
        out.push([poly[ia], poly[ib], poly[ic]]);
        idx.remove(k);
    }
    out.push([poly[idx[0]], poly[idx[1]], poly[idx[2]]]);
    // Only a REPEATED index is dropped — a bridge puts one vertex into the
    // merged polygon twice, and a triangle that uses both copies is not a
    // triangle. A zero-area triangle over three distinct vertices STAYS: it
    // carries no area and no volume, and the directed edges it holds are what
    // keep the face closed.
    out.retain(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]);
    Some(out)
}

/// The corner point of every (region, boundary vertex), at width `w`.
///
/// # The flat interior
///
/// A bevel moves a boundary vertex INSIDE its own region's plane. It must not
/// move it ALONG that plane's normal: the reference's modifier rounds the edge
/// band and leaves the rest of the face on the face's original plane, and the
/// exact plane key (`exact2d::face_plane`) that `W-ZFIGHT` reads is destroyed
/// by a single ULP of drift along the normal.
///
/// The offset `w/s · (â + b̂)` is in the plane in EXACT arithmetic, because `â`
/// and `b̂` are directions of the region's own boundary edges. In f64 it is
/// not: `â` and `b̂` each carry a rounding residue along the normal, and the
/// scale `w/s` multiplies it up. The residue is ~1e-18 on a corpus-sized part —
/// invisible as geometry, and fatal to an exact predicate, because
/// `pv[m] + 1e-18` rounds back to `pv[m]` for some vertices of a face and up one
/// ULP for others. One flat face then carries as many plane keys as it has
/// triangles.
///
/// So, where the region's normal is an AXIS (`AXIS_COS`), the port writes the
/// vertex's OWN coordinate back into the corner point along that axis. That is
/// exact, not approximate: the corner point's normal coordinate is the bits the
/// input mesh held, so every corner point of a face whose vertices agreed on
/// that coordinate still agrees, and the face keys to ONE plane — the same
/// plane the UNBEVELED face keyed to. Measured on `bench_grinder`: the wheel's
/// beveled cap goes from 46 distinct keys over 46 facets to the split the
/// unbeveled cylinder already had, and the `W-ZFIGHT` against the spindle
/// returns.
///
/// An OBLIQUE region gets no such guarantee, and cannot: no rounding of
/// `pv + delta` lands on an oblique plane exactly for every vertex, whatever
/// the arithmetic. That residue is the `f64-exactness` class
/// (`grammar_freeze/geo_review_equiv.py`), not a bevel defect, and its exit is
/// the symbolic plane.
fn corner_points(r: &Regions, beveled: &HashMap<(u32, u32), ()>, w: f64) -> Vec<Corner> {
    let is_bev = |a: u32, b: u32| beveled.contains_key(&if a < b { (a, b) } else { (b, a) });
    let mut corners: Vec<Corner> = Vec::new();
    for (rid, reg) in r.regions.iter().enumerate() {
        // The axis the region's plane is normal to, when it has one.
        let axis = (0..3).find(|&i| reg.normal[i].abs() >= AXIS_COS);
        for lp in &reg.loops {
            let l = lp.len();
            for k in 0..l {
                let v = lp[k];
                let prev = lp[(k + l - 1) % l];
                let next = lp[(k + 1) % l];
                let bp = is_bev(prev, v);
                let bn = is_bev(v, next);
                let pv = r.pos[v as usize];
                let mut pt = if !bp && !bn {
                    pv
                } else {
                    let ahat = unit(sub(r.pos[next as usize], pv));
                    let bhat = unit(sub(r.pos[prev as usize], pv));
                    let own = cross(ahat, bhat);
                    let s = dot(reg.normal, own);
                    if s.abs() < SIN_FLOOR || (norm(own) < STRAIGHT && dot(ahat, bhat) < 0.0) {
                        // The two boundary lines are parallel, so their offsets
                        // never meet. With BOTH sides beveled the offset is a
                        // straight inset; with one side beveled the bevel
                        // terminates and the vertex stays put.
                        if bp && bn {
                            add(pv, muls(cross(reg.normal, ahat), w))
                        } else {
                            pv
                        }
                    } else {
                        let mut off = [0.0, 0.0, 0.0];
                        if bp {
                            off = add(off, ahat);
                        }
                        if bn {
                            off = add(off, bhat);
                        }
                        add(pv, muls(off, w / s))
                    }
                };
                // The flat interior: no motion along an axial region's normal.
                if let Some(m) = axis {
                    pt[m] = pv[m];
                }
                corners.push(Corner {
                    region: rid as u32,
                    v,
                    prev,
                    next,
                    pt,
                    n: reg.normal,
                    bev_prev: bp,
                    bev_next: bn,
                });
            }
        }
    }
    corners
}

/// The exact bit key of a point, with `-0.0` folded onto `0.0`.
fn bits(p: Vec3) -> [u64; 3] {
    let z = |x: f64| if x == 0.0 { 0.0 } else { x };
    [z(p[0]).to_bits(), z(p[1]).to_bits(), z(p[2]).to_bits()]
}

/// Append `i` unless it repeats the last entry.
fn push_unique(lp: &mut Vec<u32>, i: u32) {
    if lp.last() != Some(&i) {
        lp.push(i);
    }
}

/// Emit one polygon, dropping repeated and wrapped-around indices first.
fn emit_poly(out: &mut Mesh, loop_: &[u32]) {
    let mut lp: Vec<u32> = Vec::with_capacity(loop_.len());
    for &i in loop_ {
        push_unique(&mut lp, i);
    }
    if lp.len() > 2 && lp.first() == lp.last() {
        lp.pop();
    }
    if lp.len() >= 3 {
        out.face(&lp);
    }
}

/// Fill the band between two chains of points that go the same way, with the outside on the left
/// of `near`. The triangles follow the chains, so each point of one side goes to the points of
/// the other side at the same part of the way. Return each triangle, with that part for each of
/// its points.
fn emit_band(out: &mut Mesh, near: &[u32], far: &[u32]) -> Vec<([u32; 3], [f64; 3])> {
    let part = |c: &[u32]| -> Vec<f64> {
        let mut at = vec![0.0];
        for p in c.windows(2) {
            at.push(at[at.len() - 1] + norm(sub(out.pos[p[1] as usize], out.pos[p[0] as usize])));
        }
        let all = at[at.len() - 1].max(1e-300);
        at.iter().map(|x| x / all).collect()
    };
    let (p, q) = (part(near), part(far));
    let (mut i, mut j, mut made) = (0, 0, Vec::new());
    while i + 1 < near.len() || j + 1 < far.len() {
        let step_near = j + 1 == far.len() || (i + 1 < near.len() && p[i + 1] <= q[j + 1]);
        let t = if step_near { [near[i], near[i + 1], far[j]] } else { [near[i], far[j + 1], far[j]] };
        let at = if step_near { [p[i], p[i + 1], q[j]] } else { [p[i], q[j + 1], q[j]] };
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            out.tris.push(t);
            made.push((t, at));
        }
        if step_near { i += 1 } else { j += 1 }
    }
    made
}

/// The profile at a corner `v` where TWO cut edges meet and each other edge stays sharp. It
/// goes from `p0` to `p1`, and it is on the arc of each edge: the point of that arc, moved
/// along the edge to the plane of `p0`, `p1` and `v`, where the two cuts meet. The two edges
/// give one point when their angles are equal, and the profile is the mean of the two else.
/// `None` when an edge lies in that plane.
fn mitre_point(p0: Vec3, p1: Vec3, v: Vec3, edges: &[(Vec3, Vec3, Vec3); 2], t: f64) -> Option<Vec3> {
    let plane = cross(sub(p1, p0), sub(v, p0));
    let area = norm(plane);
    if area <= 1e-9 * norm(sub(p1, p0)) * norm(sub(v, p0)) {
        return None;
    }
    let plane = muls(plane, 1.0 / area);
    let mut sum = [0.0; 3];
    for &(dir, n0, n1) in edges {
        let slope = dot(dir, plane);
        if slope.abs() < 1e-3 {
            return None;
        }
        let p = arc_point(p0, p1, n0, n1, t);
        sum = add(sum, sub(p, muls(dir, dot(sub(p, p0), plane) / slope)));
    }
    Some(muls(sum, 0.5))
}

/// A point on the profile, at parameter `t` from `p0` to `p1`.
///
/// The profile is the CIRCULAR ARC through `p0` and `p1` that meets the two
/// surfaces tangentially: its centre `c` sits `rho` inside both, so
/// `c = p0 − rho·n0 = p1 − rho·n1` and `rho` solves that pair in the
/// least-squares sense. The arc is sampled at EQUAL angles.
///
/// MEASURED (Blender 5.2, size-2 cube, width 0.2, segments 4): the samples
/// `(0.876537, 0.984776)` and `(0.941421, 0.941421)` are both exactly 0.2 from
/// `(0.8, 0.8)`, at 67.5° and 45° of the 90° span. The construction reproduces
/// that centre and radius exactly — `rho = w` and `c = (1−w, y, 1−w)`.
///
/// `n0`/`n1` are the surface normals AT the two ends. For a plain edge they are
/// the two region normals; for a shared rim ring they are the mean normals of
/// the region runs on each side, which is what puts a lathe's rounded rim on
/// its torus rather than on a facet.
fn arc_point(p0: Vec3, p1: Vec3, n0: Vec3, n1: Vec3, t: f64) -> Vec3 {
    let axis = cross(n0, n1);
    let la = norm(axis);
    let dn = sub(n1, n0);
    let den = dot(dn, dn);
    if la < 1.0e-14 || den < 1.0e-12 {
        return add(muls(p0, 1.0 - t), muls(p1, t));
    }
    let ax = muls(axis, 1.0 / la);
    // A MITRED corner puts the two ends at different places ALONG the edge, so
    // the profile is a plane arc plus a slide. Split the two apart, or a
    // concave fillet — whose two corner points are a full mitre width apart
    // along the edge — comes back as a spiral through the original vertex.
    let slide = dot(sub(p1, p0), ax);
    let q1 = sub(p1, muls(ax, slide));
    // The lengths of the two tangents, from each end to the corner. A circle has equal ones. Where two
    // cuts with different angles meet they can differ much, and the mean circle below would leave the
    // solid. A conic with the same ends and the same tangents stays inside the corner.
    let (a, b) = (dot(sub(q1, p0), n1) / la, -dot(sub(q1, p0), n0) / la);
    if a * b > 0.0 && a.abs().max(b.abs()) > UNEVEN * a.abs().min(b.abs()) {
        let (q, turn) = (sub(q1, p0), libm::atan2(la, dot(n0, n1)));
        let (s, e) = (libm::sin(0.5 * turn * t), libm::sin(0.5 * turn * (1.0 - t)));
        let w = [2.0 * s * e * libm::cos(0.5 * turn), s * s]; // at the corner and at `q1`, from `p0`
        let sum = e * e + w[0] + w[1];
        let p = add(muls(cross(ax, n0), a * w[0] / sum), muls(q, w[1] / sum));
        return add(add(p0, p), muls(ax, slide * dot(p, q) / dot(q, q)));
    }
    let rho = dot(sub(q1, p0), dn) / den;
    // The two tangency constraints `c = p0 − rho·n0` and `c = q1 − rho·n1` are
    // consistent only when both ends sit on a common circle. On a lathed rim
    // they do not: the cap's corner point rides the n-gon's CIRCUMradius while
    // the side's rides its apothem. MEASURED — the reference's own arc there is
    // the circle through BOTH ends, so the port takes the mean of the two
    // tangency centres and projects it onto the perpendicular bisector of the
    // chord. That reproduces Blender's centre to 3e-7 on the 48-gon rim, where
    // taking `p0`'s centre alone leaves 1.9e-5 and a 1.4e-4 relative volume.
    let cm = muls(add(sub(p0, muls(n0, rho)), sub(q1, muls(n1, rho))), 0.5);
    let chord = sub(q1, p0);
    let lc = norm(chord);
    let c = if lc > 1.0e-15 {
        let u = muls(chord, 1.0 / lc);
        let mid = muls(add(p0, q1), 0.5);
        sub(cm, muls(u, dot(sub(cm, mid), u)))
    } else {
        cm
    };
    let (a0, a1) = (sub(p0, c), sub(q1, c));
    let (r0, r1) = (norm(a0), norm(a1));
    if r0 < 1.0e-15 || r1 < 1.0e-15 || norm(cross(a0, a1)) < 1.0e-16 {
        return add(muls(p0, 1.0 - t), muls(p1, t));
    }
    let ang = libm::acos((dot(a0, a1) / (r0 * r1)).clamp(-1.0, 1.0));
    let turn = cross(a0, a1);
    let dir = rotate_about(muls(a0, 1.0 / r0), turn, ang * t);
    // The ends of a mitred strip lie in one plane, so the slide goes with the way along the
    // chord and not with the angle. MEASURED at the inside corner of an L-shaped prism.
    let way = 0.5 * (1.0 + libm::sin(ang * (t - 0.5)) / libm::sin(0.5 * ang));
    add(add(c, muls(dir, r0 + (r1 - r0) * t)), muls(ax, slide * way))
}

fn rotate_about(v: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let (s, c) = (libm::sin(angle), libm::cos(angle));
    let k = unit(axis);
    add(
        add(muls(v, c), muls(cross(k, v), s)),
        muls(k, dot(k, v) * (1.0 - c)),
    )
}

/// The point at distance `w` inside every plane in `planes`, in the
/// least-squares sense — the vertex incentre a round bevel rolls its ball into.
/// Three planes solve it exactly; more than three are over-determined and the
/// normal equations pick the best point.
fn incentre(planes: &[(Vec3, f64)], w: f64, fallback: Vec3) -> Vec3 {
    let mut ata = [[0.0f64; 3]; 3];
    let mut atb = [0.0f64; 3];
    for (n, d) in planes {
        let rhs = d - w;
        for i in 0..3 {
            for j in 0..3 {
                ata[i][j] += n[i] * n[j];
            }
            atb[i] += n[i] * rhs;
        }
    }
    let det = ata[0][0] * (ata[1][1] * ata[2][2] - ata[1][2] * ata[2][1])
        - ata[0][1] * (ata[1][0] * ata[2][2] - ata[1][2] * ata[2][0])
        + ata[0][2] * (ata[1][0] * ata[2][1] - ata[1][1] * ata[2][0]);
    if det.abs() < 1.0e-18 {
        return fallback;
    }
    let mut x = [0.0f64; 3];
    for k in 0..3 {
        let mut mtx = ata;
        for i in 0..3 {
            mtx[i][k] = atb[i];
        }
        let dk = mtx[0][0] * (mtx[1][1] * mtx[2][2] - mtx[1][2] * mtx[2][1])
            - mtx[0][1] * (mtx[1][0] * mtx[2][2] - mtx[1][2] * mtx[2][0])
            + mtx[0][2] * (mtx[1][0] * mtx[2][1] - mtx[1][1] * mtx[2][0]);
        x[k] = dk / det;
    }
    x
}

/// Fill a rounded corner with a patch ON THE SPHERE of radius `w` about the
/// vertex incentre.
///
/// MEASURED: every corner-patch vertex of the segments-4 cube at width 0.2 —
/// `(0.91547, 0.91547, 0.91547)`, `(0.931251, 0.931251, 0.874474)` — is exactly
/// 0.2 from `(0.8, 0.8, 0.8)`, the point 0.2 inside all three faces.
///
/// With `tips`, `lp` is one arc of `segs` steps for each edge, and [`emit_blocks`] makes the
/// facets. `tips` holds the start of each arc, and the normal there. A corner where outer and
/// inner edges meet lies on no sphere, and takes the surface of [`Patch`]. `at` is the corner
/// before the cut.
fn emit_round_corner(
    out: &mut Mesh,
    lp: &[u32],
    planes: &[(Vec3, f64)],
    w: f64,
    segs: usize,
    tips: Option<&[(Vec3, Vec3)]>,
    at: Vec3,
) {
    let n = lp.len();
    let pts: Vec<Vec3> = lp.iter().map(|&i| out.pos[i as usize]).collect();
    let mut cen = [0.0, 0.0, 0.0];
    for p in &pts {
        cen = add(cen, *p);
    }
    cen = muls(cen, 1.0 / n as f64);
    // The centre is the point the whole ring is `w` from. `incentre` states that
    // directly for a convex corner; a corner that mixes convex and concave edges
    // has no such point, so the ring itself is FITTED instead. Either way the
    // fit is then CHECKED, and a corner that is not a spherical cap at all falls
    // back to a flat fill — a wrong patch there would be worse than a flat one,
    // and an unchecked blend collapses to a hole when the ring spans a full
    // hemisphere.
    let mut c = incentre(planes, w, cen);
    let fits = |c: Vec3| -> bool {
        pts.iter()
            .all(|p| (norm(sub(*p, c)) - w).abs() <= 0.02 * w)
    };
    if !fits(c) {
        if let Some(f) = sphere_fit(&pts) {
            c = f;
        }
    }
    let dirs: Vec<Vec3> = pts.iter().map(|p| unit(sub(*p, c))).collect();
    let mut apex = [0.0, 0.0, 0.0];
    for d in &dirs {
        apex = add(apex, *d);
    }
    let apex = unit(apex);
    let ok = fits(c)
        && norm(apex) > 0.5
        && dirs.iter().all(|d| dot(*d, apex) > 0.1);
    if let (false, Some(tips)) = (ok, tips) {
        // an outside edge is an arc whose ends lie behind the planes of each other
        let outside = |i: usize| {
            let ((p, a), (q, b)) = (tips[i], tips[(i + 1) % tips.len()]);
            dot(sub(q, p), sub(b, a)) > 0.0
        };
        if (1..tips.len()).any(|i| outside(i) != outside(0)) {
            MIXED.with(|c| c.set(true));
        }
        let patch = Patch::of(tips, at, segs);
        return emit_blocks(out, lp, segs, |i, u, v| patch.at(i, u, v));
    }
    if !ok {
        // Not a spherical cap — fan from the ring's centroid. A fan uses every
        // boundary edge exactly once whatever the ring's shape, which an
        // ear-clip of a badly non-planar ring does not guarantee.
        out.pos.push(cen);
        let mid = (out.pos.len() - 1) as u32;
        for k in 0..n {
            let k1 = (k + 1) % n;
            if lp[k] != lp[k1] {
                out.tris.push([mid, lp[k], lp[k1]]);
            }
        }
        return;
    }
    if tips.is_some() {
        let ball = ball_patch(&dirs, apex, segs);
        return emit_blocks(out, lp, segs, |i, u, v| add(c, muls(ball(i, u, v), w)));
    }
    let mut prev: Vec<u32> = lp.to_vec();
    let l = segs.div_ceil(2);
    for j in 1..l {
        let t = j as f64 / l as f64;
        let mut cur = Vec::with_capacity(n);
        for d in &dirs {
            let blend = unit(add(muls(*d, 1.0 - t), muls(apex, t)));
            out.pos.push(add(c, muls(blend, w)));
            cur.push((out.pos.len() - 1) as u32);
        }
        for k in 0..n {
            let k1 = (k + 1) % n;
            emit_poly(out, &[prev[k], prev[k1], cur[k1], cur[k]]);
        }
        prev = cur;
    }
    out.pos.push(add(c, muls(apex, w)));
    let tip = (out.pos.len() - 1) as u32;
    for k in 0..n {
        let k1 = (k + 1) % n;
        if prev[k] != prev[k1] {
            out.tris.push([tip, prev[k], prev[k1]]);
        }
    }
}

/// The facets of a corner between `n` rounded edges: `n` blocks of `segs / 2` by `segs / 2`
/// facets on the surface `at(block, u, v)`. For an odd `segs` a strip between two blocks and one
/// `n`-gon in the middle fill the rest.
fn emit_blocks(out: &mut Mesh, lp: &[u32], segs: usize, at: impl Fn(usize, f64, f64) -> Vec3) {
    let (n, m, half) = (lp.len() / segs, segs / 2, segs as f64 / 2.0);
    let even = segs.is_multiple_of(2);
    // the point `j` steps to the arc before the corner `i`, and `k` steps to the arc after it
    let mut ids: HashMap<(usize, usize, usize), u32> = HashMap::new();
    let mut apex_at = None;
    for i in 0..n {
        let before = (i + n - 1) % n;
        for j in 0..=m {
            for k in 0..=m {
                let id = if j == 0 {
                    lp[i * segs + k]
                } else if k == 0 {
                    lp[(i * segs + n * segs - j) % (n * segs)]
                } else if let Some(id) = apex_at.filter(|_| j == m && k == m) {
                    id
                } else if even && j == m && i > 0 {
                    ids[&(before, k, m)] // the line that two blocks share
                } else if even && k == m && i == n - 1 {
                    ids[&(0, m, j)]
                } else {
                    out.pos.push(at(i, k as f64 / half, j as f64 / half));
                    (out.pos.len() - 1) as u32
                };
                if even && j == m && k == m {
                    apex_at = Some(id);
                }
                ids.insert((i, j, k), id);
            }
        }
    }
    let at = |i, j, k| ids[&(i, j, k)];
    // a facet is not flat, and Blender cuts it along its shorter diagonal
    let mut quad = |[a, b, c, d]: [u32; 4]| {
        let long = |p: u32, q: u32| norm(sub(out.pos[p as usize], out.pos[q as usize]));
        let turned = long(b, d) < long(a, c) * (1.0 - 1e-9);
        emit_poly(out, &if turned { [b, c, d, a] } else { [a, b, c, d] });
    };
    for i in 0..n {
        let next = (i + 1) % n;
        for j in 0..m {
            for k in 0..m {
                quad([at(i, j, k), at(i, j, k + 1), at(i, j + 1, k + 1), at(i, j + 1, k)]);
            }
            if !even {
                quad([at(i, j, m), at(next, m, j), at(next, m, j + 1), at(i, j + 1, m)]);
            }
        }
    }
    if !even {
        out.face(&(0..n).map(|i| at(i, m, m)).collect::<Vec<_>>());
    }
}

/// How far [`ball_patch`] pulls the points of a line to the middle of a corner: a step `s`
/// of the way goes to `s (1 + PULL (1 − s))` of the angle. FITTED on the corner patch of
/// Blender 5.2 at 3 to 12 segments: the volume between the patch and its centre agrees to
/// 3e-4 of `w³`.
const PULL: f64 = 0.48;

/// The way between two directions, along the great circle.
fn slerp(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    let angle = libm::acos(dot(a, b).clamp(-1.0, 1.0));
    if angle < 1e-9 {
        return a;
    }
    let (s0, s1) = (libm::sin((1.0 - t) * angle), libm::sin(t * angle));
    muls(add(muls(a, s0), muls(b, s1)), 1.0 / libm::sin(angle))
}

/// The directions of a ball corner. Block `i` goes from the corner point `i` of the ring to the
/// middle of the arc after it (`u = 1`), of the arc before it (`v = 1`), and to `apex`.
fn ball_patch(dirs: &[Vec3], apex: Vec3, segs: usize) -> impl Fn(usize, f64, f64) -> Vec3 {
    let n = dirs.len() / segs;
    let pull = |s: f64| s * (1.0 + PULL * (1.0 - s));
    let tip: Vec<Vec3> = (0..n).map(|i| dirs[i * segs]).collect();
    let mid: Vec<Vec3> = (0..n).map(|i| slerp(tip[i], tip[(i + 1) % n], 0.5)).collect();
    move |i, u, v| {
        let (p, q) = (mid[i], mid[(i + n - 1) % n]);
        let edges = [
            (slerp(tip[i], p, u), 1.0 - v),
            (slerp(q, apex, pull(u)), v),
            (slerp(tip[i], q, v), 1.0 - u),
            (slerp(p, apex, pull(v)), u),
            (tip[i], -(1.0 - u) * (1.0 - v)),
            (p, -u * (1.0 - v)),
            (q, -(1.0 - u) * v),
            (apex, -u * v),
        ];
        unit(edges.iter().fold([0.0; 3], |s, (x, f)| add(s, muls(*x, *f))))
    }
}

/// A smooth surface through a ring of arcs, for a corner that is no ball. It has the blocks of
/// [`ball_patch`], and each block is a grid of `half + 1` by `half + 1` points.
///
/// The surface is the combined subdivision scheme of A. Levin, "Filling an N-sided hole using
/// combined subdivision schemes" (1999): the scheme of Catmull and Clark inside, with a rule at
/// the edge that makes it end on the arcs. MEASURED: with 2 and with 4 segments, the corner of
/// an L-shaped prism agrees with Blender 5.2 to 1e-4 of the width.
struct Patch {
    n: usize,
    half: usize,
    grid: Vec<Vec3>,
}

impl Patch {
    /// How far the first middle point goes from the mean of the corner points to the corner
    /// before the cut. FITTED on Blender 5.2, for 2, 3, 4 and more segments. The points of the
    /// patch agree to 0.012 of the width up to 20 segments.
    const FULL: [f64; 4] = [0.559, 0.637, 0.551, 0.6];

    fn of(tips: &[(Vec3, Vec3)], corner: Vec3, segs: usize) -> Patch {
        let n = tips.len();
        let mean = muls(tips.iter().fold([0.0; 3], |s, t| add(s, t.0)), 1.0 / n as f64);
        let full = Self::FULL[segs.clamp(2, 5) - 2];
        let apex = add(mean, muls(sub(corner, mean), full));
        let mut patch = Patch { n, half: 1, grid: vec![apex; 4 * n] };
        patch.end_on(tips);
        while 2 * patch.half < segs.max(3) {
            patch = patch.refined(tips);
        }
        patch
    }

    /// A point of the arc after the corner `i`, at the part `t` of its angle.
    fn arc(tips: &[(Vec3, Vec3)], i: usize, t: f64) -> Vec3 {
        let ((p, a), (q, b)) = (tips[i], tips[(i + 1) % tips.len()]);
        if t == 0.0 { p } else { arc_point(p, q, a, b, t) }
    }

    /// The place in `grid` of the point `j` steps to the arc before the corner `i`, and `k` steps
    /// to the arc after it. One step past the middle line it is a point of the next block.
    fn place(&self, i: usize, j: usize, k: usize) -> usize {
        let (n, h) = (self.n, self.half);
        let (i, j, k) = match (j > h, k > h) {
            (true, _) => ((i + n - 1) % n, k, 2 * h - j),
            (_, true) => ((i + 1) % n, 2 * h - k, j),
            _ => (i, j, k),
        };
        (i * (h + 1) + j) * (h + 1) + k
    }

    /// The point of the block `i` at the parts `u` and `v` of its two sides.
    fn at(&self, i: usize, u: f64, v: f64) -> Vec3 {
        let h = self.half as f64;
        let cell = |s: f64| ((s * h) as usize).min(self.half - 1);
        let (j, k) = (cell(v), cell(u));
        let (g, f) = (v * h - j as f64, u * h - k as f64);
        let row = |j| add(muls(self.get(i, j, k), 1.0 - f), muls(self.get(i, j, k + 1), f));
        add(muls(row(j), 1.0 - g), muls(row(j + 1), g))
    }

    fn get(&self, i: usize, j: usize, k: usize) -> Vec3 {
        self.grid[self.place(i, j, k)]
    }

    /// Put the points of the edge on the arcs.
    fn end_on(&mut self, tips: &[(Vec3, Vec3)]) {
        let steps = 2.0 * self.half as f64;
        for i in 0..self.n {
            for k in 0..=self.half {
                let (to, from) = (self.place(i, 0, k), self.place(i, k, 0));
                self.grid[to] = Self::arc(tips, i, k as f64 / steps);
                if k > 0 {
                    self.grid[from] = Self::arc(tips, (i + self.n - 1) % self.n, 1.0 - k as f64 / steps);
                }
            }
        }
    }

    /// The patch with half the step.
    fn refined(mut self, tips: &[(Vec3, Vec3)]) -> Patch {
        let (n, h) = (self.n, self.half);
        // the edge moves out by a sixth of its second difference, so that the smooth surface of
        // the next steps ends on the arc
        let steps = 2.0 * h as f64;
        let bent = |i: usize, k: usize| {
            let at = |k: usize| Self::arc(tips, i, k as f64 / steps);
            let sides = add(at(k - 1), at(k + 1));
            sub(muls(at(k), 4.0 / 3.0), muls(sides, 1.0 / 6.0))
        };
        for i in 0..n {
            for k in 1..=h {
                let (to, from) = (self.place(i, 0, k), self.place(i, k, 0));
                self.grid[to] = bent(i, k);
                self.grid[from] = bent((i + n - 1) % n, 2 * h - k);
            }
        }
        let mean = |ps: &[Vec3]| muls(ps.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / ps.len() as f64);
        let face = |i, j, k| {
            mean(&[self.get(i, j, k), self.get(i, j, k + 1), self.get(i, j + 1, k), self.get(i, j + 1, k + 1)])
        };
        // the faces past a middle line are faces of the next block
        let face_at = |i: usize, j: usize, k: usize| match (j >= h, k >= h) {
            (true, _) => face((i + n - 1) % n, k, 2 * h - 1 - j),
            (_, true) => face((i + 1) % n, 2 * h - 1 - k, j),
            _ => face(i, j, k),
        };
        let along_k = |i, j: usize, k| {
            mean(&[self.get(i, j, k), self.get(i, j, k + 1), face_at(i, j - 1, k), face_at(i, j, k)])
        };
        let along_j = |i, j, k: usize| {
            mean(&[self.get(i, j, k), self.get(i, j + 1, k), face_at(i, j, k - 1), face_at(i, j, k)])
        };
        let mut out = Patch { n, half: 2 * h, grid: vec![[0.0; 3]; n * (2 * h + 1) * (2 * h + 1)] };
        for i in 0..n {
            for j in 1..=2 * h {
                for k in 1..=2 * h {
                    let (a, b) = (j / 2, k / 2);
                    let p = match (j % 2, k % 2) {
                        (1, 1) => face(i, a, b),
                        (0, 1) => along_k(i, a, b),
                        (1, 0) => along_j(i, a, b),
                        _ if a == h && b == h => {
                            let edges: Vec<Vec3> = (0..n).map(|i| along_k(i, h, h - 1)).collect();
                            let faces: Vec<Vec3> = (0..n).map(|i| face(i, h - 1, h - 1)).collect();
                            let g = middle_weight(n);
                            add(mean(&edges), muls(sub(self.get(0, h, h), mean(&faces)), g))
                        }
                        _ => {
                            let next = match b < h {
                                true => along_k(i, a, b),
                                false => along_j((i + 1) % n, h - 1, a),
                            };
                            let below = match a < h {
                                true => along_j(i, a, b),
                                false => along_k((i + n - 1) % n, b, h - 1),
                            };
                            let edges = [along_k(i, a, b - 1), next, along_j(i, a - 1, b), below];
                            let faces = [face_at(i, a - 1, b - 1), face_at(i, a - 1, b), face_at(i, a, b - 1), face_at(i, a, b)];
                            add(mean(&edges), muls(sub(self.get(i, a, b), mean(&faces)), 0.25))
                        }
                    };
                    let to = out.place(i, j, k);
                    out.grid[to] = p;
                }
            }
        }
        out.end_on(tips);
        out
    }
}
/// The weight of the old middle point of `n` blocks in the new one: the middle rule of the scheme
/// of Catmull and Clark with bounded curvature (M. Sabin). It is 1/4 for `n = 4`.
fn middle_weight(n: usize) -> f64 {
    let k = libm::cos(core::f64::consts::PI / n as f64);
    // the real root of x³ + (4k² − 3) x − 2k = 0
    let mut x = 1.0f64;
    for _ in 0..60 {
        let c = 4.0 * k * k - 3.0;
        x -= (x * x * x + c * x - 2.0 * k) / (3.0 * x * x + c);
    }
    (k * x + 2.0 * k * k - 1.0) / (x * x * (k * x + 1.0))
}

/// The algebraic least-squares sphere centre through `pts` — the fallback when
/// no single offset distance satisfies every incident plane.
fn sphere_fit(pts: &[Vec3]) -> Option<Vec3> {
    if pts.len() < 4 {
        return None;
    }
    let mut ata = [[0.0f64; 4]; 4];
    let mut atb = [0.0f64; 4];
    for p in pts {
        let row = [2.0 * p[0], 2.0 * p[1], 2.0 * p[2], 1.0];
        let rhs = dot(*p, *p);
        for i in 0..4 {
            for j in 0..4 {
                ata[i][j] += row[i] * row[j];
            }
            atb[i] += row[i] * rhs;
        }
    }
    solve4(&mut ata, &mut atb).map(|x| [x[0], x[1], x[2]])
}

/// Gaussian elimination with partial pivoting on a 4x4 system.
fn solve4(a: &mut [[f64; 4]; 4], b: &mut [f64; 4]) -> Option<[f64; 4]> {
    for k in 0..4 {
        let mut piv = k;
        for i in k + 1..4 {
            if a[i][k].abs() > a[piv][k].abs() {
                piv = i;
            }
        }
        if a[piv][k].abs() < 1.0e-12 {
            return None;
        }
        a.swap(k, piv);
        b.swap(k, piv);
        for i in k + 1..4 {
            let f = a[i][k] / a[k][k];
            let row = a[k];
            for (j, cell) in a[i].iter_mut().enumerate().skip(k) {
                *cell -= f * row[j];
            }
            b[i] -= f * b[k];
        }
    }
    let mut x = [0.0f64; 4];
    for i in (0..4).rev() {
        let mut s = b[i];
        for j in i + 1..4 {
            s -= a[i][j] * x[j];
        }
        x[i] = s / a[i][i];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_cone};

    fn approx_has(m: &Mesh, p: Vec3) -> bool {
        m.pos.iter().any(|q| norm(sub(*q, p)) < 1.0e-6)
    }

    /// The bevel MOVES a face, it does not mint one: every inset face keeps its
    /// source triangle's provenance, and only the chamfer strip is unclaimed.
    #[test]
    fn the_inset_faces_carry_provenance_and_the_chamfer_does_not() {
        let mut cube = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let id = 0x4000_0009;
        cube.stamp(id);
        let m = bevel(&cube, 0.1, 1, false, None, &[], None).unwrap();
        let claimed = (0..m.tris.len()).filter(|&i| m.prov_of(i) == id).count();
        assert_eq!(claimed, 12, "the six inset faces, two triangles each");
        assert!(m.tris.len() > 12, "the chamfer adds triangles");
        assert_eq!(
            (0..m.tris.len())
                .filter(|&i| m.prov_of(i) == crate::mesh::PROV_UNSET)
                .count(),
            m.tris.len() - 12
        );
    }

    /// Every edge used exactly twice, over the welded mesh.
    fn is_watertight(m: &Mesh) -> bool {
        let r = region::merge(m);
        let mut count: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &r.tris {
            for (a, c) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let k = if a < c { (a, c) } else { (c, a) };
                *count.entry(k).or_default() += 1;
            }
        }
        count.values().all(|&n| n == 2)
    }

    #[test]
    fn beveled_cube_reproduces_the_measured_blender_mesh() {
        // MEASURED (Blender 5.2, size-2 cube, width 0.2, segments 1, angle 40):
        // 24 verts, 26 faces, volume 7.562666716258 (f32 storage), and the
        // corner triangle at (1,1,1) is (0.8,0.8,1) (0.8,1,0.8) (1,0.8,0.8).
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let b = bevel(&m, 0.2, 1, false, None, &[], None).unwrap();
        let r = region::merge(&b);
        assert_eq!(r.pos.len(), 24, "one vertex per (face, corner)");
        assert_eq!(r.regions.len(), 26, "6 squares + 12 chamfers + 8 corners");
        assert_eq!(
            r.regions.iter().filter(|g| g.loops[0].len() == 3).count(),
            8,
            "eight corner MITRES, not eight three-plane points"
        );
        for p in [
            [0.8, 0.8, 1.0],
            [0.8, 1.0, 0.8],
            [1.0, 0.8, 0.8],
            [-0.8, -0.8, -1.0],
        ] {
            assert!(approx_has(&b, p), "missing measured vertex {p:?}");
        }
        assert!((b.signed_volume() - 7.562666716258).abs() < 1e-6);
        assert!(is_watertight(&b));
    }

    #[test]
    fn beveled_cylinder_rim_reproduces_the_measured_vertex() {
        // MEASURED (Blender 5.2, 8-gon cylinder r=1 depth=2, width 0.2): 48
        // verts, 50 faces, volume 5.233505794199, and the side face's corner at
        // the rim vertex (1,0,1) is (0.923463, 0.184776, 0.8).
        let m = bm_cone(1.0, 1.0, 2.0, 8);
        let b = bevel(&m, 0.2, 1, false, None, &[], None).unwrap();
        let r = region::merge(&b);
        assert_eq!(r.pos.len(), 48);
        assert_eq!(r.regions.len(), 50);
        assert!((b.signed_volume() - 5.233505794199).abs() < 1e-6);
        assert!(approx_has(&b, [0.9234633, 0.1847760, 0.8]));
        assert!(is_watertight(&b));
    }

    #[test]
    fn a_facet_under_the_forty_degree_limit_is_not_beveled() {
        // MEASURED (Blender 5.2, 48-gon cylinder r=1 depth=2, width 0.05): 192
        // verts, 146 faces, volume 6.249822554950. A 48-gon turns 7.5 degrees
        // per facet, so only the two rims reach the limit — 146 = 48 side quads
        // + 2 caps + 96 chamfers, and NO corner face.
        let m = bm_cone(1.0, 1.0, 2.0, 48);
        let b = bevel(&m, 0.05, 1, false, None, &[], None).unwrap();
        let r = region::merge(&b);
        assert_eq!(r.pos.len(), 192);
        assert_eq!(r.regions.len(), 146);
        assert!((b.signed_volume() - 6.249822554950).abs() < 1e-5);
        assert!(is_watertight(&b));
    }

    #[test]
    fn a_round_rides_the_measured_arc_and_sphere() {
        // MEASURED (Blender 5.2, size-2 cube, width 0.2, segments 4): volume
        // 7.787069096552. The port's corner TRIANGULATION differs from
        // Blender's grid fill, so the volume lands within the patch's own
        // discretisation, not on it.
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let b = bevel(&m, 0.2, 4, false, None, &[], None).unwrap();
        assert!(is_watertight(&b));
        let v = b.signed_volume();
        assert!(
            (v - 7.787069096552).abs() < 2.0e-3,
            "round volume {v} against the measured 7.787069"
        );
        // the arc: the profile ring is exactly `w` from the corner incentre.
        for p in [[0.876537, 0.984776, 0.8], [0.941421, 0.941421, 0.8]] {
            assert!(approx_has(&b, p), "missing measured arc sample {p:?}");
        }
    }

    #[test]
    fn a_rounded_lathe_rim_is_a_torus_band_with_one_shared_arc() {
        // MEASURED (Blender 5.2, 48-gon cylinder r 0.055 h 0.04, width 0.018,
        // segments 4): 480 verts, 434 faces, volume 0.000330601. 434 is
        // 48 side quads + 2 caps + 96 rim edges x 4 chamfer quads, with NO
        // corner face; 480 is five 48-gon rings per rim. The two rim edges at a
        // rim vertex SHARE their arc column.
        let m = bm_cone(0.055, 0.055, 0.04, 48);
        let b = bevel(&m, 0.018, 4, false, None, &[], None).unwrap();
        let r = region::merge(&b);
        assert_eq!(r.pos.len(), 480);
        assert_eq!(r.regions.len(), 434);
        assert!(is_watertight(&b));
        let v = b.signed_volume();
        assert!(
            (v - 0.000330601).abs() < 1e-8,
            "rounded rim volume {v} against the measured 0.000330601"
        );
    }

    /// The flat interior: outside the band an AXIAL face keeps the exact plane
    /// the unbeveled face had, over ONE exact key.
    ///
    /// The witness is a 48-gon cylinder turned onto the `x` axis by
    /// `roty(π/2)`, which is `bench_grinder`'s `wheel`. `cos(π/2)` is 6.12e-17,
    /// not zero, so the composed transform leaves the cap ring's `x` on two
    /// ADJACENT f64 values — the flat face is already split before any bevel.
    /// The bevel must not move the cap ALONG its normal: every beveled cap
    /// vertex keeps an `x` the unbeveled cap already held, so the exact plane a
    /// flush neighbour keys to survives the bevel.
    #[test]
    fn a_beveled_axial_face_keeps_the_unbeveled_face_s_exact_plane() {
        use crate::exact2d::face_plane;
        use crate::mat4::Mat4;
        use std::collections::HashSet;

        let xf = Mat4::translate([0.215, 0.0, 0.32])
            .matmul(&Mat4::rot('y', core::f64::consts::FRAC_PI_2));
        let mut cyl = bm_cone(0.13, 0.13, 0.03, 48);
        cyl.transform(&xf);

        // The `x` bits of every vertex within the cap band, and the plane keys
        // of every +x-facing facet there.
        let cap_x = |m: &Mesh| -> HashSet<u64> {
            m.pos
                .iter()
                .filter(|p| (p[0] - 0.23).abs() < 1.0e-3)
                .map(|p| p[0].to_bits())
                .collect()
        };
        let cap_keys = |m: &Mesh| -> Vec<crate::exact2d::PlaneKey> {
            m.tris
                .iter()
                .filter_map(|t| {
                    let tri = [
                        m.pos[t[0] as usize],
                        m.pos[t[1] as usize],
                        m.pos[t[2] as usize],
                    ];
                    let cx = (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0;
                    if (cx - 0.23).abs() > 1.0e-3 {
                        return None;
                    }
                    let k = face_plane(&tri)?;
                    (crate::exact2d::plane_normal(&k)[0] > 0.999).then_some(k)
                })
                .collect()
        };

        let plain_x = cap_x(&cyl);
        assert!(!plain_x.is_empty(), "the unbeveled cap has a +x face");
        let plain: HashSet<_> = cap_keys(&cyl).into_iter().collect();

        let b = bevel(&cyl, 0.006, 1, false, None, &[], None).unwrap();
        // THE GUARANTEE: the bevel introduces no NEW `x` on the flat interior.
        assert!(
            cap_x(&b).is_subset(&plain_x),
            "the bevel moved the cap along its own normal"
        );
        // So the flush plane survives. `plain_top` below pins the EXACT case;
        // here the cap's own dominant plane — the one a neighbour whose face
        // lands on the same `x` keys to — must still carry a share of the cap.
        // Before the flat-interior rule it carried NONE of it (46 facets, 46
        // distinct keys, `bench_grinder`'s measured defect).
        let keys = cap_keys(&b);
        let kept = keys.iter().filter(|k| plain.contains(*k)).count();
        assert!(
            kept * 3 >= keys.len(),
            "the beveled cap must stay on the planes the unbeveled cap carried, \
             got {kept} of {}",
            keys.len()
        );
        // A face that is EXACTLY axial to begin with keeps its single key.
        let cube = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let bc = bevel(&cube, 0.2, 1, false, None, &[], None).unwrap();
        let top: HashSet<_> = bc
            .tris
            .iter()
            .filter_map(|t| {
                let tri = [bc.pos[t[0] as usize], bc.pos[t[1] as usize], bc.pos[t[2] as usize]];
                if tri.iter().any(|p| (p[2] - 1.0).abs() > 1.0e-9) {
                    return None;
                }
                face_plane(&tri)
            })
            .collect();
        assert_eq!(top.len(), 1, "the beveled cube's top face is ONE plane");
        let plain_top: HashSet<_> = cube
            .tris
            .iter()
            .filter_map(|t| {
                let tri = [cube.pos[t[0] as usize], cube.pos[t[1] as usize], cube.pos[t[2] as usize]];
                if tri.iter().any(|p| (p[2] - 1.0).abs() > 1.0e-9) {
                    return None;
                }
                face_plane(&tri)
            })
            .collect();
        assert_eq!(top, plain_top, "and it is the UNBEVELED top's own plane");
    }

    /// The octopod's leg: a boolean put two points 1e-9 apart on an edge, and the clamp took
    /// the bevel of the whole solid away.
    #[test]
    fn a_noise_edge_does_not_clamp_the_bevel() {
        let cube = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let mut noisy = cube.clone();
        let (a, b) = (cube.tris[0][0], cube.tris[0][1]);
        let (pa, pb) = (cube.pos[a as usize], cube.pos[b as usize]);
        let n = cube.pos.len() as u32;
        for t in [0.5, 0.5 + 1e-9] {
            noisy.pos.push(add(muls(pa, 1.0 - t), muls(pb, t)));
        }
        // each triangle on the edge a-b becomes a fan through the two new points
        noisy.tris = cube
            .tris
            .iter()
            .flat_map(|t| {
                let Some(k) = (0..3).find(|&k| {
                    let e = (t[k], t[(k + 1) % 3]);
                    e == (a, b) || e == (b, a)
                }) else {
                    return vec![*t];
                };
                let (p, q, r) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let (m0, m1) = if p == a { (n, n + 1) } else { (n + 1, n) };
                vec![[p, m0, r], [m0, m1, r], [m1, q, r]]
            })
            .collect();
        assert!((noisy.signed_volume() - 8.0).abs() < 1e-9);
        let (clean, got) = (
            bevel(&cube, 0.2, 1, false, None, &[], None).unwrap(),
            bevel(&noisy, 0.2, 1, false, None, &[], None).unwrap(),
        );
        assert!((clean.signed_volume() - got.signed_volume()).abs() < 1e-6, "{}", got.signed_volume());
    }

    #[test]
    fn the_clamp_is_global_and_measured() {
        // MEASURED (Blender 5.2): a size-2 cube at width 1.5 or 1.0 both come
        // back at offset 1.0 — verts at 0 and +/-1, volume unchanged from the
        // 1.0 case. And a 0.18 x 0.06 x 0.008 bar at width 0.005 clamps to
        // 0.004, half its thickness.
        let cube = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        let a = bevel(&cube, 1.5, 1, false, None, &[], None).unwrap();
        let b = bevel(&cube, 1.0, 1, false, None, &[], None).unwrap();
        assert!((a.signed_volume() - b.signed_volume()).abs() < 1e-12);
        assert!(a.pos.iter().all(|p| p.iter().all(|&x| x.abs() < 1.0 + 1e-12)));
        assert!(approx_has(&a, [0.0, 0.0, 1.0]));

        let bar = bm_box([-0.09, -0.03, -0.004], [0.09, 0.03, 0.004]);
        let c = bevel(&bar, 0.005, 1, false, None, &[], None).unwrap();
        let d = bevel(&bar, 0.004, 1, false, None, &[], None).unwrap();
        assert!((c.signed_volume() - d.signed_volume()).abs() < 1e-15);
        // the clamp is GLOBAL: a fat body beside a thin one takes the thin
        // one's limit. Measured on a 2-cube unioned with a 0.2-thick slab at
        // width 0.3 — every offset comes back 0.1.
        assert!(approx_has(&c, [0.086, 0.026, 0.004]));
    }

    #[test]
    fn a_bevel_across_a_hole_does_not_cross_its_own_face() {
        // `mounted_bracket::column` — the library bolt `hw.bolt(0.1, 0.05)`.
        // The union's bottom face is an ANNULUS: the hex head's underside with
        // the shank's rim as a hole. The bevel moves the outer boundary IN and
        // the hole boundary OUT, so the kernel's own annulus triangulation —
        // which carries an ear across three outer corners — no longer tiles the
        // offset face, and the ear crosses the hole's chamfer strip. The
        // operand gate then refuses the whole part.
        let head = bm_cone(0.1, 0.1, 0.06, 6);
        let mut shank = bm_cone(0.045, 0.045, 0.05, 48);
        for p in &mut shank.pos {
            p[2] -= 0.055;
        }
        let u = crate::csg::boolean(&head, &shank, "union")
            .unwrap()
            .expect("the bolt union");
        assert!(crate::csg::operand_passes_gate(&u), "the union itself is sound");
        let b = bevel(&u, 0.004, 1, false, None, &[], None).unwrap();
        assert!(
            crate::csg::operand_passes_gate(&b),
            "the beveled bolt must still pass the kernel's own input gate"
        );
        assert!(is_watertight(&b));
        // The repair re-triangulates ONE planar region. A planar polygon's
        // divergence volume is `d/3` times its signed area, and a signed area
        // is a functional of the boundary alone, so the repaired part denotes
        // the same solid to the last bit. This is the number the ε mesh gate
        // reads, and it does not move.
        assert_eq!(b.signed_volume(), 0.0018644339138769415);
    }

    #[test]
    fn an_offset_that_inverts_an_annulus_keeps_its_own_triangulation() {
        // `maintenance_gantry::upper__arm__boom` — three boxes unioned, then
        // `round(0.03)`. The end box's face carries the boom's cross-section as
        // a HOLE, and the wall between the two boundaries is 0.03 wide against
        // a 0.02 offset, so the offset drives the hole THROUGH the outer
        // boundary. No polygon bounds that face, so the repair above must not
        // fire: the reference's own output is within the ε gate of the
        // substituted mesh, and rebuilding from a boundary that does not bound
        // leaves a hole in the solid.
        let a = bm_box([0.0, -0.09, -0.07], [2.55, 0.09, 0.07]);
        let b = bm_box([0.1, -0.13, -0.02], [1.55, 0.13, 0.12]);
        let c = bm_box([2.35, -0.12, -0.1], [2.72, 0.12, 0.16]);
        let u = crate::csg::fold_union(&[a, b, c]).unwrap().expect("the boom");
        let r = bevel(&u, 0.03, 4, false, None, &[], None).unwrap();
        assert!(is_watertight(&r), "the boom stays closed through the round");
    }

    #[test]
    fn a_selective_bevel_takes_only_the_named_edges() {
        let m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        // the four edges parallel to Z
        let sel: Vec<(Vec3, Vec3)> = [
            ([1.0, 1.0, -1.0], [1.0, 1.0, 1.0]),
            ([-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0]),
            ([1.0, -1.0, -1.0], [1.0, -1.0, 1.0]),
            ([-1.0, -1.0, -1.0], [-1.0, -1.0, 1.0]),
        ]
        .into_iter()
        .collect();
        let b = bevel(&m, 0.2, 1, false, Some(&sel), &[], None).unwrap();
        assert!(is_watertight(&b));
        let r = region::merge(&b);
        // 6 originals + 4 chamfers, and no corner face: at each corner exactly
        // one edge is beveled, so the three corner points collapse to two.
        assert_eq!(r.regions.len(), 10);
        // the volume is the prism's: 8 minus four w^2/2 wedges of full height.
        let w = 0.2f64;
        assert!((b.signed_volume() - (8.0 - 4.0 * (w * w / 2.0) * 2.0)).abs() < 1e-12);
    }
}


