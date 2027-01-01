//! The animation baker — `animate` channels resolved, classified, and sampled
//! into the node-space curves a glTF animation replays.
//!
//! This is the Rust half of the export path `aitna/bpy/render.py` drives:
//! `resolve_channels` (which bucket a channel name falls in), `_loop_timebase`
//! (the shared loop period), `sweep_values` (a channel's value at each phase),
//! and `drive_rig`'s coupled branch (re-assemble at the driver value, read every
//! target joint's DOF). The pose math itself is NOT re-implemented here — it is
//! [`crate::rigmath`], already pinned by `aitna/golden/rigmath_golden.json`.
//!
//! The output record ([`AnimBake`]) is the `aitna anim --json` contract
//! `grammar_freeze/anim_equiv.py` grades, field for field.
//!
//! # The four channel buckets (survey S2 §1)
//!
//! | bucket | test | meaning |
//! |---|---|---|
//! | `joint_keyed` | the name IS a joint | keyframe that joint's node directly |
//! | `coupled` | the name is a DRIVER of >= 1 joint | re-assemble per phase, read each target joint's DOF |
//! | `material` | the name reaches a `finish … with:` material | an appearance channel — glTF core has no material animation, so it never reaches a node. A `coupled` name that also reaches one is in both |
//! | `geom` | none of the above | a param with no joint behind it, that a part reads |
//!
//! A `coupled`, a `material` or a `geom` channel can also place, turn or scale a PART.
//! [`part_plan`] finds that from the compiled parts, and the clip then holds a node track
//! for each such part ([`crate::part_motion`]). The bucket does not change with it, because
//! the reference has the same four.
//!
//! # Two contracts that look like bugs and are not
//!
//! * **The phase step is `i / n`, never `i / (n - 1)`.** The last sample sits
//!   ONE step short of a full cycle, so a `loop` clip does not double-key the
//!   identical start and end pose. A player that held both would stutter for one
//!   frame at the seam.
//! * **A periodless clip runs for [`DEFAULT_PERIOD`] seconds per cycle.** The
//!   Python reference used to inherit whatever Blender's scene fps happened to
//!   be, which is not a value the source program states. One constant, stated
//!   here, is the single authority (RATIFIED, DECISIONS.md).

mod together;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use crate::compile::Params;
use crate::curve::PathRead;
use crate::ast::{Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::dof_reach::{part_reach, PartReach, Slim};
use crate::easing::{self, Ease};
use crate::eval::Env;
use crate::ir::{AssetIR, JointNode};
use crate::mat4::Mat4;
use crate::part_motion::{self, PartTrack, Snapshot};
use crate::shape_motion::{self, Pose, Skin, WeightTrack};
use crate::rigmath::{self, ChannelMeta, Joint, JointKind};
use together::Mix;

/// Phases sampled per channel in the `aitna anim --json` dump. PRIME on
/// purpose: a `pingpong` fold is symmetric about the half cycle, and a
/// composite sample count can align a bug with that symmetry and read as a
/// pass. `grammar_freeze/anim_equiv.py` pins the same number.
pub const N_PHASES: usize = 17;

/// Re-exported so a reader of this module finds the periodless-clip constant
/// where the clip is built. It is DECLARED next to [`rigmath::loop_timebase`],
/// which is what returns `None` and sends a caller here, and it has a Python
/// twin there (`aitna/rigmath.py::DEFAULT_PERIOD`) — one number, stated once
/// per language.
pub use crate::rigmath::{KeyRate, DEFAULT_PERIOD, MAX_KEYS};

// --------------------------------------------------------------------------- //
//  the resolved channel                                                        //
// --------------------------------------------------------------------------- //

/// Which of the four buckets a channel resolved into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    JointKeyed,
    Coupled,
    Material,
    Geom,
}

/// One resolved `animate` channel: everything the sweep needs, plus where it
/// routes.
#[derive(Clone)]
pub struct Channel {
    pub name: String,
    pub bucket: Bucket,
    /// The joints this channel actuates — one for `joint_keyed` (`name` is that joint or
    /// its DOF), the driven set for `coupled`, empty otherwise.
    pub targets: Vec<String>,
    /// `kind` / `domain` / `mode`, the three fields [`rigmath::sweep_value`]
    /// reads.
    pub meta: ChannelMeta,
    /// Seconds per cycle, or `None` when the channel declares neither `period:`
    /// nor `rate:`.
    pub period: Option<f64>,
    /// The evaluated shaping curve, or `None` for no `ease:`.
    pub ease: Option<Ease>,
    /// The clip of the program that holds the line.
    pub clip: Option<ClipOf>,
    /// The steps of a line that a `sequence` makes. Else empty.
    pub(crate) steps: Rc<[StepLine]>,
    /// It moves the node of a part that no joint moves ([`part_plan`]).
    pub carries: bool,
}

impl Channel {
    /// What tells two channels apart: one joint can have a line in each of two clips.
    fn key(&self) -> (String, Option<String>) {
        (self.name.clone(), self.clip.as_ref().map(|c| c.name.clone()))
    }
}

/// The channels of one clip ([`Channel::key`]).
type Members = BTreeSet<(String, Option<String>)>;

/// A clip of the program, with the time that ALL its lines give it. A line that moves no node is
/// one of them, so the parts of a clip that go into a file in two ways have one length.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipOf {
    /// `gripper__grab` for the clip `grab` of the instance `gripper`.
    pub name: String,
    pub t: Option<f64>,
    pub once: bool,
}

/// The `aitna anim --json` record for one asset.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct AnimBake {
    pub shape: String,
    pub channels: Buckets,
    pub loop_secs: Option<f64>,
    pub n_phases: usize,
    pub channel_cyc: BTreeMap<String, i64>,
    pub channel_curve: BTreeMap<String, Vec<f64>>,
    pub joint_curves: BTreeMap<String, Vec<Vec<f64>>>,
    pub rest_pose: BTreeMap<String, Vec<f64>>,
    pub clips: Vec<Clip>,
}

/// The four-way bucketing, by name.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Buckets {
    pub joint_keyed: Vec<String>,
    pub coupled: Vec<String>,
    pub material: Vec<String>,
    pub geom: Vec<String>,
}

/// One synthetic named clip (a `--clip NAME=chan,chan` split).
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub name: String,
    pub members: Vec<String>,
    pub member_joints: Vec<String>,
    pub loop_secs: Option<f64>,
    /// Every joint this clip does NOT drive, held at its rest world matrix —
    /// `bake_clips`'s `_restore_hold` contract, so a cross-fade to another clip
    /// returns those joints to rest instead of freezing them mid-motion.
    pub rest_hold: BTreeMap<String, Vec<f64>>,
}

/// One non-fatal animation finding.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Advisory {
    pub code: String,
    pub channel: String,
    pub message: String,
}

// --------------------------------------------------------------------------- //
//  ease expressions                                                            //
// --------------------------------------------------------------------------- //

/// Evaluate an `ease:` EXPRESSION to its curve, or `None` when the expression
/// does not denote one.
///
/// An `Ease` is not an [`crate::eval::Val`] — no corpus construct passes a curve
/// around as a value — so this walks the syntax rather than calling
/// [`Env::eval`], and uses `Env` only for the NUMERIC arguments
/// (`bezier(0.05, 0, 0.15, 1)`) and for the name hops
/// ([`Env::def_expr`] / [`Env::module_def_expr`]).
///
/// The forms, mirroring `evaluator.py`'s `_ev_Name` / `_ev_FieldAcc` / `call`:
/// a family name (`sine`, bare = its `.inOut` view), a family variant
/// (`sine.inOut`), a constructor call (`bezier` / `steps` / `stops`), an algebra
/// call (`reverse` / `remap` / `clamp` / `smoothstep` / `then`, and the
/// pipe form of the three maps), a `let`-bound name (`punch_ease`), and
/// an imported module member (`fx.breathe`).
pub fn eval_ease(node: &Expr, env: &mut Env, depth: usize) -> Option<Ease> {
    eval_ease_at(node, env, depth, true)
}

pub use crate::easing::{ease_position_words, ease_word_msg};

/// [`eval_ease`] with `at_pos`: is `node` at an Ease position? There an easing
/// word is its curve first. Below a `let` hop it is not: the name scopes as in
/// the reference evaluator (a binding first, the family second), so
/// `ease: tame` over `let tame: Ease = quad` reads a `let quad` when one exists.
fn eval_ease_at(node: &Expr, env: &mut Env, depth: usize, at_pos: bool) -> Option<Ease> {
    if depth > 16 {
        return None; // a self-referential `let` — refuse rather than recurse
    }
    match &node.kind {
        ExprKind::Name(id) => {
            let family = easing::FAMILIES.contains(&id.as_str());
            if family && at_pos {
                return easing::family(id, "inOut");
            }
            match env.at_def(id, |env, def| eval_ease_at(def, env, depth + 1, false)) {
                Some(curve) => curve,
                None if family => easing::family(id, "inOut"),
                None => None,
            }
        }
        ExprKind::Field(base, member) => {
            // `sine.inOut` — a variant view off a family. Below a `let` hop a
            // binding of the family's name wins, and a variant view off it is
            // no curve (the reference reads `.out` off the binding's value).
            if let ExprKind::Name(fam) = &base.kind {
                if easing::FAMILIES.contains(&fam.as_str())
                    && easing::VARIANTS.contains(&member.as_str())
                    && (at_pos || env.def_expr(fam).is_none())
                {
                    return easing::family(fam, member);
                }
                // `fx.breathe` — an imported module's own `let breathe: Ease`.
                // Its own names resolve in the scope of that module.
                let curve = |env: &mut Env, def: &Expr| eval_ease_at(def, env, depth + 1, false);
                if let Some(curve) = env.at_module_def(fam, member, curve) {
                    return curve;
                }
            }
            None
        }
        ExprKind::Call { head, pos, .. } => {
            let ExprKind::Name(h) = &head.kind else { return None };
            let num = |env: &mut Env, e: &Expr| -> Option<f64> {
                match env.eval(e).ok()? {
                    crate::eval::Val::Num(n) => Some(n.f()),
                    _ => None,
                }
            };
            match h.as_str() {
                "bezier" => {
                    if pos.len() < 4 {
                        return None;
                    }
                    let a = num(env, &pos[0])?;
                    let b = num(env, &pos[1])?;
                    let c = num(env, &pos[2])?;
                    let d = num(env, &pos[3])?;
                    Some(easing::bezier(a, b, c, d))
                }
                "steps" => Some(easing::steps(crate::signatures::built_count("steps", "", num(env, pos.first()?)?).ok()?)),
                "stops" => {
                    // one list/tuple argument, or the values spread positionally.
                    let items: Vec<Expr> = match pos.first().map(|e| &e.kind) {
                        Some(ExprKind::List(xs)) | Some(ExprKind::Vec(xs)) if pos.len() == 1 => {
                            xs.clone()
                        }
                        _ => pos.clone(),
                    };
                    let mut vs = Vec::with_capacity(items.len());
                    for it in &items {
                        vs.push(num(env, it)?);
                    }
                    Some(easing::stops(&vs))
                }
                "reverse" => Some(easing::reverse(eval_ease_at(pos.first()?, env, depth + 1, at_pos)?)),
                // the scalar maps lifted over time (opsem §9, DECISIONS
                // 2026-10-21): the Ease is first, then `lo` and `hi`.
                "remap" | "clamp" | "smoothstep" => {
                    let e = eval_ease_at(pos.first()?, env, depth + 1, at_pos)?;
                    let lo = num(env, pos.get(1)?)?;
                    let hi = num(env, pos.get(2)?)?;
                    match h.as_str() {
                        "remap" => Some(easing::remap(e, lo, hi)),
                        "clamp" => Some(easing::clamp(e, lo, hi)),
                        // an edge of zero width has no ramp: the reference raises
                        _ if lo == hi => None,
                        _ => Some(easing::smoothstep(e, lo, hi)),
                    }
                }
                "then" => {
                    let a = eval_ease_at(pos.first()?, env, depth + 1, at_pos)?;
                    let b = eval_ease_at(pos.get(1)?, env, depth + 1, at_pos)?;
                    Some(easing::then(a, b))
                }
                _ => None,
            }
        }
        // `e |> clamp(0, 1)`: the pipe is the call with the subject inserted
        // first (`evaluator.py` `_ev_Pipe`, the texture-head branch). Only the
        // three maps take a piped subject, as in the reference.
        ExprKind::Pipe(subj, right) => {
            let ExprKind::Call { head, pos, named } = &right.kind else { return None };
            let ExprKind::Name(h) = &head.kind else { return None };
            if !matches!(h.as_str(), "remap" | "clamp" | "smoothstep") {
                return None;
            }
            let mut p2 = Vec::with_capacity(pos.len() + 1);
            p2.push((**subj).clone());
            p2.extend(pos.iter().cloned());
            let call = ExprKind::Call { head: head.clone(), pos: p2, named: named.clone() }
                .spanned(node.span);
            eval_ease_at(&call, env, depth + 1, at_pos)
        }
        _ => None,
    }
}

// --------------------------------------------------------------------------- //
//  timebase + sweep                                                            //
// --------------------------------------------------------------------------- //

/// The number of FULL cycles a channel of period `p` completes over the shared
/// loop `t` — `render.drive_rig`'s `cyc` closure. No period, or no shared loop,
/// means exactly one cycle.
///
/// The rounding is HALF-TO-EVEN, matching Python's `round()`. A period that
/// divides the loop an exact half-integer number of times is the only input
/// where half-away-from-zero would answer differently, and it does occur
/// (two channels at `period: 2` and `period: 3` give `t = 6`, `t/p = 3` and
/// `2` — but `period: 4` against `t = 6` gives `1.5`).
pub fn channel_cycles(period: Option<f64>, t: Option<f64>) -> i64 {
    match (t, period) {
        (Some(t), Some(p)) if p != 0.0 => round_half_even(t / p).max(1.0) as i64,
        _ => 1,
    }
}

fn round_half_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

/// Round to 9 decimal places, the precision the dump publishes a driver value
/// at (`ROUND` in `grammar_freeze/anim_equiv.py`, itself
/// `aitna/golden/rigmath_golden.json`'s).
///
/// The dump QUANTIZES a coupled channel's driver value before re-assembling at
/// it, so the joint curves it reports are the ones the published driver numbers
/// actually produce. Without that, a reader who replays the dump's own
/// `channel_curve` gets a pose the dump's own `joint_curves` disagrees with, by
/// the last few decimals — a discrepancy with no cause a reader could find.
/// The glTF writer does NOT quantize; it has no serialized driver value to stay
/// consistent with.
///
/// Formatting and re-parsing is the definition, not a trick: it rounds the
/// exact decimal expansion half-to-even, which is what Python's `round(x, 9)`
/// does.
pub fn round9(x: f64) -> f64 {
    let v: f64 = format!("{x:.9}").parse().unwrap_or(x);
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// One channel's sampled curve: `n` values at phases `(i / n) * cycles`.
pub fn sample_channel(ch: &Channel, cycles: i64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let phase = (i as f64 / n as f64) * cycles as f64;
            rigmath::sweep_value(&ch.meta, phase, ch.ease.as_ref().map(|e| {
                let f: &dyn Fn(f64) -> f64 = &**e;
                f
            }))
        })
        .collect()
}

/// The same sweep, CLOSED: `n + 1` values, the last at phase `cycles` exactly.
///
/// That last value is the LOOP POINT. A `loop` or `pingpong` channel has
/// completed a whole number of cycles there, so it equals value 0 again, and a
/// player wrapping `0 → duration` finds no jump. A `once` channel instead
/// reaches its domain's `hi`, which is where it is meant to stop.
///
/// The open form ([`sample_channel`]) is what the differential dump publishes —
/// it must not double-key the seam. The closed form is what a glTF sampler
/// needs — it must key the seam exactly once, at the end.
pub fn sample_channel_closed(ch: &Channel, cycles: f64, n: usize) -> Vec<f64> {
    (0..=n)
        .map(|i| {
            let phase = (i as f64 / n as f64) * cycles;
            rigmath::sweep_value(
                &ch.meta,
                phase,
                ch.ease.as_ref().map(|e| {
                    let f: &dyn Fn(f64) -> f64 = &**e;
                    f
                }),
            )
        })
        .collect()
}

/// The keyframe TIME, in seconds, of phase index `i` of `n` over a clip of
/// `loop_secs` — the seconds axis a glTF sampler's `input` accessor carries.
///
/// `i / n` (not `i / (n - 1)`), so the last key sits one step short of the seam
/// and the loop closes onto key 0 without a duplicated pose.
pub fn keyframe_time(i: usize, n: usize, loop_secs: f64) -> f64 {
    (i as f64 / n as f64) * loop_secs
}

/// Re-exported beside the clip it measures — see [`DEFAULT_PERIOD`].
pub use crate::rigmath::clip_duration;

/// Probe points across ONE cycle for the `W-ANIM-DEAD` test. Odd, and not a
/// factor of any keyframe count this module uses, so the probe cannot land on
/// the same phases twice.
const DEAD_PROBE: usize = 33;

/// Every channel whose value never moves ACROSS ITS OWN CYCLE — the
/// `W-ANIM-DEAD` set.
///
/// The test is on the sampled values, not on the declaration: a channel can
/// declare a domain, a mode and a period and still resolve to one constant (a
/// zero-width domain, an `ease` that flattens it, a coupled DOF expression that
/// ignores its driver). `checker.py:2450`'s static heuristic has a false-flag
/// history, so this asks the numbers instead.
///
/// It samples ONE cycle, NOT the emitted keyframes, and that distinction is
/// load-bearing. A keyframe set spans `cyc` cycles of the shared loop, so when
/// `cyc` is a multiple of the key count every key lands on the same phase and
/// a perfectly healthy channel reads as constant. `gear_spinner_beacon` does
/// exactly that: `period: 3` against a 51-second loop gives `cyc = 17`, which
/// is the differential dump's own sample count. Sampling the CYCLE has no such
/// resonance — it is the question "does this channel move at all", asked
/// directly.
pub fn dead_channels(channels: &[&Channel]) -> Vec<Advisory> {
    let mut out = Vec::new();
    for c in channels {
        let vs = sample_channel(c, 1, DEAD_PROBE);
        let Some(&first) = vs.first() else { continue };
        // a coupled channel that also feeds a material is in the list twice
        let told = out.iter().any(|a: &Advisory| a.channel == c.name);
        if !told && vs.iter().all(|v| (v - first).abs() <= 1e-12) {
            out.push(Advisory {
                code: "W-ANIM-DEAD".into(),
                channel: c.name.clone(),
                message: format!(
                    "animate '{}': every sampled value across one cycle is {first} — \
                     this channel animates nothing",
                    c.name
                ),
            });
        }
    }
    out
}

// --------------------------------------------------------------------------- //
//  the bake                                                                    //
// --------------------------------------------------------------------------- //

/// A channel's declaration as the `animate` line states it — `domain` keeps the
/// PRESENT/ABSENT distinction the merge with the param's own meta needs (an
/// absent range lets the param's declared domain survive; a present one wins). It is
/// the `over` range as the author writes it; a joint gives its own ([`JointNode::sweep`]).
#[derive(Clone)]
pub(crate) struct RawAnim {
    pub(crate) name: String,
    pub(crate) mode: String,
    pub(crate) domain: Option<(f64, f64)>,
    pub(crate) period: Option<f64>,
    pub(crate) ease: Option<Ease>,
    /// The path of the clip that holds the line: the instances from the root, and its name.
    pub(crate) clip: Option<Vec<String>>,
    /// The motions of a line that a `sequence` makes ([`lower_sequence`]). Else empty.
    pub(crate) steps: Rc<[StepLine]>,
}

/// What one step of a `sequence` gives to one joint or param.
#[derive(Clone)]
pub(crate) struct StepLine {
    /// The second at which the step starts, and its length.
    pub(crate) start: f64,
    pub(crate) secs: f64,
    /// The clip, where the step names one.
    pub(crate) clip: Option<String>,
    /// The line with its range, its mode and its period, each one stated.
    pub(crate) line: RawAnim,
    /// The `ease:` as it is on the wire.
    pub(crate) label: Option<String>,
}

impl StepLine {
    fn period(&self) -> f64 {
        self.line.period.unwrap_or(DEFAULT_PERIOD)
    }

    fn meta(&self) -> ChannelMeta {
        ChannelMeta { kind: None, domain: self.line.domain, mode: Some(self.line.mode.clone()) }
    }

    /// The step on the wire. `scale` gives a range in the unit of the channel.
    pub(crate) fn wire(&self, scale: &dyn Fn((f64, f64)) -> (f64, f64)) -> crate::ir::StepRec {
        let (lo, hi) = scale(self.line.domain.unwrap_or((0.0, 0.0)));
        crate::ir::StepRec {
            start: self.start,
            secs: self.secs,
            clip: self.clip.clone(),
            mode: self.line.mode.clone(),
            domain: [lo, hi],
            period: self.period(),
            ease: self.label.clone().filter(|s| !s.is_empty()),
        }
    }

    /// The value at the second `s` of the step. From its end on, the value there: a line that
    /// repeats and has just run a whole cycle holds the end of that cycle.
    fn at(&self, s: f64) -> f64 {
        let ease = self.line.ease.as_ref().map(|e| {
            let f: &dyn Fn(f64) -> f64 = &**e;
            f
        });
        let meta = self.meta();
        let phase = s.clamp(0.0, self.secs) / self.period();
        let whole = (phase - phase.round()).abs() < 1e-9;
        let phase = if whole { phase.round() } else { phase };
        if rigmath::restarts(&meta) {
            if whole && s >= self.secs - 1e-9 {
                return rigmath::sweep_end(&meta, ease);
            }
            crate::branch::note(|| phase.floor());
        }
        rigmath::sweep_value(&meta, phase, ease)
    }

    /// The seconds of the sequence where the line has a corner: its start, its end, where a `once`
    /// line stops, and where a `pingpong` turns.
    fn corners(&self) -> impl Iterator<Item = f64> + '_ {
        let step = match self.line.mode.as_str() {
            "once" => self.period(),
            "pingpong" => self.period() / 2.0,
            _ => f64::INFINITY,
        };
        let most = if self.line.mode == "once" { 1 } else { MAX_KEYS };
        let turns = (1..=most).map(move |k| k as f64 * step).take_while(|s| *s < self.secs - 1e-9);
        turns.chain([0.0, self.secs]).map(|s| self.start + s)
    }
}

/// The value of a sequence at the second `t`: that of the last step that has started, and before
/// the first one, the value with which it starts (the rule of the starting value).
fn sequence_at(steps: &[StepLine], t: f64) -> f64 {
    let k = steps.iter().rposition(|s| s.start <= t + 1e-9).unwrap_or(0);
    crate::branch::note(|| k as f64);
    steps[k].at(t - steps[k].start)
}

/// One step: the name of its clip, and each line with the name that the source gives it.
type Step = (Option<String>, Vec<(RawAnim, Option<String>)>);

/// The lines of the `sequence` `name`, one for each joint or param that its clips move
/// (operational semantics §9.3.3). Each is an ordinary `once` line, whose `ease:` runs the steps. So the
/// export, the review, the tables, an instance and a part that moves read it as any other line.
///
/// `lines` are the lines of the clips, with their ranges stated ([`stated`]).
fn lower_sequence(name: &str, steps: &[Step]) -> Vec<RawAnim> {
    let mut rows: Vec<(String, Vec<StepLine>)> = Vec::new();
    let mut start = 0.0;
    for (clip, lines) in steps {
        let once = lines.iter().filter(|l| l.0.mode == "once").map(|l| l.0.period.unwrap_or(DEFAULT_PERIOD));
        let Some(secs) = once.reduce(f64::max) else { continue }; // the checker refuses it
        for (line, label) in lines {
            let step = StepLine { start, secs, clip: clip.clone(), line: line.clone(), label: label.clone() };
            match rows.iter_mut().find(|r| r.0 == line.name) {
                Some(row) => row.1.push(step),
                None => rows.push((line.name.clone(), vec![step])),
            }
        }
        start += secs;
    }
    let total = start;
    let row = |(channel, steps): (String, Vec<StepLine>)| {
        let ends = steps.iter().filter_map(|s| s.line.domain).flat_map(|(a, b)| [a, b]);
        let (lo, hi) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let steps: Rc<[StepLine]> = steps.into();
        let run = steps.clone();
        let ease: Ease = Rc::new(move |u| {
            if hi > lo { (sequence_at(&run, u * total) - lo) / (hi - lo) } else { 0.0 }
        });
        RawAnim {
            name: channel,
            mode: "once".into(),
            domain: Some((lo, hi)),
            period: Some(total),
            ease: Some(ease),
            clip: Some(vec![name.to_string()]),
            steps,
        }
    };
    rows.into_iter().map(row).collect()
}

/// The joint that `animate name` drives directly, or `None`: a joint comes first, then a
/// param, then the DOF of a joint. Two joints with that DOF name, or a coupled DOF, give
/// none (the checker refuses both) — `evaluator.py::animated_joint` (AF-304).
pub(crate) fn animated_joint(body: &[Stmt], name: &str) -> Option<String> {
    let rel = crate::relations::analyze_shape_relations(body);
    let joints = || {
        body.iter().filter_map(|s| match &s.kind {
            StmtKind::Joint { name, dof, .. } if !rel.dead_joint_names.contains(name) => {
                Some((name, dof))
            }
            _ => None,
        })
    };
    if joints().any(|(j, _)| j == name) {
        return Some(name.to_string());
    }
    if body.iter().any(|s| matches!(&s.kind, StmtKind::Param { name: n, .. } if n == name)) {
        return None;
    }
    let mut named = joints().filter(|(_, dof)| match dof {
        Some(crate::ast::Dof::Param { name: d, .. } | crate::ast::Dof::Coupled { name: d, .. }) => d == name,
        None => false,
    });
    match (named.next(), named.next()) {
        (Some((j, Some(crate::ast::Dof::Param { .. }))), None) => Some(j.clone()),
        _ => None,
    }
}

/// The joints that the path `left.shoulder` names: the joint `shoulder` of the shape in the part
/// `left`. Where `left` is an array, it is that joint of each copy, as in `finish left.arm`.
pub(crate) fn member_joints<'j>(joints: &'j [JointNode], path: &'j str) -> impl Iterator<Item = &'j JointNode> {
    joints.iter().filter(move |j| {
        // `bays::0__unit::swing`: the name of a part, and for an array the number of the copy
        let after = |id: &'j str| id.strip_prefix("::").or_else(|| id.strip_prefix("__"));
        let mut rest = Some(j.id.as_str());
        for (k, name) in path.split('.').enumerate() {
            if k > 0 {
                rest = rest.and_then(after);
                while let Some(next) = rest.map(|r| r.trim_start_matches(|c: char| c.is_ascii_digit())) {
                    match after(next).filter(|_| Some(next) != rest) {
                        Some(inner) => rest = Some(inner),
                        None => break,
                    }
                }
            }
            rest = rest.and_then(|r| r.strip_prefix(name));
        }
        rest == Some("")
    })
}

