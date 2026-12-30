//! `W-DETACH`: a moving part that slides OFF its mount. The port of
//! `render.py::detach_advisories`.
//!
//! The subject is a GEOMETRY channel: an `animate` line whose param reaches no
//! joint and no material, so each frame builds the model again. `W-CLASH` and
//! `I-CARRY` read the rig and never see such a motion.
//!
//! # The contract
//!
//! For each geometry channel, alone, with every other param at the values of the
//! review:
//!
//! ```text
//! joined(a, b)  ⟺  max( pen(A, B), pen(B, A) ) > eps       at rest
//! moves(a, i)   ⟺  the centre of a's box is over 1e-3 from its rest place
//! apart(a, b, i) ⟺ no surface contact within the tolerance of `W-FLOAT`, and
//!                  neither part inside the other, at sample i
//! W-DETACH      ⟺  joined(a, b)  ∧  exactly one of a, b ever moves
//!                  ∧  apart(a, b, i) for some sample i
//! ```
//!
//! `pen` and `eps` are those of `W-OVERLAP`. Two parts that share VOLUME at rest
//! are one mechanism. Flush contact is not that evidence: a lift that stands on
//! the floor leaves it by design. When both parts move, neither is the mount of
//! the other: two leg groups in antiphase pass through each other and are not
//! joined.
//!
//! The channel is read at `n` phases of one loop, and `n` is a parameter
//! ([`super::Options::detach_samples`]). TIME IS SAMPLED, as in `W-CLASH`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::anim;
use crate::ir::AssetIR;
use crate::mat4::{Mat4, Vec3};
use crate::realize::{realize_value, Mesh};

use super::coverage::{geometry_channels, Motion, NotRun, Reason};
use super::{
    boxes_meet, contact_tolerance, dist, inside, obj_name, overlap_depth, solid_of,
    surfaces_touch, Advisory, Island, Measure, Shapes, Solid, OVERLAP_EPS_FLOOR,
    OVERLAP_EPS_REL,
};

/// How far the centre of a part's box travels before the part "moves": the
/// reference's number.
const MOVED: f64 = 1e-3;

/// The rows of every geometry channel, and what gave no answer.
#[allow(clippy::too_many_arguments)]
pub(super) fn detach(
    ir: &AssetIR,
    motion: &Motion<'_>,
    channels: &[anim::Channel],
    parts: &[(String, Mesh)],
    known: &Shapes,
    solids: &[Arc<Solid>],
    diags: &[f64],
    samples: usize,
) -> (Vec<Advisory>, Vec<NotRun>) {
    let geometry = geometry_channels(ir, channels);
    if geometry.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut joined = Vec::new();
    for a in 0..parts.len() {
        for b in a + 1..parts.len() {
            let eps = OVERLAP_EPS_FLOOR.max(OVERLAP_EPS_REL * diags[a].min(diags[b]));
            let (sa, sb) = (&solids[a], &solids[b]);
            if known.measured(Measure::Joined, sa, sb, eps, || shared_depth(sa, sb, eps)) > eps {
                joined.push((a, b));
            }
        }
    }
    let (mut rows, mut not_run) = (Vec::new(), Vec::new());
    if joined.is_empty() {
        return (rows, not_run);
    }
    let rest = Placed::of(ir);
    let tolerance = contact_tolerance(parts);
    for c in geometry {
        let (found, failed) = sweep(motion, c, &rest, parts, solids, &joined, tolerance, samples);
        rows.extend(found);
        if let Some(why) = failed.first() {
            not_run.push(NotRun {
                code: "W-DETACH".into(),
                reason: Reason::Error,
                msg: format!(
                    "{} of {samples} samples of channel '{}' do not build: {why}",
                    failed.len(),
                    c.name
                ),
                pairs: Vec::new(),
            });
        }
    }
    (rows, not_run)
}

