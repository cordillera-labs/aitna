//! `B-CLASH`: parts that pass THROUGH each other when the joints move. The port
//! of `render.py::clash_advisories`.
//!
//! # The contract
//!
//! ```text
//! P        = the pose plan: a list of joint DOF assignments           [`plan`]
//! rel(s)   = W_b(s)⁻¹ · W_a(s)   the map from part a's frame to part b's
//! D(s)     = max( pen(rel(s)·A, B), pen(B, rel(s)·A) )      [`overlap_depth`]
//! rest     = the TRUE depth of the rest pose                [`rest_depth`]
//! B-CLASH  ⟺  max over s in P of D(s)  −  rest  >  eps
//! ```
//!
//! `W(s)` is `rigmath::part_worlds` at the DOFs of pose `s`, `A` and `B` are the
//! two LOCAL meshes, and `pen` is the measure of `B-OVERLAP`: exact, order-free
//! and zero on contact. A rigid pair keeps its shape, so each part is realized
//! once and only the relative map changes.
//!
//! ## Only motion that CREATES penetration fires
//!
//! The baseline is the depth at rest (DECISIONS, "Zero errors and warnings is an
//! achievable state"). A carriage that sits 0.01 deep in its rail and keeps that
//! depth over its whole travel is silent: its depth belongs to the seat law. The
//! reference has another rule there. It DROPS a pair whose rest depth is over
//! `eps`, so a pair that touches deeply at rest is never graded, however deep
//! the motion drives it. The trolley of `tower_crane` sits 0.05 deep in the boom
//! and travels to 0.11.
//!
//! THE BASELINE IS NOT `D(rest)`. `pen` reads vertices and chord midpoints, so
//! it is a LOWER bound of the depth of the solids, and the bound moves when a
//! mesh only turns. The difference of two lower bounds has no meaning. Measured
//! on `mining_crawler`: a round wheel turns on its own axle inside the bogie
//! beam. The solids keep their overlap, and `pen` goes from 0.020 to 0.047,
//! because the chords of the wheel's caps turn. So `rest` is the supremum
//!
//! ```text
//! rest = sup over x in rel0·A ∩ B of max( d(x, ∂B), d(x, ∂(rel0·A)) )
//! ```
//!
//! which [`rest_depth`] brackets by branch and bound: `d` is 1-Lipschitz, so a
//! box of radius `r` around `m` holds no value over `d(m) + r`. `D(s)` stays a
//! lower bound, so a decided `D(s) − rest` states no more than the motion created.
//! Only a pair that penetrates in motion AND at rest pays for the search.
//!
//! ## Each witness is confirmed
//!
//! The parity walk of [`inside`] merges two crossings that are closer than
//! `1e-4`. A ray that clips a corner then counts one crossing where the solid
//! has two, and a point in the air reads as inside. Measured on
//! `turbine_intake`: a point of the lip reads 0.101 deep in the rotor, and the
//! lip is 0.09 thick. The sweep asks thousands of points, so it meets such rays.
//! It accepts a witness only when the winding number of the solid agrees
//! ([`winds`]).
//!
//! ## The pose plan
//!
//! 1. Both tiers: [`ClashSamples::path`] samples of the declared animation, at
//!    phase `i / n` of the shared loop. Every channel moves together.
//! 2. `mechanism` only: the box of DOF domains. Each domained driver param and
//!    each domained joint with no driver is one axis. Each axis goes to its two
//!    ends with the others at rest, and then [`ClashSamples::domain`] points of a
//!    Kronecker sequence with the golden ratio fill the box.
//!
//! THE COUNTS ARE PARAMETERS OF THE CONTRACT. Both kernels must give the same
//! verdict at ANY count, so a new default is a tuning choice. The plan of the
//! reference is copied sample for sample for that reason, and that includes its
//! weak point: a channel that runs `c` cycles in the shared loop is read at
//! `n / gcd(n, c)` phases only. `harbor_crane` runs one channel 12 times, so 12
//! samples hold it still. [`undersampled`] ANNOUNCES such a channel, because its
//! silence is not a clean bill.
//!
//! TIME IS SAMPLED. A thin part can pass through another between two samples
//! (DEFERRED, "Continuous-time animation interference").
//!
//! ## The threshold
//!
//! `animation` grants the game allowance, 2 % of the smaller part's diagonal.
//! `mechanism` grants the surface tolerance of `B-OVERLAP`. Both are the
//! reference's numbers.
//!
//! ## The ceiling
//!
//! The work is COUNTED, not timed, so one input gives one answer on every
//! machine. The unit is a CONTACT TRIANGLE: a triangle of one part that meets the
//! other part at one pose. The measure costs what its contact region costs, and
//! on the corpus one unit took 6 to 35 µs native. The triangles that a pose only
//! moves count too, [`MOVED_PER_UNIT`] to the unit.
//!
//! [`Tier::clash_ceiling`] bounds the sum. The pairs with the fewest triangles
//! run first, so the ceiling refuses as few pairs as it can. A pair is measured
//! over all its poses or it is REFUSED, and each refused pair is named in
//! [`Review::not_run`](super::Review).

use std::collections::{BTreeMap, HashMap};

use crate::anim::{self, Bucket, Channel};
use crate::ir::AssetIR;
use crate::mat4::{Mat4, Vec3};
use crate::realize::Mesh;
use crate::rigmath;

use super::coverage::{direct_joint, Motion, NotRun, Reason};
use super::{
    aabb, cross, dist, dot, inside, obj_name, overlap_depth, solid_of, sub, tri_of, Advisory, Bvh,
    BvhNode, Island, Tier,
};

/// How many poses the sweep reads. See the module note: the counts are
/// parameters of the contract, and these defaults are the reference's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClashSamples {
    /// Samples of the declared animation over one shared loop. At least 2: one
    /// pose holds no motion.
    pub path: usize,
    /// Interior samples of the DOF domain box (`mechanism` only).
    pub domain: usize,
}