/// The declared `animate` lines, evaluated, and then the lines of each `sequence` —
/// `evaluator.py::shape_animations`. A line of a step with no name is only in its sequence.
///
/// `joints` are the built joints of the shape: a line for a joint of an instance takes its range there.
pub(crate) fn shape_animations(body: &[Stmt], env: &mut Env, joints: &[JointNode]) -> Vec<RawAnim> {
    let mut out = Vec::new();
    let mut labels = Vec::new();
    for st in body {
        let StmtKind::Animate { name, domain, mode, period, rate, ease, clip } = &st.kind else {
            continue;
        };
        let dom = crate::compile::domain_range_expr(domain.as_ref(), env);
        // period (s/cycle) wins; rate (cycles/s) is its reciprocal.
        let num = |env: &mut Env, e: &Expr| match env.eval(e) {
            Ok(crate::eval::Val::Num(n)) => Some(n.f()),
            _ => None,
        };
        let period_v = if let Some(p) = period {
            num(env, p)
        } else if let Some(r) = rate {
            match num(env, r) {
                Some(r) if r != 0.0 => Some(1.0 / r),
                _ => None,
            }
        } else {
            None
        };
        let ease_v = ease.as_ref().and_then(|e| eval_ease(e, env, 0));
        out.push(RawAnim {
            name: name.clone(),
            mode: mode.clone().unwrap_or_default(),
            domain: dom,
            period: period_v,
            ease: ease_v,
            clip: clip.as_ref().map(|c| vec![c.name.clone()]),
            steps: Rc::new([]),
        });
        labels.push(ease.as_ref().and_then(crate::compile::ease_label));
    }
    let in_clip = |l: &RawAnim, clip: &str| l.clip.as_ref().is_some_and(|c| c[0] == clip);
    let mut sequences = Vec::new();
    for st in body {
        let StmtKind::Sequence { name, steps } = &st.kind else { continue };
        let steps: Vec<_> = (steps.iter())
            .map(|s| {
                let own = out.iter().zip(&labels).filter(|(l, _)| in_clip(l, &s.name));
                let own: Vec<_> = own.map(|(l, label)| (stated(l.clone(), body, env, joints), label.clone())).collect();
                ((!s.name.contains(' ')).then(|| s.name.clone()), own)
            })
            .collect();
        sequences.extend(lower_sequence(name, &steps));
    }
    out.retain(|l| l.clip.as_ref().is_none_or(|c| !c[0].contains(' ')));
    out.extend(sequences);
    out
}

/// `line` with its range and its mode stated: the defaults that a channel takes later
/// ([`resolve_channels`], [`plays_once`]). The range of a joint is that of its DOF, in its own unit.
fn stated(mut line: RawAnim, body: &[Stmt], env: &mut Env, joints: &[JointNode]) -> RawAnim {
    let (kind, own) = match animated_joint(body, &line.name) {
        None if crate::vocab::is_member(&line.name) => {
            let own = member_joints(joints, &line.name).next().and_then(|j| Some((j.sweep(None)?, j.dof_scale)));
            (None, own.map(|((lo, hi), k)| (lo / k, hi / k)))
        }
        Some(j) => {
            let dof = body.iter().find_map(|s| match &s.kind {
                StmtKind::Joint { name, dof: Some(crate::ast::Dof::Param { domain, .. }), .. } if *name == j => Some(domain),
                _ => None,
            });
            (None, dof.and_then(|d| crate::compile::domain_range(d, env)))
        }
        None => param_metas(body, env).remove(&line.name).unwrap_or((None, None)),
    };
    let own = line.domain.or(own);
    if line.mode.is_empty() {
        let mode = match (kind.as_deref(), own) {
            (Some("angle"), _) => "loop",
            (_, Some(_)) => "pingpong",
            _ => "once",
        };
        line.mode = mode.into();
    }
    line.domain = own.or(Some((0.0, 2.0 * std::f64::consts::PI)));
    line
}

/// A declared param's animation-relevant meta: its `kind` word and its RANGE
/// domain. A CHOICE-set domain is not a range, so it reads as `None`.
type ParamMeta = (Option<String>, Option<(f64, f64)>);

/// `name → (kind, range domain)` for the shape's own `param` declarations. A
/// CHOICE-set domain is not a range, so it reads as `None` — the same answer
/// `rigmath::sweep_value` gets from the reference, which tests the domain for
/// being a 2-tuple.
fn param_metas(body: &[Stmt], env: &mut Env) -> HashMap<String, ParamMeta> {
    let mut out = HashMap::new();
    for st in body {
        if let StmtKind::Param { name, kind, domain, .. } = &st.kind {
            let dom = match domain {
                Some(Domain::Range(_)) => crate::compile::domain_range(domain, env),
                _ => None,
            };
            out.insert(name.clone(), (kind.clone(), dom));
        }
    }
    out
}

/// The set of param names that flow into any `finish … with:` MATERIAL — the
/// appearance channels (`evaluator.py::material_drivers`).
fn material_drivers(body: &[Stmt]) -> BTreeSet<String> {
    let params: BTreeSet<String> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    let mut out = BTreeSet::new();
    let fns = crate::sem::fnmap(body);
    for st in body {
        let StmtKind::Finish { material, inside, .. } = &st.kind else { continue };
        for m in [material, inside].into_iter().flatten() {
            for n in crate::sem::ref_closure_thru_fns(body, m, &fns) {
                if params.contains(&n) {
                    out.insert(n);
                }
            }
        }
    }
    out
}

/// The `animate` lines of the instances in the assembly, at each depth —
/// `evaluator.py::assembly_animations`.
///
/// A sub-shape's own `animate` rides its instance: a clock hand keeps turning when the
/// HOST shape is the build target. The compile puts the line on the joint
/// ([`crate::ir::JointNode::animate`]), and each instance copies its joints, so the joint
/// of each copy is a channel of its own. The joints of `body` itself have declared lines.
fn assembly_animations(body: &[Stmt], ir: &AssetIR) -> Vec<RawAnim> {
    let own: BTreeSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Joint { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let stamps = |j: &'_ JointNode| -> Vec<RawAnim> {
        let line = |s: &crate::ir::Stamp| RawAnim {
            name: j.id.clone(),
            domain: j.sweep(s.0.domain),
            ..(*s.0).clone()
        };
        j.animate.iter().filter(|_| !own.contains(j.id.as_str())).map(line).collect()
    };
    ir.joints.iter().flat_map(stamps).collect()
}

/// Refuse two clips with one name in the file: the instance `a` with a clip `b__c`, and its
/// instance `b` with a clip `c`. The copies of one layout share the path of a clip, and they
/// play together. Refuse too a clip of each of two instances that moves one clock: all instances
/// of a shape share the clock, so a player cannot run the clip of one of them alone
/// (`clips.py::one_clip_for_each_name`, `one_home_for_each_clock`).
pub(crate) fn check_clip_paths(body: &[Stmt], joints: &[JointNode], clocks: &[Clock]) -> Result<(), String> {
    let own = body.iter().filter_map(|s| match &s.kind {
        StmtKind::Animate { clip: Some(c), .. } if !c.name.contains(' ') => Some(vec![c.name.clone()]),
        StmtKind::Sequence { name, .. } => Some(vec![name.clone()]),
        _ => None,
    });
    let stamps = joints.iter().flat_map(|j| &j.animate).filter_map(|s| s.0.clip.clone());
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let moved = clocks.iter().filter_map(|c| c.line.0.clip.clone());
    for path in own.chain(stamps).chain(moved) {
        let name = path.join("__");
        let first = seen.entry(name.clone()).or_insert_with(|| path.clone());
        if *first != path {
            return Err(crate::vocab::clip_twice(&name, first, &path));
        }
    }
    let mut homes: HashMap<&str, &[String]> = HashMap::new();
    for c in clocks {
        let Some(path) = c.line.0.clip.as_deref() else { continue };
        let first = *homes.entry(&c.name).or_insert(path);
        if first[..first.len() - 1] != path[..path.len() - 1] {
            return Err(crate::vocab::clip_of_two(&c.name, first, path));
        }
    }
    Ok(())
}

/// A param that the shape of an instance animates, where the call gives it no value.
///
/// The `animate` line belongs to the shape, so all copies that leave the param out show one
/// motion: a clock is ONE channel of the assembly, at each depth. A compile gives it a
/// value by its name, as it does for a param of the outermost shape. The joint of a copy
/// has its line on the joint ([`JointNode::animate`]) and needs no clock.
///
/// A param that has a line in each of two clips is two clocks with one name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Clock {
    /// `gun.flex`, or `arms.gun.flex` for the shape `gun` of an imported file `arms.aitna`.
    pub(crate) name: String,
    line: crate::ir::Stamp,
    kind: Option<String>,
    domain: Option<(f64, f64)>,
    paints: bool,
    reach: PartReach,
    /// The meta of the param, as the wire has it for a param of the outermost shape.
    param: serde_json::Value,
}

impl Clock {
    /// `src` and `source` are the text and the path of the file of the shape. The file is a
    /// part of the name, because two files can have a shape of one name
    /// (`evaluator.py::clock_name`).
    pub(crate) fn name(src: &str, source: Option<&str>, shape: &str, param: &str) -> String {
        let plain = crate::vocab::plain(shape);
        let own = plain.rsplit('.').next().unwrap_or(&plain);
        match source.filter(|_| !crate::eval::in_entry_file(src)).and_then(|s| Path::new(s).file_stem()?.to_str()) {
            Some(file) => format!("{file}.{own}.{param}"),
            None => format!("{own}.{param}"),
        }
    }

    /// What tells two clocks apart.
    pub(crate) fn key(&self) -> (&str, Option<&[String]>) {
        (&self.name, self.line.0.clip.as_deref())
    }

    /// The clock in the host of the instance `name`.
    pub(crate) fn of_instance(self, name: &str) -> Clock {
        Clock { line: self.line.of_instance(name), ..self }
    }

    /// Does the instance `name` of this shape add nothing to this clock? A line in a clip
    /// belongs to its instance, and all instances share a line outside.
    pub(crate) fn holds(&self, name: &str) -> bool {
        self.line.0.clip.as_ref().is_none_or(|path| path.len() == 2 && path[0] == name)
    }
}

/// The params that `body` animates, without the lines that drive a joint directly.
pub(crate) fn own_clocks(body: &[Stmt]) -> impl Iterator<Item = &str> {
    let param = |n: &str| body.iter().any(|s| matches!(&s.kind, StmtKind::Param { name, .. } if name == n));
    body.iter().filter_map(move |s| match &s.kind {
        StmtKind::Animate { name, .. } if param(name) && animated_joint(body, name).is_none() => {
            Some(name.as_str())
        }
        _ => None,
    })
}

/// The clock of each param in `names` (`param → clock`) of the shape `body`.
pub(crate) fn clocks_of(
    body: &[Stmt],
    program: &[Stmt],
    imports: &crate::compile::Imports,
    names: &HashMap<String, String>,
) -> Vec<Clock> {
    if names.is_empty() {
        return Vec::new();
    }
    let mut env = Env::from_body(body);
    env.add_file_lets(program);
    for (alias, m) in imports.iter() {
        env.add_import(alias, m);
    }
    let params = param_metas(body, &mut env);
    let mats = material_drivers(body);
    let rows = crate::compile::shape_params(body, program, imports).unwrap_or_default();
    let clock = |a: RawAnim| {
        let name = names.get(&a.name)?.clone();
        let (kind, domain) = params.get(&a.name).cloned().unwrap_or((None, None));
        Some(Clock {
            name,
            kind,
            domain: a.domain.or(domain),
            paints: mats.contains(&a.name),
            reach: part_reach(body, program, imports.all(), &a.name),
            param: rows[&a.name].clone(),
            line: crate::ir::Stamp(std::rc::Rc::new(a)),
        })
    };
    shape_animations(body, &mut env, &[]).into_iter().filter_map(clock).collect()
}

/// The channels that the copies in `ir` have, for a client that plays the model: the rows of
/// `channels` and of `params` that the wire has for the outermost shape alone. `None` when no
/// copy moves by itself.
pub(crate) fn copy_channels(ir: &AssetIR) -> Option<serde_json::Value> {
    let row = |name: &str, a: &RawAnim, domain: Option<(f64, f64)>, joint: Option<&JointNode>| {
        let mut row = serde_json::json!({ "name": name, "mode": a.mode, "domain": domain, "period": a.period });
        if let Some(path) = &a.clip {
            row["clip"] = path.join("__").into();
        }
        if !a.steps.is_empty() {
            let scale = |d| joint.and_then(|j| j.sweep(Some(d))).unwrap_or(d);
            row["steps"] = a.steps.iter().map(|s| serde_json::json!(s.wire(&scale))).collect();
        }
        row
    };
    let joints = ir.joints.iter().filter(|j| j.id.contains("::"));
    // the wire has the lines of the outermost shape itself, also one for a joint of an instance
    let on_wire = |j: &JointNode, a: &RawAnim| {
        let clip = a.clip.as_ref().map(|p| p.join("__"));
        ir.channels.iter().any(|c| c.name == j.id && c.clip == clip)
    };
    let joints = joints.flat_map(|j| {
        let own = j.animate.iter().filter(move |s| !on_wire(j, &s.0));
        own.map(move |s| row(&j.id, &s.0, j.sweep(s.0.domain), Some(j)))
    });
    let clocks = ir.clocks.iter().map(|c| row(&c.name, &c.line.0, c.domain, None));
    let channels: Vec<_> = joints.chain(clocks).collect();
    let params: BTreeMap<_, _> = ir.clocks.iter().map(|c| (&c.name, &c.param)).collect();
    (!channels.is_empty()).then(|| serde_json::json!({ "channels": channels, "params": params }))
}

/// The channels of the clocks of `ir`. A clock that turns a joint and paints is two
/// channels, as in [`resolve_channels`].
fn clock_channels(ir: &AssetIR) -> Vec<Channel> {
    let mut out = Vec::new();
    for k in &ir.clocks {
        let targets = clock_joints(ir, &k.name);
        let bucket = match (targets.is_empty(), k.paints) {
            (false, _) => Bucket::Coupled,
            (true, true) => Bucket::Material,
            (true, false) => Bucket::Geom,
        };
        let line = &k.line.0;
        let meta = ChannelMeta { kind: k.kind.clone(), domain: k.domain, mode: Some(line.mode.clone()) };
        let c = Channel {
            name: k.name.clone(),
            bucket,
            targets,
            meta,
            period: line.period,
            ease: line.ease.clone(),
            clip: line.clip.as_ref().map(|p| ClipOf { name: p.join("__"), t: None, once: false }),
            steps: line.steps.clone(),
            carries: false,
        };
        let paint = (bucket == Bucket::Coupled && k.paints)
            .then(|| Channel { bucket: Bucket::Material, targets: Vec::new(), ..c.clone() });
        out.push(c);
        out.extend(paint);
    }
    out
}

/// The joints that the clock `name` moves.
fn clock_joints(ir: &AssetIR, name: &str) -> Vec<String> {
    ir.joints.iter().filter(|j| j.clocks.contains(name)).map(|j| j.id.clone()).collect()
}

/// The joints whose DOF reads the channel `name`: a param of the shape, or a clock.
fn driven_joints(ir: &AssetIR, name: &str) -> Option<Vec<String>> {
    let clock = || Some(clock_joints(ir, name)).filter(|j| !j.is_empty());
    ir.drivers.get(name).cloned().or_else(clock)
}

/// The joint records the pose math reads, off a compiled IR.
pub fn joints_of(ir: &AssetIR) -> Vec<Joint> {
    ir.joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: vec3_or_zero(&j.pivot),
            axis: vec3_or_zero(&j.axis),
            path_pieces: j.path_pieces.clone(),
            rail_turn: j.rail_turn,
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect()
}

fn vec3_or_zero(v: &[f64]) -> [f64; 3] {
    [
        v.first().copied().unwrap_or(0.0),
        v.get(1).copied().unwrap_or(0.0),
        v.get(2).copied().unwrap_or(0.0),
    ]
}

/// Resolve every `animate` channel of `body` into its bucket + sweep metadata.
///
/// The lines of the instances come after the declared ones: those that move a joint
/// ([`assembly_animations`]), and those that move a param ([`clock_channels`]). An instance's
/// line whose name a DECLARED channel already covers is dropped, matching the reference's
/// "channels declared here win" rule.
fn resolve_channels(body: &[Stmt], env: &mut Env, ir: &AssetIR) -> Vec<Channel> {
    let (joints, drivers) = (&ir.joints, &ir.drivers);
    let stamps = assembly_animations(body, ir);
    let rig_names: BTreeSet<&str> = joints.iter().map(|j| j.id.as_str()).collect();
    let params = param_metas(body, env);
    let mats = material_drivers(body);
    let mut anims = shape_animations(body, env, joints);
    // the compile put a line for a joint of an instance on that joint, so it is in `stamps`
    anims.retain(|a| !crate::vocab::is_member(&a.name));
    for a in &mut anims {
        a.domain = crate::compile::animated_range(body, joints, &a.name, a.domain);
    }
    let declared: BTreeSet<String> = anims.iter().map(|a| a.name.clone()).collect();
    anims.extend(stamps.into_iter().filter(|a| !declared.contains(&a.name)));
    let mut out = Vec::with_capacity(anims.len());
    for a in anims {
        let (kind, pdom) = params.get(&a.name).cloned().unwrap_or((None, None));
        // `{**param_meta, **animate_line}`: the animate line's own range wins;
        // an ABSENT range lets the param's declared domain survive.
        let domain = a.domain.or(pdom);
        let meta = ChannelMeta { kind, domain, mode: Some(a.mode.clone()) };
        let (bucket, targets) = if rig_names.contains(a.name.as_str()) {
            (Bucket::JointKeyed, vec![a.name.clone()])
        } else if let Some(j) = animated_joint(body, &a.name).filter(|j| rig_names.contains(j.as_str())) {
            // the channel keeps the name of the DOF; the target is the joint
            (Bucket::JointKeyed, vec![j])
        } else if let Some(ds) = drivers.get(&a.name) {
            let targets: Vec<String> =
                ds.iter().filter(|d| rig_names.contains(d.as_str())).cloned().collect();
            if targets.is_empty() {
                (Bucket::Geom, Vec::new())
            } else {
                (Bucket::Coupled, targets)
            }
        } else if mats.contains(&a.name) {
            (Bucket::Material, Vec::new())
        } else {
            (Bucket::Geom, Vec::new())
        };
        let c = Channel {
            name: a.name,
            bucket,
            targets,
            meta,
            period: a.period,
            ease: a.ease,
            steps: a.steps,
            clip: a.clip.map(|p| ClipOf { name: p.join("__"), t: None, once: false }),
            carries: false,
        };
        // One clock can turn an arm AND blink a lamp: a coupled channel that feeds
        // a material is a material channel too.
        let blink = (bucket == Bucket::Coupled && mats.contains(&c.name))
            .then(|| Channel { bucket: Bucket::Material, targets: Vec::new(), ..c.clone() });
        out.push(c);
        out.extend(blink);
    }
    out.extend(clock_channels(ir));
    let named = |c: &Channel| c.clip.as_ref().map(|c| c.name.clone());
    let names: BTreeSet<String> = out.iter().filter_map(named).collect();
    for name in names {
        let mut lines: Vec<&mut Channel> =
            out.iter_mut().filter(|c| named(c).as_ref() == Some(&name)).collect();
        // One `once` line makes the clip play one time. It ends with its longest `once` line,
        // and a line that repeats runs until then. There a line with no period has its own.
        if lines.iter().any(|c| plays_once(c)) {
            lines.iter_mut().for_each(|c| c.period = c.period.or(Some(DEFAULT_PERIOD)));
        }
        let end = lines.iter().filter(|c| plays_once(c)).filter_map(|c| c.period).reduce(f64::max);
        let t = end.or_else(|| loop_secs(&lines.iter().map(|c| &**c).collect::<Vec<_>>()));
        for c in &mut lines {
            c.clip = Some(ClipOf { name: name.clone(), t, once: end.is_some() });
        }
    }
    out
}

/// The shared loop period over a channel set — the rational lcm of the declared
/// periods, `None` when none of them declares one.
pub fn loop_secs(channels: &[&Channel]) -> Option<f64> {
    let ps: Vec<f64> = channels.iter().filter_map(|c| c.period).collect();
    rigmath::loop_timebase(&ps)
}

/// The compile inputs of a coupled channel's per-key re-entry: everything but
/// the one bound channel.
///
/// `params` is the session's slider binding. Each key binds `params` plus the
/// channel, so the key compiles the design that the caller sees. A key that
/// bound the channel alone would compile every other param at its default.
#[derive(Clone, Copy)]
pub struct PhaseArgs<'a> {
    pub params: &'a Params,
    pub shape: &'a str,
    pub body: &'a [Stmt],
    pub src: &'a str,
    pub source: Option<&'a str>,
    pub program: &'a [Stmt],
    pub base_dir: Option<&'a Path>,
    pub resolver: &'a crate::modules::Resolver,
    /// The clip that a live view plays ([`in_view`]). `None` is the first one.
    pub view: Option<&'a str>,
}

impl<'a> PhaseArgs<'a> {
    /// The same compile of a shape that lost statements ([`Slim`]).
    fn cut<'b>(&self, s: &'b Slim) -> PhaseArgs<'b>
    where
        'a: 'b,
    {
        PhaseArgs { body: &s.body, program: &s.program, resolver: &s.resolver, ..*self }
    }
}

/// The joint rests of the shape compiled with ONE channel bound to one value,
/// memoized by that binding (live-edit plan, step 2).
///
/// A memo serves ONE source state with ONE param binding (`PhaseArgs::params`).
/// The key therefore holds the channel and the value only. The tracks and the clip
/// of one build share a memo ([`Motion`]). Do not share it between two bindings.
///
/// A coupled channel re-enters the compile once per key. A compile is a pure
/// function of its input, so two keys that bind the same value get the same
/// IR: the closing key of a seamless loop repeats the first one, and a
/// ping-pong curve visits each value twice. The memo key is the value's f64
/// BIT pattern, so a hit is an identical input and the output stays the same
/// bit for bit (plan §7). The new values of a curve go to
/// [`crate::compile::joint_rests`] together, which needs one compile for all of
/// them where the channel moves DOFs and nothing else.
#[derive(Default)]
pub struct PhaseMemo {
    rests: HashMap<(String, u64), HashMap<String, f64>>,
    /// The signature ([`crate::branch`]) of the evaluation behind each of `rests`.
    branches: HashMap<(String, u64), u64>,
    /// The channels that need a compile for each value.
    alone: BTreeSet<String>,
    /// Per channel, the shape without the statements that no joint needs
    /// ([`crate::dof_reach::joints_only`]). `None` where the full shape is compiled.
    slim: HashMap<String, Option<Slim>>,
    /// The channels whose slim shape gave the rests of a second full compile.
    proved: BTreeSet<String>,
    /// Per channel, that second value and its rests, until the slim shape gives them.
    proof: HashMap<String, (f64, HashMap<String, f64>)>,
    /// The channels whose slim shape needs a compile for each value.
    single: BTreeSet<String>,
    /// Per channel, a value and the rests of a FULL compile there. Each compile of a
    /// `slim` body gives them again, or the body is not used.
    known: HashMap<String, Known>,
    /// The parts of a compile at a binding of some channels, against those at rest.
    parts: HashMap<Vec<(String, u64)>, Snapshot>,
    /// The bindings of `parts` that a FULL compile gave, until `slim_parts` is known.
    full: Vec<Binding>,
    /// The shape without the parts that no channel reaches
    /// ([`crate::dof_reach::parts_only`]), and its compile at rest. `Some(None)` where the
    /// full shape is compiled.
    slim_parts: Option<Option<(Slim, AssetIR)>>,
    /// The candidate for `slim_parts`, its compile at rest, and the bindings of `full`
    /// that it must still give again.
    trial: Option<(Slim, AssetIR, Vec<Binding>)>,
    /// What the clock of an instance ([`Clock`]) can change other than through a joint.
    clocks: HashMap<String, PartReach>,
    /// The channels behind each name that is a [`Mix`].
    mixes: HashMap<String, Vec<(Channel, f64)>>,
    /// The most morph targets that a part gets. 0 leaves the motion of a shape out, and the
    /// client builds the model again for it.
    morphs: usize,
}

/// The full compiles that a slim body must give again before the memo uses it.
const PROOFS: usize = 4;

/// What one compile of the joints alone gave ([`PhaseMemo::slim_step`]).
enum SlimStep {
    /// The rests at the first values, and their signatures.
    Rests(Vec<HashMap<String, f64>>, Vec<u64>),
    /// No new value: the compile was a comparison.
    Checked,
    /// Only the full shape can answer.
    No,
}

struct Known {
    value: f64,
    rests: HashMap<String, f64>,
    /// Did the memo bind the value itself? The compile of the caller reads the exact
    /// number of the author, and its rests can differ in the last bit.
    bound: bool,
}

impl PhaseMemo {
    /// Does each value of the channel cost a compile, of the full shape or of the slim one?
    fn one_by_one(&self, channel: &str) -> bool {
        self.alone.contains(channel) || self.single.contains(channel)
    }

    /// Make sure that the memo holds the rests at each value of `curve`.
    fn fill(&mut self, a: &PhaseArgs<'_>, channel: &str, curve: &[f64]) -> Result<(), String> {
        while self.step(a, channel, curve, false)? {}
        Ok(())
    }

    /// [`PhaseMemo::fill`], and the signatures too. A record switches the memo of the
    /// `fn` calls off, so only the search for the jumps asks for it.
    fn fill_signed(&mut self, a: &PhaseArgs<'_>, channel: &str, curve: &[f64]) -> Result<(), String> {
        while self.step(a, channel, curve, true)? {}
        Ok(())
    }

    /// The compile that the caller has is a full compile at the value that each channel
    /// has at rest.
    fn learn(&mut self, a: &PhaseArgs<'_>, ir: &AssetIR) {
        self.learn_clocks(ir);
        let params = ir.params.as_object().into_iter().flatten();
        for (name, p) in params.filter(|(n, _)| ir.drivers.contains_key(*n)) {
            let bound = a.params.get(name).map(|v| v.f());
            if let Some(v) = bound.or_else(|| p["default"].as_f64()) {
                let rests = ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect();
                self.known.entry(name.clone()).or_insert(Known { value: v, rests, bound: false });
            }
        }
    }

    fn learn_clocks(&mut self, ir: &AssetIR) {
        self.clocks = ir.clocks.iter().map(|c| (c.name.clone(), c.reach)).collect();
    }

