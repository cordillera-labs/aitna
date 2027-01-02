//! `W-CLASH`: parts that pass THROUGH each other when the joints move. The port
//! of `render.py::clash_advisories`.
//!
//! # The contract
//!
//! ```text
//! P        = the pose plan: a list of joint DOF assignments           [`plan`]
//! rel(s)   = W_b(s)⁻¹ · W_a(s)   the map from part a's frame to part b's
//! D(s)     = max( pen(rel(s)·A, B), pen(B, rel(s)·A) )      [`overlap_depth`]
//! rest     = the TRUE depth of the rest pose                [`rest_depth`]
//! W-CLASH  ⟺  max over s in P of D(s)  −  rest  >  eps
//! ```
//!
//! `W(s)` is `rigmath::part_worlds` at the DOFs of pose `s`, `A` and `B` are the
//! two LOCAL meshes, and `pen` is the measure of `W-OVERLAP`: exact, order-free
//! and zero on contact.
//!
//! ## A size moves the meshes too
//!
//! A param can feed the geometry AND a joint: `s = turn * reach`, with a wall at
//! `reach`. So each pose reads its OWN model: the parts and the rig of the compile
//! at its driver values ([`Plan::sizes`]). A part is realized once for each shape
//! that the models give it, so a pose that changes the DOFs alone builds nothing.
//!
//! The baseline is a depth in the same model. In the domain box it is the pose with
//! the sizes held and the other drivers at rest: `turn = 0` at the `reach` of the
//! pose. A pair that only a size moves has no such rest, and a declared animation
//! is a motion whatever it rebuilds. There the baseline has the new meshes at the
//! DOFs of the review. So the motion of a stroke that also stretches a hose is
//! measured and never excused as a size.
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
//! ## The rest pose is a pose too
//!
//! `W-OVERLAP` leaves out a part that a joint carries (DECISIONS, "`W-OVERLAP` asks
//! UNRELATED pairs only"): its seat can prescribe an overlap. But a joint whose `rest:` is
//! not 0 has MOVED the part from where it is drawn, and the penetration that this creates
//! is no seat (AF-423). So the plan starts with the rest pose, and its baseline is the
//! parts as drawn: each DOF at 0. It does not need an animation.
//!
//! Its depth is the TRUE one, by the search of [`rest_depth`], and not the points of `pen`. Two
//! links that share a base bend into each other at a corner, and no corner and no midpoint of an
//! edge lies at the deepest point (AF-486). A pose in motion keeps `pen`: many poses pass the
//! deepest one, and the search costs too much for each.
//!
//! One case is silent: the poses move the pair, and no pose changes the overlap ([`kept`]).
//! A wheel that a `rest:` presses into the road and that then turns has no fault to see.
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
//!    ends with the others at rest. Then each two axes take their four combinations of
//!    ends ([`rigmath::end_rows`]), and [`ClashSamples::domain`] points of
//!    [`rigmath::spread`] fill the box. An axis of a `count` or an `index` takes the
//!    nearest whole number.
//!
//! 3. `mechanism` only, for each pair with no clash in the poses of 1 and 2: the search of
//!    [`seek`] in the same box. The Python reference does not have it.
//!
//! THE COUNTS ARE PARAMETERS OF THE CONTRACT. Both kernels must give the same
//! verdict at ANY count, so a new default is a tuning choice.
//!
//! `n` is the least count, from [`ClashSamples::path`] up, that shares no factor
//! with the cycle count of any channel ([`rigmath::fair_count`]). A channel that
//! runs `c` cycles in the shared loop is read at `n / gcd(n, c)` phases, so a
//! shared factor hides a part of its motion. `harbor_crane` runs one channel 12
//! times: 12 samples hold it still, and 13 samples read 13 phases of it.
//!
//! TIME IS SAMPLED. A thin part can pass through another between two samples
//! (DEFERRED, "Continuous-time animation interference").
//!
//! ## The threshold
//!
//! `animation` grants the game allowance, 2 % of the smaller part's diagonal.
//! `mechanism` grants the surface tolerance of `W-OVERLAP`. Both are the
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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::anim::{self, Bucket, Channel};
use crate::ir::{AssetIR, JointNode};
use crate::mat4::{Mat4, Vec3};
use crate::realize::Mesh;
use crate::rigmath;
use crate::tape;

mod seek;

use self::seek::{Seeker, Space};
use super::coverage::{Motion, NotRun, Reason};
use super::{
    aabb, cross, dist, dot, inside, nearest_on_triangle, obj_name, overlap_depth, seg_crosses_tri, solid_of, sub,
    tri_of, Advisory, Bvh, BvhNode, Island, Tier,
};

/// How many poses the sweep reads. See the module note: the counts are
/// parameters of the contract, and these defaults are the reference's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClashSamples {
    /// The least number of samples of the declared animation over one shared
    /// loop. At least 2: one pose holds no motion.
    pub path: usize,
    /// Samples inside the box of the DOF domains (`mechanism` only). A clash that fills the
    /// share `s` of the box needs about `1 / s` of them.
    pub domain: usize,
    /// The most work for the search of one pair ([`seek`]), in contact triangles. 0 is no search:
    /// the reference has none, so a comparison of the two kernels asks for 0.
    pub search: u64,
}

impl Default for ClashSamples {
    fn default() -> Self {
        ClashSamples { path: 12, domain: 64, search: 10_000 }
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
    /// The params and the joints that the pose sets.
    pub values: Vec<(String, f64)>,
    /// `at` is the rest pose, and `rest` is the penetration of the parts as drawn.
    pub still: bool,
    /// The part that holds the other one fully at rest, when the other one comes out through
    /// its surface ([`escape`]).
    pub out_of: Option<String>,
}

/// One pose of the plan: the DOF of every joint, and the author's words for it.
struct Pose {
    dofs: HashMap<String, f64>,
    label: String,
    /// The params and the joints that the pose sets.
    values: Vec<(String, f64)>,
    /// The model of this pose: an index of [`Plan::sizes`] plus one, or 0 for the
    /// model of the review.
    size: usize,
    /// The DOFs of the same model at rest. The first one whose relative map
    /// differs from the pose is the baseline of a pair.
    rest: Vec<HashMap<String, f64>>,
    /// The rest pose itself, against the parts as drawn ([`drawn`]).
    still: bool,
    /// The number of the space that the pose lies in: an index of [`Plan::spaces`], and 0 in
    /// [`Plan::reach`].
    space: Option<usize>,
}

/// The DOF of each joint with the parts AS DRAWN: 0, and for a `travel` joint its rest,
/// because its part has no other place than the one on the rail.
fn drawn(ir: &AssetIR) -> HashMap<String, f64> {
    let at = |j: &JointNode| if j.kind == "travel" { j.rest } else { 0.0 };
    ir.joints.iter().map(|j| (j.id.clone(), at(j))).collect()
}

/// The values of the params that build the parts again, over all samples of the box: a mesh
/// costs far more than a pose.
const MODELS: usize = 16;

/// What gives the DOFs of a pose with no compile.
#[derive(Default)]
struct Drive {
    /// The DOFs as a function of the drivers. A plan with drivers and no function has no spaces.
    dofs: Option<Dofs>,
    /// The value of each driver at rest, and the DOF of each joint.
    drivers: BTreeMap<String, f64>,
    rest: HashMap<String, f64>,
}

/// The poses, and the models that a param of the sweep builds in another shape.
#[derive(Default)]
pub(super) struct Plan {
    poses: Vec<Pose>,
    /// The poses of the box of ALL axes, for a shape with `rangeset`. Nobody promised them
    /// ([`reach_advisories`]).
    reach: Vec<Pose>,
    sizes: Vec<AssetIR>,
    /// The params of the sweep that build the parts again.
    sized: BTreeSet<String>,
    /// The poses that move two or more axes of the box together.
    pub(super) mixed: usize,
    /// What [`seek`] searches for `W-CLASH`, and for `I-REACH`.
    spaces: Vec<Space>,
    reach_space: Vec<Space>,
    drive: Drive,
    /// [`ClashSamples::search`].
    search: u64,
}

impl Plan {
    /// The poses that keep the meshes of the review, each with its label.
    pub(super) fn same_meshes(&self) -> impl Iterator<Item = (&HashMap<String, f64>, &str)> {
        self.poses.iter().filter(|p| p.size == 0 && !p.still).map(|p| (&p.dofs, p.label.as_str()))
    }
}

// ----------------------------------------------------------- the pose plan --

/// The joint that the channel `c` names directly: `resolve_channels` says which one.
fn keyed_joint(c: &Channel) -> Option<&str> {
    c.targets.first().filter(|_| c.bucket == Bucket::JointKeyed).map(String::as_str)
}

/// The channels that move a joint, by name.
fn movers(channels: &[Channel]) -> Vec<&Channel> {
    let moves = |c: &&Channel| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled);
    let mut out: Vec<&Channel> = channels.iter().filter(moves).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// One axis of the DOF domain box.
struct Axis {
    lo: f64,
    hi: f64,
    /// A driver param. Else the axis is a joint's own DOF.
    driver: bool,
    /// A param of kind `count` or `index`, which has no value between two whole numbers.
    whole: bool,
}

impl Axis {
    /// The value at the share `u` of the interval.
    fn at(&self, u: f64) -> f64 {
        let v = self.lo + (self.hi - self.lo) * u;
        if self.whole { (v + 0.5).floor() } else { v }
    }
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
                out.insert(d.clone(), Axis { lo, hi, driver: true, whole: whole_param(p) });
            }
        }
    }
    for j in ir.joints.iter().filter(|j| j.drivers.is_empty()) {
        if let Some([lo, hi]) = j.domain.as_deref() {
            out.insert(j.id.clone(), Axis { lo: *lo, hi: *hi, driver: false, whole: false });
        }
    }
    out
}

/// The DOF of every joint, as the program gives it.
fn rests(ir: &AssetIR) -> HashMap<String, f64> {
    ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect()
}

/// The value at rest of an axis: a joint, or a param at its bound value or its default.
fn rest_of(ir: &AssetIR, name: &str) -> f64 {
    match ir.joints.iter().find(|j| j.id == name) {
        Some(j) => j.rest,
        None => match ir.param_values.get(name) {
            Some(v) => v.f(),
            None => ir.params[name]["default"].as_f64().unwrap_or(0.0),
        },
    }
}

/// Do the two compiles of one program differ in the DOF values alone? A `travel`
/// joint keeps the point of its DOF in `pivot`, and its rail is `path_pieces`.
fn same_model(a: &AssetIR, b: &AssetIR) -> bool {
    a.parts.len() == b.parts.len()
        && a.joints.len() == b.joints.len()
        && a.joints.iter().zip(&b.joints).all(|(x, y)| {
            x.id == y.id
                && x.kind == y.kind
                && x.parent == y.parent
                && x.path_pieces == y.path_pieces
                && x.rail_turn == y.rail_turn
                && (x.path_pieces.is_some() || (x.pivot == y.pivot && x.axis == y.axis))
        })
        && a.parts.iter().zip(&b.parts).all(|(x, y)| x.id == y.id && x.owner == y.owner && x.geo == y.geo)
}

/// The DOF of every joint, and the model as [`Pose::size`] counts it.
type Modelled = (HashMap<String, f64>, usize);

/// The key of [`Planner::known`].
fn key_of(drivers: &[(&str, f64)]) -> Vec<(String, u64)> {
    drivers.iter().map(|(d, v)| (d.to_string(), v.to_bits())).collect()
}