impl Default for ClashSamples {
    fn default() -> Self {
        ClashSamples { path: 12, domain: 16 }
    }
}

/// One pair that motion drives into each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    /// The two parts, in name order.
    pub parts: [String; 2],
    /// The deepest penetration over the pose plan.
    pub depth: f64,
    /// The penetration at rest, a lower bound that is tight enough for the
    /// verdict. `depth − rest` is what the motion creates.
    pub rest: f64,
    /// The pose of `depth`, as the channel values the author can type.
    pub at: String,
}

/// One pose of the plan: the DOF of every joint, and the author's words for it.
pub(super) struct Pose {
    dofs: HashMap<String, f64>,
    label: String,
}

// ----------------------------------------------------------- the pose plan --

/// A channel that moves a joint. `joint` is the joint it keys directly, and
/// `None` for a driver param, whose joints take their DOF from an expression.
struct Mover<'a> {
    channel: &'a Channel,
    joint: Option<&'a str>,
    cycles: i64,
}

/// The channels that move a joint, by name, on their shared loop.
fn movers<'a>(ir: &'a AssetIR, channels: &'a [Channel]) -> Vec<Mover<'a>> {
    let mut out: Vec<Mover> = channels
        .iter()
        .filter_map(|c| {
            let joint = direct_joint(ir, &c.name);
            (joint.is_some() || c.bucket == Bucket::Coupled)
                .then_some(Mover { channel: c, joint, cycles: 1 })
        })
        .collect();
    out.sort_by(|a, b| a.channel.name.cmp(&b.channel.name));
    let loop_secs = anim::loop_secs(&out.iter().map(|m| m.channel).collect::<Vec<_>>());
    for m in &mut out {
        m.cycles = anim::channel_cycles(m.channel.period, loop_secs);
    }
    out
}

/// One axis of the DOF domain box.
struct Axis {
    lo: f64,
    hi: f64,
    /// A driver param. Else the axis is a joint's own DOF.
    driver: bool,
}

/// The DOF domain box, by name.
fn domain_box(ir: &AssetIR) -> BTreeMap<String, Axis> {
    let mut out = BTreeMap::new();
    for d in ir.drivers.keys() {
        // A CHOICE domain is a list of designs, not a range a hand can sweep. On
        // the wire a choice of two numbers has the shape of a range, and
        // `choice_labels` is what tells them apart.
        let Some(p) = ir.params.get(d).filter(|p| p.get("choice_labels").is_none()) else {
            continue;
        };
        let ends = p.get("domain").and_then(|v| v.as_array()).map(Vec::as_slice);
        if let Some([lo, hi]) = ends {
            if let (Some(lo), Some(hi)) = (lo.as_f64(), hi.as_f64()) {
                out.insert(d.clone(), Axis { lo, hi, driver: true });
            }
        }
    }
    for j in ir.joints.iter().filter(|j| j.drivers.is_empty()) {
        if let Some([lo, hi]) = j.domain.as_deref() {
            out.insert(j.id.clone(), Axis { lo: *lo, hi: *hi, driver: false });
        }
    }
    out
}

/// Turns named DOF values into the DOF of every joint. A driver param re-enters
/// the compile, which is how a nested or imported coupled DOF resolves in its
/// own scope. All drivers of one pose bind together, because one joint can read
/// two of them.
struct Poser<'a> {
    motion: &'a Motion<'a>,
    rest: HashMap<String, f64>,
}

impl Poser<'_> {
    fn dofs(
        &self,
        drivers: &[(&str, f64)],
        joints: &[(&str, f64)],
    ) -> Result<HashMap<String, f64>, String> {
        let mut dofs = if drivers.is_empty() {
            self.rest.clone()
        } else {
            let m = self.motion;
            let mut binding = m.params.clone();
            for (name, v) in drivers {
                binding.insert(name.to_string(), crate::exactnum::Num::from(*v));
            }
            crate::compile::compile_static_with_params(
                m.shape, m.body, m.src, m.source, &binding, m.program, m.base_dir, m.resolver,
            )?
            .joints
            .iter()
            .map(|j| (j.id.clone(), j.rest))
            .collect()
        };
        for (j, v) in joints {
            dofs.insert(j.to_string(), *v);
        }
        Ok(dofs)
    }
}

/// The pose plan of the module note. `Err` is a driver value at which the
/// program does not compile.
pub(super) fn plan(
    ir: &AssetIR,
    motion: &Motion<'_>,
    channels: &[Channel],
    samples: ClashSamples,
    tier: Tier,
) -> Result<Vec<Pose>, String> {
    let poser = Poser {
        motion,
        rest: ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect(),
    };
    let mut out = Vec::new();

    let movers = movers(ir, channels);
    let tracks: Vec<Vec<f64>> = movers
        .iter()
        .map(|m| anim::sample_channel(m.channel, m.cycles, samples.path))
        .collect();
    for i in 0..if movers.is_empty() { 0 } else { samples.path } {
        let (mut drivers, mut joints, mut label) = (Vec::new(), Vec::new(), Vec::new());
        for (m, t) in movers.iter().zip(&tracks) {
            match m.joint {
                Some(j) => joints.push((j, t[i])),
                None => drivers.push((m.channel.name.as_str(), t[i])),
            }
            label.push(format!("{}≈{:.2}", m.channel.name, t[i]));
        }
        out.push(Pose { dofs: poser.dofs(&drivers, &joints)?, label: label.join(", ") });
    }
    if tier < Tier::Mechanism {
        return Ok(out);
    }

    let axes = domain_box(ir);
    for (name, a) in &axes {
        for v in [a.lo, a.hi] {
            let at = [(name.as_str(), v)];
            let (d, j): (&[_], &[_]) = if a.driver { (&at, &[]) } else { (&[], &at) };
            out.push(Pose { dofs: poser.dofs(d, j)?, label: format!("{name}={v:.2}") });
        }
    }
    const GOLDEN: f64 = 0.6180339887498949;
    for i in 0..if axes.is_empty() { 0 } else { samples.domain } {
        let (mut drivers, mut joints, mut label) = (Vec::new(), Vec::new(), Vec::new());
        for (k, (name, a)) in axes.iter().enumerate() {
            let u = ((i + 1) as f64 * ((k + 1) as f64 * GOLDEN)) % 1.0;
            let v = a.lo + (a.hi - a.lo) * u;
            if a.driver { &mut drivers } else { &mut joints }.push((name.as_str(), v));
            label.push(format!("{name}≈{v:.2}"));
        }
        out.push(Pose { dofs: poser.dofs(&drivers, &joints)?, label: label.join(", ") });
    }
    Ok(out)
}