    fn known_at(&mut self, channel: &str, value: f64, rests: &HashMap<String, f64>) {
        let known = || Known { value, rests: rests.clone(), bound: true };
        self.known.entry(channel.to_string()).or_insert_with(known);
    }

    fn slim_of(&mut self, a: &PhaseArgs<'_>, channel: &str) -> Option<&Slim> {
        if !self.slim.contains_key(channel) {
            let names = self.params_of(channel);
            let slim = crate::dof_reach::joints_only(a.body, a.program, a.base_dir, a.resolver, &names);
            self.slim.insert(channel.to_string(), slim);
        }
        self.slim[channel].as_ref()
    }

    /// Take the channels of `m` for one more channel.
    fn add_mix(&mut self, m: &Mix) {
        self.mixes.entry(m.name.clone()).or_insert_with(|| m.lines.clone());
    }

    /// The params that `channel` binds: its own, or those of a [`Mix`].
    fn params_of<'n>(&'n self, channel: &'n str) -> Vec<&'n str> {
        self.mixes.get(channel).map_or(vec![channel], |m| m.iter().map(|(c, _)| c.name.as_str()).collect())
    }

    /// One compile for the joint rests at `values` of `channel`.
    fn compile_rests(
        &self,
        a: &PhaseArgs<'_>,
        channel: &str,
        values: &[f64],
    ) -> Result<Vec<HashMap<String, f64>>, String> {
        let rows: Vec<Vec<crate::exactnum::Num>> = values
            .iter()
            .map(|v| match self.mixes.get(channel) {
                Some(lines) => together::values_at(lines, *v).into_iter().map(Into::into).collect(),
                None => vec![(*v).into()],
            })
            .collect();
        crate::compile::joint_rests_together(
            a.shape, a.body, a.src, a.source, a.params, a.program, a.base_dir, a.resolver,
            &self.params_of(channel), &rows,
        )
    }

    /// The second full compile that [`PhaseMemo::slim_step`] compares. `false` where the
    /// slim shape needs none, or the memo has it.
    fn proof_step(&mut self, a: &PhaseArgs<'_>, channel: &str, new: &[f64]) -> bool {
        if self.proved.contains(channel)
            || self.proof.contains_key(channel)
            || !self.known.contains_key(channel)
            || !self.slim_of(a, channel).is_some_and(|s| s.touches)
        {
            return false;
        }
        let v = new[new.len() * 3 / 8];
        let Ok(mut rests) = self.compile_rests(a, channel, &[v]) else {
            return false;
        };
        self.proof.insert(channel.to_string(), (v, rests.remove(0)));
        true
    }

    /// The rests from ONE compile of the joints alone, at all of `new` or at the first of
    /// them, with the signatures when `signed`.
    fn slim_step(&mut self, a: &PhaseArgs<'_>, channel: &str, new: &[f64], signed: bool) -> SlimStep {
        self.slim_of(a, channel);
        let (Some(known), Some(Some(cut))) = (self.known.get(channel), self.slim.get(channel)) else {
            return SlimStep::No;
        };
        // A channel that also shapes the geometry can move an anchor away from the rest pose.
        let proof = match cut.touches && !self.proved.contains(channel) {
            true => match self.proof.get(channel) {
                Some(p) => Some(p),
                None => return SlimStep::No,
            },
            false => None,
        };
        let run = |values: &[f64], lanes: usize| {
            crate::timings::note_reduced();
            let run = || self.compile_rests(&a.cut(cut), channel, values);
            if signed { crate::branch::record(lanes, run) } else { (run(), Vec::new()) }
        };
        if self.single.contains(channel) {
            let (rests, branches) = run(&[proof.map_or(new[0], |p| p.0)], 0);
            return match (rests, proof) {
                (Ok(rests), None) => SlimStep::Rests(rests, branches),
                (Ok(rests), Some(p)) if rests[0] == p.1 => {
                    self.proved.insert(channel.to_string());
                    SlimStep::Checked
                }
                _ => self.no_slim(channel),
            };
        }
        let known_at = proof.iter().map(|p| p.0);
        let values: Vec<f64> =
            std::iter::once(known.value).chain(known_at).chain(new.iter().copied()).collect();
        let proofs = values.len() - new.len();
        let (rests, branches) = run(&values, values.len() - 1);
        match rests {
            Ok(rests) if rests[0] != known.rests => self.no_slim(channel),
            // One compile cannot serve the values, so each of them gets a compile of this shape.
            Ok(rests) if rests.len() < values.len() => {
                self.single.insert(channel.to_string());
                SlimStep::Checked
            }
            Ok(mut rests) if proof.is_none_or(|p| rests[1] == p.1) => {
                self.proved.insert(channel.to_string());
                rests.drain(..proofs);
                SlimStep::Rests(rests, branches.into_iter().skip(proofs - 1).collect())
            }
            _ => self.no_slim(channel),
        }
    }

    /// One full compile cannot serve the values of the channel. Where a slim shape is left, it
    /// gets the next step: this compile gave the value to compare.
    fn refused(&mut self, channel: &str) {
        if !matches!(self.slim.get(channel), Some(Some(_))) {
            self.alone.insert(channel.to_string());
        }
    }

    /// The full compile that follows gives a value to compare again.
    fn no_slim(&mut self, channel: &str) -> SlimStep {
        if self.known.remove(channel).is_some_and(|k| k.bound) {
            self.slim.insert(channel.to_string(), None);
        }
        SlimStep::No
    }

    /// Run at most ONE compile toward [`PhaseMemo::fill`]. `false` when the memo
    /// holds each value of `curve`. (The first compile of the joints alone can fail its
    /// comparison. The full compile then follows in the same step.)
    fn step(
        &mut self,
        a: &PhaseArgs<'_>,
        channel: &str,
        curve: &[f64],
        signed: bool,
    ) -> Result<bool, String> {
        let mut seen = BTreeSet::new();
        let new: Vec<f64> = curve
            .iter()
            .copied()
            .filter(|v| {
                let key = (channel.to_string(), v.to_bits());
                let held = if signed { self.branches.contains_key(&key) } else { self.rests.contains_key(&key) };
                seen.insert(v.to_bits()) && !held
            })
            .collect();
        if new.is_empty() {
            return Ok(false);
        }
        if !self.alone.contains(channel) {
            if self.proof_step(a, channel, &new) {
                return Ok(true);
            }
            let step = self.slim_step(a, channel, &new, signed);
            if let SlimStep::Checked = step {
                return Ok(true);
            }
            if let SlimStep::Rests(rests, branches) = step {
                for (i, (v, r)) in new.iter().zip(rests).enumerate() {
                    let key = (channel.to_string(), v.to_bits());
                    if signed {
                        self.branches.insert(key.clone(), branches[i]);
                    }
                    self.rests.insert(key, r);
                }
                return Ok(true);
            }
        }
        // A channel that needs a compile for each value is not asked twice.
        let n = if self.alone.contains(channel) { 1 } else { new.len() };
        if !signed {
            let rests = self.compile_rests(a, channel, &new[..n])?;
            if rests.len() < n {
                self.refused(channel);
            }
            self.known_at(channel, new[0], &rests[0]);
            for (v, r) in new.iter().zip(rests) {
                self.rests.insert((channel.to_string(), v.to_bits()), r);
            }
            return Ok(true);
        }
        // The first value goes in twice. The compile itself reads it, with many notes
        // that are not of the DOFs, so its signature must come from a lane too.
        let lanes = if self.alone.contains(channel) { 0 } else { n };
        let values: Vec<f64> = std::iter::once(new[0]).chain(new[..lanes].iter().copied()).collect();
        let (rests, branches) = crate::branch::record(lanes, || self.compile_rests(a, channel, &values));
        let mut rests = rests?;
        self.known_at(channel, new[0], &rests[0]);
        if lanes > 0 {
            rests.remove(0);
            if rests.is_empty() {
                // The signature outside the lanes is not complete, so the next step
                // compiles this value again, with no lanes.
                self.refused(channel);
                return Ok(true);
            }
        }
        for ((v, r), b) in new.iter().zip(rests).zip(&branches) {
            let key = (channel.to_string(), v.to_bits());
            self.branches.insert(key.clone(), *b);
            self.rests.insert(key, r);
        }
        Ok(true)
    }

    /// The rests at one value of a curve that [`PhaseMemo::fill`] took.
    fn rests(&self, channel: &str, value: f64) -> &HashMap<String, f64> {
        &self.rests[&(channel.to_string(), value.to_bits())]
    }

    /// The signature at one value of a curve that [`PhaseMemo::fill_signed`] took.
    fn branch(&self, channel: &str, value: f64) -> u64 {
        self.branches[&(channel.to_string(), value.to_bits())]
    }
}

/// The joint rests that the tracks ([`channel_tracks_shared`]) and the whole-asset
/// clip ([`bake_clip_shared`]) of one build read, made ONCE for both and one compile
/// at a time. The IDE asks for one step in each message of its build worker, so a
/// newer edit waits for one compile at most.
pub struct Motion {
    /// Each coupled channel, with the values of its track and then of its clip.
    todo: Vec<(String, Vec<f64>)>,
    pub memo: PhaseMemo,
    jumps: Vec<TrackJumps>,
    channels: Vec<Channel>,
    samples: usize,
    keys: KeyRate,
    /// The memo holds every compile of the part motion.
    parts_done: bool,
    /// The DOFs as functions of the channels, after their compile.
    curves: Option<Curves>,
}

/// The DOFs of the coupled joints as FUNCTIONS of the channels ([`crate::link`]), so a
/// client gives each frame the exact pose of its moment. A table alone gives a line
/// between two samples.
///
/// A joint with no function keeps its table: the DOF has a `hash` of a channel in it, or
/// another step that [`crate::link`] does not follow.
#[derive(Clone, Debug, Default)]
pub struct Curves {
    /// The joint of each output of `program`, whose params are channels.
    pub joints: Vec<String>,
    pub program: crate::tape::Program,
}

impl Curves {
    /// Trace ONE compile of the joints with each coupled channel as a live param.
    ///
    /// The tables are the proof. A joint stays only where its function gives every rest
    /// that `memo` holds for the channels, and those come from compiles with no trace. So
    /// the tape loses no param ([`crate::link::trace_all`]): a channel that also shapes a
    /// solid still has a function for each joint.
    fn trace(a: &PhaseArgs<'_>, ir: &AssetIR, memo: &PhaseMemo) -> Curves {
        use crate::tape;
        // Each channel that drives a joint, at the value of the build. A param that is no
        // channel can drive a joint too, and it stays a constant here.
        let clocks: BTreeSet<&String> =
            ir.channels.iter().map(|c| &c.name).filter(|n| ir.drivers.contains_key(*n)).collect();
        let at: Vec<(String, f64)> = (clocks.iter().copied())
            .filter_map(|n| {
                let own = a.params.get(n).map(|v| v.f());
                Some((n.clone(), own.or_else(|| ir.params[n]["default"].as_f64())?))
            })
            .take(tape::MAX_PARAMS)
            .collect();
        if at.is_empty() {
            return Curves::default();
        }
        let names: Vec<&str> = at.iter().map(|(n, _)| n.as_str()).collect();
        let slim = crate::dof_reach::joints_only(a.body, a.program, a.base_dir, a.resolver, &names);
        let a = &slim.as_ref().map_or(*a, |s| a.cut(s));
        let compile = |nums: Vec<crate::exactnum::Num>| {
            let mut params = a.params.clone();
            params.extend(at.iter().map(|(n, _)| n.clone()).zip(nums));
            crate::compile::compile_static_with_params(
                a.shape, a.body, a.src, a.source, &params, a.program, a.base_dir, a.resolver,
            )
        };
        let (traced, tape) = tape::trace_all(&at, compile);
        let Ok(traced) = traced else { return Curves::default() };
        let found: Vec<(String, u32)> = (traced.joints.iter())
            .filter_map(|j| Some((j.id.clone(), tape.node_of(j.rest)?)))
            .collect();
        let nodes: Vec<u32> = found.iter().map(|f| f.1).collect();
        let program = tape.program(&nodes);
        let mut good = vec![true; found.len()];
        let mut check = |point: &[f64], want: &dyn Fn(&str) -> Option<f64>| {
            let out = program.eval(point);
            for (i, (joint, _)) in found.iter().enumerate() {
                good[i] &= matches!((&out, want(joint)), (Some(o), Some(w)) if tape::near(o[i], w));
            }
        };
        // one witness for each value of each table
        let start: Vec<f64> = at.iter().map(|p| p.1).collect();
        let mut away = start.clone();
        for (k, (channel, _)) in at.iter().enumerate() {
            let mut seen: Vec<f64> = Vec::new();
            for ((_, bits), rests) in memo.rests.iter().filter(|((c, _), _)| c == channel) {
                let mut point = start.clone();
                point[k] = f64::from_bits(*bits);
                seen.push(point[k]);
                check(&point, &|j| rests.get(j).copied());
            }
            seen.sort_by(f64::total_cmp);
            away[k] = seen.get(seen.len() * 3 / 8).copied().unwrap_or(start[k]);
        }
        // a table moves one channel, so one more compile moves all of them together
        if at.len() > 1 {
            let Ok(ir) = compile(away.iter().map(|v| (*v).into()).collect()) else {
                return Curves::default();
            };
            let rests: HashMap<&str, f64> =
                ir.joints.iter().map(|j| (j.id.as_str(), j.rest)).collect();
            check(&away, &|j| rests.get(j).copied());
        }
        let kept: Vec<&(String, u32)> =
            found.iter().zip(&good).filter(|(_, g)| **g).map(|(f, _)| f).collect();
        Curves {
            joints: kept.iter().map(|f| f.0.clone()).collect(),
            program: tape.program(&kept.iter().map(|f| f.1).collect::<Vec<_>>()),
        }
    }
}

/// The search for the jumps in the table of one channel ([`Motion::jump_step`]).
struct TrackJumps {
    channel: String,
    targets: Vec<String>,
    /// The values that the search looks at next, in rows. Each pair of neighbours in a
    /// row is a stretch that can hold a jump.
    rows: Vec<Vec<f64>>,
    /// A stretch of this length is short enough.
    least: f64,
    /// The two ends of each stretch that jumps.
    found: Vec<(f64, f64)>,
}

impl Motion {
    /// `ir` is the compile with `a.params`. `samples` is the size of a track and
    /// `keys` the size of the clip.
    pub fn new(a: &PhaseArgs<'_>, ir: &AssetIR, samples: usize, keys: KeyRate) -> Motion {
        let channels = in_view(resolved_channels(a.body, a.program, a.base_dir, a.resolver, ir), a.view);
        let clips = clip_sets(&channels);
        let mut todo = Vec::new();
        let mut jumps = Vec::new();
        for c in &channels {
            // A coupled channel that feeds a material stands in the list twice.
            if c.bucket == Bucket::Material {
                continue;
            }
            let mut values = Vec::new();
            if let Some(targets) = driven_joints(ir, &c.name) {
                let ([lo, hi], row) = track_values(c, samples);
                values.extend(&row);
                jumps.push(TrackJumps {
                    channel: c.name.clone(),
                    targets,
                    rows: vec![row],
                    least: (hi - lo).abs() * TRACK_JUMP,
                    found: Vec::new(),
                });
            }
            if c.bucket == Bucket::Coupled {
                let (t, once, n) = clips
                    .iter()
                    .find(|s| s.channels.iter().any(|m| m.key() == c.key()))
                    .map_or((None, false, 1), |s| {
                        let (t, once) = clip_time(&s.channels);
                        (t, once, ClipSpan::of(&s.channels).keys(keys))
                    });
                let cycles = clip_cycles(c, t, once);
                values.extend(sample_channel_closed(c, cycles, n));
                values.push(channel_at(c, cycles, Moment::end(1.0)).0);
            }
            if !values.is_empty() {
                todo.push((c.name.clone(), values));
            }
        }
        let mut memo = PhaseMemo::default();
        memo.learn(a, ir);
        for s in &clips {
            let (t, once) = clip_time(&s.channels);
            let n = ClipSpan::of(&s.channels).keys(keys);
            for m in together::mixes(&s.channels, t, once) {
                let line = timeline(n, 1.0, &[]).0.into_iter().chain([Moment::at(1.0)]);
                todo.push((m.name.clone(), line.map(together::code).collect()));
                memo.add_mix(&m);
            }
        }
        Motion { todo, memo, jumps, channels, samples, keys, parts_done: false, curves: None }
    }

    /// Run at most one compile. `false` when nothing is left to do.
    /// `ir` is the compile that [`Motion::new`] took.
    pub fn step(&mut self, a: &PhaseArgs<'_>, ir: &AssetIR) -> Result<bool, String> {
        let _t = crate::timings::span(crate::timings::Stage::Animate);
        while let Some((name, values)) = self.todo.last() {
            if self.memo.step(a, name, values, false)? {
                return Ok(true);
            }
            self.todo.pop();
        }
        if self.curves.is_none() {
            let curves = Curves::trace(a, ir, &self.memo);
            self.curves = Some(curves);
            if !self.jumps.is_empty() {
                return Ok(true);
            }
        }
        if !self.parts_done {
            if let Err(Missing(mut all)) = self.parts(a) {
                self.memo.take_parts(a, ir, all.swap_remove(0));
                return Ok(true);
            }
            self.parts_done = true;
        }
        Ok(false)
    }

    /// Read what the tables and the clips of the build read of the part motion.
    fn parts(&self, a: &PhaseArgs<'_>) -> Result<(), Missing> {
        let plan = part_plan(a, &self.channels, self.keys, &self.memo)?;
        let mut channels = self.channels.clone();
        mark_carries(&mut channels, &plan);
        part_tables(&channels, &plan, self.samples, &self.memo)?;
        for ClipSet { channels: timed, .. } in clip_sets(&channels) {
            let (t, once) = clip_time(&timed);
            let span = ClipSpan::of(&timed);
            // A clip with a rate looks for jumps first, so its keys come later.
            let line = timeline(span.keys(self.keys), span.duration, &[]).0;
            part_tracks(&plan.frames, &part_bindings(&timed, t, once, &line), &self.memo)?;
            // The fit of a shape measures it between two keys too. Where the way there is
            // not straight, it adds keys, and the clip makes those compiles.
            if timed.iter().any(|c| plan.shapes.values().any(|by| by.contains(&c.name))) {
                let mid = |w: &[Moment]| Moment::at((w[0].u + w[1].u) / 2.0);
                let mids: Vec<Moment> = line.windows(2).map(mid).collect();
                self.memo.all_parts(&part_bindings(&timed, t, once, &mids))?;
            }
        }
        Ok(())
    }

    /// Search the tables for the values where a joint JUMPS: at most one compile.
    /// `false` when the search is done, and [`Motion::tracks`] then has all of them.
    ///
    /// A client draws a line between two samples of a table, so a jump slides across
    /// one of them. The search cuts each stretch whose ends took different branches
    /// ([`crate::branch`]) down to [`TRACK_JUMP`]. The clip needs the exact moment
    /// ([`find_jumps`]). A table does not, because each sample that it gets is a true one.
    pub fn jump_step(&mut self, a: &PhaseArgs<'_>) -> Result<bool, String> {
        let _t = crate::timings::span(crate::timings::Stage::Animate);
        for j in &mut self.jumps {
            while !j.rows.is_empty() {
                if self.memo.step(a, &j.channel, &j.rows.concat(), true)? {
                    return Ok(true);
                }
                j.cut(&self.memo);
            }
        }
        Ok(false)
    }

    /// The tables and the functions of every channel. It takes the steps that are left of
    /// [`Motion::step`]. `ir` is the compile that [`Motion::new`] took.
    pub fn tracks(
        &mut self,
        a: &PhaseArgs<'_>,
        rel_path: &str,
        ir: &AssetIR,
    ) -> Result<ChannelTracks, String> {
        while self.step(a, ir)? {}
        let mut t = channel_tracks_shared(a, rel_path, self.samples, ir, &mut self.memo)?;
        self.add_jumps(&mut t);
        t.curves = self.curves.clone().filter(|c| !c.joints.is_empty());
        t.drop_shared();
        Ok(t)
    }

    /// Put the jumps that [`Motion::jump_step`] found into the tables of `t`: the two
    /// ends of a jump are two more samples.
    fn add_jumps(&self, t: &mut ChannelTracks) {
        for j in &self.jumps {
            let Some(track) = t.channels.get_mut(&j.channel) else { continue };
            for v in j.found.iter().flat_map(|(a, b)| [*a, *b]) {
                let i = track.values.partition_point(|x| *x < v);
                if track.values.get(i) == Some(&v) {
                    continue;
                }
                let rests = self.memo.rests(&j.channel, v);
                // a joint that no rest names holds its place, as in the table
                for (joint, dofs) in &mut track.joints {
                    dofs.insert(i, rests.get(joint).map_or(dofs[0], |x| round9(*x)));
                }
                track.values.insert(i, v);
            }
        }
    }
}

/// The length of a jump in a table, as a part of the domain of its channel: one frame in
/// a million can fall inside it.
const TRACK_JUMP: f64 = 1.0 / (1u64 << 20) as f64;

impl TrackJumps {
    /// Keep the stretches of the rows that can hold a jump, and cut each of them again.
    fn cut(&mut self, memo: &PhaseMemo) {
        let at = |v: f64| memo.rests(&self.channel, v);
        let jumps = |a: f64, b: f64| {
            memo.branch(&self.channel, a) != memo.branch(&self.channel, b)
                && self.targets.iter().any(|j| match (at(a).get(j), at(b).get(j)) {
                    (Some(a), Some(b)) => (a - b).abs() > 1e-7,
                    _ => false,
                })
        };
        let pairs = self.rows.iter().flat_map(|r| r.windows(2)).map(|w| (w[0], w[1]));
        let open: Vec<(f64, f64)> = pairs.filter(|w| jumps(w.0, w.1)).collect();
        let (short, long): (Vec<_>, Vec<_>) =
            open.into_iter().partition(|(a, b)| b - a <= self.least);
        // As in `find_jumps`, with fewer lanes: a newer edit waits for one round.
        let cuts = if memo.one_by_one(&self.channel) { 1 } else { (256 / long.len().max(1)).clamp(1, 63) };
        let row = |a: f64, b: f64| -> Vec<f64> {
            let cut = |i: usize| a + (b - a) * (i as f64 / (cuts + 1) as f64);
            (0..=cuts).map(cut).chain([b]).collect()
        };
        self.rows = long.into_iter().map(|(a, b)| row(a, b)).collect();
        self.found.extend(short);
    }
}

// --------------------------------------------------------------------------- //
//  the parts that a channel moves with no joint                                //
// --------------------------------------------------------------------------- //

/// Some channels, each with a value. The order is that of the channel names.
type Binding = Vec<(String, f64)>;

/// A step of the part motion needs the compiles at these bindings.
struct Missing(Vec<Binding>);

/// What the channels of a shape do to its parts.
#[derive(Clone, Debug, Default)]
pub struct PartPlan {
    /// The channels that move a part as one body.
    pub carries: Vec<String>,
    /// The frame of the node of each part that moves, one for all the clips.
    pub frames: BTreeMap<String, part_motion::Trs>,
    /// The channels that change a material too. Some reach it through an instance, so
    /// their bucket does not tell.
    pub paints: Vec<String>,
    /// The channels that move a part only together with another one.
    pub mixed: BTreeSet<String>,
    /// The channels that change the shape of each part, where morph targets can hold it.
    pub shapes: BTreeMap<String, BTreeSet<String>>,
    /// A part (or `""`, the asset) that a channel changes in a way that no node holds.
    pub lost: Vec<LostMotion>,
}

/// A motion that the file does not hold.
#[derive(Clone, Debug, PartialEq)]
pub struct LostMotion {
    pub channel: String,
    pub part: String,
    pub why: Cow<'static, str>,
}

impl PhaseMemo {
    /// The memo of a bake for a file, whose parts can have `morphs` morph targets.
    pub fn for_file(morphs: usize) -> PhaseMemo {
        PhaseMemo { morphs, ..PhaseMemo::default() }
    }

    pub fn has_morphs(&self) -> bool {
        self.morphs > 0
    }

    /// Set the most morph targets of a part, 0 for none, before the first compile.
    pub fn set_morphs(&mut self, morphs: usize) {
        if (morphs > 0) != (self.morphs > 0) {
            self.parts.clear();
            self.full.clear();
            self.slim_parts = None;
            self.trial = None;
        }
        self.morphs = morphs;
    }

    fn parts(&self, at: Binding) -> Result<&Snapshot, Missing> {
        self.parts.get(&parts_key(&at)).ok_or_else(|| Missing(vec![at]))
    }

    /// The compile at each of `at`, or all the bindings that have none.
    fn all_parts(&self, at: &[Binding]) -> Result<Vec<&Snapshot>, Missing> {
        let found: Vec<Option<&Snapshot>> =
            at.iter().map(|b| self.parts.get(&parts_key(b))).collect();
        let missing: Vec<Binding> =
            at.iter().zip(&found).filter(|f| f.1.is_none()).map(|f| f.0.clone()).collect();
        if missing.is_empty() { Ok(found.into_iter().flatten().collect()) } else { Err(Missing(missing)) }
    }

    /// Run ONE compile toward the one that [`Missing`] asks for. While the slim shape is on
    /// trial, the compile is of the trial, and the caller asks for `at` again.
    fn take_parts(&mut self, a: &PhaseArgs<'_>, rest: &AssetIR, at: Binding) {
        if self.slim_parts.is_none() && self.try_slim(a) {
            return;
        }
        let snap = match &self.slim_parts {
            Some(Some((s, rest))) => compile_parts(&a.cut(s), rest, &at, self.morphs > 0),
            _ => compile_parts(a, rest, &at, self.morphs > 0),
        };
        self.parts.insert(parts_key(&at), snap);
        if self.slim_parts.is_none() {
            self.full.push(at);
        }
    }

