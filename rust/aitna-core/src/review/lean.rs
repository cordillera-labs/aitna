//! `W-LEAN`: a part that rides a rail and leans the wrong way, so one side of it
//! cuts the surface below and the other side stands clear of it. The reference is
//! `render.py::lean_advisories`.
//!
//! # The contract
//!
//! ```text
//! J        = a `travel` or `slide` joint, at one pose
//! c, t     = the world position of J and its direction of motion
//! X        = the load: the parts that J carries, at any depth of the joint tree
//! H        = the parts that J does not carry and that no other rail carries
//! R(φ)     = the turn by φ about the line through c along t, |φ| ≤ 60°
//! D(φ, h)  = max over x in X of the depth of R(φ)·x in h        [`clash::depth`]
//! tol      = max(1e-4, 0.01 · diagonal of the box of X)
//! S        = { h in H : D(0, h) > tol, and D(φ, h) ≤ tol/2 at some φ }
//! F        = { φ : D(φ, h) ≤ tol/2 for each h in H, a joined h left out }
//! W-LEAN  ⟺  S is not empty, and F is ONE interval that holds neither end of the
//!             range and is at most [`WINDOW`] wide
//! ```
//!
//! A part h with `D(0, h) > tol` that fits at no angle is JOINED to the load: a rail
//! inside its carriage. It says nothing about a lean, so F leaves it out, at this pose
//! and at the later ones. φ takes
//! whole degrees. The poses are the rest pose and then the poses of the `W-CLASH`
//! plan that keep the meshes ([`clash::Plan`]). The first pose that fires is the
//! report.
//!
//! `W-CLASH` subtracts the depth at rest, and this rule reads what it subtracts. So a
//! load that `W-CLASH` reports against a part of S gives no second row: there the
//! motion makes the depth, as when a cleat crosses the end of a side rail.
//!
//! ## Why a window and not a depth
//!
//! The depth at rest alone is no defect: of 354 programs in the repository, 69 hold
//! a jointed part that is deep in another one, and almost all of them are joins that
//! the author made (a pin in a bore, a carriage round its tube). The window asks for
//! the CORRECTION. A load that must stand flat on a surface fits at one angle, and
//! each side cuts the surface when it turns away from there. A load that only strikes
//! something with one side is free over a wide range.
//!
//! ## Why the whole load, and the whole surface
//!
//! One wheel that cuts the road comes free at any turn that lifts it. The wheels of
//! the two sides together leave one angle. In the same way a road of five strips
//! closes the interval only when all its strips count.
//!
//! ## What it does not see
//!
//! A load with one line of contact (a motorcycle) may lean, and is silent. A load that
//! stands on two wheels and cuts nothing is silent, because a jump is legal. A wrong
//! pitch is silent: the turn is about the direction of motion alone.
//!
//! ## The cost
//!
//! Only a pair that is deep pays for a scan. `D` moves by at most `r` for each radian,
//! where `r` is the largest distance of the load from the axis, so a deep angle skips
//! its neighbours. The work is counted as in `W-CLASH`, against the same ceiling.

use std::collections::{HashMap, HashSet};

use crate::ir::AssetIR;
use crate::mat4::{Mat4, Vec3};
use crate::realize::Mesh;
use crate::rigmath;

use super::coverage::{NotRun, Reason};
use super::{aabb, clash, cross, dist, dot, obj_name, solid_of, sub, Advisory, Island};

/// The range of the turn, in degrees.
const RANGE: i32 = 60;
/// The widest interval of fit, in degrees, that is a flat stand.
const WINDOW: i32 = 20;

/// One rail that carries a leaning load.
pub(super) struct Lean {
    pub joint: String,
    /// The parts of S and the parts of the load that cut them, in name order.
    pub parts: Vec<String>,
    pub depth: f64,
    /// The turn that makes the load fit, in degrees.
    pub turn: f64,
    /// The pose, or `None` for the rest pose.
    pub at: Option<String>,
}

/// The ceiling came before the end of the rail.
struct Refused;

/// Has the part a triangle whose box meets the box `at`, which `inv` takes to the
/// frame of the part?
fn near(s: &Island, at: &(Vec3, Vec3), inv: &Mat4) -> bool {
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        inv.xform_point(std::array::from_fn(|d| if i >> d & 1 == 0 { at.0[d] } else { at.1[d] }))
    });
    let (lo, hi) = aabb(&corners);
    s.bvh.as_ref().is_some_and(|b| b.meets(s, lo, hi))
}