/// The holes in the plan itself: motion that the tier asks about and that no
/// pose shows. One row for the channels the sample count aliases, and one for
/// the DOFs that declare no domain.
pub(super) fn undersampled(
    ir: &AssetIR,
    channels: &[Channel],
    samples: ClashSamples,
    tier: Tier,
) -> Vec<NotRun> {
    fn gcd(a: usize, b: usize) -> usize {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let mut out = Vec::new();
    let movers = movers(ir, channels);
    let n = samples.path;
    // Fewer than half of the promised phases: the channel is not swept at the
    // count that the review claims.
    let thin: Vec<String> = movers
        .iter()
        .map(|m| (m, n / gcd(n, m.cycles as usize)))
        .filter(|(_, phases)| phases * 2 < n)
        .map(|(m, phases)| format!("'{}' at {phases}", m.channel.name))
        .collect();
    if !thin.is_empty() {
        let fair = (n..)
            .find(|&k| movers.iter().all(|m| gcd(k, m.cycles as usize) == 1))
            .expect("a count of one more than a multiple of every cycle count exists");
        out.push(NotRun {
            code: "B-CLASH".into(),
            reason: Reason::Sampling,
            msg: format!(
                "{n} samples of the shared loop read channel(s) {} phase(s) of their cycle, \
                 because they run several cycles in one loop; {fair} samples read each \
                 channel at {fair}",
                thin.join(", ")
            ),
            pairs: Vec::new(),
        });
    }
    if tier >= Tier::Mechanism {
        let axes = domain_box(ir);
        let mut open: Vec<&str> = ir
            .drivers
            .keys()
            .filter(|d| {
                ir.params.get(*d).is_none_or(|p| p.get("choice_labels").is_none())
            })
            .chain(ir.joints.iter().filter(|j| j.drivers.is_empty()).map(|j| &j.id))
            .filter(|n| !axes.contains_key(*n))
            .map(String::as_str)
            .collect();
        open.sort_unstable();
        if !open.is_empty() {
            out.push(NotRun {
                code: "B-CLASH".into(),
                reason: Reason::NoDomain,
                msg: format!(
                    "{} declare(s) no domain, so the reachable range is unknown and only \
                     the declared animation moved it",
                    open.join(", ")
                ),
                pairs: Vec::new(),
            });
        }
    }
    out
}

// --------------------------------------------------------------- the sweep --

/// One part of the sweep, in its LOCAL frame.
struct Body<'a> {
    name: String,
    id: &'a str,
    /// The joint that carries the part. `None` is a static part.
    joint: Option<&'a str>,
    solid: Island,
    diag: f64,
    centre: Vec3,
}

/// One pair with motion, and the poses the box test admits.
struct Job {
    a: usize,
    b: usize,
    eps: f64,
    poses: Vec<(usize, Mat4)>,
    /// The triangles that the poses move: the order of the work.
    moved: u64,
}

/// The triangles that a pose moves and tests by their boxes alone, for one unit
/// of work.
const MOVED_PER_UNIT: u64 = 256;

/// The eight corners of a part's box, moved, and boxed again.
fn moved_box(s: &Island, m: &Mat4) -> (Vec3, Vec3) {
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        m.xform_point(std::array::from_fn(|d| if i >> d & 1 == 0 { s.lo[d] } else { s.hi[d] }))
    });
    aabb(&corners)
}

/// Can the two boxes hold a point that is deeper than `floor` in both solids?
/// Such a point lies at least `floor` inside each face of the box around it.
fn boxes_allow(alo: Vec3, ahi: Vec3, blo: Vec3, bhi: Vec3, floor: f64) -> bool {
    (0..3).all(|d| alo[d] + floor <= bhi[d] && blo[d] + floor <= ahi[d])
}

/// `s` moved by `m`.
fn moved(s: &Island, m: &Mat4) -> Island {
    let verts: Vec<Vec3> = s.verts.iter().map(|&v| m.xform_point(v)).collect();
    let (lo, hi) = aabb(&verts);
    let bvh = s.bvh.as_ref().map(|t| t.refit(&verts, &s.tris));
    Island { verts, tris: s.tris.clone(), lo, hi, owner: 0, bvh }
}

/// Is `p` inside the solid by its WINDING NUMBER: the solid angle of the whole
/// surface around `p`, over `4π`? It reads every triangle, so it confirms a
/// witness and searches for none. The absolute value accepts a surface that
/// winds inward.
fn winds(s: &Island, p: Vec3) -> bool {
    let mut angle = 0.0;
    for t in 0..s.tris.len() {
        let [a, b, c] = tri_of(s, t).map(|v| sub(v, p));
        let (la, lb, lc) = (dot(a, a).sqrt(), dot(b, b).sqrt(), dot(c, c).sqrt());
        let den = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        angle += 2.0 * libm::atan2(dot(a, cross(b, c)), den);
    }
    libm::fabs(angle) > 2.0 * std::f64::consts::PI
}