    /// Run one compile of the trial of the slim shape. The memo uses that shape when it says
    /// the same about the parts as each full compile. `false` where there is nothing to try.
    fn try_slim(&mut self, a: &PhaseArgs<'_>) -> bool {
        if let Some((s, rest, mut left)) = self.trial.take() {
            let same = left.pop().is_none_or(|b| {
                compile_parts(&a.cut(&s), &rest, &b, self.morphs > 0) == self.parts[&parts_key(&b)]
            });
            match (same, left.is_empty()) {
                (true, false) => self.trial = Some((s, rest, left)),
                (true, true) => self.slim_parts = Some(Some((s, rest))),
                (false, _) => self.slim_parts = Some(None),
            }
            return true;
        }
        // `parts_only` reads the params of this shape, and a clock moves parts too.
        if !self.clocks.is_empty() {
            self.slim_parts = Some(None);
            return false;
        }
        // A still part proves nothing, so wait for a part that moves.
        let moves = |b: &Binding| self.parts[&parts_key(b)].parts().next().is_some();
        if self.full.len() < PROOFS || !self.full.iter().any(moves) {
            return false;
        }
        let mut left = std::mem::take(&mut self.full);
        left.drain(..left.len().saturating_sub(2 * PROOFS));
        let animated = |st: &'_ Stmt| match &st.kind {
            StmtKind::Animate { name, .. } => Some(name.clone()),
            _ => None,
        };
        let names: Vec<String> = a.body.iter().filter_map(animated).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let Some(s) = crate::dof_reach::parts_only(a.body, a.program, a.base_dir, a.resolver, &names) else {
            self.slim_parts = Some(None);
            return false;
        };
        match crate::compile::compile_static_with_params(
            a.shape, &s.body, a.src, a.source, a.params, &s.program, a.base_dir, &s.resolver,
        ) {
            Ok(rest) => self.trial = Some((s, rest, left)),
            Err(_) => self.slim_parts = Some(None),
        }
        true
    }

    /// The compile at each of `at`, which [`PhaseMemo::with_parts`] would also give.
    fn at_each<const N: usize>(&mut self, a: &PhaseArgs<'_>, rest: &AssetIR, at: [Binding; N]) -> [&Snapshot; N] {
        let keys = at.each_ref().map(parts_key);
        // a compile of the trial can come first, and it gives none of `at`
        for (at, key) in at.into_iter().zip(&keys) {
            while !self.parts.contains_key(key) {
                self.take_parts(a, rest, at.clone());
            }
        }
        keys.map(|k| &self.parts[&k])
    }

    /// Run `f` until it has each compile that it asks for.
    fn with_parts<T>(
        &mut self,
        a: &PhaseArgs<'_>,
        rest: &AssetIR,
        f: impl Fn(&PhaseMemo) -> Result<T, Missing>,
    ) -> T {
        self.learn_clocks(rest);
        loop {
            match f(self) {
                Ok(v) => return v,
                Err(Missing(all)) => {
                    for at in all {
                        while !self.parts.contains_key(&parts_key(&at)) {
                            self.take_parts(a, rest, at.clone());
                        }
                    }
                }
            }
        }
    }
}

/// What the shape of `a` does to its parts at `at`, against its compile `rest` at rest.
fn compile_parts(
    a: &PhaseArgs<'_>,
    rest: &AssetIR,
    at: &Binding,
    shapes: bool,
) -> Snapshot {
    let mut params = a.params.clone();
    for (name, v) in at {
        params.insert(name.clone(), crate::exactnum::Num::from(*v));
    }
    let ir = crate::compile::compile_static_with_params(
        a.shape, a.body, a.src, a.source, &params, a.program, a.base_dir, a.resolver,
    );
    // The rest pose compiles, so a refusal here costs this motion and not the clip.
    ir.map_or_else(|_| Snapshot::broken(), |ir| part_motion::snapshot(rest, &ir, shapes))
}

fn parts_key(at: &Binding) -> Vec<(String, u64)> {
    at.iter().map(|(n, v)| (n.clone(), v.to_bits())).collect()
}

/// What the channel `c` can change other than through a joint: a static read, and the most
/// where it cannot tell.
fn reach_of(
    a: &PhaseArgs<'_>,
    modules: &crate::compile::Imports,
    clocks: &HashMap<String, PartReach>,
    c: &Channel,
) -> PartReach {
    if let Some(r) = clocks.get(&c.name) {
        return *r;
    }
    let declared = a.body.iter().any(|st| matches!(&st.kind, StmtKind::Param { name, .. } if *name == c.name));
    if c.bucket == Bucket::JointKeyed || !declared {
        return PartReach::None;
    }
    part_reach(a.body, a.program, modules.all(), &c.name)
}

/// `animate j` beside `-> s = amount`, with `amount` animated too.
const OWN_LINE: &str = "an `animate` line of the joint itself replaces the value that this param gives it. \
    Animate the param or the joint, and not both";

const TWO_CLIPS: &str = "a channel that repeats moves the same part, and one node plays one clip";

/// The places of a domain where [`part_plan`] looks at one channel alone: an inner point
/// first, because a channel often rests at an end.
const PROBES: [f64; 3] = [0.381_966_011_250_105, 1.0, 0.0];

/// The moments of the even keys of a clip of `timed`, each with the values of the channels
/// that can reach a part.
fn key_bindings(timed: &[&Channel], keys: KeyRate) -> Vec<Binding> {
    let (t, once) = clip_time(timed);
    let span = ClipSpan::of(timed);
    let line = timeline(span.keys(keys), span.duration, &[]).0;
    part_bindings(timed, t, once, &line)
}

/// What the channels do to the parts: the rows of [`part_plan`].
#[derive(Default)]
struct Behind<'m> {
    /// By channel and part.
    lost: BTreeMap<(&'m str, &'m str), &'static str>,
    /// By part, each map with its channel.
    moved: BTreeMap<&'m str, Vec<(&'m str, &'m Mat4)>>,
    /// By part, the channels that change its shape.
    shaped: BTreeMap<&'m str, BTreeSet<&'m str>>,
    paints: BTreeSet<&'m str>,
    /// The parts with a channel that moves or changes them alone.
    alone: BTreeSet<&'m str>,
}

impl<'m> Behind<'m> {
    /// Take the compile `snap` at a value of the channel `c` alone.
    fn note(&mut self, c: &'m str, snap: &'m Snapshot) {
        self.lost.extend(snap.lost.iter().map(|(k, v)| ((c, k.as_str()), *v)));
        if snap.painted {
            self.paints.insert(c);
        }
        for (part, m) in &snap.moved {
            self.moved.entry(part).or_default().push((c, m));
        }
        for part in snap.shaped.keys() {
            self.shaped.entry(part).or_default().insert(c);
        }
        self.alone.extend(snap.parts());
    }
}

/// Which of `channels` move a part, and what they do that a node cannot hold.
///
/// It looks at each key of the clips, with all channels together: a part can move for a
/// short time only (a phase of a sequence), and two channels can move a part that neither
/// moves alone (`q * w`). Then it finds the channel behind each motion.
fn part_plan(
    a: &PhaseArgs<'_>,
    channels: &[Channel],
    keys: KeyRate,
    memo: &PhaseMemo,
) -> Result<PartPlan, Missing> {
    let mut plan = PartPlan::default();
    let mut seen = Behind::default();
    // Every channel that can reach a part counts as one that moves a part.
    let imports = crate::compile::Imports::load(a.program, a.base_dir, a.resolver);
    let mut all = channels.to_vec();
    for c in &mut all {
        let reach = reach_of(a, &imports, &memo.clocks, c);
        c.carries = reach == PartReach::Parts;
        // An instance can take its colour from a channel, and the bucket does not tell. A
        // material channel of this shape paints, so it needs no compile.
        let paints = channels.iter().any(|m| m.bucket == Bucket::Material && m.name == c.name);
        if reach == PartReach::Paint && !paints {
            let ([lo, hi], _) = track_values(c, 2);
            for p in PROBES {
                if memo.parts(vec![(c.name.clone(), lo + (hi - lo) * p)])?.painted {
                    plan.paints.push(c.name.clone());
                    break;
                }
            }
        }
    }
    for ClipSet { channels: timed, .. } in clip_sets(&all) {
        let mut reach: Vec<&str> = Vec::new();
        let mut shapes_only = true;
        for c in channels {
            let here = timed.iter().any(|t| t.carries && t.key() == c.key());
            if !here || reach.contains(&c.name.as_str()) {
                continue;
            }
            reach.push(&c.name);
            let ([lo, hi], _) = track_values(c, 2);
            for p in PROBES {
                let snap = memo.parts(vec![(c.name.clone(), lo + (hi - lo) * p)])?;
                seen.note(&c.name, snap);
                shapes_only &=
                    snap.moved.is_empty() && snap.shaped.is_empty() && !snap.lost.is_empty();
            }
        }
        // Each channel changes the shape of a part and moves none: the file cannot show
        // them, and the client builds the model again. Do not compile at each key for that.
        if shapes_only {
            continue;
        }
        let at = key_bindings(&timed, keys);
        let snaps = memo.all_parts(&at)?;
        let new = |seen: &Behind<'_>, s: &Snapshot| s.parts().any(|p| !seen.alone.contains(p));
        if snaps.iter().any(|s| new(&seen, s)) {
            for c in &reach {
                let one = |b: &Binding| b.iter().filter(|b| b.0 == *c).cloned().collect();
                for snap in memo.all_parts(&at.iter().map(one).collect::<Vec<Binding>>())? {
                    seen.note(c, snap);
                }
            }
        }
        let paints = seen.paints.is_empty();
        for snap in snaps {
            for (part, m) in &snap.moved {
                let by = seen.moved.entry(part).or_default();
                if seen.alone.contains(part.as_str()) {
                    // the frame must serve the channels together too
                    by.extend(by.first().map(|b| (b.0, m)));
                } else {
                    // What no channel does alone belongs to all of them.
                    by.extend(reach.iter().map(|c| (*c, m)));
                    plan.mixed.extend(reach.iter().map(|c| c.to_string()));
                }
            }
            for part in snap.shaped.keys().filter(|p| !seen.alone.contains(p.as_str())) {
                seen.shaped.entry(part).or_default().extend(&reach);
                plan.mixed.extend(reach.iter().map(|c| c.to_string()));
            }
            for (part, why) in &snap.lost {
                if !seen.alone.contains(part.as_str()) {
                    seen.lost.extend(reach.iter().map(|c| ((*c, part.as_str()), *why)));
                }
            }
            if snap.painted && paints {
                seen.paints.extend(&reach);
            }
        }
    }
    let Behind { mut lost, moved, shaped, paints, .. } = seen;
    for (part, by) in shaped {
        plan.shapes.insert(part.to_string(), by.into_iter().map(str::to_string).collect());
    }
    plan.paints.extend(paints.into_iter().map(str::to_string));
    let mut carries = BTreeSet::new();
    for (part, maps) in moved {
        // The channels that only place this part. One that also shapes it is lost.
        let maps: Vec<(&str, &Mat4)> = maps
            .into_iter()
            .filter(|(c, _)| !lost.contains_key(&(*c, part)) && !lost.contains_key(&(*c, "")))
            .collect();
        if maps.is_empty() {
            continue;
        }
        let all: Vec<Mat4> =
            std::iter::once(Mat4::IDENT).chain(maps.iter().map(|m| m.1.clone())).collect();
        match part_motion::frame(&all, [0.0; 3]) {
            Ok(f) => {
                plan.frames.insert(part.to_string(), f);
                carries.extend(maps.iter().map(|m| m.0));
            }
            Err(why) => lost.extend(maps.iter().map(|m| ((m.0, part), why))),
        }
    }
    // A part whose place is lost keeps its rest shape too: half of a motion is no motion.
    plan.shapes.retain(|part, by| {
        by.retain(|c| {
            ![part.as_str(), ""].iter().any(|p| lost.contains_key(&(c.as_str(), *p)))
        });
        !by.is_empty()
    });
    carries.extend(plan.shapes.values().flatten().map(String::as_str));
    plan.carries = carries.into_iter().map(str::to_string).collect();
    plan.lost = lost
        .into_iter()
        .map(|((channel, part), why)| LostMotion {
            channel: channel.to_string(),
            part: part.to_string(),
            why: why.into(),
        })
        .collect();
    Ok(plan)
}

/// Mark the channels of `plan` that move a node.
fn mark_carries(channels: &mut [Channel], plan: &PartPlan) {
    for c in channels {
        c.carries = plan.carries.contains(&c.name);
    }
}

/// The tracks of some parts, and `(part, reason)` for each part that has no track.
type PartTracks = (Vec<PartTrack>, Vec<(String, &'static str)>);

/// The node tracks of the parts at each of `at`, and what no node can hold there.
fn part_tracks(
    frames: &BTreeMap<String, part_motion::Trs>,
    at: &[Binding],
    memo: &PhaseMemo,
) -> Result<PartTracks, Missing> {
    let snaps = memo.all_parts(at)?;
    let mut lost: BTreeMap<String, &'static str> = BTreeMap::new();
    for s in &snaps {
        lost.extend(s.lost.iter().map(|(k, v)| (k.clone(), *v)));
    }
    let mut tracks = Vec::new();
    for (part, frame) in frames {
        let moves = snaps.iter().any(|s| s.moved.contains_key(part));
        if !moves || lost.contains_key(part) || lost.contains_key("") {
            continue;
        }
        let maps: Vec<Mat4> =
            snaps.iter().map(|s| s.moved.get(part).cloned().unwrap_or(Mat4::IDENT)).collect();
        match part_motion::track(part, *frame, &maps) {
            Ok(t) => tracks.push(t),
            Err(why) => {
                lost.insert(part.clone(), why);
            }
        }
    }
    Ok((tracks, lost.into_iter().collect()))
}

/// The most poses in the table of one channel for the live view.
const MOST_SAMPLES: usize = 400;

/// The spans between two of `at` where the straight way of a player is not the motion: the
/// turn is more than 10° away, or the place or the size is more than 2 % of its whole
/// change away. `inside(k, f)` gives the values at the share `f` of the span `k`. The share
/// changes from span to span, because a whole number of turns can look still at one share.
fn rough_spans(
    frames: &BTreeMap<String, part_motion::Trs>,
    at: &[Binding],
    memo: &PhaseMemo,
    inside: impl Fn(usize, f64) -> Binding,
) -> Result<Vec<usize>, Missing> {
    let errors = span_errors(frames, at, memo, inside)?;
    Ok((0..errors.len()).filter(|k| errors[*k].0 > 1.0).collect())
}

/// The greatest error of the straight way in each span of [`rough_spans`], in the units of
/// [`part_motion::Extent::apart`] and of [`part_motion::Extent::half_pixels`].
fn span_errors(
    frames: &BTreeMap<String, part_motion::Trs>,
    at: &[Binding],
    memo: &PhaseMemo,
    inside: impl Fn(usize, f64) -> Binding,
) -> Result<Vec<(f64, f64)>, Missing> {
    let share = sample_share;
    let mids: Vec<Binding> = (0..at.len().max(1) - 1).map(|k| inside(k, share(k))).collect();
    let (ends, mids) = (memo.all_parts(at)?, memo.all_parts(&mids)?);
    let mut errors = vec![(0f64, 0f64); mids.len()];
    for (part, frame) in frames {
        let map = |s: &Snapshot| s.moved.get(part).cloned().unwrap_or(Mat4::IDENT);
        // the poses in the order of time: an end, a middle, an end …
        let line: Vec<Mat4> = (0..2 * ends.len() - 1)
            .map(|i| if i % 2 == 0 { map(ends[i / 2]) } else { map(mids[i / 2]) })
            .collect();
        // what shears is reported by `part_tracks`
        let Ok(t) = part_motion::track(part, *frame, &line) else { continue };
        let far = part_motion::Extent::of(&t.poses);
        for (k, e) in errors.iter_mut().enumerate() {
            let p = &t.poses[2 * k..2 * k + 3];
            let straight = part_motion::mix(&p[0], &p[2], share(k));
            e.0 = e.0.max(far.apart(&straight, &p[1]));
            e.1 = e.1.max(far.half_pixels(&straight, &p[1]));
        }
    }
    Ok(errors)
}

/// What the motion of the parts needs of a clip.
enum Between {
    /// More keys.
    Dense,
    /// Two keys at each of these jumps, and one key where the two moments are the same: a
    /// corner of the motion ([`corner`]).
    Jumps(Vec<(Moment, Moment)>),
}

/// The length of the stretch that [`corner`] ends with, as a share of the clip. A motion
/// that crosses its whole way in a tenth of the clip is 1e-4 of it away there, a tenth of a
/// pixel.
const CORNER: f64 = 1e-5;
/// The rounds of [`corner`] at least. A curve shows itself after five of them, and in a long
/// clip a span is not much longer than [`CORNER`].
const CORNER_HALVES: f64 = 1024.0;

/// The moment between `a` and `b` where the motion has a CORNER: the speed changes at once
/// (`min(1, 3 * t)`), and the place does not. `None` where the motion is a curve.
///
/// `bend(a, m, b)` is the distance of the middle from the straight way. In a stretch of
/// length `h` it falls as `h` at a corner, and as `h²` on a curve. The search goes to the
/// half that bends most. The middle half is a candidate too, because a corner at an end of a
/// stretch bends nothing. So at least one of the three has the corner in its inner half.
fn corner(
    a: Moment,
    b: Moment,
    bend: &mut dyn FnMut(Moment, Moment, Moment) -> f64,
) -> Option<Moment> {
    let at = |a: Moment, b: Moment, f: f64| Moment::at(a.u + (b.u - a.u) * f);
    let (mut a, mut b) = (a, b);
    let mut most: f64 = 0.0;
    let end = CORNER.min((b.u - a.u) / CORNER_HALVES);
    while b.u - a.u > end {
        let [p, m, q] = [0.25, 0.5, 0.75].map(|f| at(a, b, f));
        let three = [(bend(a, p, m), a, m), (bend(p, m, q), p, q), (bend(m, q, b), m, b)];
        let (far, x, y) = three.into_iter().fold((-1.0, a, b), |x, y| if y.0 > x.0 { y } else { x });
        let slope = far / (y.u - x.u);
        most = most.max(slope);
        if slope <= most / 32.0 {
            return None;
        }
        (a, b) = (x, y);
    }
    Some(at(a, b, 0.5))
}

/// The spans of `line` that can hold a corner with more than the limit of
/// [`part_motion::Extent::apart`] there. The sample of [`span_errors`] can miss it, because an
/// even key can be near the corner.
///
/// The compiles that the bake has give the answer. Say that the way is straight on both sides
/// of the corner. The way into the span misses its end by `l`, and the way out of it misses
/// its start by `r`. Then the corner is at the share `r / (l + r)`, and it is `l * r / (l + r)`
/// away from the straight way. The sample must be that far away too, for its place. On a curve
/// it is at three quarters of that at most, so a curve costs no compile.
fn bent_spans(
    frames: &BTreeMap<String, part_motion::Trs>,
    line: &[Moment],
    is_jump: &dyn Fn(Moment, Moment) -> bool,
    bind: &dyn Fn(Moment) -> Binding,
    memo: &PhaseMemo,
) -> Result<BTreeSet<usize>, Missing> {
    let long = |k: usize| line[k + 1].u - line[k].u;
    let mut at = Vec::new();
    for k in 0..line.len() - 1 {
        at.push(bind(line[k]));
        let inside = Moment::at(line[k].u + long(k) * sample_share(k));
        at.push(bind(if is_jump(line[k], line[k + 1]) { line[k] } else { inside }));
    }
    at.push(bind(line[line.len() - 1]));
    let snaps = memo.all_parts(&at)?;
    let mut spans = BTreeSet::new();
    for (part, frame) in frames {
        let maps: Vec<Mat4> = snaps.iter().map(|s| s.moved.get(part).cloned().unwrap_or(Mat4::IDENT)).collect();
        let Ok(t) = part_motion::track(part, *frame, &maps) else { continue };
        let far = part_motion::Extent::of(&t.poses);
        let key = |k: usize| &t.poses[2 * k];
        // The distance of the key `k` from the straight way between its neighbours, and the
        // share of that way before it.
        let miss = |k: usize| {
            let inside = k > 0 && k + 1 < line.len() && !is_jump(line[k - 1], line[k]) && !is_jump(line[k], line[k + 1]);
            inside.then(|| {
                let w = long(k - 1) / (long(k - 1) + long(k));
                (far.apart(&part_motion::mix(key(k - 1), key(k + 1), w), key(k)), w)
            })
        };
        for k in 0..line.len() - 1 {
            let (l, r) = (miss(k).map(|(d, w)| d / w), miss(k + 1).map(|(d, w)| d / (1.0 - w)));
            let s = sample_share(k);
            // the least distance of the sample when a corner of the span is over the limit
            let least = match (l, r) {
                (Some(l), Some(r)) if l * r > l + r => {
                    let (peak, f) = (l * r / (l + r), r / (l + r));
                    0.85 * peak * f64::min(s / f, (1.0 - s) / (1.0 - f))
                }
                // no key on one side: the place is not known
                (Some(d), None) | (None, Some(d)) if d > 1.0 => s.min(1.0 - s),
                _ => continue,
            };
            if far.apart(&part_motion::mix(key(k), key(k + 1), s), &t.poses[2 * k + 1]) >= least {
                spans.insert(k);
            }
        }
    }
    Ok(spans)
}

/// The share of the span `k` where [`span_errors`] looks. It changes from span to span,
/// because a whole number of turns can look still at one share.
fn sample_share(k: usize) -> f64 {
    0.25 + 0.5 * ((k as f64 + 1.0) * 0.618_033_988_749_895).fract()
}

/// The two sides of each jump of a clip, for the question whether two keys are one.
struct JumpSet(HashSet<[(u64, bool); 2]>);

impl JumpSet {
    fn of(jumps: &[(Moment, Moment)]) -> JumpSet {
        JumpSet(jumps.iter().map(|(a, b)| JumpSet::key(*a, *b)).collect())
    }
    fn key(a: Moment, b: Moment) -> [(u64, bool); 2] {
        [a, b].map(|m| ((m.u + 0.0).to_bits(), m.before)) // -0 is 0
    }
    fn holds(&self, a: Moment, b: Moment) -> bool {
        self.0.contains(&JumpSet::key(a, b))
    }
}

/// Look between the keys `line` of a clip. A step of the geometry (`floor(4 * q)`) stays a
/// step in a span of any length; a quick motion does not. With `corners`, a corner gets a key,
/// and without them it asks for more keys, as a curve does.
///
/// A search for a corner asks for one compile after the other. Each of them goes to the memo
/// alone, so the work is a pass over the keys and then a fixed number of compiles for each
/// corner (AF-507).
fn between_keys(
    frames: &BTreeMap<String, part_motion::Trs>,
    line: &[Moment],
    jumps: &[(Moment, Moment)],
    bind: &dyn Fn(Moment) -> Binding,
    corners: bool,
    (args, rest): (&PhaseArgs<'_>, &AssetIR),
    memo: &mut PhaseMemo,
) -> Between {
    let jumps = JumpSet::of(jumps);
    let is_jump = |a: Moment, b: Moment| jumps.holds(a, b);
    let at: Vec<Binding> = line.iter().map(|m| bind(*m)).collect();
    let inner = |a: Moment, b: Moment, f: f64| Moment::at(a.u + (b.u - a.u) * f);
    let rough: BTreeSet<usize> = memo
        .with_parts(args, rest, |memo| {
            rough_spans(frames, &at, memo, |k, f| {
                // nothing is between the two sides of a jump
                if is_jump(line[k], line[k + 1]) { at[k].clone() } else { bind(inner(line[k], line[k + 1], f)) }
            })
        })
        .into_iter()
        .collect();
    let gap = |memo: &mut PhaseMemo, a: Moment, b: Moment| {
        let [x, y] = memo.at_each(args, rest, [bind(a), bind(b)]);
        part_motion::gap(frames.keys(), x, y)
    };
    let corner_in = |memo: &mut PhaseMemo, k: usize| {
        corner(line[k], line[k + 1], &mut |a, m, b| {
            let [x, y, z] = memo.at_each(args, rest, [a, m, b].map(bind));
            part_motion::bend(frames.keys(), x, y, z)
        })
    };
    let mut found = Vec::new();
    'spans: for &k in &rough {
        let (mut a, mut b) = (line[k], line[k + 1]);
        if is_jump(a, b) {
            continue;
        }
        let m = inner(a, b, 0.5);
        let whole = gap(memo, a, m).max(gap(memo, m, b)).max(gap(memo, a, b));
        while b.u - a.u > 1e-9 {
            let m = inner(a, b, 0.5);
            let (x, y) = (gap(memo, a, m), gap(memo, m, b));
            if x.max(y) < 1e-3 * whole {
                let at = if corners { corner_in(memo, k) } else { None };
                let Some(at) = at else { return Between::Dense };
                found.push((at, at));
                continue 'spans;
            }
            if x > y { b = m } else { a = m }
        }
        found.push((a, b));
    }
    let bent = match corners {
        true => memo.with_parts(args, rest, |memo| bent_spans(frames, line, &is_jump, bind, memo)),
        false => BTreeSet::new(),
    };
    let bent: Vec<usize> =
        bent.into_iter().filter(|k| !rough.contains(k) && !is_jump(line[*k], line[*k + 1])).collect();
    if bent.is_empty() {
        return Between::Jumps(found);
    }
    // the way of each part through the keys; a part that shears has none
    let ways: Vec<(&String, part_motion::Way)> = memo.with_parts(args, rest, |memo| {
        let snaps = memo.all_parts(&at)?;
        let mut ways = Vec::new();
        for (part, frame) in frames {
            let maps: Vec<Mat4> = snaps.iter().map(|s| map_of(s, part)).collect();
            ways.extend(part_motion::Way::of(*frame, &maps).ok().map(|w| (part, w)));
        }
        Ok(ways)
    });
    for k in bent {
        let (a, b) = (line[k], line[k + 1]);
        let Some(m) = corner_in(memo, k) else { continue };
        let f = (m.u - a.u) / (b.u - a.u);
        let snaps = memo.at_each(args, rest, [a, m, b].map(bind));
        // how far the corner is from the straight way, for the part that is farthest
        let off = |(part, way): &(&String, part_motion::Way)| {
            let [x, y, z] = snaps.map(|s| map_of(s, part));
            let ([x, y, z], far) = way.with([&x, &y, &z]).ok()?;
            Some(far.apart(&part_motion::mix(&x, &z, f), &y))
        };
        if ways.iter().filter_map(off).fold(0.0, f64::max) > 1.0 {
            found.push((m, m));
        }
    }
    Between::Jumps(found)
}

/// The map of a part in a compile.
fn map_of(s: &Snapshot, part: &str) -> Mat4 {
    s.moved.get(part).cloned().unwrap_or(Mat4::IDENT)
}

/// A frame for each part that moves at one of `at` and has none in `frames`.
fn new_frames(
    frames: &BTreeMap<String, part_motion::Trs>,
    at: &[Binding],
    memo: &PhaseMemo,
) -> Result<BTreeMap<String, Result<part_motion::Trs, &'static str>>, Missing> {
    let mut maps: BTreeMap<&str, Vec<Mat4>> = BTreeMap::new();
    for snap in memo.all_parts(at)? {
        for (part, m) in snap.moved.iter().filter(|(p, _)| !frames.contains_key(*p)) {
            maps.entry(part).or_insert_with(|| vec![Mat4::IDENT]).push(m.clone());
        }
    }
    let frame = |m: Vec<Mat4>| part_motion::frame(&m, [0.0; 3]);
    Ok(maps.into_iter().map(|(part, m)| (part.to_string(), frame(m))).collect())
}

/// The value of each channel of `timed` that moves a part, at each moment of a clip.
fn part_bindings(timed: &[&Channel], t: Option<f64>, once: bool, line: &[Moment]) -> Vec<Binding> {
    let mut names = BTreeSet::new();
    let mut movers: Vec<&&Channel> =
        timed.iter().filter(|c| c.carries && names.insert(&c.name)).collect();
    movers.sort_by(|a, b| a.name.cmp(&b.name));
    if movers.is_empty() {
        return Vec::new();
    }
    line.iter()
        .map(|m| {
            movers
                .iter()
                .map(|c| (c.name.clone(), channel_at(c, clip_cycles(c, t, once), *m).0))
                .collect()
        })
        .collect()
}

/// The channels that move a node, or those of one clip.
fn timed_channels<'c>(
    channels: &'c [Channel],
    members: Option<&Members>,
) -> Vec<&'c Channel> {
    channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled) || c.carries)
        .filter(|c| members.is_none_or(|m| m.contains(&c.key())))
        .collect()
}