/// `max(floor, D)` of two solids in one frame, 0 for two that share no volume.
fn shared_depth(a: &Island, b: &Island, floor: f64) -> f64 {
    let (Some(ta), Some(tb)) = (&a.bvh, &b.bvh) else { return 0.0 };
    if !boxes_meet(a, b) {
        return 0.0;
    }
    let (band_a, band_b) = ta.overlap_bands(a, tb, b);
    let d = overlap_depth(a, b, &band_a, floor, &|_| false);
    overlap_depth(b, a, &band_b, d, &|_| false)
}

/// The geometry and the rest world of each part, by object name: what a sample
/// compares, so that only a part that changed is realized again.
struct Placed<'a> {
    parts: BTreeMap<String, (&'a serde_json::Value, Mat4)>,
}

impl<'a> Placed<'a> {
    fn of(ir: &'a AssetIR) -> Placed<'a> {
        let owner: HashMap<String, String> = ir
            .parts
            .iter()
            .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
            .collect();
        let worlds = crate::realize::rest_part_worlds(&anim::joints_of(ir), &owner);
        let parts = ir
            .parts
            .iter()
            .map(|p| {
                let w = worlds.get(&p.id).cloned().unwrap_or_else(Mat4::ident);
                (obj_name(&p.id), (&p.geo, w))
            })
            .collect();
        Placed { parts }
    }
}

/// The parts of the joined pairs that one sample changed, by index. `None` in the
/// map is a part that the sample does not have.
fn changed_parts(
    motion: &Motion<'_>,
    channel: &anim::Channel,
    value: f64,
    rest: &Placed<'_>,
    parts: &[(String, Mesh)],
    joined: &[(usize, usize)],
) -> Result<BTreeMap<usize, Option<Island>>, String> {
    let ir = motion.compile(&[(channel.name.as_str(), value)])?;
    let now = Placed::of(&ir);
    let mut changed = BTreeMap::new();
    for &i in joined.iter().flat_map(|(a, b)| [a, b]) {
        if changed.contains_key(&i) {
            continue;
        }
        let name = &parts[i].0;
        let Some((geo, w)) = now.parts.get(name) else {
            changed.insert(i, None);
            continue;
        };
        if rest.parts.get(name).is_some_and(|(g, r)| g == geo && r.m == w.m) {
            continue;
        }
        let _t = crate::timings::span_labelled(crate::timings::Stage::Realize, || {
            format!("W-DETACH {name}")
        });
        let solid = realize_value(geo)?.map(|mut m| {
            m.transform(w);
            solid_of(&m)
        });
        changed.insert(i, solid);
    }
    Ok(changed)
}

/// The rows of one channel, and the refusal of each sample that did not build.
#[allow(clippy::too_many_arguments)]
fn sweep(
    motion: &Motion<'_>,
    channel: &anim::Channel,
    rest: &Placed<'_>,
    parts: &[(String, Mesh)],
    solids: &[Arc<Solid>],
    joined: &[(usize, usize)],
    tolerance: f64,
    samples: usize,
) -> (Vec<Advisory>, Vec<String>) {
    let mid = |s: &Island| -> Vec3 { std::array::from_fn(|d| 0.5 * (s.lo[d] + s.hi[d])) };
    let mut moves = vec![false; parts.len()];
    let mut apart: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let values = anim::sample_channel(channel, 1, samples);
    let mut failed = Vec::new();
    for v in &values {
        let changed = match changed_parts(motion, channel, *v, rest, parts, joined) {
            Ok(c) => c,
            Err(why) => {
                failed.push(why);
                continue;
            }
        };
        for (&i, s) in &changed {
            if let Some(s) = s {
                moves[i] |= dist(mid(s), mid(&solids[i])) > MOVED;
            }
        }
        for &(a, b) in joined {
            if !changed.contains_key(&a) && !changed.contains_key(&b) {
                continue;
            }
            let at = |i: usize| match changed.get(&i) {
                Some(s) => s.as_ref(),
                None => Some(&**solids[i]),
            };
            if let (Some(sa), Some(sb)) = (at(a), at(b)) {
                if !in_contact(sa, sb, tolerance) {
                    *apart.entry((a, b)).or_default() += 1;
                }
            }
        }
    }
    let rows = apart
        .into_iter()
        .filter(|((a, b), _)| moves[*a] != moves[*b])
        .map(|((a, b), n)| {
            let (a, b) = (&parts[a].0, &parts[b].0);
            let mut names = vec![a.clone(), b.clone()];
            names.sort();
            Advisory {
                code: "W-DETACH".into(),
                msg: format!(
                    "parts '{}' and '{}' are joined at rest but lose contact in {n}/{} sampled \
                     frames of '{}' — the moving part slides off its mount. If they're meant to \
                     stay joined, pivot the limb about its hip/joint (rotate) rather than \
                     translating it.",
                    names[0],
                    names[1],
                    values.len(),
                    channel.name
                ),
                parts: names,
            }
        })
        .collect();
    (rows, failed)
}

/// Do the two solids touch, or does one hold the other?
fn in_contact(a: &Island, b: &Island, tolerance: f64) -> bool {
    let grown = (0..3).all(|d| a.lo[d] - tolerance <= b.hi[d] && b.lo[d] - tolerance <= a.hi[d]);
    grown
        && (surfaces_touch(a, b, tolerance)
            || a.verts.first().is_some_and(|&v| inside(b, v))
            || b.verts.first().is_some_and(|&v| inside(a, v)))
}

#[cfg(test)]
mod tests {
    use super::super::coverage::tests::run;
    use super::super::{Review, Tier};