/// `max(floor, D)` of the module note, with `a` moved by `rel` into `b`'s frame.
/// `confirm` accepts a witness only when [`winds`] agrees. Adds its cost to
/// `work`.
fn depth(
    a: &Island,
    b: &Island,
    rel: &Mat4,
    floor: f64,
    confirm: bool,
    work: &mut u64,
) -> f64 {
    *work += (a.tris.len() + b.tris.len()) as u64 / MOVED_PER_UNIT;
    let am = moved(a, rel);
    if !boxes_allow(am.lo, am.hi, b.lo, b.hi, floor) {
        return floor;
    }
    let (band_a, band_b) = match (&am.bvh, &b.bvh) {
        (Some(ta), Some(tb)) => ta.overlap_bands(&am, tb, b),
        _ => return floor,
    };
    *work += (band_a.len() + band_b.len()) as u64;
    // An EMPTY band is not an early exit: a part wholly inside the other crosses
    // no surface, and the vertex term of the measure still reads it.
    let d = overlap_depth(&am, b, &band_a, floor, &|c| confirm && !winds(b, c));
    overlap_depth(b, &am, &band_b, d, &|c| confirm && !winds(&am, c))
}

/// Decide whether the TRUE depth of a pair that holds still reaches `enough`: the
/// supremum of the module note. The answer is a true lower bound of it, and it is
/// at least `enough` exactly when the search found such a point.
///
/// Best first over boxes. The box with the highest bound splits across its
/// longest side. The search ends when a point reaches `enough`, when no bound
/// reaches it, or when the bounds close to within `slack` of the best value. A
/// promising point climbs to its local peak first, which is what closes the gap
/// on a slab, where a whole plane is equally deep. After [`REST_CELLS`] boxes the
/// question is undecided, and the pair fires on the best value found.
fn rest_depth(a: &Island, b: &Island, floor: f64, enough: f64, slack: f64) -> f64 {
    // The deeper of the two distances at `p`, negative by the distance to the
    // region when `p` is outside a solid. Its value over a ball around `p` is at
    // most the first number plus the radius.
    let value = |p: Vec3| -> (f64, bool) {
        let signed = |s: &Island| {
            let d = s.bvh.as_ref().and_then(|t| t.depth_beyond(s, p, -1.0)).unwrap_or(0.0);
            if inside(s, p) { d } else { -d }
        };
        let (da, db) = (signed(a), signed(b));
        if da < 0.0 || db < 0.0 { (da.min(db), false) } else { (da.max(db), true) }
    };
    let bound = |p: Vec3, r: f64, v: (f64, bool)| {
        // Outside by more than the radius: the box holds no shared point. Outside
        // by less: a shared point in the box is at most a diameter deep from the
        // surface that separates it from `p`, or as deep as the other solid.
        if v.1 { return v.0 + r; }
        if -v.0 > r { return f64::NEG_INFINITY; }
        let deep = |s: &Island| {
            let d = s.bvh.as_ref().and_then(|t| t.depth_beyond(s, p, -1.0)).unwrap_or(0.0);
            if inside(s, p) { d + r } else { r - d }
        };
        deep(a).max(deep(b))
    };
    let lo: Vec3 = std::array::from_fn(|d| a.lo[d].max(b.lo[d]));
    let hi: Vec3 = std::array::from_fn(|d| a.hi[d].min(b.hi[d]));
    if (0..3).any(|d| lo[d] >= hi[d]) {
        return floor;
    }
    let mut best = floor;
    let climb = |mut p: Vec3, mut v: f64, mut step: f64, best: &mut f64| {
        while step > 0.25 * slack {
            let next = (0..6)
                .map(|k| {
                    let mut q = p;
                    q[k / 2] += if k % 2 == 0 { step } else { -step };
                    (value(q), q)
                })
                .filter(|((d, both), _)| *both && *d > v)
                .max_by(|x, y| x.0 .0.total_cmp(&y.0 .0));
            match next {
                Some(((d, _), q)) => (p, v) = (q, d),
                None => step *= 0.5,
            }
        }
        if v > *best && winds(a, p) && winds(b, p) {
            *best = v;
        }
    };
    let radius = |h: Vec3| dot(h, h).sqrt();
    let mid = |lo: Vec3, hi: Vec3| std::array::from_fn::<f64, 3, _>(|d| 0.5 * (lo[d] + hi[d]));
    let half = |lo: Vec3, hi: Vec3| std::array::from_fn::<f64, 3, _>(|d| 0.5 * (hi[d] - lo[d]));
    // `(bound, lo, hi)`. A linear scan for the highest bound would cost more than
    // the distances, so the boxes live in a heap keyed by the bound's bits.
    let mut heap = std::collections::BinaryHeap::new();
    let mut boxes: Vec<(Vec3, Vec3)> = vec![(lo, hi)];
    heap.push((u64::MAX, 0usize));
    for _ in 0..REST_CELLS {
        let Some((key, i)) = heap.pop() else { break };
        if best >= enough || f64::from_bits(key) <= enough.max(best + slack) {
            break;
        }
        let (lo, hi) = boxes[i];
        let axis = (0..3).max_by(|&x, &y| (hi[x] - lo[x]).total_cmp(&(hi[y] - lo[y]))).unwrap_or(0);
        for side in 0..2 {
            let (mut l, mut h) = (lo, hi);
            if side == 0 { h[axis] = 0.5 * (lo[axis] + hi[axis]) } else { l[axis] = 0.5 * (lo[axis] + hi[axis]) }
            let (m, r) = (mid(l, h), radius(half(l, h)));
            let v = value(m);
            let top = bound(m, r, v);
            if top <= enough {
                continue;
            }
            if v.1 && v.0 > best {
                climb(m, v.0, r, &mut best);
            }
            if top > best + slack {
                heap.push((top.to_bits(), boxes.len()));
                boxes.push((l, h));
            }
        }
    }
    best
}