/// The domain of a channel's track, and the `samples` driver values over it.
fn track_values(c: &Channel, samples: usize) -> ([f64; 2], Vec<f64>) {
    let (lo, hi) = c.meta.domain.unwrap_or(if c.meta.kind.as_deref() == Some("angle") {
        (0.0, 2.0 * std::f64::consts::PI)
    } else {
        (0.0, 1.0)
    });
    let n = samples.max(2);
    ([lo, hi], (0..n).map(|i| lo + (hi - lo) * (i as f64) / ((n - 1) as f64)).collect())
}

/// Bake one asset's full animation record — the `aitna anim --json` contract.
///
/// The bake binds no param, so every param takes its default: the CLI has no
/// slider. A coupled channel re-enters the compile with its driver bound
/// ([`crate::compile::joint_rests`]), which is how a nested or imported coupled
/// DOF resolves in its OWN scope rather than the caller's.
#[allow(clippy::too_many_arguments)]
pub fn bake(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
) -> Result<AnimBake, String> {
    let empty = Params::new();
    let ir = crate::compile::compile_static_with_params(
        shape, body, src, source, &empty, program, base_dir, resolver,
    )?;
    let joints = joints_of(&ir);
    let rig_names: BTreeSet<String> = joints.iter().map(|j| j.id.clone()).collect();
    let rest_map: HashMap<String, f64> = joints.iter().map(|j| (j.id.clone(), j.rest)).collect();

    let imports = crate::compile::Imports::load(program, base_dir, resolver);
    let mut env = Env::from_body(body);
    env.add_file_lets(program);
    for (alias, m) in imports.iter() {
        env.add_import(alias, m);
    }
    // One record has one line for a joint, so it holds what a view plays.
    let channels = in_view(resolve_channels(body, &mut env, &ir), None);

    let mut buckets = Buckets::default();
    for c in &channels {
        let dst = match c.bucket {
            Bucket::JointKeyed => &mut buckets.joint_keyed,
            Bucket::Coupled => &mut buckets.coupled,
            Bucket::Material => &mut buckets.material,
            Bucket::Geom => &mut buckets.geom,
        };
        dst.push(c.name.clone());
    }
    for v in [
        &mut buckets.joint_keyed,
        &mut buckets.coupled,
        &mut buckets.material,
        &mut buckets.geom,
    ] {
        v.sort();
        v.dedup();
    }

    // The shared timebase covers the channels that reach a NODE — a material or
    // geom channel exports nothing, so it does not stretch the loop.
    let timed: Vec<&Channel> = channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled))
        .collect();
    let t = loop_secs(&timed);

    let mut channel_cyc: BTreeMap<String, i64> = BTreeMap::new();
    let mut channel_curve: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    // Per joint, the DOF value at each phase — rest everywhere the channels do
    // not reach.
    let mut dof_tracks: HashMap<String, Vec<f64>> = rig_names
        .iter()
        .map(|jn| (jn.clone(), vec![rest_map.get(jn).copied().unwrap_or(0.0); N_PHASES]))
        .collect();

    let args = PhaseArgs { params: &empty, shape, body, src, source, program, base_dir, resolver, view: None };
    let mut memo = PhaseMemo::default();
    let mixes = together::mixes(&timed, t, false);
    for c in &channels {
        if c.bucket == Bucket::Geom {
            continue; // a geom channel reaches no node and is not sampled
        }
        let cyc = channel_cycles(c.period, t);
        // Quantized: see [`round9`] — the coupled re-assembly below must read
        // exactly the driver value this record publishes.
        let curve: Vec<f64> = sample_channel(c, cyc, N_PHASES).into_iter().map(round9).collect();
        channel_cyc.insert(c.name.clone(), cyc);
        match c.bucket {
            Bucket::JointKeyed => {
                dof_tracks.insert(c.targets[0].clone(), curve.clone());
            }
            // the joints of a mix need all its curves, which come after this loop
            Bucket::Coupled if mixes.iter().any(|m| m.holds(c)) => {}
            Bucket::Coupled => {
                // Re-assemble at each phase's driver value and read every target
                // joint's actuated DOF (`render.drive_rig`'s coupled branch).
                let mut tracks: HashMap<&str, Vec<f64>> =
                    c.targets.iter().map(|jn| (jn.as_str(), Vec::new())).collect();
                memo.fill(&args, &c.name, &curve)?;
                for s in &curve {
                    let dv = memo.rests(&c.name, *s);
                    for jn in &c.targets {
                        let v = dv
                            .get(jn.as_str())
                            .copied()
                            .unwrap_or_else(|| rest_map.get(jn).copied().unwrap_or(0.0));
                        tracks.get_mut(jn.as_str()).expect("a target track").push(v);
                    }
                }
                for (jn, tr) in tracks {
                    dof_tracks.insert(jn.to_string(), tr);
                }
            }
            _ => {}
        }
        channel_curve.insert(c.name.clone(), curve);
    }

    for m in &mixes {
        let names: Vec<&str> = m.lines.iter().map(|(c, _)| c.name.as_str()).collect();
        for (k, rests) in together::rests(&args, &names, &channel_curve)?.iter().enumerate() {
            for jn in &m.targets {
                dof_tracks.get_mut(jn).expect("a joint of the rig")[k] = rests.get(jn).copied().unwrap_or(0.0);
            }
        }
    }
    // a line on the joint itself replaces what a param gives it
    for c in channels.iter().filter(|c| c.bucket == Bucket::JointKeyed) {
        dof_tracks.insert(c.targets[0].clone(), channel_curve[&c.name].clone());
    }

    // The joints any channel actuates — the ones a glTF animation keyframes.
    let mut actuated: BTreeSet<String> = BTreeSet::new();
    for c in &channels {
        if matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled) {
            actuated.extend(c.targets.iter().cloned());
        }
    }

    let mut joint_curves: BTreeMap<String, Vec<Vec<f64>>> =
        actuated.iter().map(|jn| (jn.clone(), Vec::new())).collect();
    // `i` indexes the PHASE, and EVERY joint's track is read at it. An
    // iterator would walk one track, which is the wrong axis.
    #[allow(clippy::needless_range_loop)]
    for i in 0..N_PHASES {
        let dofs: HashMap<String, f64> = rig_names
            .iter()
            .map(|jn| (jn.clone(), dof_tracks[jn][i]))
            .collect();
        let jw = rigmath::joint_worlds(&joints, &dofs);
        for jn in &actuated {
            if let Some(m) = jw.get(jn) {
                joint_curves.get_mut(jn).expect("an actuated curve").push(m.m.to_vec());
            }
        }
    }

    let rest_jw = rigmath::joint_worlds(&joints, &rest_map);
    let rest_pose: BTreeMap<String, Vec<f64>> =
        rest_jw.iter().map(|(k, m)| (k.clone(), m.m.to_vec())).collect();

    let clips = synth_clips(&channels, &rig_names, &rest_jw);

    Ok(AnimBake {
        shape: ir.shape,
        channels: buckets,
        loop_secs: t,
        n_phases: N_PHASES,
        channel_cyc,
        channel_curve,
        joint_curves,
        rest_pose,
        clips,
    })
}

/// One coupled channel's DOF table: the driver domain, the driver values it was
/// sampled at, and every driven joint's DOF at each of those values.
#[derive(Debug, serde::Serialize)]
pub struct ChannelTrack {
    pub domain: [f64; 2],
    pub values: Vec<f64>,
    pub joints: BTreeMap<String, Vec<f64>>,
}

/// The `/api/tracks` envelope: per-channel DOF tables so a client that cannot
/// evaluate Aitna expressions still poses COUPLED joints by interpolation.
#[derive(Debug, serde::Serialize)]
pub struct ChannelTracks {
    /// The cache key `service.py::channel_tracks` computes — the rig plus the
    /// channel set. A consumer compares it for equality and nothing else.
    pub rig_key: String,
    pub samples: usize,
    pub channels: BTreeMap<String, ChannelTrack>,
    /// The clip that an export of the asset holds: with [`ClipSpan::keys`] an
    /// editor states the key count before it exports. `None` for a design that
    /// moves no joint. The service has no such field, so the envelope of the
    /// browser adds it ([`ChannelTracks::browser_json`]).
    #[serde(skip)]
    pub clip: Option<ClipSpan>,
    /// The parts that a channel moves with no joint, by channel. As `clip`, this is in
    /// the envelope of the browser only.
    #[serde(skip)]
    pub parts: BTreeMap<String, PartTable>,
    /// The channels that need a new mesh or a new material for each value: they have no
    /// table at all.
    #[serde(skip)]
    pub rebuild: Vec<String>,
    /// The joints with an exact function, in the envelope of the browser only.
    #[serde(skip)]
    pub curves: Option<Curves>,
}

/// The nodes of the parts that one channel moves, over the domain of the channel.
#[derive(Debug, serde::Serialize)]
pub struct PartTable {
    pub values: Vec<f64>,
    pub parts: BTreeMap<String, PartPoses>,
}

/// One node: its frame at rest (`t`, `q`), and per value `t`, `q` as `(w, x, y, z)` and
/// `s`. The part of the build moves by `T·R·S·(T₀·R₀)⁻¹` ([`crate::part_motion`]).
#[derive(Debug, serde::Serialize)]
pub struct PartPoses {
    pub frame: ([f64; 3], rigmath::Quat),
    pub t: Vec<[f64; 3]>,
    pub q: Vec<rigmath::Quat>,
    pub s: Vec<[f64; 3]>,
}

impl ChannelTracks {
    /// A table holds one channel, with the others at rest. So a joint that two channels drive has
    /// a true table only where the other one stands still. Where the joint has no function
    /// ([`Curves`]) either, the client builds the model again for the values of these channels.
    fn drop_shared(&mut self) {
        let exact = |j: &String| self.curves.as_ref().is_some_and(|c| c.joints.contains(j));
        let mut users: BTreeMap<&String, Vec<&String>> = BTreeMap::new();
        for (name, t) in &self.channels {
            for j in t.joints.keys().filter(|j| !exact(j)) {
                users.entry(j).or_default().push(name);
            }
        }
        let lost: BTreeSet<String> =
            users.into_values().filter(|n| n.len() > 1).flatten().cloned().collect();
        for name in lost {
            self.channels.remove(&name);
            self.parts.remove(&name);
            self.rebuild.push(name);
        }
        self.rebuild.sort();
        self.rebuild.dedup();
    }

    /// The envelope of the service, with `clip`, `parts` and `rebuild`.
    pub fn browser_json(&self) -> Result<serde_json::Value, serde_json::Error> {
        let mut v = serde_json::to_value(self)?;
        v["clip"] = serde_json::to_value(self.clip)?;
        v["parts"] = serde_json::to_value(&self.parts)?;
        v["rebuild"] = serde_json::to_value(&self.rebuild)?;
        if let Some(c) = &self.curves {
            v["curves"] = serde_json::json!({ "joints": c.joints, "program": c.program.to_json() });
        }
        Ok(v)
    }
}

/// Sample every COUPLED channel's driven joints across the channel's domain —
/// the port of `aitna/service.py::channel_tracks`.
///
/// The sampling axis is the DRIVER's own domain, not the animation phase
/// [`bake`] walks: the IDE scrubs a driver slider and needs the pose at that
/// value. `samples` values span `[lo, hi]` inclusive, and each one binds the
/// driver ([`crate::compile::joint_rests`]), which is how a nested or imported
/// coupled DOF resolves in its OWN scope. `bake`'s coupled branch does the same.
///
/// A DIRECT joint channel needs no table (the client drives the DOF straight),
/// so only channels the IR names as drivers appear.
///
/// `params` is the slider binding. Every sample binds `params` plus the
/// driver, so the table belongs to the design on screen. An empty `params`
/// leaves every param at its default.
#[allow(clippy::too_many_arguments)]
pub fn channel_tracks(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    params: &Params,
    rel_path: &str,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    samples: usize,
) -> Result<ChannelTracks, String> {
    let ir = crate::compile::compile_static_with_params(
        shape, body, src, source, params, program, base_dir, resolver,
    )?;
    channel_tracks_of(
        shape, body, src, source, params, rel_path, program, base_dir, resolver, samples, &ir,
    )
}

/// [`channel_tracks`] over a base IR that the caller compiled. `ir` must be
/// the compile with the same `params`: that is the IR [`channel_tracks`]
/// compiles, and the IR an `/api/ir` compile with that slider binding makes.
/// The IDE's build session passes its one compile here (live-edit plan,
/// step 2). The compiles with the driver bound still run.
#[allow(clippy::too_many_arguments)]
pub fn channel_tracks_of(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    params: &Params,
    rel_path: &str,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    samples: usize,
    ir: &AssetIR,
) -> Result<ChannelTracks, String> {
    let a = PhaseArgs { params, shape, body, src, source, program, base_dir, resolver, view: None };
    channel_tracks_shared(&a, rel_path, samples, ir, &mut PhaseMemo::default())
}

/// [`channel_tracks`] for a client that draws the model: with the exact functions of the
/// joints ([`Curves`]).
pub fn channel_tracks_exact(
    a: &PhaseArgs<'_>,
    rel_path: &str,
    samples: usize,
) -> Result<ChannelTracks, String> {
    let ir = crate::compile::compile_static_with_params(
        a.shape, a.body, a.src, a.source, a.params, a.program, a.base_dir, a.resolver,
    )?;
    Motion::new(a, &ir, samples, KeyRate::Preview).tracks(a, rel_path, &ir)
}

/// [`channel_tracks_of`] over the rests that `memo` holds. It compiles for the
/// values that `memo` does not hold, and it leaves them there.
pub fn channel_tracks_shared(
    a: &PhaseArgs<'_>,
    rel_path: &str,
    samples: usize,
    ir: &AssetIR,
    memo: &mut PhaseMemo,
) -> Result<ChannelTracks, String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    memo.learn(a, ir);
    let rest_map: HashMap<String, f64> =
        ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect();
    let mut channels = in_view(resolved_channels(a.body, a.program, a.base_dir, a.resolver, ir), a.view);
    let plan = memo.with_parts(a, ir, |m| part_plan(a, &channels, KeyRate::Preview, m));
    mark_carries(&mut channels, &plan);
    let parts = memo.with_parts(a, ir, |m| part_tables(&channels, &plan, samples, m));

    let rig_key = tracks_rig_key(rel_path, ir, samples);

    let mut out: BTreeMap<String, ChannelTrack> = BTreeMap::new();
    for c in &channels {
        // Only a channel the IR names as a DRIVER gets a table — `service.py`'s
        // `if ch.name not in asset.drivers: continue`.
        let Some(targets) = driven_joints(ir, &c.name) else { continue };
        let (domain, values) = track_values(c, samples);
        memo.fill(a, &c.name, &values)?;
        let mut joints: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for v in &values {
            let dv = memo.rests(&c.name, *v);
            for jn in &targets {
                let x = dv
                    .get(jn.as_str())
                    .copied()
                    .unwrap_or_else(|| rest_map.get(jn).copied().unwrap_or(0.0));
                joints.entry(jn.clone()).or_default().push(round9(x));
            }
        }
        out.insert(c.name.clone(), ChannelTrack { domain, values, joints });
    }
    let mut rebuild: Vec<String> = channels
        .iter()
        .filter(|c| c.bucket != Bucket::JointKeyed)
        .map(|c| c.name.clone())
        .filter(|n| !out.contains_key(n) && !parts.contains_key(n))
        .collect();
    rebuild.sort();
    rebuild.dedup();
    Ok(ChannelTracks { rig_key, samples, channels: out, clip: loop_span(&channels), parts, rebuild, curves: None })
}

/// The tables of the channels that move parts, for a client that draws each part itself.
///
/// A table holds one channel, with the others at the values of the build. So a part that
/// two channels move has no table, and neither has a channel that no joint reads and that
/// also shapes or paints a part: the client then builds the model again for each value.
fn part_tables(
    channels: &[Channel],
    plan: &PartPlan,
    samples: usize,
    memo: &PhaseMemo,
) -> Result<BTreeMap<String, PartTable>, Missing> {
    let mut out: BTreeMap<String, PartTable> = BTreeMap::new();
    let mut users: HashMap<String, Vec<String>> = HashMap::new();
    if plan.frames.is_empty() {
        // The channels shape parts and move no node.
        return Ok(out);
    }
    for c in channels.iter().filter(|c| c.carries) {
        let shapes = plan.paints.contains(&c.name)
            || plan.mixed.contains(&c.name)
            || plan.shapes.values().any(|by| by.contains(&c.name))
            || plan.lost.iter().any(|l| l.channel == c.name);
        if out.contains_key(&c.name) || (shapes && c.bucket != Bucket::Coupled) {
            continue;
        }
        // A quick turn needs more poses. A step has no table: the client builds it again.
        // The client then goes straight from pose to pose, so each span gets the poses that
        // keep that way half a pixel from the motion. No function of a part exists, as it
        // does for a joint ([`Curves`]).
        let bind = |v: f64| vec![(c.name.clone(), v)];
        let mut n = samples.max(2);
        let table = loop {
            let (_, values) = track_values(c, n);
            let at: Vec<Binding> = values.iter().map(|v| bind(*v)).collect();
            let errors = span_errors(&plan.frames, &at, memo, |k, f| {
                bind(values[k] + (values[k + 1] - values[k]) * f)
            })?;
            if errors.iter().all(|e| e.0 <= 1.0) {
                let values = finer(&values, &errors);
                let at = values.iter().map(|v| bind(*v)).collect::<Vec<_>>();
                memo.all_parts(&at)?;
                break Some((values, at));
            }
            n = 2 * n - 1;
            if n > MOST_SAMPLES {
                break None;
            }
        };
        let Some((values, at)) = table else { continue };
        let (tracks, _) = part_tracks(&plan.frames, &at, memo)?;
        let mut parts = BTreeMap::new();
        for t in tracks {
            users.entry(t.part.clone()).or_default().push(c.name.clone());
            parts.insert(
                t.part,
                PartPoses {
                    frame: (t.frame.t, t.frame.q),
                    t: t.poses.iter().map(|p| p.t).collect(),
                    q: t.poses.iter().map(|p| p.q).collect(),
                    s: t.poses.iter().map(|p| p.s).collect(),
                },
            );
        }
        if !parts.is_empty() {
            out.insert(c.name.clone(), PartTable { values, parts });
        }
    }
    for name in users.into_values().filter(|n| n.len() > 1).flatten() {
        out.remove(&name);
    }
    Ok(out)
}

/// Cut each span into the pieces that bring its error to half a pixel. The error of a
/// straight way falls with the square of its length. The table never has more than
/// [`MOST_SAMPLES`]: each pose is a compile.
fn finer(values: &[f64], errors: &[(f64, f64)]) -> Vec<f64> {
    let cuts = |scale: f64| -> Vec<usize> {
        // the look is not at the worst place of its span, so there is a reserve
        errors.iter().map(|e| ((1.5 * e.1).sqrt() * scale).ceil().max(1.0) as usize).collect()
    };
    let mut n = cuts(1.0);
    let whole: usize = n.iter().sum();
    if whole >= MOST_SAMPLES {
        let room = MOST_SAMPLES.saturating_sub(1 + n.len()) as f64;
        n = cuts(room / whole as f64);
    }
    let mut out = vec![values[0]];
    for (w, n) in values.windows(2).zip(n) {
        out.extend((1..n).map(|i| w[0] + (w[1] - w[0]) * i as f64 / n as f64));
        out.push(w[1]);
    }
    out
}

/// `service.py::channel_tracks`'s cache key, byte for byte: the sha256 of a
/// `json.dumps(..., sort_keys=True)` over the path, the shape, the sample
/// count, every joint's rig record, every channel record, and the sorted driver
/// names — truncated to 24 hex characters.
fn tracks_rig_key(rel_path: &str, ir: &AssetIR, samples: usize) -> String {
    let joints: Vec<serde_json::Value> = ir
        .joints
        .iter()
        .map(|j| {
            serde_json::json!([
                j.id,
                j.kind,
                j.dof,
                j.rest,
                j.domain,
                j.drivers,
            ])
        })
        .collect();
    let chans: Vec<serde_json::Value> = ir
        .channels
        .iter()
        .map(|c| serde_json::json!([c.name, c.mode, c.domain, c.period]))
        .collect();
    let drivers: Vec<&String> = ir.drivers.keys().collect();
    let payload = serde_json::json!([rel_path, ir.shape, samples, joints, chans, drivers]);
    crate::hash::sha256_hex(&crate::pyjson::dumps_compact(&payload))[..24].to_string()
}

/// Two deterministic synthetic clips (channels sorted by name, first half in
/// clip `a`, the rest in `b`). `--clip` is an export-time flag, not language
/// surface, so there is nothing in the source to read a real split off — this
/// is what makes the per-clip timebase and the rest-hold contract gradable.
fn synth_clips(
    channels: &[Channel],
    rig_names: &BTreeSet<String>,
    rest_jw: &HashMap<String, Mat4>,
) -> Vec<Clip> {
    let mut members: Vec<&Channel> = channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled))
        .collect();
    if members.len() < 2 {
        return Vec::new();
    }
    members.sort_by(|a, b| a.name.cmp(&b.name));
    let mid = members.len().div_ceil(2);
    let mut out = Vec::new();
    for (tag, group) in [("a", &members[..mid]), ("b", &members[mid..])] {
        if group.is_empty() {
            continue;
        }
        let mut names: Vec<String> = group.iter().map(|c| c.name.clone()).collect();
        names.sort();
        let member_joints: BTreeSet<String> =
            group.iter().flat_map(|c| c.targets.iter().cloned()).collect();
        let clip_t = loop_secs(group);
        let rest_hold: BTreeMap<String, Vec<f64>> = rig_names
            .iter()
            .filter(|jn| !member_joints.contains(*jn))
            .filter_map(|jn| rest_jw.get(jn).map(|m| (jn.clone(), m.m.to_vec())))
            .collect();
        out.push(Clip {
            name: tag.to_string(),
            members: names,
            member_joints: member_joints.into_iter().collect(),
            loop_secs: clip_t,
            rest_hold,
        });
    }
    out
}


// --------------------------------------------------------------------------- //
//  the glTF clip                                                               //
// --------------------------------------------------------------------------- //

/// The keys of a PREVIEW clip: the live view of an editor bakes one for each edit
/// and plays the channel tracks, so it pays for this count whatever the length.
///
/// An export takes [`KeyRate`], whose default follows the length of the clip. In
/// both cases the clip emits ONE key more: it closes the seam at `t = duration`,
/// where the phase has advanced a WHOLE number of cycles and the value equals key 0
/// again. A player then loops `0 → duration` with no jump.
pub const PREVIEW_KEYS: KeyRate = KeyRate::Preview;

/// The length and the key grid of one clip, and the count that `rate` gives it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct ClipSpan {
    pub duration: f64,
    pub grid: usize,
}

impl ClipSpan {
    /// The clip of `channels` on their shared loop, or to the end of the longest one
    /// when all of them play one time.
    fn of(channels: &[&Channel]) -> ClipSpan {
        let (t, once) = clip_time(channels);
        // A clip that plays one time has its own keys at its corners ([`corners`]).
        let cycles = channels.iter().map(|c| {
            let cycles = if once { 1 } else { channel_cycles(c.period, t) };
            (cycles, !(once && c.clip.is_some()) && c.meta.mode.as_deref() == Some("pingpong"))
        });
        ClipSpan { duration: clip_duration(t), grid: rigmath::key_grid(cycles) }
    }

    pub fn keys(&self, rate: KeyRate) -> usize {
        rigmath::clip_keys(rate, self.duration, self.grid)
    }

    /// The advisory of a clip that is too long for its rate.
    fn limited(&self, name: &str, rate: KeyRate, channels: &[&Channel]) -> Option<Advisory> {
        let KeyRate::PerSecond(r) = rate else { return None };
        (self.duration * r > MAX_KEYS as f64 + 1e-6).then(|| Advisory {
            code: "W-ANIM-KEYS".into(),
            channel: name.into(),
            message: format!(
                "clip '{name}' of {} s would get {:.0} keys at {r} per second; it has the \
                 limit of {MAX_KEYS}, {:.1} per second{}",
                self.duration,
                self.duration * r,
                MAX_KEYS as f64 / self.duration,
                clocks_meet(channels, self.duration)
            ),
        })
    }
}

/// The span of the first clip of [`clip_sets`], or `None` when no channel moves a
/// joint: what an editor needs to state a key count before the export.
fn loop_span(channels: &[Channel]) -> Option<ClipSpan> {
    clip_sets(channels).first().map(|s| ClipSpan::of(&s.channels))
}

/// The clips of an asset with no `--clip` list, and the channels of each.
///
/// Each `clip NAME = { … }` of the program gives one, in the order of the program, and then
/// each clip of an instance. The lines outside give `loop` and `once`, after the named ones.
fn clip_sets(channels: &[Channel]) -> Vec<ClipSet<'_>> {
    sets_of(timed_channels(channels, None))
}

/// One clip of a file, and its channels.
struct ClipSet<'c> {
    name: String,
    /// The program names it. Else it is the `loop` or the `once` of the lines outside.
    named: bool,
    channels: Vec<&'c Channel>,
}

fn sets_of(channels: Vec<&Channel>) -> Vec<ClipSet<'_>> {
    let mut sets: Vec<ClipSet<'_>> = Vec::new();
    let (inside, outside): (Vec<&Channel>, Vec<&Channel>) =
        channels.into_iter().partition(|c| c.clip.is_some());
    for c in inside {
        let name = c.clip.as_ref().map_or(String::new(), |c| c.name.clone());
        match sets.iter_mut().find(|s| s.name == name) {
            Some(s) => s.channels.push(c),
            None => sets.push(ClipSet { name, named: true, channels: vec![c] }),
        }
    }
    let (once, rest): (Vec<_>, Vec<_>) = outside.into_iter().partition(|c| plays_once(c));
    for (name, channels) in [("loop", rest), ("once", once)] {
        if !channels.is_empty() {
            sets.push(ClipSet { name: name.to_string(), named: false, channels });
        }
    }
    sets
}