/// One rail at one pose.
struct Scene<'a> {
    load: Vec<(&'a str, &'a Island, Mat4)>,
    c: Vec3,
    t: Vec3,
    /// The largest distance of the load from the axis.
    reach: f64,
    ceiling: u64,
}

impl Scene<'_> {
    /// `max(floor, depth)` of one part of the load in the host, after the turn.
    fn part(&self, x: usize, host: &Island, inv: &Mat4, deg: i32, floor: f64, work: &mut u64) -> f64 {
        let turn = Mat4::translate(self.c)
            .matmul(&Mat4::axis_angle(self.t, f64::from(deg).to_radians()))
            .matmul(&Mat4::translate(self.c.map(|v| -v)));
        let (_, solid, w) = &self.load[x];
        let rel = inv.matmul(&turn).matmul(w);
        // The box test costs nothing, and most parts of a scene are far away.
        let (lo, hi) = clash::moved_box(solid, &rel);
        if !clash::boxes_allow(lo, hi, host.lo, host.hi, floor) {
            return floor;
        }
        clash::depth(solid, host, &rel, floor, true, work)
    }

    /// `max(floor, D(deg, host))`.
    fn cut(&self, host: &Island, inv: &Mat4, deg: i32, floor: f64, work: &mut u64) -> Result<f64, Refused> {
        let mut d = floor;
        for x in 0..self.load.len() {
            if *work >= self.ceiling {
                return Err(Refused);
            }
            d = self.part(x, host, inv, deg, d, work);
        }
        Ok(d)
    }

    /// The angles of `among` (ascending) at which the load fits the host.
    fn fits(&self, host: &Island, inv: &Mat4, among: &[i32], fit: f64, work: &mut u64) -> Result<Vec<i32>, Refused> {
        let mut out = Vec::new();
        let mut from = i32::MIN;
        for &deg in among {
            if deg < from {
                continue;
            }
            let d = self.cut(host, inv, deg, fit, work)?;
            if d > fit {
                // No angle nearer than this can fit.
                from = deg + (((d - fit) / self.reach.max(1e-9)).to_degrees().floor().min(200.0) as i32).max(1);
            } else {
                out.push(deg);
            }
        }
        Ok(out)
    }
}

/// Is `f` one interval that holds neither end of the range and is narrow?
fn stands(f: &[i32]) -> bool {
    match (f.first(), f.last()) {
        (Some(&a), Some(&b)) => {
            a > -RANGE && b < RANGE && b - a <= WINDOW && (b - a) as usize + 1 == f.len()
        }
        _ => false,
    }
}