/// The sweep over a pose plan: the clashes in name order, and the pairs that the
/// ceiling refused.
pub(super) fn sweep(
    ir: &AssetIR,
    locals: &[(usize, Mesh)],
    poses: &[Pose],
    tier: Tier,
    ceiling: u64,
) -> (Vec<Clash>, Vec<[String; 2]>) {
    let joints = anim::joints_of(ir);
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let rest = rigmath::part_worlds(&joints, &owner, &HashMap::new());
    let mut bodies: Vec<Body> = locals
        .iter()
        .filter(|(_, m)| !m.pos.is_empty())
        .map(|(i, mesh)| {
            let p = &ir.parts[*i];
            let solid = solid_of(mesh);
            Body {
                name: obj_name(&p.id),
                id: &p.id,
                joint: p.owner.as_deref().filter(|_| rest.contains_key(&p.id)),
                diag: dist(solid.lo, solid.hi),
                centre: std::array::from_fn(|d| 0.5 * (solid.lo[d] + solid.hi[d])),
                solid,
            }
        })
        .collect();
    bodies.sort_by(|a, b| a.name.cmp(&b.name));
    // A part with no joint is baked at identity.
    let world = |w: &HashMap<String, Mat4>, b: &Body| w.get(b.id).cloned().unwrap_or_else(Mat4::ident);
    let at: Vec<Vec<Mat4>> = poses
        .iter()
        .map(|p| {
            let w = rigmath::part_worlds(&joints, &owner, &p.dofs);
            bodies.iter().map(|b| world(&w, b)).collect()
        })
        .collect();
    let centres: Vec<Vec<Vec3>> = at
        .iter()
        .map(|w| bodies.iter().zip(w).map(|(b, m)| m.xform_point(b.centre)).collect())
        .collect();

    let mut jobs = Vec::new();
    for a in 0..bodies.len() {
        for b in a + 1..bodies.len() {
            // Two static parts, or two parts of one joint: no relative motion.
            // The static rules own such a pair.
            if bodies[a].joint == bodies[b].joint {
                continue;
            }
            jobs.extend(job(&bodies, a, b, &at, &centres, tier));
        }
    }
    // Cheapest first. The sort is stable, so equal costs keep the name order.
    jobs.sort_by_key(|j| j.moved);
    let mut work = 0u64;
    let (mut hits, mut refused) = (Vec::new(), Vec::new());
    for j in &jobs {
        let (a, b) = (&bodies[j.a], &bodies[j.b]);
        let rel0 = world(&rest, b).ortho_inverse().matmul(&world(&rest, a));
        let Ok(found) = measure(j, a, b, &rel0, &mut work, ceiling) else {
            refused.push([a.name.clone(), b.name.clone()]);
            continue;
        };
        if let Some((worst, s, base)) = found {
            hits.push(Clash {
                parts: [a.name.clone(), b.name.clone()],
                depth: worst,
                rest: base,
                at: poses[s].label.clone(),
            });
        }
    }
    hits.sort_by(|a, b| a.parts.cmp(&b.parts));
    refused.sort();
    (hits, refused)
}

/// The poses at which the pair can penetrate deeper than `eps`. `None` when
/// there is none, or when the pair holds still over the whole plan.
fn job(
    bodies: &[Body],
    a: usize,
    b: usize,
    at: &[Vec<Mat4>],
    centres: &[Vec<Vec3>],
    tier: Tier,
) -> Option<Job> {
    let (pa, pb) = (&bodies[a], &bodies[b]);
    let small = pa.diag.min(pb.diag);
    let eps = if tier >= Tier::Mechanism {
        1e-5_f64.max(5e-4 * small)
    } else {
        2e-4_f64.max(0.02 * small)
    };
    let reach = 0.5 * (pa.diag + pb.diag);
    let mut poses: Vec<(usize, Mat4)> = Vec::new();
    for (s, w) in at.iter().enumerate() {
        if dist(centres[s][a], centres[s][b]) > reach {
            continue;
        }
        let rel = w[b].ortho_inverse().matmul(&w[a]);
        let (lo, hi) = moved_box(&pa.solid, &rel);
        // A pose that repeats a relative map repeats its depth.
        if boxes_allow(lo, hi, pb.solid.lo, pb.solid.hi, eps)
            && !poses.iter().any(|(_, r)| r.m == rel.m)
        {
            poses.push((s, rel));
        }
    }
    if poses.is_empty() {
        return None;
    }
    let first = at.first().map(|w| w[b].ortho_inverse().matmul(&w[a]))?;
    let still = at.iter().all(|w| {
        let rel = w[b].ortho_inverse().matmul(&w[a]);
        rel.m.iter().zip(&first.m).all(|(x, y)| (x - y).abs() < 1e-9)
    });
    if still {
        return None;
    }
    let tris = (pa.solid.tris.len() + pb.solid.tris.len()) as u64;
    Some(Job { a, b, eps, moved: tris * poses.len() as u64, poses })
}

/// The most boxes that [`rest_depth`] splits for one pair.
const REST_CELLS: usize = 16384;

/// The ceiling came before the end of the pair.
struct Refused;