/// Builds the plan. A driver param re-enters the compile, which is how a nested or
/// imported coupled DOF resolves in its own scope. All drivers of one pose bind
/// together, because one joint can read two of them.
struct Planner<'a> {
    ir: &'a AssetIR,
    motion: &'a Motion<'a>,
    plan: Plan,
    /// The answers of [`Planner::model`], by the bits of the values: a wave has each value
    /// two times in a loop.
    known: HashMap<Vec<(String, u64)>, Modelled>,
    /// The space of the next pose ([`Pose::space`]).
    space: Option<usize>,
}

/// The DOF of every joint as a function of the driver params, from ONE compile
/// ([`tape::trace_all`]). A pose that builds no other parts then costs no compile.
struct Dofs {
    params: Vec<String>,
    program: tape::Program,
    /// The joint of each output of `program`.
    joints: Vec<String>,
    /// The joints that no param moves.
    fixed: HashMap<String, f64>,
}

impl Dofs {
    /// Trace the program at the values `start` of the drivers. They are points inside the ranges,
    /// so a joint that stands still does not have the value of a param by accident.
    fn trace(motion: &Motion<'_>, start: &[(&str, f64)]) -> Option<Dofs> {
        if start.is_empty() || start.len() > tape::MAX_PARAMS {
            return None;
        }
        let start: Vec<(String, f64)> = start.iter().map(|(n, v)| (n.to_string(), *v)).collect();
        let names = start.iter().map(|p| p.0.as_str());
        let compile = |nums: Vec<crate::exactnum::Num>| motion.compile_exact(names.zip(nums));
        let (traced, tape) = tape::trace_all(&start, compile);
        let (mut joints, mut nodes, mut fixed) = (Vec::new(), Vec::new(), HashMap::new());
        for j in &traced.ok()?.joints {
            match tape.node_of(j.rest) {
                Some(n) => {
                    joints.push(j.id.clone());
                    nodes.push(n);
                }
                None => {
                    fixed.insert(j.id.clone(), j.rest);
                }
            }
        }
        let program = tape.program(&nodes);
        Some(Dofs { params: start.into_iter().map(|p| p.0).collect(), program, joints, fixed })
    }

    fn at(&self, drivers: &[(&str, f64)]) -> Option<HashMap<String, f64>> {
        let point: Option<Vec<f64>> =
            self.params.iter().map(|p| drivers.iter().find(|(d, _)| d == p).map(|d| d.1)).collect();
        let mut out = self.fixed.clone();
        out.extend(self.joints.iter().cloned().zip(self.program.eval(&point?)?));
        Some(out)
    }

    /// Does it give the DOFs of each compile in `known` that has a value for each param? A trace
    /// can lose a param that some code reads as a plain number, and those compiles have no trace.
    fn holds(&self, known: &HashMap<Vec<(String, u64)>, Modelled>) -> bool {
        known.iter().filter(|(key, _)| key.len() == self.params.len()).all(|(key, (dofs, _))| {
            let at: Vec<_> = key.iter().map(|(n, b)| (n.as_str(), f64::from_bits(*b))).collect();
            // a guard that fails says that the function does not hold there, and that is no error
            self.at(&at).is_none_or(|got| dofs.iter().all(|(j, v)| got.get(j).is_some_and(|g| tape::near(*g, *v))))
        })
    }
}

impl Planner<'_> {
    /// The compile at `drivers`, and its model.
    fn model(&mut self, drivers: &[(&str, f64)]) -> Result<Modelled, String> {
        if drivers.is_empty() {
            return Ok((rests(self.ir), 0));
        }
        let key = key_of(drivers);
        if let Some(known) = self.known.get(&key) {
            return Ok(known.clone());
        }
        let ir = self.motion.compile(drivers)?;
        let dofs = rests(&ir);
        let known = std::iter::once(self.ir).chain(&self.plan.sizes).position(|m| same_model(m, &ir));
        let size = known.unwrap_or_else(|| {
            self.plan.sizes.push(ir);
            self.plan.sizes.len()
        });
        self.known.insert(key, (dofs.clone(), size));
        Ok((dofs, size))
    }

    /// Add one pose. `sizes` holds the drivers that build another model.
    fn pose(
        &mut self,
        drivers: &[(&str, f64)],
        joints: &[(&str, f64)],
        label: String,
        sizes: &HashSet<&str>,
    ) -> Result<(), String> {
        let (mut dofs, size) = self.model(drivers)?;
        for (j, v) in joints {
            dofs.insert(j.to_string(), *v);
        }
        let mut rest = Vec::new();
        if size > 0 && !sizes.is_empty() {
            let held: Vec<_> = drivers.iter().filter(|(d, _)| sizes.contains(d)).copied().collect();
            rest.push(self.model(&held)?.0);
        }
        rest.push(rests(self.ir));
        let values = drivers.iter().chain(joints).map(|(n, v)| (n.to_string(), *v)).collect();
        self.plan.poses.push(Pose { dofs, label, values, size, rest, still: false, space: self.space });
        Ok(())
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
) -> Result<Plan, String> {
    let plan = Plan { drive: Drive { rest: rests(ir), ..Drive::default() }, search: samples.search, ..Plan::default() };
    let mut out = Planner { ir, motion, plan, known: HashMap::new(), space: None };

    let (now, was) = (rests(ir), drawn(ir));
    if now != was {
        out.plan.poses.push(Pose {
            dofs: now,
            label: "the rest pose".into(),
            values: Vec::new(),
            size: 0,
            rest: vec![was],
            still: true,
            space: None,
        });
    }

    for show in anim::shows(movers(channels)) {
        if show.lines.is_empty() {
            continue;
        }
        let joints_of: Vec<Option<&str>> = show.lines.iter().map(|l| keyed_joint(l.channel)).collect();
        let n = rigmath::fair_count(samples.path * show.steps(), show.lines.iter().map(|l| l.laps()));
        for i in 0..n + usize::from(show.ends) {
            let (mut drivers, mut joints, mut label) = (Vec::new(), Vec::new(), Vec::new());
            for (l, joint) in show.lines.iter().zip(&joints_of) {
                let (name, v) = (l.channel.name.as_str(), l.at(i as f64 / n as f64));
                match joint {
                    Some(j) => joints.push((*j, v)),
                    None => drivers.push((name, v)),
                }
                label.push(format!("{name}≈{v:.2}"));
            }
            let mut label = label.join(", ");
            if let Some(clip) = &show.clip {
                label += &format!(" in the clip `{clip}`");
            }
            out.pose(&drivers, &joints, label, &HashSet::new())?;
        }
    }
    if tier < Tier::Mechanism {
        return Ok(out.plan);
    }

    /// A place in a range that is no end, no middle and no simple fraction of it.
    const INSIDE: f64 = 0.6180339887498949;
    let axes = domain_box(ir);
    let promised = std::mem::take(&mut out.plan.poses);
    let mut sizes: HashSet<&str> = HashSet::new();
    out.space = Some(0);
    for (name, a) in &axes {
        for v in [a.lo, a.hi] {
            let at = [(name.as_str(), v)];
            let (d, j): (&[_], &[_]) = if a.driver { (&at, &[]) } else { (&[], &at) };
            out.pose(d, j, format!("{name}={v:.2}"), &HashSet::new())?;
            if out.plan.poses.last().is_some_and(|p| p.size > 0) {
                sizes.insert(name);
            }
        }
    }
    // A periodic size has the model of the rest at both ends.
    for (name, a) in axes.iter().filter(|(_, a)| a.driver) {
        if !sizes.contains(name.as_str())
            && !same_model(ir, &motion.compile(&[(name, a.at(INSIDE))])?)
        {
            sizes.insert(name);
        }
    }
    let names: Vec<&str> = axes.keys().map(String::as_str).collect();
    let rows = mixed(&names, &sizes, samples.domain);
    out.plan.mixed = if axes.len() < 2 { 0 } else { rows.len() };
    // The poses with a compile prove the functions of the DOFs: the ends, and the first MODELS
    // points. After them only a pose where no function holds costs a compile.
    let compiled = rigmath::end_rows(axes.len()).len() + MODELS;
    let (mut quick, mut first): (Option<Dofs>, Vec<(&str, f64)>) = (None, Vec::new());
    let mut size_of: Vec<usize> = Vec::new();
    for (i, (n, u)) in rows.into_iter().enumerate() {
        let (mut drivers, mut joints, mut label) = (Vec::new(), Vec::new(), Vec::new());
        for ((name, a), u) in axes.iter().zip(u) {
            let v = a.at(u);
            if a.driver { &mut drivers } else { &mut joints }.push((name.as_str(), v));
            label.push(format!("{name}{n}{v:.2}"));
        }
        if i + MODELS == compiled {
            first = drivers.clone();
        }
        if i == compiled {
            quick = Dofs::trace(motion, &first).filter(|q| q.holds(&out.known));
        }
        if let Some(dofs) = quick.as_ref().and_then(|q| q.at(&drivers)) {
            // the sizes have the values of the point MODELS before, so the model is the same
            out.known.insert(key_of(&drivers), (dofs, size_of[i - MODELS]));
        }
        out.pose(&drivers, &joints, label.join(", "), &sizes)?;
        size_of.push(out.plan.poses.last().map_or(0, |p| p.size));
    }
    // The search holds the sizes at rest, so it has a trace of its own: one that starts at other sizes
    // can lose how a joint follows them.
    let drivers: Vec<(&str, &Axis)> = axes
        .iter()
        .filter(|(n, a)| a.driver && !sizes.contains(n.as_str()))
        .map(|(n, a)| (n.as_str(), a))
        .collect();
    let mut known = samples.search > 0;
    if known && !drivers.is_empty() {
        let rest: Vec<(&str, f64)> = drivers.iter().map(|(n, _)| (*n, rest_of(ir, n))).collect();
        let start: Vec<(&str, f64)> = drivers.iter().map(|(n, a)| (*n, a.at(INSIDE))).collect();
        let traced = Dofs::trace(motion, &start).filter(|f| {
            let same = |at: &[(&str, f64)], dofs: &HashMap<String, f64>| {
                f.at(at).is_none_or(|got| dofs.iter().all(|(j, v)| got.get(j).is_some_and(|g| tape::near(*g, *v))))
            };
            // the compiles with one driver at an end are there already
            let end = |k: usize, v: f64| {
                let mut at = rest.clone();
                at[k].1 = v;
                out.known.get(&key_of(&at[k..=k])).is_none_or(|(dofs, _)| same(&at, dofs))
            };
            same(&rest, &rests(ir)) && drivers.iter().enumerate().all(|(k, (_, a))| end(k, a.lo) && end(k, a.hi))
        });
        known = traced.is_some();
        out.plan.drive.drivers = rest.iter().map(|(n, v)| (n.to_string(), *v)).collect();
        out.plan.drive.dofs = traced;
    }
    let space = known.then(|| {
        let axis = |(n, a): (&String, &Axis)| {
            let rest = rest_of(ir, n);
            let ends = if sizes.contains(n.as_str()) { [rest; 2] } else { [a.lo, a.hi] };
            (n.clone(), Axis { lo: ends[0], hi: ends[1], ..*a }, rest)
        };
        Space { axes: axes.iter().map(axis).collect(), within: String::new() }
    });
    let all = std::mem::replace(&mut out.plan.poses, promised);
    if ir.rangesets.is_empty() {
        out.plan.poses.extend(all);
        out.plan.spaces.extend(space);
    } else {
        out.plan.reach = all;
        out.plan.reach_space.extend(space);
        out.promised(&axes, samples, &mut sizes, known)?;
    }
    out.plan.sized = sizes.iter().map(|s| s.to_string()).collect();
    Ok(out.plan)
}