    fn rows(r: &Review) -> Vec<Vec<&str>> {
        r.advisories
            .iter()
            .filter(|a| a.code == "W-DETACH")
            .map(|a| a.parts.iter().map(String::as_str).collect())
            .collect()
    }

    /// A limb whose root sits 0.05 deep in the body. `pose` is its motion.
    fn limb(pose: &str) -> String {
        format!(
            "t = shape {{
  param gait: ratio in 0..1 = 0
  part body = cube((0.4, 0.4, 0.4))
  part limb = cube((0.5, 0.1, 0.1)) |> move((0.4, 0, 0)) |> {pose}
  animate gait pingpong
}}"
        )
    }

    #[test]
    fn a_limb_that_slides_off_its_body_fires() {
        let src = limb("move((gait * 0.3, 0, 0))");
        for tier in [Tier::Animation, Tier::Mechanism] {
            let r = run(&src, tier, true);
            assert_eq!(rows(&r), [["body", "limb"]], "{tier:?}");
            assert!(r.not_run.is_empty(), "{:?}", r.not_run);
        }
        assert!(rows(&run(&src, Tier::Standard, true)).is_empty());
    }

    #[test]
    fn a_limb_that_pivots_on_its_body_is_silent() {
        assert!(rows(&run(&limb("rotz(gait * 0.6)"), Tier::Animation, true)).is_empty());
        assert!(rows(&run(&limb("move((gait * 0.02, 0, 0))"), Tier::Animation, true)).is_empty());
    }

    /// Flush contact is no joint: the lift stands ON the floor and leaves it.
    #[test]
    fn a_lift_that_leaves_the_floor_is_silent() {
        let src = "t = shape {
  param up: ratio in 0..1 = 0
  part floor = cube((1, 1, 0.1))
  part lift = cube((0.2, 0.2, 0.2)) |> move((0, 0, 0.15 + up))
  animate up pingpong
}";
        assert!(rows(&run(src, Tier::Animation, true)).is_empty());
    }

    /// Two groups in antiphase overlap at rest, and neither carries the other.
    #[test]
    fn two_parts_that_both_move_are_not_a_mount() {
        let src = "t = shape {
  param gait: ratio in 0..1 = 0
  part left = cube((0.2, 0.2, 0.2)) |> move((gait, 0, 0))
  part right = cube((0.2, 0.2, 0.2)) |> move((0.1 - gait, 0, 0))
  animate gait pingpong
}";
        assert!(rows(&run(src, Tier::Animation, true)).is_empty());
    }
}