/// `(depth, pose, rest)` of a pair that motion drives together, else `None`.
///
/// Each measurement starts at the deepest one so far, and the first starts at
/// `eps`: a rest depth is never negative, so nothing under `eps` can fire. A
/// clean pair therefore never pays for its rest depth.
fn measure(
    j: &Job,
    a: &Body,
    b: &Body,
    rel0: &Mat4,
    work: &mut u64,
    ceiling: u64,
) -> Result<Option<(f64, usize, f64)>, Refused> {
    // Move the smaller mesh. The measure is symmetric, so this is cost alone.
    let swap = a.solid.verts.len() > b.solid.verts.len();
    let (still, mover) = if swap { (&a.solid, &b.solid) } else { (&b.solid, &a.solid) };
    let turn = |rel: &Mat4| if swap { rel.ortho_inverse() } else { rel.clone() };
    let mut deepest = |confirm: bool| {
        let mut best = None;
        let mut worst = j.eps;
        for (s, rel) in &j.poses {
            if *work >= ceiling {
                return Err(Refused);
            }
            let d = depth(mover, still, &turn(rel), worst, confirm, work);
            if d > worst {
                worst = d;
                best = Some((d, *s, rel));
            }
        }
        Ok(best)
    };
    // A confirmation reads the whole mesh, and a wrong parity is rare. So the
    // first sweep takes every witness, and only its answer is confirmed. A
    // refuted answer costs a second sweep that confirms each witness.
    let Some((mut worst, mut pose, rel)) = deepest(false)? else { return Ok(None) };
    if depth(mover, still, &turn(rel), j.eps, true, &mut 0) < worst {
        let Some((d, s, _)) = deepest(true)? else { return Ok(None) };
        (worst, pose) = (d, s);
    }
    let rel0 = turn(rel0);
    let mut base = depth(mover, still, &rel0, 0.0, true, work);
    if base > 0.0 && worst - base > j.eps {
        base = rest_depth(&moved(mover, &rel0), still, base, worst - j.eps, j.eps / 16.0);
    }
    Ok((worst - base > j.eps).then_some((worst, pose, base)))
}

/// The advisory of one clash.
pub(super) fn advisory(c: &Clash, tier: Tier) -> Advisory {
    let [a, b] = &c.parts;
    let span = if tier >= Tier::Mechanism {
        "somewhere in their DOF range"
    } else {
        "during the declared animation"
    };
    // Under the last printed digit the pair is clear at rest.
    let base = if c.rest >= 5e-4 {
        format!(", against ~{:.3} at rest", c.rest)
    } else {
        String::new()
    };
    Advisory {
        code: "B-CLASH".into(),
        parts: vec![a.clone(), b.clone()],
        msg: format!(
            "parts '{a}' and '{b}' pass through each other {span} (at {}, penetrating \
             ~{:.3}{base}) — a real mechanism never sweeps one part through another. Bound \
             the DOF domain to the clear range, move the pivot, or reshape the parts to clear.",
            c.at, c.depth
        ),
    }
}

/// The `not_run` row of the pairs that the ceiling refused.
pub(super) fn refusal(pairs: Vec<[String; 2]>, ceiling: u64) -> Option<NotRun> {
    if pairs.is_empty() {
        return None;
    }
    let named: Vec<String> = pairs.iter().take(4).map(|[a, b]| format!("'{a}'+'{b}'")).collect();
    Some(NotRun {
        code: "B-CLASH".into(),
        reason: Reason::Budget,
        msg: format!(
            "the ceiling of this tier ({ceiling} contact triangles) left {} pair(s) unmeasured \
             ({}{})",
            pairs.len(),
            named.join(", "),
            if pairs.len() > 4 { ", …" } else { "" }
        ),
        pairs,
    })
}

impl Bvh {
    /// This tree over the same triangles at new vertex positions. A rigid motion
    /// keeps the clusters of a tree tight, so the sweep moves the boxes and does
    /// not sort again. The tree is an accelerator: its shape moves no verdict.
    fn refit(&self, verts: &[Vec3], tris: &[[usize; 3]]) -> Bvh {
        let mut nodes: Vec<BvhNode> = Vec::with_capacity(self.nodes.len());
        nodes.extend(self.nodes.iter().map(|n| BvhNode { ..*n }));
        // `build_node` pushes a parent before its children, so the reverse order
        // visits each child first.
        for i in (0..nodes.len()).rev() {
            let n = &nodes[i];
            let (lo, hi) = if n.count > 0 {
                let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for &t in &self.order[n.start..n.start + n.count] {
                    for &v in &tris[t] {
                        for d in 0..3 {
                            lo[d] = lo[d].min(verts[v][d]);
                            hi[d] = hi[d].max(verts[v][d]);
                        }
                    }
                }
                (lo, hi)
            } else {
                let (l, r) = (&nodes[n.left], &nodes[n.right]);
                (
                    std::array::from_fn(|d| l.lo[d].min(r.lo[d])),
                    std::array::from_fn(|d| l.hi[d].max(r.hi[d])),
                )
            };
            (nodes[i].lo, nodes[i].hi) = (lo, hi);
        }
        Bvh { nodes, order: self.order.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::super::coverage::tests::{run, run_with};
    use super::super::{islands_of, Options, Review};
    use super::*;

    fn pairs(r: &Review) -> Vec<(&str, &str)> {
        r.advisories
            .iter()
            .filter(|a| a.code == "B-CLASH")
            .map(|a| (a.parts[0].as_str(), a.parts[1].as_str()))
            .collect()
    }

    fn reasons(r: &Review) -> Vec<Reason> {
        r.not_run.iter().filter(|n| n.code == "B-CLASH").map(|n| n.reason).collect()
    }

    // ---- the fixtures of `aitna/bpy/test_geo.py` (`CLASH_*`), verbatim -----

    /// An arm at +X swings about +Z. The post stands at +Y.
    fn swing(hi: &str) -> String {
        format!(
            "t = shape {{
  param swing: angle in 0..{hi} = 0
  let hip: Frame = pivot((0, 0, 0.3), about:(0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm  = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a = swing
  animate swing loop
}}"
        )
    }

    const SLIDER: &str = "t = shape {
  param run: ratio in 0..1 = 0
  part rail = cube((1.2, 0.14, 0.1)) |> move((0, 0, 0.05))
  part car = cube((0.16, 0.14, 0.08)) |> move((-0.5, 0, 0.14))
  joint ride = slide car to:segment((-0.5, 0, 0.14), (0.5, 0, 0.14)) -> s = run
  animate run loop
}";

    const PIN: &str = "t = shape {
  param turn: angle in 0..tau = 0
  let axle: Frame = pivot((0, 0, 0.1), about: (0, 0, 1))
  part knuckle = cube((0.2, 0.2, 0.2)) |> move((0, 0, 0.1))
  part pin = cyl(0.05, 0.3) |> move((0, 0, 0.05))
  joint spin = hinge pin to:axle.normal -> a = turn
  animate turn loop
}";