/// The channels of a view that plays one thing: the clip `want`, or the first one of the program, with
/// the `loop` lines outside the clips. A program with no clip gives all its channels (`clips.py::view`).
fn in_view(channels: Vec<Channel>, want: Option<&str>) -> Vec<Channel> {
    let mut clips = channels.iter().filter_map(|c| c.clip.as_ref()).map(|c| c.name.as_str());
    let first = clips.clone().next().map(str::to_string);
    let Some(shown) = want.filter(|w| clips.any(|c| c == *w)).map(str::to_string).or(first) else {
        return channels;
    };
    let shown = |c: &Channel| match &c.clip {
        Some(clip) => clip.name == shown,
        None => !plays_once(c),
    };
    channels.into_iter().filter(shown).collect()
}

/// One channel of a [`Show`].
pub(crate) struct Line<'c> {
    pub(crate) channel: &'c Channel,
    /// The cycles in one run of its clip.
    cycles: f64,
    /// The runs of its clip in the time of the show.
    runs: f64,
    /// The clip plays one time, and then the line holds its end.
    once: bool,
}

impl Line<'_> {
    /// The value at the share `u` of the show.
    pub(crate) fn at(&self, u: f64) -> f64 {
        let x = u * self.runs;
        let ease = self.channel.ease.as_ref().map(|e| {
            let f: &dyn Fn(f64) -> f64 = &**e;
            f
        });
        let phase = if self.once { x.min(1.0) } else { x } * self.cycles;
        rigmath::sweep_value(&self.channel.meta, phase, ease)
    }

    /// The whole cycles of the line in the show ([`rigmath::fair_count`]).
    pub(crate) fn laps(&self) -> i64 {
        (self.cycles * if self.once { self.runs.min(1.0) } else { self.runs }).ceil() as i64
    }
}

/// What a player runs at the same time.
pub(crate) struct Show<'c> {
    /// The clip of the program, where it is one.
    pub(crate) clip: Option<String>,
    /// It plays one time, so its end is a pose too.
    pub(crate) ends: bool,
    pub(crate) lines: Vec<Line<'c>>,
}

impl Show<'_> {
    /// The steps that move something: 1 for a clip.
    pub(crate) fn steps(&self) -> usize {
        let starts = self.lines.iter().flat_map(|l| l.channel.steps.iter()).map(|s| s.start.to_bits());
        starts.collect::<BTreeSet<u64>>().len().max(1)
    }
}

/// The shows of an asset: each clip, one after the other, with the `loop` lines outside the
/// clips under it. A program with no clip has one show, and all its channels are in it
/// (`aitna/clips.py::shows` is the Python twin).
///
/// The review reads this list and the export writes [`clip_sets`], of the same function
/// ([`sets_of`]), so the two have the same clips.
pub(crate) fn shows<'c>(channels: Vec<&'c Channel>) -> Vec<Show<'c>> {
    if channels.iter().all(|c| c.clip.is_none()) {
        let t = loop_secs(&channels);
        let line = |channel: &'c Channel| Line {
            channel,
            cycles: channel_cycles(channel.period, t) as f64,
            runs: 1.0,
            once: false,
        };
        return vec![Show { clip: None, ends: false, lines: channels.into_iter().map(line).collect() }];
    }
    let mut sets = sets_of(channels);
    let under = sets.iter().position(|s| !s.named && s.name == "loop").map(|i| sets.remove(i));
    if sets.is_empty() {
        sets.extend(under);
        return sets.iter().map(|s| show(s, None)).collect();
    }
    sets.iter().map(|s| show(s, under.as_ref())).collect()
}

/// The show of one clip, with the lines of `under` below it. It lasts until each of the two has
/// run at least one time, and to a common end where the clip repeats.
fn show<'c>(set: &ClipSet<'c>, under: Option<&ClipSet<'c>>) -> Show<'c> {
    let time = |s: &ClipSet<'c>| {
        let (t, once) = clip_time(&s.channels);
        (t, once, clip_duration(t))
    };
    let own = time(set);
    let all = match under.map(time) {
        None => own.2,
        Some(low) if own.1 => own.2.max(low.2),
        Some(low) => rigmath::loop_timebase(&[own.2, low.2]).unwrap_or(own.2),
    };
    let mut lines = Vec::new();
    for s in std::iter::once(set).chain(under) {
        let (t, once, span) = time(s);
        lines.extend(s.channels.iter().map(|&channel| Line {
            channel,
            cycles: clip_cycles(channel, t, once),
            runs: all / span,
            once,
        }));
    }
    Show { clip: set.named.then(|| set.name.clone()), ends: own.1, lines }
}

/// The loop of a clip of `channels`, and `true` when the clip plays one time. That
/// clip ends with its longest channel, and the others hold.
/// A clip of the program knows its own time ([`ClipOf`]).
fn clip_time(channels: &[&Channel]) -> (Option<f64>, bool) {
    if let Some(clip) = channels.first().and_then(|c| c.clip.as_ref()) {
        return (clip.t, clip.once);
    }
    if !channels.is_empty() && channels.iter().all(|c| plays_once(c)) {
        (channels.iter().filter_map(|c| c.period).reduce(f64::max), true)
    } else {
        (loop_secs(channels), false)
    }
}

/// One joint's animated node properties. A property this joint never moves is
/// `None` — a hinge rotates about a fixed pivot, a slide translates without
/// rotating, and only a travel joint moves both.
pub struct JointTrack {
    /// The RAW joint id — the name the rig manifest and the glTF node share.
    pub joint: String,
    /// Node-LOCAL translation per key.
    pub translation: Option<Vec<[f64; 3]>>,
    /// Node-LOCAL rotation per key, `(w, x, y, z)`.
    pub rotation: Option<Vec<rigmath::Quat>>,
}

/// One seamless loop over the shared timebase, as node-local TRS tracks.
pub struct GltfClip {
    /// The glTF animation name. [`bake_clip`] names the single whole-asset loop
    /// `loop`; [`bake_named_clips`] names each clip after its `--clip NAME`.
    pub name: String,
    /// Seconds for one full loop — [`clip_duration`].
    pub duration: f64,
    /// Key times in SECONDS, `0 … duration` inclusive.
    pub times: Vec<f64>,
    pub tracks: Vec<JointTrack>,
    /// The parts that move with no joint, at the same keys.
    pub parts: Vec<PartTrack>,
    /// The parts that another clip moves and this one does not, at rest.
    pub parts_hold: Vec<PartTrack>,
    /// The parts whose shape this clip changes.
    pub shapes: Vec<WeightTrack>,
    /// The parts whose shape another clip changes and this one does not, at rest.
    pub shapes_hold: Vec<WeightTrack>,
    /// What [`fit_shapes`] reads of the clip.
    play: Play,
    /// The REST-HOLD tracks of a named clip: every joint the clip does NOT
    /// drive, at its rest node-local TRS, ONE key. This is what makes a runtime
    /// cross-fade to another clip return those joints to rest instead of
    /// freezing them mid-motion (`export.py::bake_clips`'s `_restore_hold`).
    /// [`bake_clip`]'s whole-asset loop leaves it empty — a single clip has no
    /// other clip to fade from.
    pub rest_hold: Vec<JointTrack>,
    /// Every channel of the clip is `animate … once`: the clip plays one time and holds
    /// its last pose. glTF has no field for this, so the writer states it in `extras`.
    pub once: bool,
    /// `W-ANIM-DEAD` per channel that never moves (R2: the channel is still
    /// emitted in full; this only reports it).
    ///
    /// ASSET-level, not clip-level: one bake reports the same advisories on
    /// every clip it returns, so a consumer reads them once.
    pub advisories: Vec<Advisory>,
    /// Channels that reach no node at all — an appearance channel (glTF core
    /// has no material animation) and a channel that changes the shape of a part
    /// (it would need the mesh rebuilt per frame). ASSET-level, like
    /// [`GltfClip::advisories`].
    pub material: Vec<String>,
    pub geom: Vec<String>,
    /// The motion that no node holds, by channel and part.
    pub lost: Vec<LostMotion>,
    /// `W-ANIM-KEYS`: this clip has fewer keys than its rate asks for.
    pub limited: Option<Advisory>,
}

impl GltfClip {
    /// True when the asset moves at least one NODE — i.e. there is an animation
    /// to write. False for an asset whose only channels are appearance or
    /// geometry ones, which still carries advisories.
    pub fn animates(&self) -> bool {
        !self.tracks.is_empty() || !self.parts.is_empty() || !self.shapes.is_empty()
    }

    /// The joints and the parts whose last pose is not their first one: a player that repeats the
    /// clip shows a jump there. The poses count, and not the values of the channels.
    pub fn open_ends(&self) -> Vec<&str> {
        fn apart<const N: usize>(a: &[f64; N], b: &[f64; N]) -> bool {
            a.iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-6 * x.abs().max(y.abs()).max(1.0))
        }
        // `q` and `-q` are one turn
        let turned = |a: &rigmath::Quat, b: &rigmath::Quat| apart(a, b) && apart(a, &b.map(|x| -x));
        fn ends<T>(v: &[T]) -> Option<(&T, &T)> {
            v.first().zip(v.last())
        }
        let joints = self.tracks.iter().filter(|t| {
            t.translation.as_deref().and_then(ends).is_some_and(|(a, b)| apart(a, b))
                || t.rotation.as_deref().and_then(ends).is_some_and(|(a, b)| turned(a, b))
        });
        let parts = (self.parts.iter())
            .filter(|p| ends(&p.poses).is_some_and(|(a, b)| apart(&a.t, &b.t) || turned(&a.q, &b.q) || apart(&a.s, &b.s)));
        let shapes = self.shapes.iter().filter(|s| {
            ends(&s.weights).is_some_and(|(a, b)| a.iter().zip(b).any(|(x, y)| (x - y).abs() > 1e-6))
        });
        let mut out: Vec<&str> = joints.map(|t| t.joint.as_str()).collect();
        out.extend(parts.map(|p| p.part.as_str()));
        out.extend(shapes.map(|s| s.morph.part.as_str()));
        out
    }
}

/// The node-LOCAL translation + rotation of `j` at DOF `dof`, INCLUDING the
/// constant parent-inverse the composition law puts between a joint and its
/// parent (`world(j) = world(parent) · T(-pivot_parent) · local(j)`; a TRAVEL
/// parent contributes the identity instead — its children ride the curve frame
/// rigidly).
fn node_local_trs(j: &Joint, dof: f64, parent: Option<&Joint>) -> ([f64; 3], rigmath::Quat) {
    let (mut t, q) = rigmath::joint_local_trs(j, dof);
    if let Some(p) = parent {
        if p.kind != JointKind::Travel {
            t = [t[0] - p.pivot[0], t[1] - p.pivot[1], t[2] - p.pivot[2]];
        }
    }
    (t, q)
}

/// Choose the sign of each quaternion key to stay in the same hemisphere as
/// its predecessor. `q` and `-q` encode the same rotation, but raw component
/// interpolation (notably Blender F-curves) travels the long way between
/// opposite representatives. glTF's LINEAR rotation rule already selects the
/// short path; canonicalizing here also protects less careful consumers and
/// keeps the Rust and Blender bakes byte-semantically aligned.
fn make_quaternions_compatible(qs: &mut [rigmath::Quat], reference: rigmath::Quat) {
    let mut previous = reference;
    for q in qs {
        let dot = (0..4).map(|k| previous[k] * q[k]).sum::<f64>();
        if dot < 0.0 {
            // Negate all four components: `-q` is the same rotation, on the near
            // side of the hemisphere boundary.
            for c in q.iter_mut() {
                *c = -*c;
            }
        }
        previous = *q;
    }
}

/// The node-LOCAL TRS of `j` in the REST pose the realizer BAKES.
///
/// A travel joint's rest frame is NOT `joint_local` at the rest DOF: the
/// reference seats it at the IR's own `pivot`/`axis`, sampled off the rail's
/// EXACT curve, while the animation law samples the CANONICAL polyline (spec
/// §3.7.1) — a chord approximation that differs by ~8e-4 on a `circle(0.4)`
/// rail. The mesh bytes are baked against the exact-curve rest, so the STATIC
/// node transform must use it too; the animation tracks stay on the polyline
/// law, which is the runtime contract `rigmath_golden.json` pins. See
/// RESEARCH.md's entry on the two travel-rest laws.
fn rest_node_trs(j: &Joint, parent: Option<&Joint>) -> ([f64; 3], rigmath::Quat) {
    let (mut t, q) = match j.kind {
        JointKind::Travel => (j.pivot, rigmath::travel_turn(j.rail_turn, j.axis)),
        _ => rigmath::joint_local_trs(j, j.rest),
    };
    if let Some(p) = parent {
        if p.kind != JointKind::Travel {
            t = [t[0] - p.pivot[0], t[1] - p.pivot[1], t[2] - p.pivot[2]];
        }
    }
    (t, q)
}

/// The static node-local TRS of every joint, by raw id — what a glTF writer
/// puts on the joint nodes so the un-animated document shows the REST pose the
/// mesh bytes were baked for.
pub fn rest_node_transforms(joints: &[Joint]) -> BTreeMap<String, ([f64; 3], rigmath::Quat)> {
    let by: HashMap<&str, &Joint> = joints.iter().map(|j| (j.id.as_str(), j)).collect();
    joints
        .iter()
        .map(|j| {
            let parent = j.parent.as_deref().and_then(|p| by.get(p).copied());
            (j.id.clone(), rest_node_trs(j, parent))
        })
        .collect()
}

/// Bake ONE seamless loop for `ir`'s animated joints, as node-local TRS tracks.
///
/// `Ok(None)` means the asset animates no NODE — it declares no channel, or
/// every channel it declares is an appearance or geometry channel, neither of
/// which glTF core can carry.
///
/// R2: every animated property gets the full key set, including a channel whose
/// sampled values never move. Blender's exporter drops such a channel on an
/// undocumented internal epsilon; this writer emits it and reports
/// `W-ANIM-DEAD` instead, so what the file contains is stated by one rule
/// rather than by a heuristic that drifts between versions.
#[allow(clippy::too_many_arguments)]
pub fn bake_clip(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    params: &Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &AssetIR,
    keys: KeyRate,
) -> Result<GltfClip, String> {
    let a = PhaseArgs { params, shape, body, src, source, program, base_dir, resolver, view: None };
    bake_clip_shared(&a, ir, keys, &mut PhaseMemo::default())
}

/// [`bake_clip`] over the rests that `memo` holds. It compiles for the values that
/// `memo` does not hold, and it leaves them there.
pub fn bake_clip_shared(
    a: &PhaseArgs<'_>,
    ir: &AssetIR,
    keys: KeyRate,
    memo: &mut PhaseMemo,
) -> Result<GltfClip, String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    memo.learn(a, ir);
    let ctx = part_ctx(a, ir, keys, memo);
    let mut frames = ctx.frames.clone();
    bake_from_ctx(a, &ctx, &mut frames, "loop", None, keys, memo)
}

/// The clips of an asset with no `--clip` list: the `loop` of [`bake_clip_shared`], and a
/// second clip `once` for the channels that play one time. A player repeats a clip or it
/// does not, so the two kinds cannot share one. The clips move different joints, and a
/// player starts them together. An asset with no `once` channel has the one clip `loop`.
pub fn bake_clips_shared(
    a: &PhaseArgs<'_>,
    ir: &AssetIR,
    keys: KeyRate,
    memo: &mut PhaseMemo,
) -> Result<Vec<GltfClip>, String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    memo.learn(a, ir);
    let ctx = part_ctx(a, ir, keys, memo);
    let mut frames = ctx.frames.clone();
    let sets = clip_sets(&ctx.channels);
    let named = sets.iter().any(|s| s.named);
    let in_file = |name: &str| sets.iter().any(|s| s.named && s.name == name);
    let names: BTreeSet<&str> =
        ctx.channels.iter().filter_map(|c| c.clip.as_ref()).map(|c| c.name.as_str()).collect();
    let empty: Vec<Advisory> = names
        .into_iter()
        .filter(|n| !in_file(n))
        .map(|n| Advisory {
            code: "W-ANIM-CLIP".into(),
            channel: n.into(),
            message: format!(
                "the clip `{n}` moves no joint and no part, so the file has no animation with this name"
            ),
        })
        .collect();
    if !named && !sets.iter().any(|s| s.name == "once") {
        let mut clips = vec![bake_from_ctx(a, &ctx, &mut frames, "loop", None, keys, memo)?];
        clips[0].advisories.extend(empty);
        fit_shapes(a, &ctx, &mut clips, Together::All, memo);
        return Ok(clips);
    }
    // The clip that a player starts together with each other one.
    let under = sets.iter().position(|s| !s.named && s.name == "loop");
    let mut clips = Vec::new();
    for ClipSet { name, channels, .. } in &sets {
        let members = channels.iter().map(|c| c.key()).collect();
        clips.push(bake_from_ctx(a, &ctx, &mut frames, name, Some(&members), keys, memo)?);
    }
    let (joints, taken): (BTreeSet<String>, BTreeSet<String>) = match under {
        Some(i) => (
            clips[i].tracks.iter().map(|t| t.joint.clone()).collect(),
            clips[i].parts.iter().map(|p| p.part.clone()).collect(),
        ),
        None => Default::default(),
    };
    let mut both: Vec<LostMotion> = Vec::new();
    for (i, clip) in clips.iter_mut().enumerate() {
        // `loop` runs at the same time, so each clip leaves its joints alone, and it leaves
        // theirs. With no clip in the program, `once` runs with it and holds nothing.
        clip.rest_hold.retain(|t| named && Some(i) != under && !joints.contains(&t.joint));
        clip.parts_hold.retain(|p| named && Some(i) != under && !taken.contains(&p.part));
        if Some(i) == under {
            continue;
        }
        // One node plays one of them. The clip that repeats keeps the part.
        let (lost, own): (Vec<_>, Vec<_>) =
            clip.parts.drain(..).partition(|p| taken.contains(&p.part));
        clip.parts = own;
        both.extend(lost.into_iter().map(|p| LostMotion {
            channel: clip.name.clone(),
            part: p.part,
            why: TWO_CLIPS.into(),
        }));
        let (lost, own): (Vec<_>, Vec<_>) =
            clip.tracks.drain(..).partition(|t| joints.contains(&t.joint));
        clip.tracks = own;
        both.extend(lost.into_iter().map(|t| LostMotion {
            channel: clip.name.clone(),
            part: moved_by(ir, &t.joint),
            why: TWO_CLIPS.into(),
        }));
    }
    clips[0].lost.extend(both);
    clips[0].advisories.extend(empty);
    let how = if named { Together::With(under) } else { Together::All };
    fit_shapes(a, &ctx, &mut clips, how, memo);
    Ok(clips)
}

/// The part that a joint moves, for a message.
fn moved_by(ir: &AssetIR, joint: &str) -> String {
    let part = ir.joints.iter().find(|j| j.id == joint).and_then(|j| j.part.as_deref());
    part.unwrap_or(joint).replace("::", "__")
}

/// Which clips of a file a player runs at the same time.
#[derive(Clone, Copy, PartialEq)]
enum Together {
    /// All of them: the `loop` and the `once` of a program with no clip.
    All,
    /// Each one with this one, and no two others.
    With(Option<usize>),
}

/// The timeline of a clip, with the channels that move or shape a part.
#[derive(Default)]
struct Play {
    channels: Vec<Channel>,
    t: Option<f64>,
    once: bool,
    line: Vec<Moment>,
    times: Vec<f64>,
}

/// The poses of one part, from compiles of the whole program.
struct PartPosesFrom<'a> {
    args: &'a PhaseArgs<'a>,
    ir: &'a AssetIR,
    memo: &'a mut PhaseMemo,
    /// The clips that change the shape of the part.
    plays: Vec<&'a Play>,
    part: &'a str,
    /// The values of the channels at each pose, by its `id`.
    at: Vec<Binding>,
    by: HashMap<Vec<(String, u64)>, usize>,
}

impl PartPosesFrom<'_> {
    fn id(&mut self, clip: usize, m: Moment) -> usize {
        let p = self.plays[clip];
        let timed: Vec<&Channel> = p.channels.iter().collect();
        let at = part_bindings(&timed, p.t, p.once, &[m]).pop().unwrap_or_default();
        *self.by.entry(parts_key(&at)).or_insert_with(|| {
            self.at.push(at);
            self.at.len() - 1
        })
    }
}

/// The mesh of a part with its corner normals.
fn skin_of(geo: &serde_json::Value, curves: &[crate::geo::Curve]) -> Option<Skin> {
    let mesh = crate::realize::realize_part(geo, curves).ok()??;
    let normals = crate::shade::corner_normals(&mesh);
    Some(Skin { pos: mesh.pos, tris: mesh.tris, normals })
}

impl shape_motion::Poses for PartPosesFrom<'_> {
    fn skin(&mut self, id: usize) -> Result<(Skin, Mat4), &'static str> {
        let (part, at) = (self.part, &self.at[id]);
        self.memo.with_parts(self.args, self.ir, |m| {
            let snap = m.parts(at.clone())?;
            if let Some(why) = snap.lost.get(part).or_else(|| snap.lost.get("")) {
                return Ok(Err(*why));
            }
            let skin = match snap.shaped.get(part) {
                Some((geo, curves)) => skin_of(geo, curves),
                None => {
                    let p = self.ir.parts.iter().find(|p| p.id == part);
                    p.and_then(|p| skin_of(&p.geo, &p.curves))
                }
            };
            let node = snap.moved.get(part).cloned().unwrap_or(Mat4::IDENT);
            Ok(skin.map(|s| (s, node)).ok_or(part_motion::VANISHES))
        })
    }

    fn at(&mut self, clip: usize, u: f64) -> usize {
        self.id(clip, Moment::at(u))
    }
}

/// Give the clips the weights of each part whose shape a channel changes. The clips of one
/// asset share the targets. Two clips that run at the same time cannot both change one part.
fn fit_shapes(
    args: &PhaseArgs<'_>,
    ctx: &ClipCtx<'_>,
    clips: &mut [GltfClip],
    how: Together,
    memo: &mut PhaseMemo,
) {
    let under = |c: usize| how == Together::With(Some(c));
    let plays: Vec<Play> = clips.iter_mut().map(|c| std::mem::take(&mut c.play)).collect();
    let names: Vec<String> = clips.iter().map(|c| c.name.clone()).collect();
    for (part, by) in &ctx.shapes {
        let Some(rest) = ctx.ir.parts.iter().find(|p| p.id == *part) else { continue };
        let Some(rest) = skin_of(&rest.geo, &rest.curves) else { continue };
        let used: Vec<usize> = (0..plays.len())
            .filter(|&c| plays[c].channels.iter().any(|ch| by.contains(&ch.name)))
            .collect();
        let mut from = PartPosesFrom {
            args,
            ir: ctx.ir,
            memo,
            plays: used.iter().map(|&c| &plays[c]).collect(),
            part,
            at: Vec::new(),
            by: HashMap::new(),
        };
        let mut lines: Vec<(String, Vec<Pose>)> = Vec::new();
        for (k, &c) in used.iter().enumerate() {
            let Play { line, times, .. } = &plays[c];
            let gap = 1e-5 * (times.last().copied().unwrap_or(0.0) + 1.0);
            let poses = (0..line.len()).map(|i| Pose {
                id: from.id(k, line[i]),
                time: times[i],
                u: line[i].u,
                jump: times.get(i + 1).is_some_and(|t| t - times[i] < gap),
            });
            lines.push((names[c].clone(), poses.collect()));
        }
        let channel = by.iter().cloned().collect::<Vec<_>>().join(", ");
        let limit = from.memo.morphs;
        let found = match used.len() {
            0 => continue,
            n if n > 1 && (how == Together::All || used.iter().any(|&c| under(c))) => Err(TWO_CLIPS),
            _ => shape_motion::fit((part, &channel), &lines, limit, &rest, &mut from),
        };
        let tracks = match found {
            Ok(tracks) => tracks.unwrap_or_default(),
            Err(why) => {
                clips[0].lost.push(LostMotion { channel, part: part.clone(), why: why.into() });
                continue;
            }
        };
        let Some(morph) = tracks.first().map(|t| t.morph.clone()) else { continue };
        for (&c, track) in used.iter().zip(tracks) {
            clips[c].shapes.push(track);
        }
        // The cross-fade to a clip that leaves the shape alone ends at rest.
        let free = how != Together::All && !used.iter().any(|&c| under(c));
        for clip in clips.iter_mut().enumerate().filter(|(c, _)| free && !under(*c) && !used.contains(c)) {
            clip.1.shapes_hold.push(WeightTrack {
                morph: morph.clone(),
                times: vec![0.0],
                weights: vec![vec![0.0; morph.targets.len()]],
            });
        }
    }
}

/// The cycles of `c` in a clip of `t` seconds. A clip that repeats has a whole number of them.
fn clip_cycles(c: &Channel, t: Option<f64>, once: bool) -> f64 {
    match (once, t, c.period) {
        (true, Some(t), Some(p)) if p > 0.0 => t / p,
        _ => channel_cycles(c.period, t) as f64,
    }
}

/// Does the channel play one time? The default mode is that of [`rigmath::sweep_value`].
fn plays_once(c: &Channel) -> bool {
    match c.meta.mode.as_deref() {
        Some(m) if !m.is_empty() => m == "once",
        _ => c.meta.kind.as_deref() != Some("angle") && c.meta.domain.is_none(),
    }
}

/// The channel that a `--clip` list names. An author writes the name of a channel, or for
/// a channel that drives a joint, the name of that joint or of its DOF. A DOF name of two
/// joints that move is an error. Any other name comes back as it is, and a note names it.
fn clip_channel(name: &str, channels: &[Channel], ir: &AssetIR) -> Result<String, String> {
    if channels.iter().any(|c| c.name == name) {
        return Ok(name.to_string());
    }
    let direct = || channels.iter().filter(|c| c.bucket == Bucket::JointKeyed);
    if let Some(c) = direct().find(|c| c.targets[0] == name) {
        return Ok(c.name.clone());
    }
    let dof = |id: &str| ir.joints.iter().find(|j| j.id == id).and_then(|j| j.dof.as_deref());
    let named: BTreeMap<&str, &str> = direct()
        .filter(|c| dof(&c.targets[0]) == Some(name))
        .map(|c| (c.targets[0].as_str(), c.name.as_str()))
        .collect();
    if named.len() > 1 {
        let joints: Vec<String> = named.keys().map(|j| j.to_string()).collect();
        return Err(format!(
            "--clip: '{name}' is the DOF of {} joints that move: {}. Name the joint",
            joints.len(),
            py_list(&joints)
        ));
    }
    Ok(named.values().next().map_or(name, |c| c).to_string())
}