/// Measure each rail of the asset. `locals` holds the meshes in their own frames.
pub(super) fn lean(
    ir: &AssetIR,
    locals: &[(usize, Mesh)],
    plan: Option<&clash::Plan>,
    clashes: &[clash::Clash],
    ceiling: u64,
) -> (Vec<Lean>, Option<NotRun>) {
    let by: HashMap<&str, &crate::ir::JointNode> =
        ir.joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let rail = |j: &str| matches!(by[j].kind.as_str(), "travel" | "slide");
    if !ir.joints.iter().any(|j| rail(&j.id)) {
        return (Vec::new(), None);
    }
    // A joint and the joints above it.
    let chain = |j: Option<&str>| {
        let mut out: Vec<&str> = Vec::new();
        let mut at = j.and_then(|j| by.get(j));
        while let Some(j) = at.filter(|j| !out.contains(&j.id.as_str())) {
            out.push(&j.id);
            at = j.parent.as_deref().and_then(|p| by.get(p));
        }
        out
    };
    let bodies: Vec<(&str, Island, Vec<&str>)> = locals
        .iter()
        .filter(|(_, m)| !m.pos.is_empty())
        .map(|(i, m)| {
            let p = &ir.parts[*i];
            (p.id.as_str(), solid_of(m), chain(p.owner.as_deref()))
        })
        .collect();
    let joints = crate::anim::joints_of(ir);
    let owner: HashMap<String, String> =
        ir.parts.iter().filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o))).collect();
    let mut poses = vec![(ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect(), None)];
    poses.extend(plan.into_iter().flat_map(clash::Plan::same_meshes).map(|(d, l)| (d.clone(), Some(l))));

    let mut work = 0;
    let (mut out, mut refused) = (Vec::new(), Vec::new());
    let mut done: HashSet<&str> = HashSet::new();
    let mut joined: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (dofs, at) in &poses {
        let jw = rigmath::joint_worlds(&joints, dofs);
        let pw = rigmath::part_worlds(&joints, &owner, dofs);
        let place = |id: &str| pw.get(id).cloned().unwrap_or_else(Mat4::ident);
        for j in ir.joints.iter().filter(|j| rail(&j.id)) {
            let Some(w) = jw.get(&j.id).filter(|_| !done.contains(j.id.as_str())) else { continue };
            let c = w.xform_point([0.0; 3]);
            let tip = if j.kind == "travel" {
                [0.0, 0.0, 1.0]
            } else {
                std::array::from_fn(|d| j.axis.get(d).copied().unwrap_or(0.0))
            };
            let t = sub(w.xform_point(tip), c);
            let len = dot(t, t).sqrt();
            let carried = |b: &(&str, Island, Vec<&str>)| b.2.contains(&j.id.as_str());
            let load: Vec<_> =
                bodies.iter().filter(|b| carried(b)).map(|b| (b.0, &b.1, place(b.0))).collect();
            if load.is_empty() || len < 1e-12 {
                continue;
            }
            let (mut lo, mut hi, mut reach) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], 0.0f64);
            let (mut back, mut front) = (f64::INFINITY, f64::NEG_INFINITY);
            for (_, s, m) in &load {
                for v in &s.verts {
                    let p = m.xform_point(*v);
                    let r = cross(sub(p, c), t);
                    reach = reach.max(dot(r, r).sqrt() / len);
                    let s = dot(sub(p, c), t) / len;
                    (back, front) = (back.min(s), front.max(s));
                    for d in 0..3 {
                        lo[d] = lo[d].min(p[d]);
                        hi[d] = hi[d].max(p[d]);
                    }
                }
            }
            let tol = 1e-4_f64.max(0.01 * dist(lo, hi));
            // The box of the cylinder that the load sweeps in a whole turn. A part with no
            // triangle in it is clear of the load, or holds the load at every angle.
            let swept = {
                let end = |s: f64, d: usize| c[d] + s * t[d] / len;
                let r = |d: usize| reach * (1.0 - (t[d] / len).powi(2)).max(0.0).sqrt();
                let lo: Vec3 = std::array::from_fn(|d| end(back, d).min(end(front, d)) - r(d));
                let hi: Vec3 = std::array::from_fn(|d| end(back, d).max(end(front, d)) + r(d));
                (lo, hi)
            };
            let above = chain(Some(&j.id));
            let joined = joined.entry(j.id.as_str()).or_default();
            let mut hosts: Vec<_> = bodies
                .iter()
                .filter(|b| !carried(b) && !joined.contains(b.0) && !b.2.iter().any(|k| rail(k) && !above.contains(k)))
                .map(|b| (b.0, &b.1, place(b.0).ortho_inverse()))
                .filter(|(_, s, inv)| near(s, &swept, inv))
                .collect();
            // The small ones first: they narrow the angles that the large ones scan.
            hosts.sort_by_key(|h| h.1.tris.len());
            let scene = Scene { load, c, t, reach, ceiling };
            match one(&scene, &hosts, tol, joined, &mut work) {
                Ok(None) => {}
                // `W-CLASH` has the pair: the motion makes this depth.
                Ok(Some((parts, ..)))
                    if clashes.iter().any(|k| k.parts.iter().all(|p| parts.contains(p))) => {}
                Ok(Some((parts, depth, turn))) => {
                    done.insert(&j.id);
                    out.push(Lean { joint: j.id.clone(), parts, depth, turn, at: at.map(str::to_string) });
                }
                Err(Refused) => {
                    done.insert(&j.id);
                    refused.push(j.id.as_str());
                }
            }
        }
    }
    let not_run = (!refused.is_empty()).then(|| NotRun {
        code: "W-LEAN".into(),
        reason: Reason::Budget,
        msg: format!(
            "the ceiling of this tier ({ceiling} contact triangles) left the load of {} joint(s) \
             unmeasured at some pose ({})",
            refused.len(),
            refused.iter().take(4).copied().collect::<Vec<_>>().join(", ")
        ),
        pairs: Vec::new(),
    });
    (out, not_run)
}