/// The rows of shares that move the axes `names` together: each two of them at their four
/// combinations of ends (`=`), and `inside` points of the box (`≈`).
fn mixed(names: &[&str], sizes: &HashSet<&str>, inside: usize) -> Vec<(&'static str, Vec<f64>)> {
    let ends = rigmath::end_rows(names.len()).into_iter().map(|r| ("=", r.into_iter().map(f64::from).collect()));
    let inside = (0..if names.is_empty() { 0 } else { inside }).map(|i| {
        let mut u = rigmath::spread(i, names.len());
        // a size builds the parts again, so it goes round the first MODELS values
        for ((u, name), held) in u.iter_mut().zip(names).zip(rigmath::spread(i % MODELS, names.len())) {
            if sizes.contains(name) {
                *u = held;
            }
        }
        ("≈", u)
    });
    ends.chain(inside).collect()
}

impl<'a> Planner<'a> {
    /// The poses that the `rangeset` of the shape promise: the box of each set, and each axis in no set
    /// alone, over its range. The axes that a set does not name are at rest.
    fn promised(
        &mut self,
        axes: &'a BTreeMap<String, Axis>,
        samples: ClashSamples,
        sizes: &mut HashSet<&'a str>,
        known: bool,
    ) -> Result<(), String> {
        const INSIDE: f64 = 0.6180339887498949;
        let ir = self.ir;
        let named: HashSet<&str> = ir.rangesets.iter().flat_map(|s| &s.axes).map(|a| a.name.as_str()).collect();
        self.space = None;
        for (name, a) in axes.iter().filter(|(n, _)| !named.contains(n.as_str())) {
            for i in 0..=samples.path {
                let v = a.at(i as f64 / samples.path as f64);
                let at = [(name.as_str(), v)];
                let (d, j): (&[_], &[_]) = if a.driver { (&at, &[]) } else { (&[], &at) };
                self.pose(d, j, format!("{name}={v:.2}"), sizes)?;
            }
        }
        for set in &ir.rangesets {
            // (name, the axis, its value while the others move)
            let mut own: Vec<(&str, Axis, f64)> = Vec::new();
            for a in &set.axes {
                let rest = rest_of(ir, &a.name);
                let driver = ir.joints.iter().all(|j| j.id != a.name);
                let whole = driver && whole_param(&ir.params[&a.name]);
                let [lo, hi] = a.range.unwrap_or([a.at.unwrap_or(rest); 2]);
                let axis = Axis { lo, hi, driver, whole };
                let hold = rest.max(lo.min(hi)).min(lo.max(hi));
                // a param that drives no joint can build another model too
                if driver && !axes.contains_key(&a.name) && !sizes.contains(a.name.as_str()) {
                    for v in [axis.at(INSIDE), hold] {
                        if !same_model(ir, &self.motion.compile(&[(&a.name, v)])?) {
                            sizes.insert(&a.name);
                        }
                    }
                }
                own.push((&a.name, axis, hold));
            }
            self.space = Some(self.plan.spaces.len());
            let within = format!(" in `rangeset {}`", set.name);
            let moving: Vec<usize> = (0..own.len()).filter(|&k| own[k].1.lo != own[k].1.hi).collect();
            let hold: Vec<f64> = own.iter().map(|o| o.2).collect();
            let mut at = vec![];
            for &k in &moving {
                for v in [own[k].1.lo, own[k].1.hi] {
                    let mut pose = hold.clone();
                    pose[k] = v;
                    at.push(pose);
                }
            }
            if moving.is_empty() {
                at.push(hold.clone());
            } else {
                let names: Vec<&str> = moving.iter().map(|&k| own[k].0).collect();
                for (_, u) in mixed(&names, sizes, samples.domain) {
                    let mut pose = hold.clone();
                    for (u, &k) in u.into_iter().zip(&moving) {
                        pose[k] = own[k].1.at(u);
                    }
                    at.push(pose);
                }
            }
            for pose in at {
                let (mut drivers, mut joints, mut label) = (Vec::new(), Vec::new(), Vec::new());
                for ((name, axis, _), v) in own.iter().zip(pose) {
                    if axis.driver { &mut drivers } else { &mut joints }.push((*name, v));
                    label.push(format!("{name}≈{v:.2}"));
                }
                self.pose(&drivers, &joints, label.join(", ") + &within, sizes)?;
            }
            // a set that holds a size at another value has other parts, and no search
            let searched = known && own.iter().all(|(n, _, hold)| !sizes.contains(n) || *hold == rest_of(ir, n));
            let space = own.into_iter().filter(|_| searched).map(|(n, a, hold)| match sizes.contains(n) {
                true => (n.to_string(), Axis { lo: hold, hi: hold, ..a }, hold),
                false => (n.to_string(), a, hold),
            });
            self.plan.spaces.push(Space { axes: space.collect(), within });
        }
        Ok(())
    }
}

/// A param of kind `count` or `index`.
fn whole_param(p: &serde_json::Value) -> bool {
    let kind = p.get("kind").and_then(|k| k.as_str()).unwrap_or_default();
    ["count", "index"].iter().any(|k| kind.eq_ignore_ascii_case(k))
}

/// The DOFs with a range that this review does not sweep, below the `mechanism` tier: each
/// one that no channel in `channels` moves. The `standard` tier sweeps none, so it gives no
/// channel here.
pub(super) fn unasked(ir: &AssetIR, channels: &[Channel]) -> Option<NotRun> {
    let mut still = domain_box(ir);
    for m in movers(channels) {
        still.remove(keyed_joint(m).unwrap_or(&m.name));
    }
    let names: Vec<&str> = still.keys().map(String::as_str).collect();
    (!names.is_empty() && ir.parts.len() > 1).then(|| NotRun {
        code: "W-CLASH".into(),
        reason: Reason::Tier,
        msg: format!(
            "{} can move ({}{}), and this tier does not sweep the range. The `mechanism` tier does",
            if names.len() == 1 { "1 joint or param".into() } else { format!("{} joints or params", names.len()) },
            names[..names.len().min(4)].join(", "),
            if names.len() > 4 { ", …" } else { "" }
        ),
        pairs: Vec::new(),
    })
}

/// The params with a range that move no joint, for a shape with joints that this tier sweeps: the
/// review holds each one at its value.
pub(super) fn held(ir: &AssetIR) -> Vec<String> {
    let Some(params) = ir.params.as_object().filter(|_| !domain_box(ir).is_empty()) else { return Vec::new() };
    let ranged = |p: &serde_json::Value| p.get("domain").is_some_and(|d| !d.is_null());
    params.iter().filter(|(n, p)| ranged(p) && !ir.drivers.contains_key(*n)).map(|(n, _)| n.clone()).collect()
}

/// The DOFs that declare no domain: the `mechanism` tier asks for their whole
/// reachable range, and only the declared animation moves them.
pub(super) fn open_domains(ir: &AssetIR) -> Option<NotRun> {
    let axes = domain_box(ir);
    let mut open: Vec<&str> = ir
        .drivers
        .keys()
        .filter(|d| ir.params.get(*d).is_none_or(|p| p.get("choice_labels").is_none()))
        .chain(ir.joints.iter().filter(|j| j.drivers.is_empty()).map(|j| &j.id))
        .filter(|n| !axes.contains_key(*n) && ir.rangesets.iter().flat_map(|s| &s.axes).all(|a| a.name != **n))
        .map(String::as_str)
        .collect();
    open.sort_unstable();
    (!open.is_empty()).then(|| NotRun {
        code: "W-CLASH".into(),
        reason: Reason::NoDomain,
        msg: format!(
            "{} declare(s) no domain, so the reachable range is unknown and only the declared \
             animation moved it",
            open.join(", ")
        ),
        pairs: Vec::new(),
    })
}

// --------------------------------------------------------------- the sweep --

/// One mesh of a part, in its LOCAL frame. A part has one for each shape that the
/// models of the plan give it.
struct Body {
    solid: Island,
    diag: f64,
    centre: Vec3,
}

/// One part in one model.
struct Slot<'a> {
    id: &'a str,
    body: usize,
    /// The joint that carries the part. `None` is a static part.
    joint: Option<&'a str>,
}

/// One model of the plan: its rig, and its parts by object name.
struct Model<'a> {
    joints: Vec<rigmath::Joint>,
    owner: HashMap<String, String>,
    slots: BTreeMap<String, Slot<'a>>,
}

/// A map with no exact form, which another thread can read.
#[derive(Clone, Copy, PartialEq)]
struct Floats([f64; 16]);

impl Floats {
    fn mat(&self) -> Mat4 {
        Mat4::of(self.0)
    }
}

/// The poses of a pair that share two meshes and a baseline.
struct Group {
    a: usize,
    b: usize,
    eps: f64,
    rel0: Floats,
    poses: Vec<(usize, Floats)>,
    /// The pose of `poses` that is the rest pose. It takes the TRUE depth ([`rest_depth`]).
    still: Option<usize>,
}

/// One pair with motion, and the poses the box test admits.
struct Job {
    parts: [String; 2],
    groups: Vec<Group>,
    /// The triangles that the poses move: the order of the work.
    moved: u64,
}

/// The triangles that a pose moves and tests by their boxes alone, for one unit
/// of work.
const MOVED_PER_UNIT: u64 = 256;

/// The eight corners of a part's box, moved, and boxed again.
pub(super) fn moved_box(s: &Island, m: &Mat4) -> (Vec3, Vec3) {
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        m.xform_point(std::array::from_fn(|d| if i >> d & 1 == 0 { s.lo[d] } else { s.hi[d] }))
    });
    aabb(&corners)
}

/// Can the two boxes hold a point that is deeper than `floor` in both solids?
/// Such a point lies at least `floor` inside each face of the box around it.
pub(super) fn boxes_allow(alo: Vec3, ahi: Vec3, blo: Vec3, bhi: Vec3, floor: f64) -> bool {
    (0..3).all(|d| alo[d] + floor <= bhi[d] && blo[d] + floor <= ahi[d])
}

/// `s` moved by `m`.
fn moved(s: &Island, m: &Mat4) -> Island {
    let verts: Vec<Vec3> = s.verts.iter().map(|&v| m.xform_point(v)).collect();
    let (lo, hi) = aabb(&verts);
    let bvh = s.bvh.as_ref().map(|t| t.refit(&verts, &s.tris));
    Island { verts, tris: s.tris.clone(), lo, hi, bvh }
}