/// Bake one NAMED clip per `specs` entry — the `--clip NAME=chan,chan` mode of
/// `aitna/bpy/export.py`, which the reroute engine consumes as glTF animation
/// names it selects by state (`idle` / `walk` / …).
///
/// A clip is a FULL-RIG pose track. Its member channels animate over the clip's
/// OWN loop — the lcm of only THOSE channels' periods, [`loop_secs`] over the
/// member set — and every joint the clip does not drive takes a one-key
/// rest-hold track ([`GltfClip::rest_hold`]). Two clips of one asset therefore
/// have different durations, and a cross-fade between them returns the joints
/// the incoming clip does not drive to rest.
///
/// The name of a clip is the name a consumer selects it by. `specs` entries
/// that repeat a name MERGE into one clip carrying the union of their channels,
/// in first-appearance order — Blender's glTF exporter merges same-named NLA
/// tracks into one animation, and this writer matches that.
///
/// Returns the clips plus the NOTE lines `export.py` prints, verbatim: a
/// channel a clip names that the rig does not have, a clip with no rig channel
/// at all (skipped), and the rig channels that appear in no clip (not
/// exported). The caller decides where a note goes — stderr for the CLI, the
/// review envelope for the wasm entry.
#[allow(clippy::too_many_arguments)]
pub fn bake_named_clips(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    params: &Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &AssetIR,
    keys: KeyRate,
    specs: &[(String, Vec<String>)],
    morphs: usize,
) -> Result<(Vec<GltfClip>, Vec<String>), String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    // Every clip of one bake shares the rests.
    let args = PhaseArgs { params, shape, body, src, source, program, base_dir, resolver, view: None };
    let mut memo = PhaseMemo::for_file(morphs);
    memo.learn(&args, ir);
    let mut ctx = part_ctx(&args, ir, keys, &mut memo);
    // One list of clips is in force, and `--clip` makes this one. So a joint has one line. A
    // sequence is made of the lines of clips, and it is none of them.
    let mut lines = std::mem::take(&mut ctx.channels);
    lines.retain(|c| c.steps.is_empty());
    ctx.channels = lines.iter().map(|c| Channel { clip: None, ..c.clone() }).collect();
    let mut frames = ctx.frames.clone();
    let rig_channels: BTreeSet<String> = ctx
        .channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled) || c.carries)
        .map(|c| c.name.clone())
        .collect();

    // Same-named specs merge, first appearance fixes the order.
    let mut order: Vec<String> = Vec::new();
    let mut merged: HashMap<String, Vec<String>> = HashMap::new();
    for (name, chans) in specs {
        let slot = merged.entry(name.clone()).or_insert_with(|| {
            order.push(name.clone());
            Vec::new()
        });
        for c in chans {
            let c = clip_channel(c, &ctx.channels, ir)?;
            let own: BTreeSet<&str> = lines
                .iter()
                .filter(|l| l.name == c)
                .filter_map(|l| l.clip.as_ref().map(|c| c.name.as_str()))
                .collect();
            if own.len() > 1 {
                let own: Vec<String> = own.into_iter().map(|c| format!("`{c}`")).collect();
                return Err(format!(
                    "--clip: '{c}' has a motion in each of the clips {}. Export with no --clip \
                     to get each of them",
                    own.join(", ")
                ));
            }
            if !slot.contains(&c) {
                slot.push(c);
            }
        }
    }

    let mut notes: Vec<String> = Vec::new();
    // The orphan note comes first, as `export.py::main` prints it before it
    // calls `bake_clips`.
    let clipped: BTreeSet<&String> = merged.values().flatten().collect();
    let orphan: Vec<String> = rig_channels
        .iter()
        .filter(|c| !clipped.contains(c))
        .cloned()
        .collect();
    if !orphan.is_empty() {
        notes.push(format!(
            "note: rig channel(s) {} appear in no --clip — not exported",
            py_list(&orphan)
        ));
    }

    let mut clips = Vec::new();
    for name in &order {
        let want = &merged[name];
        let members: BTreeSet<String> =
            want.iter().filter(|c| rig_channels.contains(*c)).cloned().collect();
        let missing: Vec<String> = want
            .iter()
            .filter(|c| !rig_channels.contains(*c))
            .cloned()
            .collect();
        if !missing.is_empty() {
            let mut m = missing;
            m.sort();
            notes.push(format!(
                "note: clip '{name}': channel(s) {} not found among the rig channels — \
                 skipped in this clip",
                py_list(&m)
            ));
        }
        if members.is_empty() {
            notes.push(format!("note: clip '{name}' has no rig channels — skipped"));
            continue;
        }
        let keyed = members.iter().map(|m| (m.clone(), None)).collect();
        let clip = bake_from_ctx(&args, &ctx, &mut frames, name, Some(&keyed), keys, &mut memo)?;
        let one_time: Vec<String> = ctx
            .channels
            .iter()
            .filter(|c| members.contains(&c.name) && plays_once(c))
            .map(|c| c.name.clone())
            .collect();
        if !clip.once && !one_time.is_empty() {
            notes.push(format!(
                "note: clip '{name}' mixes channels that repeat with channel(s) {} that play \
                 once — a player that repeats the clip plays them again. Put them in their own \
                 --clip",
                py_list(&one_time)
            ));
        }
        clips.push(clip);
    }
    fit_shapes(&args, &ctx, &mut clips, Together::With(None), &mut memo);
    Ok((clips, notes))
}

/// A Python list literal of strings — `['a', 'b']`. The note lines quote
/// `export.py`'s `print(f"… {sorted(missing)} …")` byte for byte, so a consumer
/// that greps one path's output finds the same text in the other's.
fn py_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
    format!("[{}]", inner.join(", "))
}

/// What every clip of one asset shares: the joints, the rest DOFs, and the
/// resolved channels. Resolving costs an import load and a full `Env` walk, so
/// a multi-clip bake pays it ONCE and filters the channel list per clip.
struct ClipCtx<'i> {
    ir: &'i AssetIR,
    frames: BTreeMap<String, part_motion::Trs>,
    shapes: BTreeMap<String, BTreeSet<String>>,
    lost: Vec<LostMotion>,
    joints: Vec<Joint>,
    rig_names: BTreeSet<String>,
    rest_map: HashMap<String, f64>,
    channels: Vec<Channel>,
    material: Vec<String>,
    geom: Vec<String>,
    /// The rows of `W-RAIL-SCALE`: a clip shows what the rest pose hides.
    rails: Vec<Advisory>,
}

/// Every `animate` channel of a compiled asset, resolved to its bucket: the
/// declared lines, plus the lines of instanced sub-shapes ([`assembly_animations`]).
/// `ir` is the compile of `body`. The imports load once for each call.
pub(crate) fn resolved_channels(
    body: &[Stmt],
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &AssetIR,
) -> Vec<Channel> {
    let imports = crate::compile::Imports::load(program, base_dir, resolver);
    let mut env = Env::from_body(body);
    env.add_file_lets(program);
    for (alias, m) in imports.iter() {
        env.add_import(alias, m);
    }
    resolve_channels(body, &mut env, ir)
}

/// [`clip_ctx`] with the part motion of the channels.
fn part_ctx<'i>(
    a: &PhaseArgs<'_>,
    ir: &'i AssetIR,
    keys: KeyRate,
    memo: &mut PhaseMemo,
) -> ClipCtx<'i> {
    let mut ctx = clip_ctx(a.body, a.program, a.base_dir, a.resolver, ir);
    if keys == KeyRate::Preview {
        ctx.channels = in_view(ctx.channels, a.view); // the live view plays no other clip
    }
    let plan = memo.with_parts(a, ir, |m| part_plan(a, &ctx.channels, keys, m));
    mark_carries(&mut ctx.channels, &plan);
    // A channel that a node holds in full is not a motion that the file lacks.
    ctx.geom.retain(|g| !plan.carries.contains(g) || plan.lost.iter().any(|l| l.channel == *g));
    let unlisted: Vec<String> =
        plan.paints.into_iter().filter(|p| !ctx.material.contains(p)).collect();
    // The reason of such a channel is the row of its material.
    ctx.geom.retain(|g| !unlisted.contains(g));
    ctx.material.extend(unlisted);
    ctx.material.sort();
    ctx.lost = plan.lost;
    ctx.frames = plan.frames;
    ctx.shapes = plan.shapes;
    ctx
}

fn clip_ctx<'i>(
    body: &[Stmt],
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &'i AssetIR,
) -> ClipCtx<'i> {
    let joints = joints_of(ir);
    let rig_names: BTreeSet<String> = joints.iter().map(|j| j.id.clone()).collect();
    let rest_map: HashMap<String, f64> = joints.iter().map(|j| (j.id.clone(), j.rest)).collect();

    let channels = resolved_channels(body, program, base_dir, resolver, ir);

    // An APPEARANCE or GEOMETRY channel reaches no node, so it neither stretches
    // the loop nor takes a track. It is still reported: a channel the author
    // declared and the file cannot carry is exactly what a consumer must be told.
    let mut material: Vec<String> = channels
        .iter()
        .filter(|c| c.bucket == Bucket::Material)
        .map(|c| c.name.clone())
        .collect();
    let mut geom: Vec<String> = channels
        .iter()
        .filter(|c| c.bucket == Bucket::Geom)
        .map(|c| c.name.clone())
        .collect();
    material.sort();
    geom.sort();

    ClipCtx {
        ir,
        frames: BTreeMap::new(),
        shapes: BTreeMap::new(),
        lost: Vec::new(),
        joints,
        rig_names,
        rest_map,
        channels,
        material,
        geom,
        rails: crate::review::rail_scale_advisories(ir)
            .into_iter()
            .map(|a| Advisory { code: a.code, channel: String::new(), message: a.msg })
            .collect(),
    }
}

// --------------------------------------------------------------------------- //
//  the TIMELINE of a clip: its keys, and two keys at each jump                 //
// --------------------------------------------------------------------------- //

/// One moment of a clip. `u` in `[0, 1]` is the share of its loop. At the moment
/// where a channel starts its next cycle, `before` is the END of the old cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moment {
    u: f64,
    before: bool,
}

impl Moment {
    fn at(u: f64) -> Moment {
        Moment { u, before: false }
    }
    fn end(u: f64) -> Moment {
        Moment { u, before: true }
    }
}

/// The value of `c` at a moment, and the signature of its `ease:`
/// ([`crate::branch`]).
fn channel_at(c: &Channel, cycles: f64, m: Moment) -> (f64, u64) {
    let (v, notes) = crate::branch::record(0, || {
        let ease = c.ease.as_ref().map(|e| {
            let f: &dyn Fn(f64) -> f64 = &**e;
            f
        });
        let phase = m.u * cycles;
        let whole = (phase - phase.round()).abs() < 1e-9;
        if m.before && whole && rigmath::restarts(&c.meta) {
            return rigmath::sweep_end(&c.meta, ease);
        }
        rigmath::sweep_value(&c.meta, if whole { phase.round() } else { phase }, ease)
    });
    (v, notes[0])
}

/// The node pose of the joint of each DOF that `c` drives, at one value of `c`.
struct Poses<'a> {
    by: HashMap<&'a str, &'a Joint>,
    /// The rail of each `travel` joint. [`rigmath::joint_local_trs`] measures it at each
    /// call, and the search for the jumps makes thousands of calls.
    rails: HashMap<&'a str, PathRead>,
}

impl<'a> Poses<'a> {
    fn of(joints: &'a [Joint]) -> Poses<'a> {
        let rails = joints
            .iter()
            .filter(|j| j.kind == JointKind::Travel)
            .filter_map(|j| Some((j.id.as_str(), PathRead::rail(j.path_pieces.as_deref())?)))
            .collect();
        Poses { by: joints.iter().map(|j| (j.id.as_str(), j)).collect(), rails }
    }

    /// The pose for a COMPARISON of two DOFs of one joint.
    fn trs(&self, joint: &str, dof: f64) -> Option<([f64; 3], rigmath::Quat)> {
        let j = self.by.get(joint).copied()?;
        let parent = j.parent.as_deref().and_then(|p| self.by.get(p).copied());
        let Some((at, tangent)) = self.rails.get(joint).map(|r| r.at(dof)) else {
            return Some(node_local_trs(j, dof, parent));
        };
        // the parent moves every point of the rail by one amount, so no comparison of
        // two poses needs it
        Some((at, rigmath::travel_turn(j.rail_turn, tangent)))
    }

    /// The angle in radians that the joint turns between two DOF values with no jump
    /// between them. A quaternion cannot tell 350° from 10°, so a hinge gives its DOF.
    fn turn(&self, joint: &str, a: f64, b: f64) -> f64 {
        match self.by.get(joint).map(|j| &j.kind) {
            Some(JointKind::Travel) => {
                let (Some((_, p)), Some((_, q))) = (self.trs(joint, a), self.trs(joint, b)) else {
                    return 0.0;
                };
                let dot = (0..4).map(|i| p[i] * q[i]).sum::<f64>().abs();
                2.0 * libm::acos(dot.min(1.0))
            }
            Some(JointKind::Slide) | None => 0.0,
            Some(_) => (a - b).abs(),
        }
    }

    /// Does the frame of a `travel` joint turn more than [`MAX_TURN`] between two DOF
    /// values? At neighbouring moments that is a corner of the rail, or the point where
    /// the frame rolls over. A smaller corner is a facet of a sampled curve: a line
    /// through it is nearer to the curve.
    fn flips(&self, joint: &str, a: f64, b: f64) -> bool {
        self.by.get(joint).is_some_and(|j| j.kind == JointKind::Travel)
            && self.turn(joint, a, b) > MAX_TURN
    }

    /// Do two DOF values put the joint at two poses? A full turn does not. The bounds
    /// (1e-7 of the length unit, 1e-6 rad) are above the rounding of an evaluation.
    /// They judge neighbouring f64 moments, so no speed of a real motion reaches them.
    fn differ(&self, joint: &str, a: f64, b: f64) -> bool {
        let (Some((ta, qa)), Some((tb, qb))) = (self.trs(joint, a), self.trs(joint, b)) else {
            return false;
        };
        let dot = |a: rigmath::Quat, b: rigmath::Quat| (0..4).map(|i| a[i] * b[i]).sum::<f64>();
        // `|a - b|²` of unit quaternions is `2 - 2 dot`, exact near a dot of 1
        let s = if dot(qa, qb) < 0.0 { -1.0 } else { 1.0 };
        let turn: f64 = (0..4).map(|i| (qa[i] - s * qb[i]).powi(2)).sum();
        (0..3).any(|i| (ta[i] - tb[i]).abs() > 1e-7) || turn > 2.5e-13
    }
}

/// The most that a joint turns between two keys of a clip with a rate, 30°. A player
/// turns the short way, so above 180° it turns backward, and well below that an eased
/// turn is already wrong.
const MAX_TURN: f64 = std::f64::consts::PI / 6.0;

/// How often [`bake_from_ctx`] looks for one more jump of a part at one key count.
const MOST_ROUNDS: usize = 16;

/// What [`find_jumps`] saw in one channel.
#[derive(Default)]
struct Jumps {
    /// (before, after) each jump.
    at: Vec<(Moment, Moment)>,
    /// The largest turn between two keys with no jump between them, in radians.
    turn: f64,
}

/// What [`find_jumps`] looks at: a channel, or a [`Mix`] of them.
struct Voice<'a> {
    name: &'a str,
    /// The value at a moment, and the signature of the `ease:` behind it.
    at: Box<dyn Fn(Moment) -> (f64, u64) + 'a>,
    /// Where it jumps back to its start.
    restarts: Vec<f64>,
    targets: &'a [String],
    /// The DOFs are functions of the value. Else the value IS the DOF.
    coupled: bool,
    /// A part follows the value.
    carries: bool,
}