type Hosts<'a> = [(&'a str, &'a Island, Mat4)];

/// `(parts, depth, turn)` of a load that leans.
fn one<'a>(
    s: &Scene,
    hosts: &Hosts<'a>,
    tol: f64,
    joined: &mut HashSet<&'a str>,
    work: &mut u64,
) -> Result<Option<(Vec<String>, f64, f64)>, Refused> {
    let all: Vec<i32> = (-RANGE..=RANGE).collect();
    let mut open = all.clone();
    let (mut depth, mut struck) = (0.0f64, Vec::new());
    for (h, (name, host, inv)) in hosts.iter().enumerate() {
        let d = s.cut(host, inv, 0, tol, work)?;
        if d <= tol {
            continue;
        }
        let f = s.fits(host, inv, &open, 0.5 * tol, work)?;
        if f.is_empty() {
            let rest: Vec<i32> = all.iter().copied().filter(|k| !open.contains(k)).collect();
            if s.fits(host, inv, &rest, 0.5 * tol, work)?.is_empty() {
                joined.insert(name);
                continue;
            }
            return Ok(None);
        }
        open = f;
        struck.push(h);
        depth = depth.max(d);
    }
    if struck.is_empty() {
        return Ok(None);
    }
    for (h, (name, host, inv)) in hosts.iter().enumerate() {
        if !struck.contains(&h) && !joined.contains(name) {
            open = s.fits(host, inv, &open, 0.5 * tol, work)?;
        }
    }
    if !stands(&open) {
        return Ok(None);
    }
    let mut parts: Vec<String> = Vec::new();
    for &h in &struck {
        let (name, host, inv) = &hosts[h];
        parts.push(obj_name(name));
        for x in 0..s.load.len() {
            if s.part(x, host, inv, 0, tol, work) > tol {
                parts.push(obj_name(s.load[x].0));
            }
        }
    }
    parts.sort();
    parts.dedup();
    Ok(Some((parts, depth, 0.5 * f64::from(open[0] + open[open.len() - 1]))))
}

/// The advisory of one lean.
pub(super) fn advisory(l: &Lean) -> Advisory {
    let at = l.at.as_deref().map(|a| format!(" (at {a})")).unwrap_or_default();
    Advisory {
        code: "W-LEAN".into(),
        parts: l.parts.clone(),
        msg: format!(
            "the load of joint '{}' leans the wrong way{at}: one side cuts ~{:.3} into the surface \
             and the other side stands clear. It fits after a turn of about {:.0}° about the \
             direction of motion. Correct the sign or the size of the lean.",
            l.joint, l.depth, l.turn
        ),
    }
}

#[cfg(test)]
mod tests {
    use crate::review::coverage::tests::{run, run_with};
    use crate::review::{Options, Tier};