    const LADDER: &str = "t = shape {
  let hip: Frame = pivot((0, 0, 0.3), about: (0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a: angle in 0..pi rest: 0
  animate a over 0..0.6 pingpong
}";

    #[test]
    fn an_arm_that_sweeps_through_the_post_fires() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            let r = run(&swing("pi"), tier, true);
            assert_eq!(pairs(&r), [("arm", "post")], "{tier:?}");
            assert_eq!(reasons(&r), [], "{tier:?}");
            // The post is 0.1 thick, so no point is deeper than half of that.
            assert!((0.04..=0.05).contains(&r.clashes[0].depth), "{:?}", r.clashes);
            assert_eq!(r.clashes[0].rest, 0.0);
        }
    }

    #[test]
    fn a_domain_bounded_to_the_clear_range_is_silent() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(&swing("0.7"), tier, true)), [], "{tier:?}");
        }
    }

    #[test]
    fn a_flush_slider_on_its_rail_is_silent() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(SLIDER, tier, true)), [], "{tier:?}");
        }
    }

    #[test]
    fn a_pin_that_spins_inside_its_knuckle_is_silent() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(PIN, tier, true)), [], "{tier:?}");
        }
    }

    /// The case that tells the two tiers apart: the DOMAIN reaches the post and
    /// the declared animation does not. The channel names the DOF, not the joint.
    #[test]
    fn the_domain_reaches_what_the_animation_does_not() {
        assert_eq!(pairs(&run(LADDER, Tier::Animation, true)), []);
        assert_eq!(pairs(&run(LADDER, Tier::Mechanism, true)), [("arm", "post")]);
    }

    // ---- the ruled baseline: only motion that CREATES penetration ----------

    /// `SLIDER` with the car `sink` deep in the rail, and a stop block on the
    /// rail's far end whose top is `stop` over the rail's top.
    fn seated(sink: f64, stop: f64) -> String {
        format!(
            "t = shape {{
  param run: ratio in 0..1 = 0
  let bar: Solid = cube((1.4, 0.14, 0.1)) |> move((0, 0, 0.05))
  let end: Solid = cube((0.4, 0.14, {h})) |> move((0.6, 0, {z}))
  part rail = bar \u{222a} end
  part car = cube((0.16, 0.14, 0.08)) |> move((-0.5, 0, {c}))
  joint ride = slide car to:segment((-0.5, 0, 0.14), (0.5, 0, 0.14)) -> s = run
  animate run loop
}}",
            h = stop + 0.1,
            z = 0.5 * (stop + 0.1),
            c = 0.14 - sink
        )
    }

    /// TODO's ruling, "a correct model reaches zero": a correctly seated
    /// travelling carriage keeps one depth over its travel and stays silent.
    /// The reference is silent too, because it drops the pair.
    #[test]
    fn a_seated_carriage_that_travels_is_silent() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(&seated(0.01, 0.0), tier, true)), [], "{tier:?}");
        }
    }

    /// The same seat, driven into the stop. The reference drops the pair for its
    /// rest depth and never sees this.
    #[test]
    fn a_seated_carriage_that_hits_a_stop_fires() {
        let r = run(&seated(0.01, 0.06), Tier::Animation, true);
        assert_eq!(pairs(&r), [("car", "rail")]);
        let c = &r.clashes[0];
        assert!((c.rest - 0.01).abs() < 1e-6 && c.depth > 0.03, "{c:?}");
        assert!(r.advisories.iter().any(|a| a.msg.contains("against ~0.010 at rest")));
    }

    /// `mining_crawler`'s bogie: a round wheel that turns on its own axle, sunk
    /// in the beam. The solids hold still and the mesh does not, so `pen` moves.
    #[test]
    fn a_round_wheel_that_turns_in_its_beam_is_silent() {
        let src = "t = shape {
  param roll: angle in 0..tau = 0
  part beam = cube((0.9, 0.08, 0.1))
  part wheel = cyl(0.1, 0.06) |> rotx(pi / 2) |> move((0.3, 0.05, -0.04))
  joint turn = hinge wheel to:segment((0.3, 0, -0.04), (0.3, 1, -0.04)) -> a = roll
  animate roll loop
}";
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(src, tier, true)), [], "{tier:?}");
        }
    }

    // ---- what the sweep did not measure ------------------------------------

    /// The count is a parameter: the verdict of a clash that lasts for a good
    /// part of the loop does not depend on it. The post is four times as wide as
    /// the fixture's, because 5 samples step over the narrow one.
    #[test]
    fn the_verdict_holds_at_any_sample_count() {
        let wide = |hi: &str| swing(hi).replace("cube((0.1, 0.1, 0.6))", "cube((0.4, 0.1, 0.6))");
        for path in [5, 7, 12, 13, 31, 64] {
            let opts = Options {
                clash_samples: ClashSamples { path, domain: 16 },
                ..Default::default()
            };
            let r = run_with(&wide("pi"), Tier::Animation, true, opts);
            assert_eq!(pairs(&r), [("arm", "post")], "{path}");
            let r = run_with(&wide("0.7"), Tier::Animation, true, opts);
            assert_eq!(pairs(&r), [], "{path}");
        }
    }

    #[test]
    fn the_ceiling_refuses_a_pair_and_names_it() {
        let opts = Options { clash_ceiling: Some(1), ..Default::default() };
        let r = run_with(&swing("pi"), Tier::Animation, true, opts);
        assert_eq!(pairs(&r), []);
        let row = &r.not_run[0];
        assert_eq!((row.code.as_str(), row.reason), ("B-CLASH", Reason::Budget));
        assert_eq!(row.pairs, [["arm".to_string(), "post".to_string()]]);
        assert!(row.line().contains("NOT FULLY MEASURED (budget)"));
    }

    /// Two channels, one of 12 cycles in the shared loop: 12 samples read it at
    /// one phase, so the arm holds still and the clash is not seen. The review
    /// says so, and names a count that sees it.
    #[test]
    fn an_aliased_channel_is_announced() {
        let src = "t = shape {
  param swing: angle in 0..pi = 0
  param slow: angle in 0..tau = 0
  let hip: Frame = pivot((0, 0, 0.3), about:(0, 0, 1))
  let far: Frame = pivot((3, 0, 0), about:(0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm  = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  part dial = cube((0.1, 0.1, 0.1)) |> move((3, 0, 0))
  joint sweep = hinge arm to:hip.normal -> a = swing
  joint turn = hinge dial to:far.normal -> b = slow
  animate swing loop period: 1
  animate slow loop period: 12
}";
        let r = run(src, Tier::Animation, true);
        assert_eq!(pairs(&r), []);
        assert_eq!(reasons(&r), [Reason::Sampling]);
        assert!(r.not_run[0].msg.contains("13 samples"), "{}", r.not_run[0].msg);
        let opts = Options {
            clash_samples: ClashSamples { path: 13, domain: 16 },
            ..Default::default()
        };
        let r = run_with(src, Tier::Animation, true, opts);
        assert_eq!((pairs(&r), reasons(&r)), (vec![("arm", "post")], vec![]));
    }

    #[test]
    fn a_joint_with_no_domain_is_announced_at_the_mechanism_tier() {
        let src = swing("pi").replace(" in 0..pi", "");
        assert_eq!(reasons(&run(&src, Tier::Mechanism, true)), [Reason::NoDomain]);
        assert_eq!(reasons(&run(&src, Tier::Animation, true)), []);
    }

    #[test]
    fn a_review_without_the_source_says_so() {
        assert_eq!(reasons(&run(&swing("pi"), Tier::Animation, false)), [Reason::NoSource]);
        assert_eq!(reasons(&run(&swing("pi"), Tier::Standard, false)), []);
    }

    /// The only channel belongs to an instanced sub-shape. The reference returns
    /// before it looks there (`station_clock`).
    #[test]
    fn a_channel_of_an_instanced_shape_is_swept() {
        let src = "arm_unit = shape {
  let hip: Frame = pivot((0, 0, 0.3), about:(0, 0, 1))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a: angle in 0..pi rest: 0
  animate a loop
}
t = shape {
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part unit = arm_unit()
}";
        let r = run(src, Tier::Animation, true);
        assert_eq!(pairs(&r), [("post", "unit__arm")]);
    }

    // ---- the parts of the measure ------------------------------------------

    fn boxed(lo: Vec3, hi: Vec3) -> Island {
        let at = |i: usize| -> Vec3 {
            std::array::from_fn(|d| if i >> d & 1 == 0 { lo[d] } else { hi[d] })
        };
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let mesh = Mesh {
            pos: (0..8).map(at).collect(),
            tris: quads
                .iter()
                .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
                .map(|t: [u32; 3]| t)
                .collect(),
            ..Default::default()
        };
        assert_eq!(islands_of(&mesh, 0).len(), 1);
        solid_of(&mesh)
    }

    /// A bar through a slab: the deepest shared point lies on the slab's middle
    /// plane, where no vertex and no chord midpoint has to be.
    #[test]
    fn the_rest_depth_is_the_supremum() {
        let slab = boxed([-1.0, -1.0, 0.0], [1.0, 1.0, 0.2]);
        let bar = boxed([-0.3, -0.4, -1.0], [0.31, 0.45, 1.7]);
        let d = rest_depth(&bar, &slab, 0.0, 1.0, 1e-6);
        assert_eq!(d, 0.0, "no point reaches 1.0, and the search says so at once");
        // The bar's own faces are farther: 0.305 to the nearest wall, inside the
        // slab as well.
        let d = rest_depth(&bar, &slab, 0.0, 0.3049, 1e-6);
        assert!((0.3049..=0.305 + 1e-12).contains(&d), "{d}");
        let apart = boxed([5.0, 0.0, 0.0], [6.0, 1.0, 1.0]);
        assert_eq!(rest_depth(&apart, &slab, 0.0, 0.1, 1e-6), 0.0);
    }

    #[test]
    fn the_winding_number_decides_inside() {
        let b = boxed([0.0; 3], [1.0, 2.0, 3.0]);
        assert!(winds(&b, [0.5, 1.0, 1.5]) && winds(&b, [1e-6, 1.0, 1.5]));
        assert!(!winds(&b, [-1e-6, 1.0, 1.5]) && !winds(&b, [0.5, 1.0, 9.0]));
    }

    /// The moved tree answers like a tree built at the new place.
    #[test]
    fn a_moved_part_measures_like_a_rebuilt_one() {
        let b = boxed([-0.3, -0.2, -0.1], [0.4, 0.5, 0.6]);
        let m = Mat4::translate([0.3, -0.1, 0.2]).matmul(&Mat4::axis_angle([1.0, 2.0, 0.5], 0.8));
        let am = moved(&b, &m);
        let fresh = Bvh::build(&am.verts, &am.tris).expect("triangles");
        for p in [[0.0, 0.0, 0.0], [1.0, 0.2, -0.4], [0.3, -0.1, 0.2]] {
            let a = am.bvh.as_ref().unwrap().depth_beyond(&am, p, -1.0);
            assert_eq!(a, fresh.depth_beyond(&am, p, -1.0));
        }
    }
}