/// Is `p` inside the solid by its WINDING NUMBER: the solid angle of the whole
/// surface around `p`, over `4π`? It reads every triangle, so it confirms a
/// witness and searches for none. The absolute value accepts a surface that
/// winds inward.
pub(super) fn winds(s: &Island, p: Vec3) -> bool {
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
pub(super) fn depth(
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
    // The climb stays in the shared box and takes at most CLIMB_STEPS (AF-435). The ray of
    // `inside` can be wrong along an edge, and outside the solids the distance grows
    // without end: on `hangar_lamp` with `tilt = 0` the climb never came back. A climb
    // that the limit stops gives a lower bound, as each other climb does.
    let climb = |mut p: Vec3, mut v: f64, mut step: f64, best: &mut f64| {
        for _ in 0..CLIMB_STEPS {
            if step <= 0.25 * slack {
                break;
            }
            let next = (0..6)
                .map(|k| {
                    let mut q = p;
                    q[k / 2] += if k % 2 == 0 { step } else { -step };
                    (value(q), q)
                })
                .filter(|((d, both), q)| {
                    *both && *d > v && (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k])
                })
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
            // The ray of `inside` is wrong in a part of solids that overlap. So the winding numbers
            // look at the start: a climb from a wrong start costs up to 1500 points, and its end
            // is refused. One pair of `strike_craft` had thousands of them, in two minutes.
            if v.1 && v.0 > best && winds(a, m) && winds(b, m) {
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

/// The true depth of a pair that holds still, within `slack`, or `floor` when it is not deeper.
/// Each round of [`rest_depth`] asks for a point that is deeper than the last one.
fn true_depth_over(a: &Island, b: &Island, floor: f64, slack: f64) -> f64 {
    let mut best = floor;
    loop {
        let next = rest_depth(a, b, best, best + slack, slack);
        if next < best + slack {
            return best.max(next);
        }
        best = next;
    }
}

/// The depth of the deepest point that two solids share, as `W-CLASH` has it: the greater of its distances
/// to the two surfaces. The search stops within a thousandth of the smaller solid, because two flat
/// faces have one depth over a whole area, and its exact value takes minutes.
pub(super) fn depth_shared(a: &Island, b: &Island) -> Option<f64> {
    let tiny = 1e-3 * dist(a.lo, a.hi).min(dist(b.lo, b.hi));
    let d = depth(a, b, &Mat4::IDENT, 0.0, true, &mut 0);
    let d = true_depth_over(a, b, d, tiny);
    (d > 0.0).then_some(d)
}

/// The models of the plan, their meshes, and the parts that do not build. A mesh is
/// realized once for each shape of a part, whatever the number of models that hold it.
fn models<'a>(
    ir: &'a AssetIR,
    sizes: &'a [AssetIR],
    locals: &[(usize, Mesh)],
    shapes: &super::Shapes,
) -> (Vec<Model<'a>>, Vec<Body>, BTreeMap<String, String>) {
    let mut bodies: Vec<Body> = Vec::new();
    let mut known: HashMap<&str, Vec<(&serde_json::Value, Option<usize>)>> = HashMap::new();
    let mut failed = BTreeMap::new();
    let mut add = |mesh: &Mesh| {
        (!mesh.pos.is_empty()).then(|| {
            let solid = solid_of(mesh);
            bodies.push(Body {
                diag: dist(solid.lo, solid.hi),
                centre: std::array::from_fn(|d| 0.5 * (solid.lo[d] + solid.hi[d])),
                solid,
            });
            bodies.len() - 1
        })
    };
    for p in &ir.parts {
        known.entry(&p.id).or_default().push((&p.geo, None));
    }
    for (i, mesh) in locals {
        let p = &ir.parts[*i];
        known.insert(&p.id, vec![(&p.geo, add(mesh))]);
    }
    let mut out = Vec::new();
    // `shape:part` of each part that the evaluator drops.
    let dropped = |m: &'a AssetIR| m.skips.iter().filter_map(|row| row.split_once(": "));
    let base: HashSet<&str> = dropped(ir).map(|(part, _)| part).collect();
    for (part, why) in sizes.iter().flat_map(dropped).filter(|(part, _)| !base.contains(part)) {
        let name = part.split_once(':').map_or(part, |(_, name)| name);
        failed.entry(name.to_string()).or_insert_with(|| why.to_string());
    }
    // the shapes that the loop below realizes
    let mut new: Vec<(&serde_json::Value, &[crate::geo::Curve])> = Vec::new();
    for p in std::iter::once(ir).chain(sizes).flat_map(|m| &m.parts) {
        let here = known.get(p.id.as_str()).is_some_and(|v| v.iter().any(|(g, _)| **g == p.geo));
        if !here {
            new.push((&p.geo, &p.curves));
        }
    }
    shapes.fill(&new, false);
    for m in std::iter::once(ir).chain(sizes) {
        let joints = anim::joints_of(m);
        let ids: HashSet<&str> = m.joints.iter().map(|j| j.id.as_str()).collect();
        let mut slots = BTreeMap::new();
        for p in &m.parts {
            let seen = known.entry(&p.id).or_default();
            let body = match seen.iter().find(|(g, _)| **g == p.geo) {
                Some((_, b)) => *b,
                None => {
                    let _t = crate::timings::span_labelled(crate::timings::Stage::Realize, || {
                        format!("W-CLASH {}", p.id)
                    });
                    let made = shapes.get(&p.geo, &p.curves, false);
                    let mesh = made.get().and_then(|m| m.mesh());
                    let mesh = mesh.unwrap_or_else(|| Err("panic in the realizer".into()));
                    let b = match mesh {
                        Ok(mesh) => mesh.and_then(|mesh| add(&mesh)),
                        Err(why) => {
                            failed.entry(obj_name(&p.id)).or_insert(why);
                            None
                        }
                    };
                    seen.push((&p.geo, b));
                    b
                }
            };
            if let Some(body) = body {
                let joint = p.owner.as_deref().filter(|o| ids.contains(o));
                slots.insert(obj_name(&p.id), Slot { id: &p.id, body, joint });
            }
        }
        let owner = m.parts.iter().filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)));
        out.push(Model { joints, owner: owner.collect(), slots });
    }
    (out, bodies, failed)
}

/// What the sweep found, and what it did not measure.
pub(super) struct Swept {
    pub hits: Vec<Clash>,
    pub refused: Vec<[String; 2]>,
    /// The pairs that overlap at rest, where no pose goes deeper: each one can be a seat, as a
    /// pin in its hole, or a fault that the rest pose has already.
    pub excused: Vec<[String; 2]>,
    /// The parts that do not build in another size, and why.
    pub failed: BTreeMap<String, String>,
}

/// How many pairs one round takes. After each round the ceiling is asked again.
const PAIRS_AT_ONCE: usize = 256;

/// The answer for one pair.
enum Answer {
    Refused,
    Clear,
    /// The pair overlaps at rest, and no pose goes deeper ([`Swept::excused`]).
    Excused,
    /// `outer` is the index of the part that the other one comes out of ([`escape`]).
    Hit { depth: f64, rest: f64, pose: usize, outer: Option<usize> },
}

/// Measure one pair, and count its work.
fn answer(bodies: &[Body], j: &Job, at: &[Placed], ceiling: u64) -> (Answer, u64) {
    let mut work = 0u64;
    let mut ask = || -> Result<Answer, Refused> {
        let mut found: Option<(f64, usize, f64)> = None;
        for g in &j.groups {
            // A deeper pose of another group wins by what its MOTION creates.
            let beat = found.map_or(g.eps, |(d, _, base)| g.eps.max(d - base));
            found = measure(g, &bodies[g.a], &bodies[g.b], beat, &mut work, ceiling)?.or(found);
        }
        if let Some((depth, pose, rest)) = found {
            let seat = at[pose].still && kept(bodies, &j.parts, at, pose, &mut work, ceiling)?;
            return Ok(if seat { Answer::Clear } else { Answer::Hit { depth, rest, pose, outer: None } });
        }
        let out = j.groups.iter().filter_map(|g| escape(g, &bodies[g.a], &bodies[g.b]));
        if let Some((depth, pose, first)) = out.max_by(|x, y| x.0.total_cmp(&y.0)) {
            return Ok(Answer::Hit { depth, rest: 0.0, pose, outer: Some(usize::from(first)) });
        }
        let sunk = |g: &Group| {
            g.still.is_none() && depth(&bodies[g.a].solid, &bodies[g.b].solid, &g.rel0.mat(), 0.0, true, &mut 0) > g.eps
        };
        Ok(if j.groups.iter().any(sunk) { Answer::Excused } else { Answer::Clear })
    };
    let answer = ask().unwrap_or(Answer::Refused);
    (answer, work)
}

/// Measure every pair with motion over the plan.
pub(super) fn sweep(
    ir: &AssetIR,
    locals: &[(usize, Mesh)],
    plan: &Plan,
    tier: Tier,
    ceiling: u64,
    shapes: &super::Shapes,
) -> Swept {
    sweep_of(ir, locals, plan, (&plan.poses, &plan.spaces), &|_, _| true, tier, ceiling, shapes)
}

/// The pairs that meet only in a pose that no `rangeset` states. `told` are the pairs that `W-CLASH`
/// has, or that it did not measure.
pub(super) fn reach(
    ir: &AssetIR,
    locals: &[(usize, Mesh)],
    plan: &Plan,
    told: &HashSet<[String; 2]>,
    tier: Tier,
    ceiling: u64,
    shapes: &super::Shapes,
) -> Option<Swept> {
    let new = |a: &str, b: &str| !told.contains(&[a.to_string(), b.to_string()]);
    (!plan.reach.is_empty()).then(|| sweep_of(ir, locals, plan, (&plan.reach, &plan.reach_space), &new, tier, ceiling, shapes))
}

#[allow(clippy::too_many_arguments)]
fn sweep_of(
    ir: &AssetIR,
    locals: &[(usize, Mesh)],
    plan: &Plan,
    (poses, spaces): (&[Pose], &[Space]),
    asked: &dyn Fn(&str, &str) -> bool,
    tier: Tier,
    ceiling: u64,
    shapes: &super::Shapes,
) -> Swept {
    let (models, bodies, failed) = models(ir, &plan.sizes, locals, shapes);
    let at: Vec<Placed> = poses
        .iter()
        .map(|p| {
            let m = &models[p.size];
            let worlds = |dofs| -> HashMap<String, Floats> {
                rigmath::part_worlds(&m.joints, &m.owner, dofs).into_iter().map(|(n, w)| (n, Floats(w.m))).collect()
            };
            Placed { model: m, now: worlds(&p.dofs), rest: p.rest.iter().map(worlds).collect(), still: p.still }
        })
        .collect();

    let names: BTreeSet<&String> = models.iter().flat_map(|m| m.slots.keys()).collect();
    let names: Vec<&String> = names.into_iter().collect();
    let mut jobs = Vec::new();
    for (i, a) in names.iter().enumerate() {
        for b in names[i + 1..].iter().filter(|b| asked(a, b)) {
            jobs.extend(job(&bodies, a, b, &at, tier));
        }
    }
    // Cheapest first. The sort is stable, so equal costs keep the name order.
    jobs.sort_by_key(|j| j.moved);
    let mut work = 0u64;
    let (mut hits, mut refused, mut excused) = (Vec::new(), Vec::new(), Vec::new());
    // Each pair counts its own work, and the sum goes in the order of the jobs. So the pairs that
    // the ceiling refuses do not depend on the number of cores.
    for jobs in jobs.chunks(PAIRS_AT_ONCE) {
        let left = ceiling.saturating_sub(work);
        let answers = super::shapes::map_on_all_cores(jobs, |j| match left {
            0 => (Answer::Refused, 0),
            _ => answer(&bodies, j, &at, left),
        });
        for (j, (answer, cost)) in jobs.iter().zip(answers) {
            work = work.saturating_add(cost);
            match answer {
                Answer::Refused => refused.push(j.parts.clone()),
                _ if work > ceiling => refused.push(j.parts.clone()),
                Answer::Clear => {}
                Answer::Excused => excused.push(j.parts.clone()),
                Answer::Hit { depth, rest, pose, outer } => {
                    let pose = &poses[pose];
                    let out_of = outer.map(|k| j.parts[k].clone());
                    let (parts, at, still) = (j.parts.clone(), pose.label.clone(), pose.still);
                    hits.push(Clash { parts, depth, rest, at, values: pose.values.clone(), still, out_of });
                }
            }
        }
    }
    // A pair with no clash in the samples is searched in each space.
    let done: HashSet<[String; 2]> = hits.iter().map(|c| c.parts.clone()).chain(refused.iter().cloned()).collect();
    for (number, space) in spaces.iter().enumerate() {
        let mut open: Vec<[String; 2]> = Vec::new();
        for (i, a) in names.iter().enumerate() {
            for b in names[i + 1..].iter().filter(|b| asked(a, b)) {
                let joint = |n: &String| models[0].slots.get(n).map(|s| s.joint);
                let pair = [a.to_string(), b.to_string()];
                if joint(a) != joint(b) && !done.contains(&pair) && hits.iter().all(|c| c.parts != pair) {
                    open.push(pair);
                }
            }
        }
        let seeker = Seeker { drive: &plan.drive, space, number, poses, at: &at, model: &models[0], bodies: &bodies, tier };
        let limit = plan.search;
        hits.extend(super::shapes::map_on_all_cores(&open, |p| seeker.seek(p, limit)).into_iter().flatten());
    }
    excused.retain(|p| hits.iter().all(|c| c.parts != *p));
    excused.sort();
    hits.sort_by(|a, b| a.parts.cmp(&b.parts));
    refused.sort();
    Swept { hits, refused, excused, failed }
}