impl<'a> Voice<'a> {
    fn of(c: &'a Channel, cycles: f64) -> Voice<'a> {
        Voice {
            name: &c.name,
            at: Box::new(move |m| channel_at(c, cycles, m)),
            restarts: together::restarts_of(c, cycles),
            targets: &c.targets,
            coupled: c.bucket == Bucket::Coupled,
            carries: c.carries,
        }
    }

    /// `c` in a mix: the mix looks at the joints.
    fn beside(c: &'a Channel, cycles: f64) -> Voice<'a> {
        Voice { targets: &[], coupled: false, ..Voice::of(c, cycles) }
    }

    fn mix(m: &'a Mix) -> Voice<'a> {
        Voice {
            name: &m.name,
            at: Box::new(|at| m.at(at)),
            restarts: m.restarts(),
            targets: &m.targets,
            coupled: true,
            carries: false,
        }
    }
}

/// The moments of a clip of `n` keys where a joint of `c` JUMPS.
///
/// A jump can be in three places only. A `loop` starts its next cycle at `j / cycles`.
/// A function inside the `ease:` or the DOF expression changes its branch
/// ([`crate::branch`]). Or the frame of a rail turns at a point ([`Poses::flips`]). Where two neighbours show one of these, this cuts the
/// stretch between them until its ends are neighbouring f64 numbers. A continuous
/// motion has one pose there, whatever its speed, so it is never taken for a jump.
fn find_jumps(
    c: &Voice<'_>,
    n: usize,
    poses: &Poses<'_>,
    args: &PhaseArgs<'_>,
    memo: &mut PhaseMemo,
) -> Result<Jumps, String> {
    let coupled = c.coupled;
    type Seen = (Moment, f64, [u64; 2]);
    let look = |ms: &[Moment], memo: &mut PhaseMemo| -> Result<Vec<Seen>, String> {
        let at: Vec<(f64, u64)> = ms.iter().map(|m| (c.at)(*m)).collect();
        if coupled {
            memo.fill_signed(args, c.name, &at.iter().map(|a| a.0).collect::<Vec<_>>())?;
        }
        Ok(ms
            .iter()
            .zip(at)
            .map(|(m, (v, e))| (*m, v, [e, if coupled { memo.branch(c.name, v) } else { 0 }]))
            .collect())
    };
    let mut line: Vec<Moment> = (0..n).map(|i| Moment::at(i as f64 / n as f64)).collect();
    line.push(Moment::end(1.0));
    for &u in &c.restarts {
        line.retain(|m| (m.u - u).abs() > 1e-12);
        let i = line.partition_point(|m| m.u < u);
        line.splice(i..i, [Moment::end(u), Moment::at(u)]);
    }
    let seen = look(&line, memo)?;
    // the DOFs of each joint at two moments
    let dofs = |a: f64, b: f64, memo: &PhaseMemo| -> Vec<(&str, f64, f64)> {
        if !coupled {
            return c.targets.iter().map(|j| (j.as_str(), a, b)).collect();
        }
        let (ra, rb) = (memo.rests(c.name, a), memo.rests(c.name, b));
        c.targets.iter().filter_map(|j| Some((j.as_str(), *ra.get(j)?, *rb.get(j)?))).collect()
    };
    let jumps = |a: &Seen, b: &Seen, memo: &PhaseMemo| {
        // two values at one moment are the two sides of a new cycle
        let branch = a.2 != b.2 || a.0.u == b.0.u;
        // An `ease:` that jumps moves the value itself, and a part follows the value.
        (c.carries && branch && (a.1 - b.1).abs() > 1e-9 * (1.0 + a.1.abs()))
            || dofs(a.1, b.1, memo)
                .into_iter()
                .any(|(j, a, b)| (branch && poses.differ(j, a, b)) || poses.flips(j, a, b))
    };
    let mut turn: f64 = 0.0;
    let mut found: Vec<(Seen, Seen)> = Vec::new();
    let mut open: Vec<(Seen, Seen)> = Vec::new();
    for w in seen.windows(2) {
        if w[0].0.u == w[1].0.u {
            found.push((w[0], w[1]));
        } else if w[0].2 != w[1].2 || jumps(&w[0], &w[1], memo) {
            open.push((w[0], w[1]));
        }
    }
    while !open.is_empty() {
        // Many cuts in one round: a compile can cost more than all its lanes.
        let cuts = if memo.one_by_one(c.name) { 1 } else { (1024 / open.len()).clamp(1, 63) };
        let inside = |a: f64, b: f64| -> Vec<Moment> {
            let mut us: Vec<f64> =
                (1..=cuts).map(|i| a + (b - a) * (i as f64 / (cuts + 1) as f64)).collect();
            us.retain(|u| *u > a && *u < b);
            us.dedup();
            us.into_iter().map(Moment::at).collect()
        };
        let sets: Vec<Vec<Moment>> = open.iter().map(|(a, b)| inside(a.0.u, b.0.u)).collect();
        let mut new = look(&sets.concat(), memo)?.into_iter();
        let mut next = Vec::new();
        for ((a, b), set) in open.into_iter().zip(sets) {
            if set.is_empty() {
                found.push((a, b));
                continue;
            }
            // two changes of the signature are two jumps in this stretch
            let mut row = vec![a];
            row.extend(new.by_ref().take(set.len()));
            row.push(b);
            // Ends with one pose hold no jump, so a branch that changes nothing
            // (an `atan2` that leaves its half plane) ends the search early.
            next.extend(
                row.windows(2)
                    .filter(|w| jumps(&w[0], &w[1], memo))
                    .map(|w| (w[0], w[1])),
            );
        }
        open = next;
    }
    found.retain(|(a, b)| jumps(a, b, memo));
    found.sort_by(|x, y| x.0 .0.u.total_cmp(&y.0 .0.u));
    // A jump at the seam ends on the closing key, and the seam needs one only.
    let at_seam = |m: Moment| m.u as f32 == 1.0;
    let mut at: Vec<(Moment, Moment)> = Vec::new();
    for (a, b) in found {
        if !at_seam(b.0) {
            at.push((a.0, b.0));
        } else if at.last().is_none_or(|(_, b)| !at_seam(*b)) {
            at.push((a.0, Moment::end(1.0)));
        }
    }
    for w in seen.windows(2) {
        let within = |(a, b): &(Moment, Moment)| a.u >= w[0].0.u && b.u <= w[1].0.u;
        if w[0].0.u < w[1].0.u && w[0].2 == w[1].2 && !at.iter().any(within) {
            turn = dofs(w[0].1, w[1].1, memo)
                .into_iter()
                .fold(turn, |m, (j, a, b)| m.max(poses.turn(j, a, b)));
        }
    }
    Ok(Jumps { at, turn })
}

/// The corners of the lines in a clip of the program that plays one time, as shares of the clip:
/// where a shorter `once` line stops, and where a `pingpong` turns. The common period of such lines
/// says nothing about the length of the clip, so no even grid has a key at each corner.
fn corners(timed: &[&Channel]) -> Vec<f64> {
    let Some(ClipOf { t: Some(t), once: true, .. }) = timed.first().and_then(|c| c.clip.as_ref()) else {
        return Vec::new();
    };
    let of = |c: &&Channel| -> Vec<f64> {
        if !c.steps.is_empty() {
            return c.steps.iter().flat_map(StepLine::corners).map(|s| s / t).filter(|u| 1e-9 < *u && *u < 1.0 - 1e-9).collect();
        }
        let p = c.period.unwrap_or(DEFAULT_PERIOD);
        let (step, most) = match plays_once(c) {
            true => (p, 1),
            // a line that starts again has two keys there ([`find_jumps`])
            false if rigmath::restarts(&c.meta) => return Vec::new(),
            false => (p / 2.0, MAX_KEYS),
        };
        (1..=most).map(|k| k as f64 * step / t).take_while(|u| *u < 1.0 - 1e-9).collect()
    };
    let mut out: Vec<f64> = timed.iter().flat_map(of).collect();
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

/// Do the channels that move a part turn back, or start again, at more moments than a clip has
/// keys? Then no clip of this length shows them, and a search for each moment is lost work
/// (AF-507).
fn turns_over_limit(timed: &[&Channel], t: Option<f64>, once: bool) -> bool {
    let steps = |c: &&&Channel| -> i64 {
        let twice = if c.meta.mode.as_deref() == Some("pingpong") { 2 } else { 1 };
        let moves = c.carries && !plays_once(c) && (twice == 2 || rigmath::restarts(&c.meta));
        if moves { (clip_cycles(c, t, once) * f64::from(twice)).ceil() as i64 } else { 0 }
    };
    let counts: Vec<i64> = timed.iter().map(|c| steps(&c)).collect();
    let most = MAX_KEYS as i64;
    if counts.iter().any(|n| *n > most) || counts.iter().sum::<i64>() <= most {
        return counts.iter().any(|n| *n > most);
    }
    // two channels can turn at one moment
    let mut at: Vec<f64> = counts.iter().flat_map(|n| (0..*n).map(|k| k as f64 / *n as f64)).collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    at.len() > MAX_KEYS
}

/// The cause of a long clip, for a message: the periods that meet again only at its end, and
/// near ones that meet sooner. Empty where the length is not from two periods.
fn clocks_meet(timed: &[&Channel], duration: f64) -> String {
    let mut periods: Vec<(&str, f64)> = Vec::new();
    for c in timed {
        let p = c.period.unwrap_or(0.0);
        if p > 0.0 && !periods.iter().any(|q| q.1 == p) {
            periods.push((&c.name, p));
        }
    }
    let longest = periods.iter().fold(0.0, |m: f64, p| m.max(p.1));
    if periods.len() < 2 || duration < 2.0 * longest {
        return String::new();
    }
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    let list = |ps: &[f64]| {
        let ps: Vec<String> = ps.iter().take(4).map(|p| format!("{} s", round(*p))).collect();
        match &ps[..] {
            [a, b] => format!("{a} and {b}"),
            _ => ps.join(", ") + if periods.len() > 4 { ", …" } else { "" },
        }
    };
    let own: Vec<f64> = periods.iter().map(|p| p.1).collect();
    let mut out = format!(". The periods {} meet again only after {} s", list(&own), round(duration));
    let near = [0.1, 0.5].into_iter().find_map(|step| {
        let near: Vec<f64> = own.iter().map(|p| round((p / step).round() * step)).collect();
        let t = rigmath::loop_timebase(&near)?;
        (near.iter().all(|p| *p > 0.0) && t <= 0.25 * duration && t <= 30.0 * longest).then_some((near, t))
    });
    if let Some((near, t)) = near {
        out += &format!("; {} meet after {} s", list(&near), round(t));
    }
    out
}

/// The moments of a clip: its `n` even keys, the key that closes the loop, and the two
/// keys of each jump. The times are in seconds. The key before a jump is one f32 step
/// before the key after it, because a glTF file holds its times as f32.
fn timeline(n: usize, duration: f64, jumps: &[(Moment, Moment)]) -> (Vec<Moment>, Vec<f64>) {
    let mut line: Vec<Moment> = (0..n).map(|i| Moment::at(i as f64 / n as f64)).collect();
    line.push(Moment::end(1.0));
    line.extend(jumps.iter().flat_map(|(a, b)| [*a, *b]));
    line.sort_by(|a, b| a.u.total_cmp(&b.u).then(b.before.cmp(&a.before)));
    line.dedup();
    let mut times: Vec<f64> = line.iter().map(|m| m.u * duration).collect();
    let sides = JumpSet::of(jumps);
    for k in (0..line.len() - 1).rev() {
        let next = times[k + 1] as f32;
        let last = sides.holds(line[k], line[k + 1]);
        if last || times[k] as f32 >= next {
            times[k] = next.next_down() as f64;
        }
    }
    (line, times)
}

/// Bake ONE clip out of a resolved [`ClipCtx`].
///
/// `members` selects the channels that drive this clip: `None` is the
/// whole-asset loop ([`bake_clip`]), `Some(set)` a named clip whose loop and
/// tracks come from those channels alone and whose other joints rest-hold.
fn bake_from_ctx(
    args: &PhaseArgs<'_>,
    ctx: &ClipCtx<'_>,
    frames: &mut BTreeMap<String, part_motion::Trs>,
    name: &str,
    members: Option<&Members>,
    keys: KeyRate,
    memo: &mut PhaseMemo,
) -> Result<GltfClip, String> {
    let ClipCtx {
        ir,
        frames: _,
        shapes,
        lost,
        joints,
        rig_names,
        rest_map,
        channels,
        material,
        geom,
        rails,
    } = ctx;
    let is_member = |c: &Channel| members.is_none_or(|m| m.contains(&c.key()));

    let timed = timed_channels(channels, members);
    let (t, once) = clip_time(&timed);
    let span = ClipSpan::of(&timed);
    let duration = span.duration;
    let poses = Poses::of(joints);
    let mut n = span.keys(keys);
    // A rate gives more keys to a clip that turns more than `MAX_TURN` between two of
    // them. One round is exact for a hinge; a `travel` can need a second one, because
    // a rail can turn more than the 180° that two keys show.
    let mut jumps: Vec<(Moment, Moment)>;
    let mut quick = false;
    let corners = corners(&timed);
    let mixes = together::mixes(&timed, t, once);
    mixes.iter().for_each(|m| memo.add_mix(m));
    let over = matches!(keys, KeyRate::PerSecond(_)) && turns_over_limit(&timed, t, once);
    loop {
        // the two sides of a corner are one key
        jumps = corners.iter().map(|u| (Moment::at(*u), Moment::at(*u))).collect();
        if keys == KeyRate::Preview {
            break;
        }
        let mut turn: f64 = 0.0;
        let voices = timed.iter().map(|c| {
            let of = if mixes.iter().any(|m| m.holds(c)) { Voice::beside } else { Voice::of };
            of(c, clip_cycles(c, t, once))
        });
        for v in voices.chain(mixes.iter().map(Voice::mix)) {
            let seen = find_jumps(&v, n, &poses, args, memo)?;
            turn = turn.max(seen.turn);
            for j in seen.at {
                if !jumps.contains(&j) {
                    jumps.push(j);
                }
            }
        }
        if over {
            quick = true;
            break;
        }
        if timed.iter().any(|c| c.carries) {
            let bind = |m: Moment| part_bindings(&timed, t, once, &[m]).remove(0);
            // A new jump gives new spans, and each can hold another one.
            let mut dense = false;
            // `--keys` gives the count, and no corner adds to it
            let corners = !matches!(keys, KeyRate::Count(_));
            for _ in 0..MOST_ROUNDS {
                let line = timeline(n, duration, &jumps).0;
                let seen = between_keys(frames, &line, &jumps, &bind, corners, (args, ir), memo);
                match seen {
                    Between::Dense => dense = true,
                    Between::Jumps(new) => {
                        let first = jumps.len();
                        jumps.extend(new);
                        if jumps.len() > first {
                            continue;
                        }
                    }
                }
                break;
            }
            if dense {
                turn = turn.max(2.0 * MAX_TURN);
            }
            let line = timeline(n, duration, &jumps).0;
            let at = part_bindings(&timed, t, once, &line);
            let (moved, _) = memo.with_parts(args, ir, |m| part_tracks(frames, &at, m));
            let sides = JumpSet::of(&jumps);
            for p in &moved {
                for (k, w) in p.poses.windows(2).enumerate() {
                    if !sides.holds(line[k], line[k + 1]) {
                        turn = turn.max(part_motion::turn(&w[0], &w[1]));
                    }
                }
            }
            if dense && n == MAX_KEYS {
                quick = true;
            }
        }
        let more = (turn / MAX_TURN - 1e-9).ceil().max(1.0) as usize;
        if matches!(keys, KeyRate::Count(_)) || more == 1 || n == MAX_KEYS {
            break;
        }
        n = (n * more).min(MAX_KEYS);
    }
    let (line, times) = timeline(n, duration, &jumps);
    let samples = line.len();
    let at = part_bindings(&timed, t, once, &line);
    // A key of a longer clip can move a part that no key of the plan moves.
    let mut lost = lost.clone();
    let late = memo.with_parts(args, ir, |m| new_frames(frames, &at, m));
    let channel = at.first().map_or(String::new(), |b| {
        b.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join(", ")
    });
    for (part, frame) in late {
        match frame {
            Ok(f) => {
                frames.insert(part, f);
            }
            // The plan reports a part that shears at its keys.
            Err(why) if !lost.iter().any(|l| l.part == part) => {
                lost.push(LostMotion { channel: channel.clone(), part, why: why.into() });
            }
            Err(_) => {}
        }
    }
    if quick {
        let why = format!("{}{}", part_motion::QUICK, clocks_meet(&timed, duration));
        lost.push(LostMotion { channel, part: String::new(), why: why.into() });
    }
    let (parts, more_lost) = memo.with_parts(args, ir, |m| part_tracks(frames, &at, m));
    for (part, why) in more_lost {
        if !lost.iter().any(|l| l.part == part) {
            let channel = at[0].iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join(", ");
            lost.push(LostMotion { channel, part, why: why.into() });
        }
    }

    let mut dof_tracks: HashMap<String, Vec<f64>> = rig_names
        .iter()
        .map(|jn| (jn.clone(), vec![rest_map.get(jn).copied().unwrap_or(0.0); samples]))
        .collect();
    let mut actuated: BTreeSet<String> = BTreeSet::new();

    // Each voice with its curve, and its value where the loop starts again. Where the end of the
    // loop is the pose of its start (a full turn), the closing key IS the start.
    let voices = channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled) && is_member(c))
        .filter(|c| !mixes.iter().any(|m| m.holds(c)))
        .map(|c| Voice::of(c, clip_cycles(c, t, once)));
    // A line on the joint itself comes last: it replaces what a param gives the joint.
    let (own, driven): (Vec<_>, Vec<_>) =
        voices.chain(mixes.iter().map(Voice::mix)).partition(|v| !v.coupled);
    for v in &driven {
        let mut curve: Vec<f64> = line.iter().map(|m| (v.at)(*m).0).collect();
        let (start, end) = ((v.at)(Moment::at(1.0)).0, curve[samples - 1]);
        // one compile for the curve and the pose of the start
        let all: Vec<f64> = curve.iter().copied().chain([start]).collect();
        memo.fill(args, v.name, &all)?;
        let (a, b) = (memo.rests(v.name, start), memo.rests(v.name, end));
        let same = v.targets.iter().all(|j| match (a.get(j), b.get(j)) {
            (Some(a), Some(b)) => !poses.differ(j, *a, *b),
            _ => true,
        });
        if same {
            curve[samples - 1] = start;
        }
        memo.fill(args, v.name, &curve)?;
        for j in v.targets {
            let rest = rest_map.get(j).copied().unwrap_or(0.0);
            let at = |s: &f64| memo.rests(v.name, *s).get(j).copied().unwrap_or(rest);
            dof_tracks.insert(j.clone(), curve.iter().map(at).collect());
            actuated.insert(j.clone());
        }
    }
    for v in &own {
        let mut curve: Vec<f64> = line.iter().map(|m| (v.at)(*m).0).collect();
        let start = (v.at)(Moment::at(1.0)).0;
        let joint = &v.targets[0];
        if !poses.differ(joint, start, curve[samples - 1]) {
            curve[samples - 1] = start;
        }
        dof_tracks.insert(joint.clone(), curve);
        for c in timed.iter().filter(|c| c.bucket == Bucket::Coupled && c.targets.contains(joint)) {
            lost.push(LostMotion { channel: c.name.clone(), part: moved_by(ir, joint), why: OWN_LINE.into() });
        }
        actuated.insert(joint.clone());
    }
    let by = &poses.by;
    let mut tracks = Vec::new();
    for jn in &actuated {
        let Some(j) = by.get(jn.as_str()).copied() else { continue };
        let parent = j.parent.as_deref().and_then(|p| by.get(p).copied());
        let dofs = &dof_tracks[jn];
        let mut ts = Vec::with_capacity(samples);
        let mut qs = Vec::with_capacity(samples);
        for &d in dofs {
            let (tr, q) = node_local_trs(j, d, parent);
            ts.push(tr);
            qs.push(q);
        }
        make_quaternions_compatible(&mut qs, rest_node_trs(j, parent).1);
        let moves_t = ts.iter().any(|v| v != &ts[0]);
        let moves_r = qs.iter().any(|v| v != &qs[0]);
        // A joint whose sampled DOF never moves still gets its ONE natural
        // property, so the clip covers every actuated joint (R2). Which
        // property that is comes from the frame law, not from the samples.
        let natural_t = matches!(j.kind, JointKind::Slide | JointKind::Travel);
        tracks.push(JointTrack {
            joint: j.id.clone(),
            translation: (moves_t || (!moves_r && natural_t)).then_some(ts),
            rotation: (moves_r || (!moves_t && !natural_t)).then_some(qs),
        });
    }

    // The REST-HOLD half of the full-rig pose track. Every joint this clip does
    // not actuate gets ONE key at its rest node-local TRS, on BOTH properties:
    // a joint another clip translates must have a translation to fade back to,
    // and the same for a rotation. Blender's exporter then drops these tracks
    // on `export_optimize_animation_size` — this writer keeps them, which is
    // R2's always-emit rule and the reason the cross-fade contract holds here
    // and not there (see RESEARCH.md's named-clip entry).
    let rest_hold: Vec<JointTrack> = if members.is_none() {
        Vec::new()
    } else {
        rig_names
            .iter()
            .filter(|jn| !actuated.contains(*jn))
            .filter_map(|jn| by.get(jn.as_str()).copied())
            .map(|j| {
                let parent = j.parent.as_deref().and_then(|p| by.get(p).copied());
                let (tr, q) = rest_node_trs(j, parent);
                JointTrack {
                    joint: j.id.clone(),
                    translation: Some(vec![tr]),
                    rotation: Some(vec![q]),
                }
            })
            .collect()
    };

    // As the joints: a part that this clip leaves alone goes back to its rest pose.
    let parts_hold: Vec<PartTrack> = if members.is_none() {
        Vec::new()
    } else {
        frames
            .iter()
            .filter(|(part, _)| !parts.iter().any(|t| t.part == **part))
            .map(|(part, f)| PartTrack { part: part.clone(), frame: *f, poses: vec![*f] })
            .collect()
    };

    // No track means no animation to write; the times axis goes with it, and
    // `GltfClip::animates` reads empty. The advisories still travel.
    let play = if shapes.is_empty() {
        Play::default()
    } else {
        let channels = timed.iter().filter(|c| c.carries).map(|c| (*c).clone()).collect();
        Play { channels, t, once, line, times: times.clone() }
    };
    let times = if tracks.is_empty() && parts.is_empty() { Vec::new() } else { times };
    Ok(GltfClip {
        name: name.to_string(),
        duration,
        times,
        tracks,
        parts,
        parts_hold,
        shapes: Vec::new(),
        shapes_hold: Vec::new(),
        play,
        rest_hold,
        once,
        advisories: dead_channels(
            &channels
                .iter()
                .filter(|c| c.bucket != Bucket::Geom)
                .collect::<Vec<_>>(),
        )
        .into_iter()
        .chain(rails.iter().cloned())
        .collect(),
        material: material.clone(),
        geom: geom.clone(),
        lost,
        limited: if timed.is_empty() { None } else { span.limited(name, keys, &timed) },
    })
}

// --------------------------------------------------------------------------- //
//  the MATERIAL clip — appearance channels, sampled                            //
// --------------------------------------------------------------------------- //

/// One material's fields at ONE key of the material clip.
///
/// The fields are the RAW `MaterialDef` values, not the
/// [`crate::finish::material_pbr`] view: the writer decides which of them a
/// target can carry, and a view that already dropped a field cannot be asked
/// again.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialSample {
    /// `emission:` as linear RGB, `None` when the material declares none.
    pub emission: Option<[f64; 3]>,
    /// `emission_strength:`.
    pub strength: Option<f64>,
    /// `flow:` — where the travelling band sits at this key, in `[0, 1]`.
    pub flow: Option<f64>,
}

/// Every material of one asset, sampled over the appearance channels' own loop.
///
/// glTF core animates node TRS and morph weights only, so [`bake_clip`] reports
/// a `material` channel and carries nothing. This is the OTHER half: the same
/// channel math ([`sample_channel_closed`]) driving a per-key re-compile, so a
/// writer with a pointer-capable target ([`crate::profile`]) can lower the
/// motion into `KHR_animation_pointer` channels. A target that reads no pointer
/// asks for none of this and pays nothing.
///
/// The join key is the material IDENTITY token
/// ([`crate::finish::mat_identity`]): the token is minted per source SITE, so
/// the same `material(…)` call keeps its token across every re-compile, and a
/// slot the finish pass already built matches its own curve by equality.
pub struct MaterialClip {
    /// The clip of the program that holds the channels.
    pub clip: Option<String>,
    /// The clip plays one time ([`GltfClip::once`] is the same mark for the joints).
    pub once: bool,
    /// The appearance channels this clip samples, sorted.
    pub channels: Vec<String>,
    /// Seconds for one full loop — the lcm of the APPEARANCE channels' periods,
    /// [`DEFAULT_PERIOD`] when none of them declares one. A material channel
    /// does not stretch the node clip's timebase and the node clip does not
    /// stretch this one; the two loops are independent by construction.
    pub duration: f64,
    /// Key times in SECONDS, `0 … duration` INCLUSIVE — the closed form, so a
    /// player wrapping the loop finds the same appearance at both ends.
    pub times: Vec<f64>,
    /// material identity token → its sample at each key, `times.len()` long.
    pub mats: BTreeMap<String, Vec<MaterialSample>>,
}

impl MaterialClip {
    /// The keys of `mid`, or an empty slice when this clip never sampled it.
    pub fn samples(&self, mid: &str) -> &[MaterialSample] {
        self.mats.get(mid).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Read every `MaterialDef` one compiled IR carries, by identity token.
///
/// Both the finish's own material and each entry of its `cycle:` list are
/// materials the asset paints with, exactly as [`crate::finish::apply_finishes`]
/// treats them.
fn materials_by_mid(ir: &AssetIR) -> BTreeMap<String, MaterialSample> {
    let mut out = BTreeMap::new();
    let mut take = |m: &serde_json::Value| {
        if m.is_null() {
            return;
        }
        // An unstated channel holds `null` (`∅`); read through `complete` (plan §6).
        let m = &crate::geo::complete_json(m);
        let f = |k: &str| m.get(k).and_then(serde_json::Value::as_f64);
        let emission = m.get("emission").and_then(|e| e.as_array()).and_then(|a| {
            let c = |i: usize| a.get(i)?.as_f64();
            Some([c(0)?, c(1)?, c(2)?])
        });
        out.insert(
            crate::ir::mat_identity(m),
            MaterialSample { emission, strength: f("emission_strength"), flow: f("flow") },
        );
    };
    for fin in &ir.finishes {
        if let Some(m) = fin.get("material") {
            take(m);
        }
        for m in fin.get("cycle").and_then(|c| c.as_array()).into_iter().flatten() {
            take(m);
        }
    }
    out
}

/// Bake the APPEARANCE clips: every material of `ir`, at every key. The channels
/// that repeat share one clip, and the `once` channels share a second one. In each
/// clip, the channels of the other clip stay at their rest.
///
/// An empty list means the asset declares no material channel, which is the case
/// for all but a handful of corpus assets — the caller then does no extra work
/// at all.
///
/// One re-compile per key covers every channel of a clip at once, so the asset has
/// one appearance state per key, not one per channel. That is `keys + 1` compiles
/// for a clip, the same price the coupled-DOF branch of [`bake_from_ctx`] pays.
#[allow(clippy::too_many_arguments)]
pub fn bake_material_clips(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    params: &Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &AssetIR,
    keys: KeyRate,
) -> Result<Vec<MaterialClip>, String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    let ctx = clip_ctx(body, program, base_dir, resolver, ir);
    let mut clips = Vec::new();
    for ClipSet { name, named, channels: chans } in
        sets_of(ctx.channels.iter().filter(|c| c.bucket == Bucket::Material).collect())
    {
        let (t, once) = clip_time(&chans);
        let span = ClipSpan::of(&chans);
        let duration = span.duration;
        let n = span.keys(keys);
        let samples = n + 1;
        let curves: Vec<(String, Vec<f64>)> = chans
            .iter()
            .map(|c| (c.name.clone(), sample_channel_closed(c, clip_cycles(c, t, once), n)))
            .collect();

        let mut mats: BTreeMap<String, Vec<MaterialSample>> = BTreeMap::new();
        for i in 0..samples {
            let mut binding = params.clone();
            for (name, curve) in &curves {
                binding.insert(name.clone(), crate::exactnum::Num::from(curve[i]));
            }
            let phased = crate::compile::compile_static_with_params(
                shape, body, src, source, &binding, program, base_dir, resolver,
            )?;
            for (mid, s) in materials_by_mid(&phased) {
                mats.entry(mid).or_insert_with(|| Vec::with_capacity(samples)).push(s);
            }
        }
        // A material only SOME keys produced cannot be animated coherently — a
        // conditional finish is a structure change, not a curve — so it is dropped
        // rather than emitted with a short sampler.
        mats.retain(|_, v| v.len() == samples);

        let mut channels: Vec<String> = curves.into_iter().map(|(n, _)| n).collect();
        channels.sort();
        clips.push(MaterialClip {
            clip: named.then_some(name),
            once,
            channels,
            duration,
            times: (0..samples).map(|i| (i as f64 / n as f64) * duration).collect(),
            mats,
        });
    }
    Ok(clips)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_phase_sits_one_step_short_of_the_seam() {
        // The loop-seam contract: `i / n`, never `i / (n - 1)`.
        let ch = Channel {
            name: "x".into(),
            bucket: Bucket::JointKeyed,
            targets: vec!["x".into()],
            meta: ChannelMeta {
                kind: Some("angle".into()),
                domain: Some((0.0, 1.0)),
                mode: Some("once".into()),
            },
            period: None,
            ease: None,
            clip: None,
            steps: Rc::new([]),
            carries: false,
        };
        let c = sample_channel(&ch, 1, N_PHASES);
        assert_eq!(c.len(), N_PHASES);
        let want = (N_PHASES - 1) as f64 / N_PHASES as f64;
        assert!((c[N_PHASES - 1] - want).abs() < 1e-12, "{}", c[N_PHASES - 1]);
        assert!((c[N_PHASES - 1] - 1.0).abs() > 1e-6, "reached the hi endpoint");
    }

    #[test]
    fn keyframe_times_span_the_loop_without_duplicating_the_seam() {
        let n = 8;
        let t = 2.0;
        assert!((keyframe_time(0, n, t) - 0.0).abs() < 1e-12);
        assert!((keyframe_time(n - 1, n, t) - 1.75).abs() < 1e-12);
    }

    #[test]
    fn a_periodless_clip_takes_the_one_stated_constant() {
        assert_eq!(clip_duration(None), DEFAULT_PERIOD);
        assert_eq!(clip_duration(Some(2.4)), 2.4);
    }

    #[test]
    fn cycles_round_half_to_even_like_the_reference() {
        assert_eq!(channel_cycles(Some(4.0), Some(6.0)), 2); // 1.5 -> 2
        assert_eq!(channel_cycles(Some(4.0), Some(10.0)), 2); // 2.5 -> 2
        assert_eq!(channel_cycles(Some(3.0), Some(6.0)), 2);
        assert_eq!(channel_cycles(None, Some(6.0)), 1);
        assert_eq!(channel_cycles(Some(2.0), None), 1);
    }

    fn chan(name: &str, lo: f64, hi: f64) -> Channel {
        Channel {
            name: name.into(),
            bucket: Bucket::JointKeyed,
            targets: vec![name.into()],
            meta: ChannelMeta {
                kind: Some("angle".into()),
                domain: Some((lo, hi)),
                mode: Some("loop".into()),
            },
            period: Some(3.0),
            ease: None,
            clip: None,
            steps: Rc::new([]),
            carries: false,
        }
    }

    #[test]
    fn a_channel_that_never_moves_raises_w_anim_dead() {
        // a zero-width domain widens to a full turn (`sweep_value`), so the
        // constant case has to be built from an ease that flattens it.
        let mut still = chan("still", 0.0, 1.0);
        still.ease = Some(crate::easing::stops(&[0.5, 0.5]));
        let moves = chan("moves", 0.0, 1.0);
        let a = dead_channels(&[&still, &moves]);
        assert_eq!(a.len(), 1, "{a:?}");
        assert_eq!(a[0].channel, "still");
        assert_eq!(a[0].code, "W-ANIM-DEAD");
    }

    /// `clamp` and `smoothstep` on an Ease, from source: the call form, the pipe
    /// form through a bound `let`, and the samples the reference pins in
    /// `test_eval.py::test_easing`.
    #[test]
    fn clamp_and_smoothstep_of_an_ease_match_the_reference() {
        let src = "h = shape {\n  param a: ratio in 0..1 = 0\n  param b: ratio in 0..1 = 0\n  \
                   param c: ratio in 0..1 = 0\n  let tame: Ease = back.out |> clamp(0, 1)\n  \
                   part body = box((0, 0, 0), (1, 1, 1)) |> move((a, b, c))\n  \
                   animate a once period: 2 ease: clamp(back.out, 0, 1)\n  \
                   animate b once period: 2 ease: tame\n  \
                   animate c once period: 2 ease: smoothstep(sine, 0.2, 0.8)\n}\n";
        let prog = crate::parse(src).expect("fixture parses");
        let body = prog
            .into_iter()
            .find_map(|st| match st.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("a shape");
        let mut env = Env::from_body(&body);
        let anims = shape_animations(&body, &mut env, &[]);
        let ease = |n: &str| {
            anims.iter().find(|a| a.name == n).and_then(|a| a.ease.clone()).expect("an ease")
        };
        let (ca, cb, cc) = (ease("a"), ease("b"), ease("c"));
        let bo = crate::easing::family("back", "out").unwrap();
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            assert!(ca(t) <= 1.0, "clamp exceeds 1 at {t}");
            if (0.0..=1.0).contains(&bo(t)) {
                assert_eq!(ca(t), bo(t), "clamp moved an inside value at {t}");
            }
            assert_eq!(cb(t), ca(t), "the pipe form differs at {t}");
        }
        let pins: [(f64, Option<f64>, f64); 5] = [
            (0.1, Some(0.40882797999999987), 0.0),
            (0.3, Some(0.9071322600000001), 0.0003087241547401307),
            (0.5, None, 0.4999999999999998),
            (0.6, Some(1.0), 0.8521178897424413),
            (0.9, Some(1.0), 1.0),
        ];
        // The maps add no rounding of their own, but the families do: the
        // reference's `back` is `t ** 3` and this one is `t * t * t`, one ulp
        // apart at t = 0.3 (RESEARCH). So the pins hold to 1e-15, not bit for bit.
        for (t, cv, sv) in pins {
            if let Some(cv) = cv {
                assert!((ca(t) - cv).abs() <= 1e-15, "clamp at {t}: {} vs {cv}", ca(t));
            }
            assert!((cc(t) - sv).abs() <= 1e-15, "smoothstep at {t}: {} vs {sv}", cc(t));
        }
    }

    /// An easing word at an Ease position is its curve, whatever binding has its
    /// name (RATIFIED by Alex 2026-10-21); a `let` hop is not an Ease position.
    /// Before, this evaluator read a family first through EVERY hop, so
    /// `ease: tame` over `let tame: Ease = quad` gave the `quad` family where the
    /// reference read the `let quad` binding (`test_eval.py`,
    /// `test_ease_word_is_the_curve`, holds the reference side).
    #[test]
    fn an_easing_word_is_the_curve_only_at_an_ease_position() {
        let src = "h = shape {\n  param a: ratio in 0..1 = 0\n  param b: ratio in 0..1 = 0\n  \
                   param c: ratio in 0..1 = 0\n  param d: ratio in 0..1 = 0\n  \
                   let quad: Ease = bezier(0.1, 0, 0.2, 1)\n  \
                   let tame: Ease = quad\n  \
                   part body = box((0, 0, 0), (1, 1, 1)) |> move((a, b, c))\n  \
                   animate a once period: 2 ease: quad\n  \
                   animate b once period: 2 ease: (quad.in |> clamp(0, 0.4))\n  \
                   animate c once period: 2 ease: tame\n  \
                   animate d once period: 2 ease: (stops(0, 1, 0.5))\n}\n";
        let prog = crate::parse(src).expect("fixture parses");
        let body = prog
            .into_iter()
            .find_map(|st| match st.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("a shape");
        let mut env = Env::from_body(&body);
        let anims = shape_animations(&body, &mut env, &[]);
        let ease = |n: &str| {
            anims.iter().find(|a| a.name == n).and_then(|a| a.ease.clone()).expect("an ease")
        };
        let quad = crate::easing::family("quad", "inOut").unwrap();
        let quad_in = crate::easing::family("quad", "in").unwrap();
        let bez = crate::easing::bezier(0.1, 0.0, 0.2, 1.0);
        assert_eq!((ease("d")(0.5), ease("d")(1.0)), (1.0, 0.5), "`stops` reads each value");
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert_eq!(ease("a")(t), quad(t), "`ease: quad` is the family at {t}");
            assert_eq!(ease("b")(t), quad_in(t).clamp(0.0, 0.4), "the piped family at {t}");
            assert_eq!(ease("c")(t), bez(t), "`ease: tame` reads `let quad` at {t}");
        }
    }

    /// The trap `gear_spinner_beacon` sprang:    /// The trap `gear_spinner_beacon` sprang: `cyc` equal to the emitted key
    /// count puts every key on the same phase, so a HEALTHY channel reads as
    /// constant. The test samples one CYCLE, so it does not.
    #[test]
    fn a_cycle_count_equal_to_the_key_count_is_not_dead() {
        let c = chan("spin", 0.0, std::f64::consts::TAU);
        let aliased = sample_channel(&c, N_PHASES as i64, N_PHASES);
        assert!(
            aliased.iter().all(|v| (v - aliased[0]).abs() < 1e-12),
            "the aliasing this guards against no longer happens — re-check the guard"
        );
        assert!(dead_channels(&[&c]).is_empty());
    }
}