    /// A car on a road with a bank of 22°. `road` and `car` are the parts, and `roll` is
    /// the lean of the car: `-bank` is correct.
    fn track(road: &str, car: &str, roll: &str) -> String {
        format!(
            "track = shape {{
  param pace: ratio in 0..1 = 0
  let bank: angle = 22°
{road}
  let line: Path = polyline([(-15, -5, 5 * tan(bank) + 0.02), (15, -5, 5 * tan(bank) + 0.02)])
{car}
  joint run = travel car to:line -> t = pace
  joint lean = hinge car on run to:(axis(segment((0, 0, -1), (0, 0, 1)))) -> roll = {roll}
  animate pace loop period: 6
}}"
        )
    }

    const ROAD: &str = "  part road = loft(polyline([(-20, 0, 0), (20, 0, 0)]), polyline([(-20, -10, 10 * tan(bank)), (20, -10, 10 * tan(bank))])) |> thicken(0.2)";
    /// The same road as two strips that meet under the middle of the car.
    const STRIPS: &str = "  part low = loft(polyline([(-20, 0, 0), (20, 0, 0)]), polyline([(-20, -5, 5 * tan(bank)), (20, -5, 5 * tan(bank))])) |> thicken(0.2)
  part high = loft(polyline([(-20, -5, 5 * tan(bank)), (20, -5, 5 * tan(bank))]), polyline([(-20, -10, 10 * tan(bank)), (20, -10, 10 * tan(bank))])) |> thicken(0.2)";
    const CAR: &str = "  part car = box((-2, -0.9, 0), (2, 0.9, 1.2)) |> rotz(-pi / 2) |> rotx(-pi / 2)";

    fn leans(src: &str) -> Vec<(Vec<String>, String)> {
        let r = run(src, Tier::Animation, true);
        r.advisories.into_iter().filter(|a| a.code == "W-LEAN").map(|a| (a.parts, a.msg)).collect()
    }

    /// The car of AF-240. The message holds the correction: two times the bank.
    #[test]
    fn a_car_with_the_wrong_sign_of_the_lean_is_reported() {
        let rows = leans(&track(ROAD, CAR, "bank"));
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].0, ["car", "road"]);
        assert!(rows[0].1.contains("a turn of about -44°"), "{}", rows[0].1);
    }

    #[test]
    fn a_car_that_stands_on_its_road_is_silent() {
        assert_eq!(leans(&track(ROAD, CAR, "-bank")), []);
        assert_eq!(leans(&track(STRIPS, CAR, "-bank")), []);
    }

    /// Against one strip the car is free on the other side. The strips together close
    /// the interval.
    #[test]
    fn a_road_of_strips_is_one_surface() {
        let rows = leans(&track(STRIPS, CAR, "bank"));
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert!(rows[0].1.contains("a turn of about -44°"), "{}", rows[0].1);
    }

    /// A car that is sunk into its road with the correct lean fits at no angle. The
    /// depth is a fault, and it is not a lean.
    #[test]
    fn a_sunk_car_does_not_lean() {
        let car = CAR.replace("-0.9, 0)", "-0.9, -0.15)");
        assert_eq!(leans(&track(ROAD, &car, "-bank")), []);
    }

    /// The rule knows no vehicle: a tray that slides on a tilted deck gives the same row.
    #[test]
    fn a_tray_on_a_tilted_deck_is_reported() {
        let ramp = |tilt: &str| {
            format!(
                "ramp = shape {{
  param run: ratio in 0..1 = 0.2
  part deck = cube((3, 1.2, 0.1)) |> move((0, 0, -0.05)) |> rotx(18°)
  part tray = cube((0.5, 0.8, 0.12)) |> move((-1, 0, 0.065)) |> rotx({tilt})
  joint ride = slide tray to:segment((-1, 0, 0), (1, 0, 0)) -> s = run
  animate run pingpong
}}"
            )
        };
        let rows = leans(&ramp("-18°"));
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].0, ["deck", "tray"]);
        assert!(rows[0].1.contains("a turn of about 36°"), "{}", rows[0].1);
        assert_eq!(leans(&ramp("18°")), []);
    }

    /// A carriage round its tube is a join.
    #[test]
    fn a_carriage_round_its_tube_is_silent() {
        let src = "t = shape {
  param s: ratio in 0..1 = 0.3
  let line: Path = polyline([(-1, 0, 0), (1, 0, 0)])
  part tube = cylinder(r: 0.05, h: 2) |> roty(pi / 2)
  part car = cube((0.2, 0.3, 0.2))
  joint run = travel car to:line -> t = s
  animate s pingpong
}";
        assert_eq!(leans(src), []);
    }

    /// A narrow wheel that leans is a motorcycle: it has no flat stand.
    #[test]
    fn a_thin_wheel_may_lean() {
        let car = "  part car = cylinder(r: 0.35, h: 0.1) |> rotx(pi / 2) |> move((0, 0, 0.33)) |> rotz(-pi / 2) |> rotx(-pi / 2)";
        assert_eq!(leans(&track(ROAD, car, "-bank + 0.3")), []);
    }

    /// The ceiling leaves a row, and never a silent pass.
    #[test]
    fn the_ceiling_is_announced() {
        let opts = Options { clash_ceiling: Some(1), ..Options::default() };
        let r = run_with(&track(ROAD, CAR, "bank"), Tier::Animation, true, opts);
        assert!(r.advisories.iter().all(|a| a.code != "W-LEAN"));
        assert!(r.not_run.iter().any(|n| n.code == "W-LEAN"), "{:?}", r.not_run);
    }
}