/// One pose of the plan, as worlds of the parts.
struct Placed<'a> {
    model: &'a Model<'a>,
    now: HashMap<String, Floats>,
    rest: Vec<HashMap<String, Floats>>,
    still: bool,
}

/// The map from the frame of `a` to the frame of `b`. A part with no joint is
/// baked at identity.
fn relative(w: &HashMap<String, Floats>, a: &str, b: &str) -> Mat4 {
    let at = |id| w.get(id).map_or(Mat4::IDENT, Floats::mat);
    at(b).ortho_inverse().matmul(&at(a))
}

/// The penetration that a tier grants to two parts.
fn tolerance(a: &Body, b: &Body, tier: Tier) -> f64 {
    let small = a.diag.min(b.diag);
    if tier >= Tier::Mechanism {
        1e-5_f64.max(5e-4 * small)
    } else {
        2e-4_f64.max(0.02 * small)
    }
}

/// Do the poses move the pair, and does each one keep the overlap of the rest pose `s`? A
/// change is a [`measure`] that fires from the rest pose to the other, or back, over the
/// surface tolerance at each tier: the corners of a bent arm change by 1 to 2 % of the part,
/// and a round wheel by less than 0.05 %. A pose with another mesh is a change.
fn kept(
    bodies: &[Body],
    parts: &[String; 2],
    at: &[Placed],
    s: usize,
    work: &mut u64,
    ceiling: u64,
) -> Result<bool, Refused> {
    let place = |w: &Placed| {
        let (a, b) = (w.model.slots.get(&parts[0])?, w.model.slots.get(&parts[1])?);
        Some((a.body, b.body, relative(&w.now, a.id, b.id)))
    };
    let Some((a, b, rest)) = place(&at[s]) else { return Ok(false) };
    let eps = tolerance(&bodies[a], &bodies[b], Tier::Mechanism);
    let mut seen = vec![rest.clone()];
    for (t, w) in at.iter().enumerate() {
        let Some((x, y, rel)) = place(w) else { return Ok(false) };
        if (x, y) != (a, b) {
            return Ok(false);
        }
        let same = |m: &Mat4| m.m.iter().zip(&rel.m).all(|(x, y)| (x - y).abs() < 1e-9);
        if seen.iter().any(same) {
            continue;
        }
        let (x, y) = (Floats(rel.m), Floats(rest.m));
        for (rel0, pose) in [(x, (s, y)), (y, (t, x))] {
            let g = Group { a, b, eps, rel0, poses: vec![pose], still: None };
            if measure(&g, &bodies[a], &bodies[b], eps, work, ceiling)?.is_some() {
                return Ok(false);
            }
        }
        seen.push(rel);
    }
    Ok(seen.len() > 1)
}

/// The work of one pair, or `None` when no pose can fire.
fn job(bodies: &[Body], a: &str, b: &str, at: &[Placed], tier: Tier) -> Option<Job> {
    let mut groups: Vec<Group> = Vec::new();
    let mut moved = 0;
    for (s, w) in at.iter().enumerate() {
        let (Some(sa), Some(sb)) = (w.model.slots.get(a), w.model.slots.get(b)) else { continue };
        // Two static parts, or two parts of one joint: no relative motion. The
        // static rules own such a pair.
        if sa.joint == sb.joint {
            continue;
        }
        let (pa, pb) = (&bodies[sa.body], &bodies[sb.body]);
        let eps = tolerance(pa, pb, tier);
        let rel = relative(&w.now, sa.id, sb.id);
        // The ball test is cheap, and the box of the moved part is exact.
        if dist(rel.xform_point(pa.centre), pb.centre) > 0.5 * (pa.diag + pb.diag) {
            continue;
        }
        let (lo, hi) = moved_box(&pa.solid, &rel);
        if !boxes_allow(lo, hi, pb.solid.lo, pb.solid.hi, eps) {
            continue;
        }
        let differs = |m: &Mat4| m.m.iter().zip(&rel.m).any(|(x, y)| (x - y).abs() >= 1e-9);
        // Still at each rest: no motion of this pose moves the pair.
        let Some(rel0) = w.rest.iter().map(|r| relative(r, sa.id, sb.id)).find(differs) else {
            continue;
        };
        let g = groups.iter().position(|g| (g.a, g.b) == (sa.body, sb.body) && g.rel0.0 == rel0.m);
        let g = g.unwrap_or_else(|| {
            groups.push(Group { a: sa.body, b: sb.body, eps, rel0: Floats(rel0.m), poses: Vec::new(), still: None });
            groups.len() - 1
        });
        // A pose that repeats a relative map repeats its depth.
        if !groups[g].poses.iter().any(|(_, r)| r.0 == rel.m) {
            groups[g].poses.push((s, Floats(rel.m)));
            if w.still {
                groups[g].still = Some(s);
            }
            moved += (pa.solid.tris.len() + pb.solid.tris.len()) as u64;
        }
    }
    (!groups.is_empty()).then(|| Job { parts: [a.into(), b.into()], groups, moved })
}

/// The most boxes that [`rest_depth`] splits for one pair.
const REST_CELLS: usize = 16384;

/// The most steps of one climb of [`rest_depth`]. The corpus needs at most 34.
const CLIMB_STEPS: usize = 256;

/// The ceiling came before the end of the pair.
struct Refused;

/// `(depth, pose, rest)` of a pair that motion drives together, else `None`.
///
/// Each measurement starts at the deepest one so far, and the first starts at
/// `eps`: a rest depth is never negative, so nothing under `eps` can fire. A
/// clean pair therefore never pays for its rest depth.
fn measure(
    j: &Group,
    a: &Body,
    b: &Body,
    beat: f64,
    work: &mut u64,
    ceiling: u64,
) -> Result<Option<(f64, usize, f64)>, Refused> {
    // Move the smaller mesh. The measure is symmetric, so this is cost alone.
    let swap = a.solid.verts.len() > b.solid.verts.len();
    let (still, mover) = if swap { (&a.solid, &b.solid) } else { (&b.solid, &a.solid) };
    let turn = |rel: &Floats| if swap { rel.mat().ortho_inverse() } else { rel.mat() };
    let rel0 = turn(&j.rel0);
    // The pair fires from the rest pose only when it is there deeper than `base + beat`, and the
    // points of `depth` give a lower bound of `base`. So the search first asks for that depth
    // alone. Two flat faces that overlap have one depth over a whole area, and its exact value
    // takes minutes.
    let low = j.still.map_or(0.0, |_| depth(mover, still, &rel0, 0.0, true, &mut 0));
    let mut deepest = |confirm: bool| {
        let mut best = None;
        let mut worst = beat;
        for (s, rel) in &j.poses {
            if *work >= ceiling {
                return Err(Refused);
            }
            let at_rest = j.still == Some(*s);
            let mut d = depth(mover, still, &turn(rel), worst, confirm || at_rest, work);
            if at_rest {
                let (mover, slack) = (moved(mover, &turn(rel)), j.eps / 16.0);
                let asked = low + beat;
                let fires = d > asked || rest_depth(&mover, still, d, asked + slack, slack) >= asked + slack;
                if fires {
                    d = true_depth_over(&mover, still, d, slack);
                }
            }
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
    if j.still != Some(pose) && depth(mover, still, &turn(rel), j.eps, true, &mut 0) < worst {
        let Some((d, s, _)) = deepest(true)? else { return Ok(None) };
        (worst, pose) = (d, s);
    }
    let mut base = depth(mover, still, &rel0, 0.0, true, work);
    if base > 0.0 && worst - base > beat {
        base = rest_depth(&moved(mover, &rel0), still, base, worst - beat, j.eps / 16.0);
    }
    Ok((worst - base > beat).then_some((worst, pose, base)))
}

/// The advisory of one clash.
pub(super) fn advisory(c: &Clash, tier: Tier) -> Advisory {
    let [a, b] = &c.parts;
    if c.still {
        let base = if c.rest >= 5e-4 {
            format!(", against ~{:.3} as drawn", c.rest)
        } else {
            String::new()
        };
        return Advisory {
            code: "W-CLASH".into(),
            parts: vec![a.clone(), b.clone()],
            msg: format!(
                "the rest values of the joints put '{a}' and '{b}' through each other \
                 (penetrating ~{:.3}{base}) — the still model shows it. Change a `rest:` value \
                 or the default of its param, move the pivot, or reshape the parts to clear.",
                c.depth
            ),
        };
    }
    let when = if tier >= Tier::Mechanism { "somewhere in the DOF range" } else { "during the declared animation" };
    if let Some(outer) = &c.out_of {
        let inner = if outer == a { b } else { a };
        return Advisory {
            code: "W-CLASH".into(),
            parts: vec![a.clone(), b.clone()],
            msg: format!(
                "'{inner}' is fully inside the solid '{outer}' at rest and comes out through its surface {when} (at {}, \
                 penetrating ~{:.3}). Cut an opening into '{outer}' with `∖`, or start the motion outside of it.",
                c.at, c.depth
            ),
        };
    }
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
        code: "W-CLASH".into(),
        parts: vec![a.clone(), b.clone()],
        msg: format!(
            "parts '{a}' and '{b}' pass through each other {span} (at {}, penetrating \
             ~{:.3}{base}) — a real mechanism never sweeps one part through another. Bound \
             the DOF domain to the clear range, move the pivot, or reshape the parts to clear.",
            c.at, c.depth
        ),
    }
}

/// The pairs that two joints bring together.
struct Meet<'c> {
    /// The joint nearest to the ground on each side that does not move the other side. `None`: only
    /// the other side moves.
    joints: [Option<&'c str>; 2],
    /// The deepest pair first, and then the others by name.
    pairs: Vec<&'c Clash>,
    /// The pose of the deepest pair: the joints and params that move the two parts against each other.
    at: String,
}

impl Meet<'_> {
    fn who(&self) -> String {
        match self.joints {
            [Some(a), Some(b)] => format!("`{a}` and `{b}`"),
            [Some(a), None] | [None, Some(a)] => format!("`{a}`"),
            _ => "the sizes".into(),
        }
    }

    fn count(&self) -> String {
        if self.pairs.len() == 1 { "1 pair of parts".into() } else { format!("{} pairs of parts", self.pairs.len()) }
    }
}

/// The pairs of one group, and the joints and params that move them.
type Found<'c> = (Vec<&'c Clash>, BTreeSet<&'c str>);

/// The pairs of [`reach`], in one group for each two joints that part their chains, by the names of
/// the joints. So the fingers of two hands are one entry, and two runs have the same order.
fn meets<'c>(ir: &'c AssetIR, plan: &Plan, hits: &'c [Clash]) -> Vec<Meet<'c>> {
    let owner: HashMap<String, &str> =
        ir.parts.iter().filter_map(|p| Some((obj_name(&p.id), p.owner.as_deref()?))).collect();
    let joints: HashMap<&str, &JointNode> = ir.joints.iter().map(|j| (j.id.as_str(), j)).collect();
    // from the ground to the part
    let chain = |part: &str| {
        let up = |j: &&'c JointNode| joints.get(j.parent.as_deref()?).copied();
        let mut out: Vec<&JointNode> =
            std::iter::successors(owner.get(part).and_then(|j| joints.get(j)).copied(), up).collect();
        out.reverse();
        out
    };
    let mut out: BTreeMap<[Option<&str>; 2], Found<'_>> = BTreeMap::new();
    for c in hits {
        let (a, b) = (chain(&c.parts[0]), chain(&c.parts[1]));
        let both = a.iter().zip(&b).take_while(|(x, y)| x.id == y.id).count();
        let mut key = [a.get(both), b.get(both)].map(|j| j.map(|j| j.id.as_str()));
        key.sort();
        let group = out.entry(key).or_default();
        group.0.push(c);
        for j in a[both..].iter().chain(&b[both..]) {
            group.1.insert(&j.id);
            group.1.extend(j.drivers.iter().map(String::as_str));
        }
    }
    let meet = |(joints, (mut pairs, moved)): ([Option<&'c str>; 2], Found<'c>)| {
        pairs.sort_by(|a, b| b.depth.total_cmp(&a.depth).then_with(|| a.parts.cmp(&b.parts)));
        pairs[1..].sort_by(|a, b| a.parts.cmp(&b.parts));
        let named = |(n, _): &&(String, f64)| moved.contains(n.as_str()) || plan.sized.contains(n);
        let at: Vec<String> = pairs[0].values.iter().filter(named).map(|(n, v)| format!("{n}≈{v:.2}")).collect();
        Meet { joints, pairs, at: at.join(", ") }
    };
    out.into_iter().map(meet).collect()
}

/// `I-REACH`: the pairs of [`reach`]. One row with their number, or with `list` one row for each
/// group of [`meets`] with all its pairs.
pub(super) fn reach_advisories(ir: &AssetIR, plan: &Plan, hits: &[Clash], list: bool) -> Vec<Advisory> {
    const WHY: &str = "No `rangeset` and no clip states that pose, so nobody promised it";
    let groups = meets(ir, plan, hits);
    if list {
        let row = |m: &Meet<'_>| {
            let [a, b] = &m.pairs[0].parts;
            let more: Vec<String> = m.pairs[1..].iter().map(|c| format!("'{}'+'{}'", c.parts[0], c.parts[1])).collect();
            Advisory {
                code: "I-REACH".into(),
                parts: m.pairs[0].parts.to_vec(),
                msg: format!(
                    "{} can bring {} together, the deepest one '{a}' and '{b}' at {} (penetrating ~{:.3}). {WHY}. If \
                     the joints can be there together, write them in one set{}",
                    m.who(),
                    m.count(),
                    m.at,
                    m.pairs[0].depth,
                    if more.is_empty() { String::new() } else { format!(". The other pairs: {}", more.join(", ")) }
                ),
            }
        };
        return groups.iter().map(row).collect();
    }
    // the first of the largest ones
    let Some(top) = groups.iter().rev().max_by_key(|m| m.pairs.len()) else { return Vec::new() };
    let [a, b] = &top.pairs[0].parts;
    let msg = if let [one] = &groups[..] {
        format!("{} can bring {} together", one.who(), one.count())
    } else {
        format!(
            "{} pairs of parts can meet in a pose that the model does not state, in {} groups. The largest one: {} can \
             bring {} together",
            hits.len(), groups.len(), top.who(), top.count()
        )
    };
    vec![Advisory {
        code: "I-REACH".into(),
        parts: Vec::new(),
        msg: format!(
            "{msg}, the deepest one '{a}' and '{b}' at {}. {WHY}. `aitna review --json --tier=mechanism --list-reach` \
             gives each group and its pairs",
            top.at
        ),
    }]
}

/// The deepest pose where a part that is fully INSIDE the other one at rest comes out through
/// its surface (AF-498): `(depth, pose, does the second part of the group hold the first)`.
///
/// The baseline of a pair is its overlap at rest, because a pin sits in its hole. A part that is
/// fully inside a solid is no pin: the solid has no opening. With the rest value at the other end
/// of the range the same motion is a clash, so the default value would decide.
fn escape(g: &Group, a: &Body, b: &Body) -> Option<(f64, usize, bool)> {
    let far = |s: &Island, p: Vec3| s.bvh.as_ref().and_then(|t| t.depth_beyond(s, p, -1.0)).unwrap_or(0.0) > g.eps;
    [(a, b, true), (b, a, false)].into_iter().find_map(|(inner, outer, first)| {
        let turn = |rel: &Floats| if first { rel.mat() } else { rel.mat().ortho_inverse() };
        let (inner, outer) = (&inner.solid, &outer.solid);
        let rest = turn(&g.rel0);
        let (lo, hi) = moved_box(inner, &rest);
        let boxed = (0..3).all(|k| lo[k] > outer.lo[k] && hi[k] < outer.hi[k]);
        let held = |p: Vec3| inside(outer, p) && far(outer, p);
        if g.still.is_some() || !boxed || !inner.verts.iter().all(|v| held(rest.xform_point(*v))) {
            return None;
        }
        let mut best: Option<(f64, usize, bool)> = None;
        for (s, rel) in &g.poses {
            let rel = turn(rel);
            let out = |v: &Vec3| {
                let p = rel.xform_point(*v);
                !inside(outer, p) && far(outer, p)
            };
            if inner.verts.iter().any(out) {
                let least = best.map_or(g.eps, |b| b.0);
                let d = depth(inner, outer, &rel, least, true, &mut 0);
                if d > least {
                    best = Some((d, *s, first));
                }
            }
        }
        best
    })
}

/// The `not_run` row of the pairs that the ceiling refused.
pub(super) fn refusal(pairs: Vec<[String; 2]>, ceiling: u64) -> Option<NotRun> {
    if pairs.is_empty() {
        return None;
    }
    let named: Vec<String> = pairs.iter().take(4).map(|[a, b]| format!("'{a}'+'{b}'")).collect();
    Some(NotRun {
        code: "W-CLASH".into(),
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

/// The `not_run` row of the parts that have no mesh at another size.
pub(super) fn unbuilt(failed: &BTreeMap<String, String>) -> Option<NotRun> {
    let (part, why) = failed.first_key_value()?;
    Some(NotRun {
        code: "W-CLASH".into(),
        reason: Reason::Error,
        msg: format!("{} part(s) do not build at a size of the sweep: '{part}': {why}", failed.len()),
        pairs: Vec::new(),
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
            .filter(|a| a.code == "W-CLASH")
            .map(|a| (a.parts[0].as_str(), a.parts[1].as_str()))
            .collect()
    }

    fn reasons(r: &Review) -> Vec<Reason> {
        r.not_run.iter().filter(|n| n.code == "W-CLASH").map(|n| n.reason).collect()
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

    /// Two arms that meet only when both are out.
    fn arms(lines: &str) -> String {
        format!(
            "t = shape {{
  part left = box((-0.12, 0, 0), (-0.06, 0.05, 0.05))
  part right = box((0.06, 0, 0), (0.12, 0.05, 0.05))
  joint l = slide left to: (segment((0, 0, 0), (0.1, 0, 0))) -> a: ratio in 0..1 rest: 0
  joint r = slide right to: (segment((0, 0, 0), (-0.1, 0, 0))) -> b: ratio in 0..1 rest: 0
  {lines}
}}"
        )
    }

    /// AF-498: a part that is fully inside a SOLID and comes out is a clash from each rest value.
    /// The same part in a bored tube, and a rod that always stands in its solid gland, are none.
    #[test]
    fn a_part_that_comes_out_of_a_solid_is_a_clash() {
        let nest = |rest: &str, tube: &str| {
            format!(
                "t = shape {{
  param out: distance in 0..2 = {rest}
  part tube = {tube}
  part inside = box((-0.3, -0.3, 0.1), (0.3, 0.3, 0.9))
  joint j = slide inside to: (segment((0, 0, 0), (0, 0, 1))) -> s = out
}}"
            )
        };
        let solid = "box((-0.5, -0.5, 0), (0.5, 0.5, 1))";
        for rest in ["0", "2"] {
            let r = run(&nest(rest, solid), Tier::Mechanism, true);
            assert_eq!((pairs(&r), r.overlap_at_rest.len()), (vec![("inside", "tube")], 0), "{rest}");
        }
        let msg = &run(&nest("0", solid), Tier::Mechanism, true).advisories;
        assert!(msg.iter().any(|a| a.msg.starts_with("'inside' is fully inside the solid 'tube'")), "{msg:?}");
        let bored = "box((-0.5, -0.5, 0), (0.5, 0.5, 1)) ∖ box((-0.31, -0.31, 0.05), (0.31, 0.31, 1.1))";
        let r = run(&nest("0", bored), Tier::Mechanism, true);
        assert_eq!((pairs(&r), r.overlap_at_rest.len()), (vec![], 0));
        let rod = "t = shape {
  part gland = box((-0.5, -0.5, 0), (0.5, 0.5, 1))
  part rod = box((-0.1, -0.1, -2), (0.1, 0.1, 3))
  joint j = slide rod to: (segment((0, 0, 0), (0, 0, 1))) -> s: distance in 0..1 rest: 0
}";
        let r = run(rod, Tier::Mechanism, true);
        assert_eq!((pairs(&r), &r.overlap_at_rest), (vec![], &vec![["gland".to_string(), "rod".to_string()]]));
    }

    /// Two arms that meet when BOTH turn inward, in 13 % of the box. No end of one joint shows
    /// it. With steps that are multiples of one number the two joints keep one relation, and
    /// 1000 samples do not show it.
    #[test]
    fn the_samples_reach_the_combinations_of_two_joints() {
        let src = "t = shape {
  part left = box((-0.27, -0.02, 0), (-0.23, 0.45, 0.03))
  part right = box((0.23, -0.02, 0), (0.27, 0.45, 0.03))
  joint l = hinge left to: (axis(segment((-0.25, 0, 0.03), (-0.25, 0, 0)))) -> a: angle in -90°..90° rest: 0
  joint r = hinge right to: (axis(segment((0.25, 0, 0.03), (0.25, 0, 0)))) -> b: angle in -90°..90° rest: 0
}";
        assert_eq!(pairs(&run(src, Tier::Mechanism, true)), [("left", "right")]);
    }

    /// Two cubes of 0.01 that each slide over 1 m, on lines that cross. They meet in 4 poses of 10000.
    fn crossing(lines: &str) -> String {
        format!(
            "t = shape {{
  part shuttle = box((0, 0, 0), (0.01, 0.01, 0.01))
  part lift = box((0.537, 0, -0.6), (0.547, 0.01, -0.59))
  joint x = slide shuttle to: (segment((0, 0, 0), (1, 0, 0))) -> a: ratio in 0..1 rest: 0
  joint z = slide lift to: (segment((0, 0, 0), (0, 0, 1))) -> b: ratio in 0..1 rest: 0
  {lines}
}}"
        )
    }

    #[test]
    fn the_search_finds_what_the_samples_miss() {
        let with = |lines: &str, search: u64| {
            let opts = Options { clash_samples: ClashSamples { search, ..Default::default() }, ..Default::default() };
            run_with(&crossing(lines), Tier::Mechanism, true, opts)
        };
        let codes = |r: &Review| -> Vec<String> {
            r.advisories.iter().map(|a| a.code.clone()).filter(|c| c == "W-CLASH" || c == "I-REACH").collect()
        };
        assert!(codes(&with("", 0)).is_empty());
        let r = with("", 10_000);
        assert_eq!(pairs(&r), [("lift", "shuttle")]);
        let at: HashMap<&str, f64> = r.clashes[0].values.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        assert!((at["x"] - 0.537).abs() < 0.01 && (at["z"] - 0.6).abs() < 0.01, "{at:?}");
        // a set is a space of its own, and the rest of the box is `I-REACH`
        for (lines, code) in [
            ("rangeset both = [x, z]", "W-CLASH"),
            ("rangeset both = [x, z = 0.6]", "W-CLASH"),
            ("rangeset low = [x, z over 0..0.3]", "I-REACH"),
        ] {
            let r = with(lines, 10_000);
            assert_eq!(codes(&r), [code], "{lines}");
            let msg = &r.advisories.iter().find(|a| a.code == code).unwrap().msg;
            assert_eq!(msg.contains("in `rangeset both`"), code == "W-CLASH", "{msg}");
        }
    }

    /// A param that moves a joint through a formula is an axis of the search, and a param that
    /// builds the parts again stays at rest.
    #[test]
    fn the_search_moves_a_param() {
        let src = crossing("").replace("  part shuttle", "  param p: ratio in 0..2 = 0\n  part shuttle");
        let src = src.replace("-> a: ratio in 0..1 rest: 0", "-> a = p * p / 4");
        let r = run(&src, Tier::Mechanism, true);
        assert_eq!(pairs(&r), [("lift", "shuttle")]);
        let p = r.clashes[0].values.iter().find(|v| v.0 == "p").unwrap().1;
        assert!((p * p / 4.0 - 0.537).abs() < 0.01, "{p}");
    }

    /// A player runs one clip at a time, with the `loop` lines outside the clips under it.
    #[test]
    fn two_clips_never_play_together() {
        let both = "animate l once period: 2\n  animate r once period: 2";
        assert_eq!(pairs(&run(&arms(both), Tier::Animation, true)), [("left", "right")]);
        let apart = "clip a = { animate l once period: 2 }\n  clip b = { animate r once period: 2 }";
        let r = run(&arms(apart), Tier::Animation, true);
        assert_eq!((pairs(&r), reasons(&r)), (vec![], vec![]));
        // each axis of the box is free at the `mechanism` tier
        assert_eq!(pairs(&run(&arms(apart), Tier::Mechanism, true)), [("left", "right")]);

        for lines in [
            "clip a = {\n  animate l once period: 2\n  animate r once period: 2\n  }",
            // the clip is short, and the loop goes on while it holds its end
            "clip a = { animate l once period: 0.1 }\n  animate r loop period: 4",
        ] {
            let r = run(&arms(lines), Tier::Animation, true);
            assert_eq!(pairs(&r), [("left", "right")], "{lines}");
            let msg = &r.advisories.iter().find(|a| a.code == "W-CLASH").unwrap().msg;
            assert!(msg.contains(" in the clip `a`, penetrating"), "{msg}");
        }
        // `once` outside the clips does not run under them
        let alone = "clip a = { animate l once period: 2 }\n  animate r once period: 2";
        assert_eq!(pairs(&run(&arms(alone), Tier::Animation, true)), []);
    }

    #[test]
    fn a_rangeset_is_a_promise_and_the_rest_is_reach() {
        let codes = |r: &Review| -> Vec<String> {
            let mine = |c: &str| c == "W-CLASH" || c == "I-REACH";
            r.advisories.iter().filter(|a| mine(&a.code)).map(|a| a.code.clone()).collect()
        };
        for (lines, code) in [
            ("rangeset a = [l, r = 0]\n  rangeset b = [r]", "I-REACH"),
            ("rangeset both = [l, r]", "W-CLASH"),
            ("rangeset a = [l, r = 1]", "W-CLASH"),
            ("rangeset both = [l over 0..0.1, r over 0..0.1]", "I-REACH"),
            ("rangeset a = [l]", "I-REACH"),
        ] {
            let r = run(&arms(lines), Tier::Mechanism, true);
            assert_eq!((codes(&r), reasons(&r)), (vec![code.to_string()], vec![]), "{lines}");
            let msg = &r.advisories.iter().find(|a| a.code == code).unwrap().msg;
            assert_eq!(msg.contains("in `rangeset "), code == "W-CLASH", "{msg}");
            // the `animation` tier plays the clips, and there is none
            assert_eq!(codes(&run(&arms(lines), Tier::Animation, true)), [""; 0], "{lines}");
        }
    }

    /// While one axis of a set goes to its ends, a param stays at its default and not at 0: the two cubes
    /// meet only there.
    #[test]
    fn a_param_of_a_rangeset_rests_at_its_default() {
        let src = "t = shape {
  param p: ratio in 0..1 = 0.534
  part shuttle = box((0, 0, 0), (0.01, 0.01, 0.01))
  part lift = box((0.537, 0, -0.6), (0.547, 0.01, -0.59))
  joint x = slide shuttle to: (segment((0, 0, 0), (1, 0, 0))) -> a = p
  joint z = slide lift to: (segment((0, 0, 0), (0, 0, 1))) -> b: ratio in 0..1 rest: 0
  rangeset both = [p, z over 0..0.597]
}";
        let clash_samples = ClashSamples { domain: 0, ..Default::default() };
        let r = run_with(src, Tier::Mechanism, true, Options { clash_samples, ..Default::default() });
        assert_eq!(pairs(&r), [("lift", "shuttle")]);
    }

    /// Two arms with a tip each are ONE entry of the list, and its pose names no joint that does
    /// not move the pair.
    #[test]
    fn the_list_of_reach_has_one_entry_for_two_arms() {
        let src = arms("part tip = box((-0.06, 0, 0), (-0.05, 0.05, 0.05))
  part flag = box((0, 0, 0.5), (0.1, 0.1, 0.6))
  joint n = slide tip on l to: (segment((0, 0, 0), (0, 0, 0.001))) -> c: ratio in 0..1 rest: 0
  joint w = hinge flag to: (axis(segment((0, 0, 0.5), (0, 0, 0.6)))) -> d: angle in 0..1 rest: 0
  rangeset one = [l, n]
  rangeset two = [r]");
        let rows = |list_reach: bool| -> Vec<Advisory> {
            let opts = Options { list_reach, ..Default::default() };
            let r = run_with(&src, Tier::Mechanism, true, opts);
            r.advisories.into_iter().filter(|a| a.code == "I-REACH").collect()
        };
        let (one, list) = (rows(false), rows(true));
        assert_eq!((one.len(), list.len()), (1, 1), "{list:?}");
        assert!(one[0].msg.starts_with("`l` and `r` can bring 2 pairs of parts together"), "{}", one[0].msg);
        assert!(list[0].msg.contains("The other pairs: '"), "{}", list[0].msg);
        assert!(!list[0].msg.contains("w≈"), "{}", list[0].msg);
    }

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

    /// AF-435: the arms of `hangar_lamp` touch in the post at rest. A wrong ray took the
    /// climb of [`rest_depth`] out of the solids, and the review never ended.
    #[test]
    fn the_climb_to_the_rest_depth_ends() {
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/corpus/eval__programs__hangar_lamp.aitna"
        ))
        .unwrap();
        let flat = src.replace("param tilt: angle in -0.2..0.75 = 0.15", "param tilt: angle in -0.2..0.75 = 0");
        assert_ne!(flat, src);
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(reasons(&run(&flat, tier, true)), [], "{tier:?}");
        }
    }

    #[test]
    fn a_domain_bounded_to_the_clear_range_is_silent() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(&swing("0.7"), tier, true)), [], "{tier:?}");
        }
    }

    /// AF-395: a `ratio` slide reaches the end of its rail, and not 1 m.
    #[test]
    fn a_ratio_slide_reaches_what_its_rail_reaches() {
        let car = |rail: f64, post: f64| {
            format!(
                "t = shape {{
  part car = cube(0.1)
  part post = cube(0.1) |> move(({post}, 0, 0))
  joint ride = slide car to:(segment((0, 0, 0), ({rail}, 0, 0))) -> s: ratio in 0..1 rest: 0
  animate ride pingpong period: 2
}}"
            )
        };
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(&car(0.3, 0.8), tier, true)), [], "{tier:?}: beyond the rail");
            assert_eq!(pairs(&run(&car(2.0, 1.95), tier, true)), [("car", "post")], "{tier:?}");
        }
    }

    /// AF-423: the arm rests in the post, and nothing moves. As drawn it is clear, so the
    /// `rest:` value made the overlap. An overlap as drawn belongs to the seat.
    #[test]
    fn a_rest_value_that_puts_a_part_into_another_fires() {
        let src = |rest: &str, post: &str| {
            format!(
                "t = shape {{
  part post = cube((0.1, 0.1, 0.6)) |> move({post})
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:(axis(segment((0, 0, 0.3), (0, 0, 1)))) -> b: angle in 0..pi rest: {rest}
}}"
            )
        };
        let r = run(&src("pi / 2", "(0, 0.4, 0.3)"), Tier::Animation, true);
        assert_eq!(pairs(&r), [("arm", "post")]);
        assert!(r.clashes[0].still && r.clashes[0].rest == 0.0, "{:?}", r.clashes);
        assert_eq!(pairs(&run(&src("0.5", "(0, 0.4, 0.3)"), Tier::Animation, true)), []);
        assert_eq!(pairs(&run(&src("0", "(0.4, 0, 0.3)"), Tier::Animation, true)), []);
        assert_eq!(pairs(&run(&src("0.02", "(0.4, 0, 0.3)"), Tier::Animation, true)), []);
    }

    /// AF-486: two bars share a base. The corner of the upper one goes `y sin b` deep, where
    /// `y (sin b + cos b)` is half the width. No corner and no midpoint of an edge is that deep, so
    /// the rest pose takes the true depth, and a move to the side does not change it.
    #[test]
    fn an_elbow_at_rest_has_its_true_depth() {
        for side in [0.0, 0.013] {
            for (bend, hits) in [(0.08_f64, 0), (0.2, 1), (0.4, 1)] {
                let src = format!(
                    "t = shape {{
  part low = cube((0.1, 0.1, 0.3)) |> move(({side}, 0, -0.15))
  part high = cube((0.1, 0.1, 0.3)) |> move((0, 0, 0.15))
  joint flex = hinge high to:(axis(segment((0, 0, 0), (1, 0, 0)))) -> b: angle in 0..1 rest: {bend}
}}"
                );
                let r = run(&src, Tier::Animation, true);
                assert_eq!(r.clashes.len(), hits, "{side} {bend}");
                let want = 0.05 * bend.sin() / (bend.sin() + bend.cos());
                assert!(r.clashes.iter().all(|c| (c.depth - want).abs() < 5e-4), "{want} {:?}", r.clashes);
            }
        }
    }

    /// A wheel that lies in the road and turns: no motion changes the overlap. As drawn, it
    /// is the seat. From a `rest:` of the slide, it is a warning when nothing turns the wheel,
    /// and when the slide moves too. A `spin` turns with no `animate`.
    #[test]
    fn an_overlap_at_rest_that_no_motion_changes_is_silent() {
        let src = |turn: &str, z: f64, drop: &str, moves: &str| {
            format!(
                "t = shape {{
  part road = cube((2, 1, 0.1)) |> move((0, 0, -0.05))
  part wheel = cyl(0.3, 0.1) |> rotx(pi / 2) |> move((0, 0, {z}))
  joint drop = slide wheel to:(axis(segment((0, 0, {z}), (0, 0, 0)))) -> d: length in 0..0.09 rest: {drop}
  joint turn = {turn} wheel on drop to:(axis(segment((0, -0.1, {z}), (0, 0.1, {z})))) -> a: angle in 0..tau rest: 1
  {moves}
}}"
            )
        };
        let hit = |turn, z, drop, moves, tier| run(&src(turn, z, drop, moves), tier, true).clashes.len();
        let slides = "animate drop over 0..0.09 pingpong";
        assert_eq!(hit("hinge", 0.26, "0", "", Tier::Animation), 0);
        assert_eq!(hit("spin", 0.26, "0", "", Tier::Animation), 0);
        assert_eq!(hit("hinge", 0.35, "0.09", "", Tier::Animation), 1);
        assert_eq!(hit("spin", 0.35, "0.09", "", Tier::Animation), 0);
        assert_eq!(hit("hinge", 0.35, "0.09", "animate turn over 0..tau loop", Tier::Animation), 0);
        assert_eq!(hit("spin", 0.35, "0.09", slides, Tier::Animation), 1);
        assert_eq!(hit("spin", 0.35, "0.09", "", Tier::Mechanism), 1);
    }

    /// AF-419: `animate b` drives the param `b`, and not the joint whose DOF has that name.
    /// The arm stands still, so the animation tier has no clash. With another name for the
    /// param, the line drives the joint, and the arm goes through the post.
    #[test]
    fn a_param_with_the_name_of_a_dof_does_not_move_the_joint() {
        let src = |param: &str| {
            format!(
                "t = shape {{
  param {param}: angle in 0..tau = 0
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  part tip = cube(0.02) |> rotz({param}) |> move((0, 0, 0.9))
  joint sweep = hinge arm to:(axis(segment((0, 0, 0.3), (0, 0, 1)))) -> b: angle in 0..pi rest: 0
  animate b loop period: 2
}}"
            )
        };
        assert_eq!(pairs(&run(&src("b"), Tier::Animation, true)), []);
        assert_eq!(pairs(&run(&src("c"), Tier::Animation, true)), [("arm", "post")]);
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

    // ---- a param that is a size AND drives a joint (AF-64) -----------------
    // The twins are `CLASH_SIZE` to `CLASH_WAVE` in `aitna/bpy/test_geo.py`.

    /// The car stops before the wall at every size.
    fn sized(travel: &str) -> String {
        format!(
            "t = shape {{
  param reach: distance in 0.5..2 = 1
  param turn: ratio in 0..1 = 0
  part wall = box((reach + 0.1, -0.5, -0.5), (reach + 0.2, 0.5, 0.5))
  part car = cube(0.1)
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = turn * {travel}
}}"
        )
    }

    const RAM: &str = "t = shape {
  param ext: ratio in 0..1 = 0
  part wall = box((0.6, -0.5, -0.5), (0.7, 0.5, 0.5))
  part hose = box((0, -0.02, 0.2), (0.1 + ext, 0.02, 0.24))
  part ram = cube(0.1)
  joint go = slide ram to:(segment((0, 0, 0), (1, 0, 0))) -> s = ext
  animate ext pingpong
}";

    const SUNK: &str = "t = shape {
  param reach: distance in 0.5..2 = 1
  param turn: ratio in 0..1 = 0
  part rail = box((-1, -0.5, -1), (4, 0.5, 0))
  part car = cube(0.4 * reach) |> move((0, 0, 0.1 * reach))
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = turn * reach
}";

    const WAVE: &str = "t = shape {
  param size: angle in 0..tau = 0
  param turn: ratio in 0..1 = 0
  let reach: distance = 1.2 - 0.7 * cos(size)
  part wall = box((reach + 0.1, -0.5, -0.5), (reach + 0.2, 0.5, 0.5))
  part car = cube(0.1)
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = (turn * 0.5 + 0.5) * reach
}";

    #[test]
    fn a_size_moves_the_meshes_with_the_joint() {
        assert_eq!(pairs(&run(&sized("reach"), Tier::Mechanism, true)), []);
        // The car goes 0.05 into the wall at every size.
        let r = run(&sized("(reach + 0.1)"), Tier::Mechanism, true);
        assert_eq!(pairs(&r), [("car", "wall")]);
        assert!((r.clashes[0].depth - 0.05).abs() < 1e-3, "{:?}", r.clashes);
        // The car hits only a wall that is nearer than the travel.
        let r = run(&sized("1.4"), Tier::Mechanism, true);
        assert_eq!(pairs(&r), [("car", "wall")]);
    }

    /// The stroke stretches the hose, so each pose is another model, and the motion
    /// is still a motion.
    #[test]
    fn a_stroke_that_rebuilds_a_part_still_clashes() {
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(pairs(&run(RAM, tier, true)), [("ram", "wall")], "{tier:?}");
        }
    }

    /// The seat gets deeper with the size, and no motion creates that depth.
    #[test]
    fn a_seat_that_grows_with_the_size_is_silent() {
        assert_eq!(pairs(&run(SUNK, Tier::Mechanism, true)), []);
    }

    /// Both ends of the domain give the model of the rest.
    #[test]
    fn a_periodic_size_is_a_size() {
        assert_eq!(pairs(&run(WAVE, Tier::Mechanism, true)), []);
    }

    /// A `count` has no value of 2.5, so the sweep asks for whole counts alone.
    #[test]
    fn a_count_that_drives_a_joint_is_swept_at_whole_numbers() {
        let src = "t = shape {
  param n: count in 2..5 = 3
  part post = cube((0.1, 0.1, 0.1)) |> move((0, 0, 2))
  part row = linear(count: n, offset: (0.3, 0, 0)) of { cube(0.1) }
  joint go = slide row to:(segment((0, 0, 0), (1, 0, 0))) -> s = n * 0.1
}";
        let r = run(src, Tier::Mechanism, true);
        assert_eq!(reasons(&r), [], "{:?}", r.not_run);
    }

    #[test]
    fn a_part_that_does_not_build_at_a_size_is_announced() {
        let src = sized("reach").replace("cube(0.1)", "cube(0.1) |> scale(1 / floor(1.5 - reach / 2))");
        let r = run(&src, Tier::Mechanism, true);
        assert_eq!(reasons(&r), [Reason::Error], "{:?}", r.not_run);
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
                clash_samples: ClashSamples { path, domain: 16, search: 0 },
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
        assert_eq!((row.code.as_str(), row.reason), ("W-CLASH", Reason::Budget));
        assert_eq!(row.pairs, [["arm".to_string(), "post".to_string()]]);
        assert!(row.line().contains("NOT FULLY MEASURED (budget)"));
    }

    /// Two channels, one of 12 cycles in the shared loop: 12 samples would
    /// read it at one phase and hold the arm still, so the sweep takes 13.
    #[test]
    fn a_channel_of_many_cycles_is_not_held_still() {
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
        assert_eq!((pairs(&r), reasons(&r)), (vec![("arm", "post")], vec![]));
    }

    #[test]
    fn a_joint_with_no_domain_is_announced_at_the_mechanism_tier() {
        let src = swing("pi").replace(" in 0..pi", "");
        assert_eq!(reasons(&run(&src, Tier::Mechanism, true)), [Reason::NoDomain]);
        assert_eq!(reasons(&run(&src, Tier::Animation, true)), []);
    }

    /// The rows come in steps. Each step holds the rows of the one before, and names the rules
    /// that are left; the complete review is the same with and without them.
    #[test]
    fn the_first_rows_come_before_the_slow_rules() {
        let src = swing("pi").replace("  animate", "  part stray = cube(0.1) |> move((9, 9, 9))\n  animate");
        let none = crate::modules::Resolver::default();
        let shapes = crate::review::Shapes::default();
        let target = crate::review::options::Target {
            src: &src, path: "t.aitna", shape: None, values: "", base_dir: None, resolver: &none,
            tier: Tier::Animation, opts: Default::default(), shapes: &shapes,
        };
        let steps = std::cell::RefCell::new(Vec::new());
        let (_, whole) = target.build(Some(&|shape, r| {
            assert_eq!(shape, "t");
            steps.borrow_mut().push(r);
        })).unwrap();
        let steps = steps.into_inner();
        let left = |r: &Review| r.not_run.iter().map(|n| n.code.clone()).collect::<Vec<_>>();
        assert_eq!(steps.len(), 2);
        assert_eq!(left(&steps[0]), ["I-HIDDEN", "I-LOOSE", "I-SEAM", "W-OVERLAP", "W-FRAME-JUMP", "W-CLASH"]);
        assert_eq!(left(&steps[1]), ["W-FRAME-JUMP", "W-CLASH"]);
        assert!(steps.iter().flat_map(|r| &r.not_run).all(|n| n.reason == Reason::Unfinished));
        assert!(steps[0].advisories.iter().any(|a| a.code == "W-FLOAT"));
        for pair in [&steps[0], &steps[1], &whole].windows(2) {
            assert!(pair[0].advisories.iter().all(|a| pair[1].advisories.contains(a)));
        }
        assert_eq!(pairs(&whole), [("arm", "post")]);
        assert_eq!(target.build(None).unwrap().1.advisories, whole.advisories);
    }

    /// Below the `mechanism` tier the review names each range that it does not sweep.
    #[test]
    fn a_range_that_the_tier_does_not_sweep_is_announced() {
        let still = swing("pi").replace("animate", "# animate");
        assert_ne!(still, swing("pi"));
        assert_eq!(reasons(&run(&still, Tier::Standard, true)), [Reason::Tier]);
        assert_eq!(reasons(&run(&still, Tier::Animation, true)), [Reason::Tier]);
        assert_eq!(reasons(&run(&still, Tier::Mechanism, true)), []);
        // the declared animation moves the joint, and only that tier reads it
        assert_eq!(reasons(&run(&swing("pi"), Tier::Standard, true)), [Reason::Tier]);
        assert_eq!(reasons(&run(&swing("pi"), Tier::Animation, true)), []);
    }

    #[test]
    fn a_review_without_the_source_says_so() {
        assert_eq!(reasons(&run(&swing("pi"), Tier::Animation, false)), [Reason::NoSource]);
        assert_eq!(reasons(&run(&swing("pi"), Tier::Standard, false)), [Reason::Tier]);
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

    pub(super) fn boxed(lo: Vec3, hi: Vec3) -> Island {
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
        let solid = solid_of(&mesh);
        assert_eq!(islands_of(&solid).len(), 1);
        solid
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
