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
//! | `material` | the name reaches a `finish … with:` material | an appearance channel — glTF core has no material animation, so it never reaches a node |
//! | `geom` | none of the above | a transform-only param with no joint behind it — it would need the mesh rebuilt per frame |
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

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::ast::{Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::compile::Params;
use crate::easing::{self, Ease};
use crate::eval::Env;
use crate::ir::AssetIR;
use crate::mat4::Mat4;
use crate::rigmath::{self, ChannelMeta, Joint, JointKind};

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
pub use crate::rigmath::DEFAULT_PERIOD;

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
pub struct Channel {
    pub name: String,
    pub bucket: Bucket,
    /// The joints this channel actuates — itself for `joint_keyed`, the driven
    /// set for `coupled`, empty otherwise.
    pub targets: Vec<String>,
    /// `kind` / `domain` / `mode`, the three fields [`rigmath::sweep_value`]
    /// reads.
    pub meta: ChannelMeta,
    /// Seconds per cycle, or `None` when the channel declares neither `period:`
    /// nor `rate:`.
    pub period: Option<f64>,
    /// The evaluated shaping curve, or `None` for no `ease:`.
    pub ease: Option<Ease>,
    /// Authored unary direct-coordinate function; sampled via Env at export time.
    pub trajectory: Option<String>,
    /// Ordinary user-authored unary easing function (normalized progress).
    pub ease_fn: Option<String>,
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

/// The Ease operands of the curve algebra, by head: the positional slots that
/// are Ease positions (`easing.py::EASE_OPERANDS`).
fn ease_operands(head: &str) -> &'static [usize] {
    match head {
        "reverse" | "remap" | "clamp" | "smoothstep" => &[0],
        "then" => &[0, 1],
        _ => &[],
    }
}

/// The `Name` nodes of `node` (an `ease:` value) that are easing-family words
/// at an Ease position (RATIFIED by Alex 2026-10-21): the root, and inside it
/// the base of a `.in`/`.out`/`.inOut` view, the Ease operands of the curve
/// algebra, and the subject of a pipe into one of the maps. A `let` hop is NOT
/// an Ease position. Each word names its curve whatever binding has that name.
/// The checker types each one `Ease` (`sem.rs`); [`eval_ease`] reads each one
/// as its curve. Port of `easing.py::ease_position_words`.
pub fn ease_position_words(node: &Expr) -> Vec<&Expr> {
    fn walk<'e>(n: &'e Expr, out: &mut Vec<&'e Expr>) {
        match &n.kind {
            ExprKind::Name(id) if easing::FAMILIES.contains(&id.as_str()) => out.push(n),
            ExprKind::Field(base, member) if easing::VARIANTS.contains(&member.as_str()) => {
                walk(base, out)
            }
            ExprKind::Call { head, pos, .. } => {
                if let ExprKind::Name(h) = &head.kind {
                    for &i in ease_operands(h) {
                        if let Some(p) = pos.get(i) {
                            walk(p, out);
                        }
                    }
                }
            }
            ExprKind::Pipe(subj, right) => {
                let head = match &right.kind {
                    ExprKind::Call { head, .. } => match &head.kind {
                        ExprKind::Name(h) => Some(h.as_str()),
                        _ => None,
                    },
                    ExprKind::Name(h) => Some(h.as_str()),
                    _ => None,
                };
                if matches!(head, Some("remap" | "clamp" | "smoothstep")) {
                    walk(subj, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(node, &mut out);
    out
}

/// The W-EASE-WORD message (`easing.py::ease_word_msg` is the reference): an
/// easing word at an Ease position, with a binding of that name in scope that
/// the word does not read.
pub fn ease_word_msg(name: &str, form: &str) -> String {
    format!(
        "`{name}` here is the easing curve `{name}`, not the {form} `{name}`: in `ease:` \
         an easing word always names its curve. Rename the {form} (e.g. `{name}_k`) to \
         keep the two apart."
    )
}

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
            match env.def_expr(id) {
                Some(def) => eval_ease_at(def, env, depth + 1, false),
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
                if let Some(def) = env.module_def_expr(fam, member) {
                    // The member's declaration lives in the module's file scope;
                    // its own free names resolve there, which for every corpus
                    // preset is a bare family or a constructor call.
                    return eval_ease_at(&def.clone(), env, depth + 1, false);
                }
            }
            None
        }
        ExprKind::Call { head, pos, .. } => {
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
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
                "steps" => Some(easing::steps(num(env, pos.first()?)? as i64)),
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
                "reverse" => Some(easing::reverse(eval_ease_at(
                    pos.first()?,
                    env,
                    depth + 1,
                    at_pos,
                )?)),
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
            let ExprKind::Call { head, pos, named } = &right.kind else {
                return None;
            };
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
            if !matches!(h.as_str(), "remap" | "clamp" | "smoothstep") {
                return None;
            }
            let mut p2 = Vec::with_capacity(pos.len() + 1);
            p2.push((**subj).clone());
            p2.extend(pos.iter().cloned());
            let call = ExprKind::Call {
                head: head.clone(),
                pos: p2,
                named: named.clone(),
            }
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

/// Sample authored direct-coordinate trajectories using the existing Aitna
/// expression evaluator. A trajectory has no normalized range remapping.
/// Export callers use this checked path so invalid motion never becomes GLB.
fn sample_channel_with_env(
    ch: &Channel, cycles: i64, n: usize, closed: bool, env: &mut Env,
) -> Result<Vec<f64>, String> {
    // A zero key count previously divided by zero while constructing times;
    // reject invalid export requests before evaluating any authored function.
    if n == 0 || cycles <= 0 {
        return Err("animation sampling requires positive key count and cycle count".into());
    }
    if ch.trajectory.is_some() && (ch.ease_fn.is_some() || ch.ease.is_some()) {
        return Err("animation cannot combine trajectory and ease drivers".into());
    }
    if ch.ease_fn.is_some() && ch.ease.is_some() {
        return Err("animation cannot combine custom and built-in ease drivers".into());
    }
    if ch.period.is_some_and(|p| !p.is_finite() || p <= 0.0) {
        return Err("animation period must be finite and positive".into());
    }
    if ch.effective_period().is_some_and(|p| !p.is_finite()) {
        return Err("animation effective period must be finite".into());
    }
    // The native GLB path must not wrap the terminal-key count or silently
    // evaluate a nonfinite clip duration when cycles and period are large.
    let count = n.checked_add(usize::from(closed))
        .ok_or("animation terminal key count overflows usize")?;
    let period = ch.effective_period().unwrap_or(DEFAULT_PERIOD);
    if !period.is_finite() || period <= 0.0
        || !(period * cycles as f64).is_finite()
    {
        return Err("animation clip duration must be finite and positive".into());
    }
    if ch.trajectory.is_none() && ch.ease_fn.is_none() {
        return Ok(if closed { sample_channel_closed(ch, cycles, n) }
            else { sample_channel(ch, cycles, n) });
    }
    if let Some(name) = &ch.ease_fn {
        let shaped = &ch.meta;
        return (0..count).map(|i| {
            let phase = (i as f64 / n as f64) * cycles as f64;
            let period = ch.period.unwrap_or(DEFAULT_PERIOD);
            let time = phase * period;
            evaluate_animation_driver(
                AnimationDriver::EasedSweep {
                    domain: shaped.domain.ok_or("custom ease requires a range")?,
                }, time, period, shaped.mode.as_deref().filter(|m| !m.is_empty()).unwrap_or("loop"),
                |u| env.eval_animation_fn(name, u),
            )
        }).collect();
    }
    let name = ch.trajectory.as_ref().expect("trajectory driver");
    let period = ch.period.ok_or("trajectory requires explicit period")?;
    let bounds = ch.meta.domain.ok_or("trajectory requires physical joint bounds")?;
    // Empty mode is the historical default loop in sweep_value and
    // trajectory_local_time. Normalize it before seam validation too.
    let mode = match ch.meta.mode.as_deref() {
        None | Some("") => "loop",
        Some(mode) => mode,
    };
    trajectory_seam(period, mode, bounds, 1e-6, |t| env.eval_animation_fn(name, t))?;
    (0..count).map(|i| {
        let clip_time = (i as f64 / n as f64) * cycles as f64 * ch.effective_period().unwrap_or(period);
        evaluate_animation_driver(
            AnimationDriver::DirectTrajectory { bounds }, clip_time, period, mode,
            |t| env.eval_animation_fn(name, t),
        )
    }).collect()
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
pub fn sample_channel_closed(ch: &Channel, cycles: i64, n: usize) -> Vec<f64> {
    (0..=n)
        .map(|i| {
            let phase = (i as f64 / n as f64) * cycles as f64;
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

/// Map global clip time to the seconds argument of a direct-coordinate
/// trajectory. Unlike an eased sweep, this never normalizes the function's
/// input or maps its output through the joint's declared domain.
///
/// The endpoint of a looping clip is evaluated at t=0 to make the GLB seam
/// explicit; callers should separately diagnose a discontinuous authored
/// function at t=period. A pingpong clip reverses local time on alternating
/// half-cycles. Once holds its terminal coordinate.
pub fn trajectory_local_time(
    clip_time: f64,
    period_secs: f64,
    mode: &str,
) -> Result<f64, &'static str> {
    if !clip_time.is_finite() || !period_secs.is_finite() || period_secs <= 0.0 {
        return Err("trajectory requires finite time and a positive finite period");
    }
    if clip_time < 0.0 {
        return Err("trajectory clip time must be nonnegative");
    }
    // Pingpong uses a doubled period. Reject a finite period whose doubled
    // value overflows: rem_euclid(INFINITY) otherwise silently degenerates
    // into forward-only playback instead of reversing the trajectory.
    if mode == "pingpong" && !(2.0 * period_secs).is_finite() {
        return Err("trajectory pingpong doubled period must be finite");
    }
    match mode {
        "once" => Ok(clip_time.min(period_secs)),
        "loop" | "" => Ok(clip_time.rem_euclid(period_secs)),
        "pingpong" => {
            let phase = clip_time.rem_euclid(2.0 * period_secs);
            Ok(if phase <= period_secs {
                phase
            } else {
                2.0 * period_secs - phase
            })
        }
        _ => Err("unknown trajectory animation mode"),
    }
}

/// Evaluate a direct-coordinate trajectory against the authoritative physical
/// joint domain. The callback is intentionally a numeric function: production
/// lowering will supply the shared expression evaluator, rather than inventing
/// an animation-specific expression language.
pub fn trajectory_coordinate(
    clip_time: f64,
    period_secs: f64,
    mode: &str,
    domain: (f64, f64),
    eval: impl FnOnce(f64) -> Result<f64, String>,
) -> Result<f64, String> {
    if !domain.0.is_finite() || !domain.1.is_finite() || domain.0 > domain.1 {
        return Err("trajectory joint domain must be finite and ordered".into());
    }
    let local = trajectory_local_time(clip_time, period_secs, mode)
        .map_err(str::to_owned)?;
    let coordinate = eval(local)?;
    if !coordinate.is_finite() {
        return Err("trajectory returned a nonfinite coordinate".into());
    }
    if coordinate < domain.0 || coordinate > domain.1 {
        return Err(format!(
            "trajectory coordinate {coordinate} is outside joint bounds [{}, {}]",
            domain.0, domain.1
        ));
    }
    Ok(coordinate)
}


/// The production-facing animation driver contract. Both variants produce a
/// physical joint coordinate; only the eased sweep maps normalized progress
/// through the authored range. Direct trajectories receive seconds, never a
/// normalized phase. The caller supplies the existing shared expression
/// evaluator as `evaluate`, so this type does not introduce another function
/// language or hold vertex-indexed animation data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationDriver {
    EasedSweep { domain: (f64, f64) },
    DirectTrajectory { bounds: (f64, f64) },
}

/// Resolve a single joint coordinate at a clip time through one of the two
/// driver contracts. `evaluate` receives normalized progress for an eased
/// sweep and local seconds for a trajectory. The mode's time folding is shared
/// with direct-coordinate sampling. A trajectory may not declare an `over:`
/// range: its bounds are the joint's authoritative physical DOF bounds.
pub fn evaluate_animation_driver(
    driver: AnimationDriver,
    clip_time: f64,
    period_secs: f64,
    mode: &str,
    mut evaluate: impl FnMut(f64) -> Result<f64, String>,
) -> Result<f64, String> {
    let local = trajectory_local_time(clip_time, period_secs, mode)
        .map_err(str::to_string)?;
    match driver {
        AnimationDriver::DirectTrajectory { bounds } => {
            let coordinate = evaluate(local)?;
            if !coordinate.is_finite() {
                return Err("trajectory returned a nonfinite coordinate".into());
            }
            if !bounds.0.is_finite() || !bounds.1.is_finite() || bounds.0 > bounds.1 {
                return Err("trajectory joint bounds must be finite and ordered".into());
            }
            if coordinate < bounds.0 || coordinate > bounds.1 {
                return Err(format!(
                    "trajectory coordinate {coordinate} is outside joint bounds [{}, {}]",
                    bounds.0, bounds.1
                ));
            }
            Ok(coordinate)
        }
        AnimationDriver::EasedSweep { domain } => {
            if !domain.0.is_finite() || !domain.1.is_finite() || domain.0 > domain.1 {
                return Err("eased sweep range must be finite and ordered".into());
            }
            let progress = evaluate(local / period_secs)?;
            if !progress.is_finite() {
                return Err("easing returned nonfinite progress".into());
            }
            // Finite endpoints do not guarantee finite interpolation: the
            // subtraction may overflow for very wide physical ranges, and
            // intentionally overshooting easing functions may overflow the
            // final coordinate. Never serialize infinities into GLB channels.
            let coordinate = domain.0 + (domain.1 - domain.0) * progress;
            if !coordinate.is_finite() {
                return Err("eased sweep produced a nonfinite coordinate".into());
            }
            Ok(coordinate)
        }
    }
}

#[cfg(test)]
mod animation_driver_contract_tests {
    use super::{evaluate_animation_driver, AnimationDriver};

    #[test]
    fn eased_sweep_rejects_finite_inputs_that_overflow_the_coordinate() {
        let wide = AnimationDriver::EasedSweep {
            domain: (-f64::MAX, f64::MAX),
        };
        assert!(evaluate_animation_driver(wide, 0.5, 1.0, "once", |_| Ok(0.5))
            .unwrap_err().contains("nonfinite coordinate"));
        let overshoot = AnimationDriver::EasedSweep {
            domain: (0.0, f64::MAX),
        };
        assert!(evaluate_animation_driver(overshoot, 0.5, 1.0, "once", |_| Ok(2.0))
            .unwrap_err().contains("nonfinite coordinate"));
    }

    #[test]
    fn normalized_sweep_and_physical_trajectory_are_distinct() {
        let sweep = AnimationDriver::EasedSweep { domain: (2.0, 6.0) };
        let trajectory = AnimationDriver::DirectTrajectory { bounds: (-3.0, 3.0) };
        assert_eq!(evaluate_animation_driver(sweep, 0.5, 2.0, "once", |u| Ok(u)).unwrap(), 3.0);
        assert_eq!(evaluate_animation_driver(trajectory, 0.5, 2.0, "once", |t| Ok(t)).unwrap(), 0.5);
        assert_eq!(evaluate_animation_driver(trajectory, 2.5, 2.0, "pingpong", |t| Ok(t)).unwrap(), 1.5);
    }

    #[test]
    fn physical_bounds_and_nonfinite_samples_fail_closed() {
        let driver = AnimationDriver::DirectTrajectory { bounds: (-1.0, 1.0) };
        assert!(evaluate_animation_driver(driver, 0.5, 2.0, "once", |_| Ok(2.0)).is_err());
        assert!(evaluate_animation_driver(driver, 0.5, 2.0, "once", |_| Ok(f64::NAN)).is_err());
        assert!(evaluate_animation_driver(driver, 0.5, 0.0, "once", |_| Ok(0.0)).is_err());
    }
}

/// Bake a direct-coordinate trajectory at explicitly supplied GLB key times.
/// Unlike a normalized ease sweep, every value is the authored physical DOF
/// coordinate at local seconds. Keeping this sampler independent of the
/// expression language lets the native exporter supply the shared evaluator.
/// The callback is invoked for every key (including off-grid test times), and
/// bounds/nonfinite checks are never deferred to the glTF consumer.
pub fn trajectory_samples(
    key_times: &[f64],
    period_secs: f64,
    mode: &str,
    domain: (f64, f64),
    mut eval: impl FnMut(f64) -> Result<f64, String>,
) -> Result<Vec<f64>, String> {
    // glTF input accessors require a nonempty, finite, monotonic timebase.
    // A NaN bypasses the adjacent comparison (NaN >= x is false), so check
    // every key before invoking the user-authored trajectory evaluator.
    if key_times.is_empty()
        || key_times.iter().any(|t| !t.is_finite() || *t < 0.0)
        || key_times.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("trajectory key times must be nonempty, finite, nonnegative and strictly increasing".into());
    }
    key_times
        .iter()
        .map(|&t| trajectory_coordinate(t, period_secs, mode, domain, &mut eval))
        .collect()
}


/// Regression for the GLB sampler's input accessor timebase: malformed key
/// times must fail before calling an authored function (which may have effects
/// in the shared evaluator), not silently produce an empty animation.
#[cfg(test)]
mod trajectory_key_time_tests {
    use super::trajectory_samples;

    #[test]
    fn malformed_key_times_fail_before_evaluation() {
        for times in [
            vec![],
            vec![f64::NAN],
            vec![0.0, f64::NAN],
            vec![0.0, f64::INFINITY],
            vec![-0.1, 0.1],
            vec![0.0, 0.0],
            vec![1.0, 0.5],
        ] {
            let mut calls = 0;
            let result = trajectory_samples(&times, 2.0, "once", (-10.0, 10.0), |_| {
                calls += 1;
                Ok(0.0)
            });
            assert!(result.is_err(), "accepted malformed timebase: {times:?}");
            assert_eq!(calls, 0, "evaluated an invalid timebase: {times:?}");
        }
        let valid = trajectory_samples(&[0.0, 0.5, 2.0], 2.0, "once",
            (-10.0, 10.0), |t| Ok(t)).unwrap();
        assert_eq!(valid, vec![0.0, 0.5, 2.0]);
    }
}

/// Measure the largest midpoint error introduced by glTF's linear interpolation
/// between sampled physical DOF coordinates. This is an independent off-keyframe
/// fidelity check: a nonlinear authored trajectory may pass all keyframe tests
/// while visibly deviating between them. Callers can increase sample density
/// until the error is within their chosen coordinate-space tolerance.
pub fn trajectory_linear_midpoint_error(
    key_times: &[f64],
    samples: &[f64],
    period_secs: f64,
    mode: &str,
    domain: (f64, f64),
    mut eval: impl FnMut(f64) -> Result<f64, String>,
) -> Result<f64, String> {
    if key_times.len() != samples.len() || key_times.len() < 2 {
        return Err("trajectory fidelity requires at least two matching keys and samples".into());
    }
    if key_times.iter().any(|t| !t.is_finite() || *t < 0.0)
        || key_times.windows(2).any(|w| w[0] >= w[1])
        || samples.iter().any(|q| !q.is_finite() || *q < domain.0 || *q > domain.1)
    {
        return Err("trajectory fidelity keys must be ordered, finite and within joint bounds".into());
    }
    // An off-keyframe interpolation audit is meaningless if the serialized
    // endpoints already disagree with the authored trajectory. A constant
    // offset applied to every GLB key would otherwise report zero error for
    // an exactly linear trajectory. Validate every key, including the last.
    for (&time, &sample) in key_times.iter().zip(samples.iter()) {
        let authored = trajectory_coordinate(time, period_secs, mode, domain, &mut eval)?;
        let discrepancy = (authored - sample).abs();
        if !discrepancy.is_finite() || discrepancy > 1e-6 {
            return Err(format!(
                "trajectory fidelity key at {time}s disagrees with authored coordinate: \
                 GLB={sample}, authored={authored}"
            ));
        }
    }
    let mut worst = 0.0_f64;
    for (times, values) in key_times.windows(2).zip(samples.windows(2)) {
        // A complete oscillation has identical endpoint and midpoint values.
        // Checking only the midpoint incorrectly certifies that motionless
        // LINEAR keys reproduce it. Use the same quarter probes as the
        // adaptive sampler, while retaining this function's scalar result.
        for fraction in [0.25, 0.5, 0.75] {
            let time = times[0] + (times[1] - times[0]) * fraction;
            if time <= times[0] || time >= times[1] {
                return Err("trajectory fidelity interval cannot resolve probes".into());
            }
            let actual = trajectory_coordinate(time, period_secs, mode, domain, &mut eval)?;
            let interpolated = values[0] + (values[1] - values[0]) * fraction;
            if !interpolated.is_finite() {
                return Err("trajectory fidelity interpolation is nonfinite".into());
            }
            worst = worst.max((actual - interpolated).abs());
        }
    }
    Ok(worst)
}



#[cfg(test)]
mod trajectory_fidelity_key_agreement_tests {
    use super::trajectory_linear_midpoint_error;

    #[test]
    fn off_keyframe_audit_rejects_wrong_glb_key_values() {
        let times = [0.0, 0.5, 1.0];
        let domain = (-10.0, 10.0);
        let error = trajectory_linear_midpoint_error(
            &times, &[1.0, 1.5, 2.0], 1.0, "once", domain, |t| Ok(t),
        ).unwrap_err();
        assert!(error.contains("disagrees with authored coordinate"), "{error}");

        let valid = trajectory_linear_midpoint_error(
            &times, &[0.0, 0.5, 1.0], 1.0, "once", domain, |t| Ok(t),
        ).unwrap();
        assert!(valid < 1e-12, "{valid}");
    }
}

/// Adaptively sample a direct typed trajectory for glTF LINEAR channels.
/// Each interval is bisected until its physical-coordinate midpoint error is
/// within tolerance. A hard depth/key budget fails closed instead of silently
/// exporting visibly inaccurate interpolation. The caller supplies the same
/// checked authored-function evaluator used by trajectory_coordinate.
pub fn trajectory_adaptive_samples(
    duration_secs: f64,
    period_secs: f64,
    mode: &str,
    domain: (f64, f64),
    tolerance: f64,
    max_depth: usize,
    max_keys: usize,
    mut eval: impl FnMut(f64) -> Result<f64, String>,
) -> Result<(Vec<f64>, Vec<f64>), String> {
    if !duration_secs.is_finite() || duration_secs <= 0.0
        || !period_secs.is_finite() || period_secs <= 0.0
        || !tolerance.is_finite() || tolerance < 0.0
        || max_keys < 2 || max_depth > 32
    {
        return Err("invalid adaptive trajectory sampling limits".into());
    }
    if !matches!(mode, "once" | "loop" | "" | "pingpong") {
        return Err("unknown trajectory animation mode".into());
    }
    // A glTF LINEAR channel cannot encode a discontinuous loop seam. Validate
    // the authored endpoints before adaptive refinement, rather than letting
    // a wrapped endpoint or dense keyframes conceal a jump.
    if matches!(mode, "loop" | "") {
        trajectory_seam(period_secs, mode, domain, tolerance, &mut eval)?;
    }
    let start = trajectory_coordinate(0.0, period_secs, mode, domain, &mut eval)?;
    let mut times = vec![0.0];
    let mut values = vec![start];
    fn subdivide(
        a: f64, qa: f64, b: f64, qb: f64, depth: usize,
        period: f64, mode: &str, domain: (f64, f64), tolerance: f64,
        max_depth: usize, max_keys: usize,
        times: &mut Vec<f64>, values: &mut Vec<f64>,
        eval: &mut impl FnMut(f64) -> Result<f64, String>,
    ) -> Result<(), String> {
        let mid = a + (b - a) * 0.5;
        if mid <= a || mid >= b {
            return Err("trajectory sampling interval cannot be subdivided".into());
        }
        let qm = trajectory_coordinate(mid, period, mode, domain, &mut *eval)?;
        // Midpoint-only checks alias periodic motion: a full sine cycle has
        // identical endpoints AND midpoint, despite large quarter-cycle motion.
        // Probe quarter points against the same LINEAR glTF segment before
        // deciding that the interval is sufficiently resolved.
        let q1_time = a + (b - a) * 0.25;
        let q3_time = a + (b - a) * 0.75;
        if q1_time <= a || q3_time >= b {
            return Err("trajectory sampling interval cannot resolve quarter points".into());
        }
        let q1 = trajectory_coordinate(q1_time, period, mode, domain, &mut *eval)?;
        let q3 = trajectory_coordinate(q3_time, period, mode, domain, &mut *eval)?;
        let delta = qb - qa;
        let error = (qm - (qa + delta * 0.5)).abs()
            .max((q1 - (qa + delta * 0.25)).abs())
            .max((q3 - (qa + delta * 0.75)).abs());
        if error > tolerance {
            if depth >= max_depth {
                return Err("trajectory interpolation exceeds maximum subdivision depth".into());
            }
            subdivide(a, qa, mid, qm, depth + 1, period, mode, domain,
                      tolerance, max_depth, max_keys, times, values, eval)?;
            subdivide(mid, qm, b, qb, depth + 1, period, mode, domain,
                      tolerance, max_depth, max_keys, times, values, eval)?;
        } else {
            if times.len() >= max_keys {
                return Err("trajectory interpolation exceeds maximum key budget".into());
            }
            times.push(b);
            values.push(qb);
        }
        Ok(())
    }
    // A sampled LINEAR segment must never straddle a local-time fold. A
    // period can be non-frame-aligned; splitting here also handles clips
    // containing several cycles without hiding a seam inside interpolation.
    let mut boundaries = Vec::new();
    let mut cycle = 1_usize;
    loop {
        let boundary = period_secs * cycle as f64;
        if !boundary.is_finite() || boundary >= duration_secs {
            break;
        }
        // Decimal clip durations and period * cycle can round to adjacent
        // binary64 values (e.g. 2.1 versus 0.7 * 3). Treat a fold within
        // two endpoint ulps as the final endpoint, not as an interior fold
        // followed by an unrepresentably narrow interpolation interval.
        // Do not apply this tolerance to earlier, resolvable folds.
        if duration_secs - boundary
            <= 2.0 * f64::EPSILON * duration_secs.abs()
        {
            break;
        }
        if boundary <= *boundaries.last().unwrap_or(&0.0) {
            return Err("trajectory cycle boundary cannot advance".into());
        }
        boundaries.push(boundary);
        if boundaries.len() + 2 > max_keys {
            return Err("trajectory cycle boundaries exceed maximum key budget".into());
        }
        cycle = cycle.checked_add(1).ok_or("trajectory cycle count overflow")?;
    }
    // Interior boundaries were constructed as cycle folds, not inferred
    // later by floating-point division. The final clip endpoint may also
    // coincide with a fold, but must be classified with a tolerance bounded
    // by the representable spacing of that endpoint.
    let interior_count = boundaries.len();
    boundaries.push(duration_secs);
    let mut previous_time = 0.0;
    let mut previous_value = start;
    for (index, boundary) in boundaries.into_iter().enumerate() {
        let final_fold = index == interior_count
            && (duration_secs / period_secs).is_finite()
            && (duration_secs / period_secs).round() >= 1.0
            && {
                let cycles = (duration_secs / period_secs).round();
                let expected = cycles * period_secs;
                (expected - duration_secs).abs()
                    <= 2.0 * f64::EPSILON * expected.abs().max(duration_secs.abs())
            };
        // Evaluate an unwrapped endpoint at a known loop fold. Inferring
        // this from boundary/period == round(boundary/period) can miss folds
        // when the multiplication and division round differently.
        let value = if matches!(mode, "loop" | "") && (index < interior_count || final_fold) {
            trajectory_coordinate(period_secs, period_secs, "once", domain, &mut eval)?
        } else {
            trajectory_coordinate(boundary, period_secs, mode, domain, &mut eval)?
        };
        subdivide(previous_time, previous_value, boundary, value, 0,
                  period_secs, mode, domain, tolerance, max_depth, max_keys,
                  &mut times, &mut values, &mut eval)?;
        previous_time = boundary;
        previous_value = value;
    }
    Ok((times, values))
}

/// Check the physical-coordinate seam of a direct trajectory without confusing
/// a wrapping clock with a continuous authored function. A looping GLB clip
/// must not conceal a jump by sampling its final key at local time zero.
/// Pingpong reverses the same function and therefore meets itself at both
/// endpoints; once is not periodic and needs no seam check.
pub fn trajectory_seam(
    period_secs: f64,
    mode: &str,
    domain: (f64, f64),
    tolerance: f64,
    mut eval: impl FnMut(f64) -> Result<f64, String>,
) -> Result<(), String> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err("trajectory seam tolerance must be finite and nonnegative".into());
    }
    if !period_secs.is_finite() || period_secs <= 0.0 {
        return Err("trajectory seam requires a positive finite period".into());
    }
    match mode {
        "once" => Ok(()),
        "pingpong" => {
            // Endpoint validation is still mandatory even though reversing the
            // trajectory makes the two pingpong seams continuous by construction.
            trajectory_coordinate(0.0, period_secs, "once", domain, &mut eval)?;
            trajectory_coordinate(period_secs, period_secs, "once", domain, &mut eval)?;
            Ok(())
        }
        "loop" | "" => {
            let first = trajectory_coordinate(0.0, period_secs, "once", domain, &mut eval)?;
            let last = trajectory_coordinate(period_secs, period_secs, "once", domain, &mut eval)?;
            if (last - first).abs() > tolerance {
                return Err(format!(
                    "trajectory loop seam jumps by {} (start {first}, end {last}); use pingpong, a continuous trajectory, or an explicit discontinuity policy",
                    (last - first).abs()
                ));
            }
            Ok(())
        }
        _ => Err("unknown trajectory animation mode".into()),
    }
}

#[cfg(test)]
mod trajectory_sampling_tests {
    use super::{trajectory_coordinate, trajectory_local_time, trajectory_samples, trajectory_seam};

    #[test]
    fn adaptive_export_rejects_invalid_period_and_mode_before_refinement() {
        use super::trajectory_adaptive_samples;
        for period in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(trajectory_adaptive_samples(
                1.0, period, "once", (0.0, 1.0), 1e-4, 8, 128,
                |t| Ok(t.min(1.0)),
            ).is_err(), "accepted invalid period {period}");
        }
        assert!(trajectory_adaptive_samples(
            1.0, 1.0, "unknown", (0.0, 1.0), 1e-4, 8, 128,
            |t| Ok(t),
        ).unwrap_err().contains("mode"));
    }

    #[test]
    fn adaptive_loop_fold_keys_use_unwrapped_endpoint_without_clock_division() {
        use super::trajectory_adaptive_samples;
        // The authored function is continuous at the seam but its raw
        // floating-point evaluation at the endpoint is not guaranteed to
        // equal evaluation of the wrapped clock.
        let period = 0.7;
        let duration = period * 3.0;
        let (times, values) = trajectory_adaptive_samples(
            duration, period, "loop", (-2.0, 2.0), 1e-4, 16, 4096,
            |t| Ok((2.0 * std::f64::consts::PI * t / period).sin()),
        ).unwrap();
        for fold in [period, period * 2.0, duration] {
            let index = times.iter().position(|t| (*t - fold).abs() < 1e-12)
                .expect("cycle fold must be represented as an explicit key");
            assert!(values[index].abs() < 1e-10,
                "loop seam at {fold} has value {}", values[index]);
        }
        assert!(times.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn rounded_final_fold_does_not_create_unresolvable_interval() {
        use super::trajectory_adaptive_samples;
        // 0.7 * 3 is one representable float below the literal 2.1.
        // Both describe the same authored three-cycle clip endpoint.
        let period = 0.7;
        let duration = 2.1;
        assert!(period * 3.0 < duration);
        let (times, values) = trajectory_adaptive_samples(
            duration, period, "loop", (-1.0, 1.0), 1e-4, 16, 4096,
            |t| Ok((2.0 * std::f64::consts::PI * t / period).sin()),
        ).unwrap();
        assert_eq!(times.last(), Some(&duration));
        assert!(times.windows(2).all(|w| w[0] < w[1]));
        assert!(times.iter().all(|t| *t != period * 3.0));
        assert!(values.last().unwrap().abs() < 1e-12);
    }

    #[test]
    fn adaptive_multicycle_export_inserts_non_frame_aligned_folds() {
        use super::trajectory_adaptive_samples;
        let period = 0.7;
        let (times, values) = trajectory_adaptive_samples(
            2.1, period, "pingpong", (-1.0, 1.0), 1e-4, 16, 4096,
            |t| Ok(t / period),
        ).unwrap();
        for boundary in [0.7, 1.4] {
            assert!(times.iter().any(|t| (*t - boundary).abs() < 1e-12),
                    "missing exact fold {boundary}: {times:?}");
        }
        assert!((values.last().unwrap() - 1.0).abs() < 1e-12);
        let (loop_times, _) = trajectory_adaptive_samples(
            2.1, period, "loop", (-1.0, 1.0), 1e-4, 16, 4096,
            |t| Ok((2.0 * std::f64::consts::PI * t / period).sin()),
        ).unwrap();
        assert!(loop_times.iter().any(|t| (*t - period).abs() < 1e-12));
    }

    #[test]
    fn adaptive_export_rejects_discontinuous_loop_seam() {
        use super::trajectory_adaptive_samples;
        // A linear ramp is smooth inside the clip but jumps when repeated.
        assert!(trajectory_adaptive_samples(
            2.0, 2.0, "loop", (0.0, 2.0), 1e-6, 12, 256, |t| Ok(t)
        ).unwrap_err().contains("seam"));
        // A truly periodic authored function is valid and retains endpoints.
        let (times, values) = trajectory_adaptive_samples(
            2.0, 2.0, "loop", (-1.0, 1.0), 1e-3, 16, 4096,
            |t| Ok((std::f64::consts::PI * t).sin())
        ).unwrap();
        assert_eq!(times.first(), Some(&0.0));
        assert_eq!(times.last(), Some(&2.0));
        assert!(values.last().unwrap().abs() < 1e-12);
    }

    #[test]
    fn fidelity_audit_detects_full_cycle_midpoint_aliasing() {
        use super::trajectory_linear_midpoint_error;
        let periodic = |t: f64| Ok((2.0 * std::f64::consts::PI * t).sin());
        let error = trajectory_linear_midpoint_error(
            &[0.0, 1.0], &[0.0, 0.0], 1.0, "loop",
            (-1.0, 1.0), periodic,
        ).unwrap();
        assert!(error > 0.99, "quarter-cycle motion hidden: {error}");
        let linear = trajectory_linear_midpoint_error(
            &[0.0, 1.0], &[0.0, 1.0], 1.0, "once",
            (0.0, 1.0), |t| Ok(t),
        ).unwrap();
        assert!(linear < 1e-12, "linear motion should be exact: {linear}");
    }

    #[test]
    fn adaptive_export_resolves_full_cycle_midpoint_aliasing() {
        use super::trajectory_adaptive_samples;
        // At 0, 0.5 and 1 seconds this sine is exactly zero. A midpoint-only
        // sampler exports a motionless GLB channel despite nonzero motion.
        let (times, values) = trajectory_adaptive_samples(
            1.0, 1.0, "loop", (-1.0, 1.0), 0.01, 16, 4096,
            |t| Ok((2.0 * std::f64::consts::PI * t).sin())
        ).unwrap();
        assert!(times.len() > 2, "quarter-cycle motion must produce keys");
        assert!(values.iter().any(|q| q.abs() > 0.5));
    }

    #[test]
    fn sampled_direct_coordinates_preserve_local_seconds_and_bounds() {
        let keys = [0.0, 0.25, 0.75, 1.25, 1.75];
        let values = trajectory_samples(&keys, 1.0, "pingpong", (-2.0, 2.0), |t| Ok(t * 2.0 - 1.0)).unwrap();
        assert_eq!(values, vec![-1.0, -0.5, 0.5, 0.5, -0.5]);
        assert!(trajectory_samples(&[0.0, 0.5, 0.5], 1.0, "loop", (-2.0, 2.0), Ok).is_err());
        assert!(trajectory_samples(&[0.0, 0.5], 1.0, "once", (-0.1, 0.1), |t| Ok(t)).is_err());
        assert!(trajectory_samples(&[0.0, f64::NAN], 1.0, "once", (-1.0, 1.0), Ok).is_err());
    }

    #[test]
    fn local_seconds_obey_once_loop_and_pingpong() {
        assert_eq!(trajectory_local_time(2.5, 2.0, "once"), Ok(2.0));
        assert_eq!(trajectory_local_time(2.5, 2.0, "loop"), Ok(0.5));
        assert_eq!(trajectory_local_time(2.5, 2.0, "pingpong"), Ok(1.5));
        assert_eq!(trajectory_local_time(4.0, 2.0, "pingpong"), Ok(0.0));
        assert_eq!(trajectory_local_time(2.0, 2.0, "loop"), Ok(0.0));
        assert!(trajectory_local_time(0.0, 0.0, "loop").is_err());
        assert!(trajectory_local_time(f64::NAN, 2.0, "loop").is_err());
    }


    #[test]
    fn seam_checks_authored_endpoint_not_wrapped_clock() {
        let linear = |t: f64| Ok(t);
        assert!(trajectory_seam(2.0, "loop", (0.0, 2.0), 1e-9, linear).is_err());
        assert!(trajectory_seam(2.0, "pingpong", (0.0, 2.0), 1e-9, linear).is_ok());
        assert!(trajectory_seam(2.0, "once", (0.0, 2.0), 1e-9, linear).is_ok());
        assert!(trajectory_seam(2.0, "loop", (-1.0, 1.0), 1e-9, |t| {
            Ok((std::f64::consts::PI * t).sin())
        }).is_ok());
        assert!(trajectory_seam(2.0, "loop", (0.0, 2.0), f64::NAN, linear).is_err());
        assert!(trajectory_seam(2.0, "pingpong", (0.0, 0.5), 1e-9, linear).is_err());
    }

    #[test]
    fn direct_coordinate_is_not_normalized_and_is_checked() {
        let q = |t| Ok(0.25 + t * 0.5);
        assert_eq!(
            trajectory_coordinate(1.0, 2.0, "once", (0.0, 2.0), q),
            Ok(0.75)
        );
        assert!(trajectory_coordinate(1.0, 2.0, "once", (0.0, 0.5), q).is_err());
        assert!(trajectory_coordinate(1.0, 2.0, "once", (0.0, 2.0), |_| Ok(f64::NAN)).is_err());
        assert!(trajectory_coordinate(1.0, 2.0, "once", (0.0, 2.0), |_| Err("bad fn".into())).is_err());
    }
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
        if vs.iter().all(|v| (v - first).abs() <= 1e-12) {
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
/// absent range lets the param's declared domain survive; a present one wins).
#[derive(Clone)]
struct RawAnim {
    name: String,
    mode: String,
    domain: Option<(f64, f64)>,
    period: Option<f64>,
    ease: Option<Ease>,
    trajectory: Option<String>,
    ease_fn: Option<String>,
}

/// The declared `animate` lines, evaluated — `evaluator.py::shape_animations`.
fn shape_animations(body: &[Stmt], env: &mut Env) -> Vec<RawAnim> {
    let rel = crate::relations::analyze_shape_relations(body);
    // A joint's declared DOF domain, keyed by BOTH the joint name and its DOF
    // name, so `animate <joint>` can omit `over` and still get its range.
    let mut jdom: HashMap<String, (f64, f64)> = HashMap::new();
    for st in body {
        if let StmtKind::Joint { name, dof, .. } = &st.kind {
            if rel.dead_joint_names.contains(name) {
                continue;
            }
            let (dof_name, dof_domain) = match dof {
                Some(crate::ast::Dof::Param { name, domain, .. }) => {
                    (Some(name.clone()), domain.clone())
                }
                Some(crate::ast::Dof::Coupled { name, .. }) => (Some(name.clone()), None),
                None => (None, None),
            };
            if let Some(d) = crate::compile::domain_range(&dof_domain, env) {
                jdom.insert(name.clone(), d);
                if let Some(dn) = dof_name {
                    jdom.insert(dn, d);
                }
            }
        }
    }
    let mut out = Vec::new();
    for st in body {
        let StmtKind::Animate {
            name,
            domain,
            mode,
            period,
            rate,
            ease,
            trajectory,
        } = &st.kind
        else {
            continue;
        };
        assert!(trajectory.is_none() || (ease.is_none() && domain.is_none()),
            "trajectory cannot combine with ease or over");
        let dom = crate::compile::domain_range_expr(domain.as_ref(), env)
            .or_else(|| jdom.get(name).copied());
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
        let ease_fn = if ease_v.is_none() {
            ease.as_ref().and_then(|e| match &e.kind {
                ExprKind::Name(name) => Some(name.clone()),
                _ => None,
            })
        } else { None };
        let trajectory_name = trajectory.as_ref().map(|e| match &e.kind {
            ExprKind::Name(name) => name.clone(),
            _ => panic!("trajectory requires a named unary function"),
        });
        if trajectory_name.is_some() {
            assert!(period_v.is_some_and(|p| p.is_finite() && p > 0.0),
                "trajectory requires a positive finite period or rate");
        }
        out.push(RawAnim {
            name: name.clone(),
            mode: mode.clone().unwrap_or_default(),
            domain: dom,
            period: period_v,
            ease: ease_v,
            trajectory: trajectory_name,
            ease_fn,
        });
    }
    out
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
        if let StmtKind::Param {
            name, kind, domain, ..
        } = &st.kind
        {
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
    for st in body {
        if let StmtKind::Finish {
            material: Some(m), ..
        } = &st.kind
        {
            for n in crate::sem::ref_closure(body, m) {
                if params.contains(&n) {
                    out.insert(n);
                }
            }
        }
    }
    out
}

/// Every shape this body INSTANCES, by the name the source spells it with — a
/// bare `wheel_arm`, a call `leg(phase: drive)`, or an imported `radar.scanner`.
///
/// A shape name in value position is an instancing reference; nothing else in
/// the language reads one. The walk covers every part/anchor/surface value
/// expression, including the closure bodies a stamping combinator carries
/// (`mirror(axis: y) of { wheel_arm |> move(…) }`).
fn instanced_shape_refs(body: &[Stmt]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for st in body {
        if let StmtKind::Named { value, .. } = &st.kind {
            collect_shape_refs(value, &mut out);
        }
    }
    out
}

fn collect_shape_refs(e: &Expr, out: &mut BTreeSet<String>) {
    match &e.kind {
        ExprKind::Name(n) => {
            out.insert(n.clone());
        }
        ExprKind::Field(base, member) => {
            if let ExprKind::Name(alias) = &base.kind {
                out.insert(format!("{alias}.{member}"));
            }
            collect_shape_refs(base, out);
        }
        ExprKind::Call { head, pos, named } => {
            collect_shape_refs(head, out);
            for p in pos {
                collect_shape_refs(p, out);
            }
            for (_, v) in named {
                collect_shape_refs(v, out);
            }
        }
        ExprKind::Unary(_, a) => collect_shape_refs(a, out),
        ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b) => {
            collect_shape_refs(a, out);
            collect_shape_refs(b, out);
        }
        ExprKind::Clause { head, arg, .. } => {
            collect_shape_refs(head, out);
            collect_shape_refs(arg, out);
        }
        ExprKind::Vec(xs) | ExprKind::List(xs) => {
            for x in xs {
                collect_shape_refs(x, out);
            }
        }
        ExprKind::Closure { body, .. } => {
            for st in &body.locals {
                if let StmtKind::Let { value, .. } | StmtKind::Named { value, .. } = &st.kind {
                    collect_shape_refs(value, out);
                }
            }
            collect_shape_refs(&body.result, out);
        }
        _ => {}
    }
}

fn find_shape<'a>(program: &'a [Stmt], name: &str) -> Option<&'a [Stmt]> {
    program.iter().find_map(|st| match &st.kind {
        StmtKind::Shape { name: n, body } if n == name => Some(body.as_slice()),
        _ => None,
    })
}

/// The INSTANCE-STAMPED `animate` channels — `evaluator.py::assembly_animations`.
///
/// A sub-shape's own `animate` rides its instance: a clock hand keeps turning
/// and an idling beacon keeps bobbing when the HOST shape is the build target.
/// The channel is keyed by the COPY's namespaced joint id, so one sub-shape
/// stamped four times yields four independent channels.
///
/// A DRIVEN joint is skipped. The parent's coupling owns that motion, and
/// keying both would fight over the same DOF. The test here is the compiled
/// assembly joint's own `drivers` list, which the harvest has already remapped
/// from the sub-shape's params to the parent params its arguments reference.
fn assembly_animations(
    body: &[Stmt],
    program: &[Stmt],
    imports: &crate::compile::Imports<'_>,
    ir: &AssetIR,
) -> Vec<(String, RawAnim)> {
    let mut out: Vec<(String, RawAnim)> = Vec::new();
    for r in instanced_shape_refs(body) {
        // The sub-shape's body, and the FILE scope its own names resolve in — an
        // imported shape reads its own module's siblings, never the caller's.
        let local;
        let (sub_body, sub_program, sub_mod) = match r.split_once('.') {
            None => match find_shape(program, &r) {
                Some(b) => (b, program, None),
                None => continue,
            },
            Some((alias, member)) => {
                let Some(m) = imports.module(alias) else {
                    continue;
                };
                local = m;
                match find_shape(&local.nodes, member) {
                    Some(b) => (b, local.nodes.as_slice(), Some(local)),
                    None => continue,
                }
            }
        };
        let mut env = Env::from_body(sub_body);
        env.add_file_lets(sub_program);
        match sub_mod {
            None => {
                for (alias, m) in imports.iter() {
                    env.add_module(alias, &m.nodes);
                }
            }
            Some(m) => {
                for (alias, child) in &m.imports {
                    env.add_module(alias, &child.nodes);
                }
            }
        }
        let anims = shape_animations(sub_body, &mut env);
        if anims.is_empty() {
            continue;
        }
        // sub-shape joint name → the DOF name that also selects it.
        let mut sub_joints: Vec<(String, Option<String>)> = Vec::new();
        for st in sub_body {
            if let StmtKind::Joint { name, dof, .. } = &st.kind {
                let dn = match dof {
                    Some(crate::ast::Dof::Param { name, .. })
                    | Some(crate::ast::Dof::Coupled { name, .. }) => Some(name.clone()),
                    None => None,
                };
                sub_joints.push((name.clone(), dn));
            }
        }
        for a in &anims {
            let Some((jname, _)) = sub_joints
                .iter()
                .find(|(n, d)| *n == a.name || d.as_deref() == Some(a.name.as_str()))
            else {
                continue;
            };
            for j in &ir.joints {
                if !j.drivers.is_empty() {
                    continue;
                }
                if !(j.id.ends_with(&format!("::{jname}")) || j.id.ends_with(&format!("__{jname}")))
                {
                    continue;
                }
                let mut stamped = a.clone();
                stamped.name = j.id.clone();
                if stamped.domain.is_none() {
                    if let Some(d) = &j.domain {
                        if d.len() == 2 {
                            stamped.domain = Some((d[0], d[1]));
                        }
                    }
                }
                out.retain(|(id, _)| id != &j.id);
                out.push((j.id.clone(), stamped));
            }
        }
    }
    out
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
/// `rig_names` is the assembly's joint id set and `drivers` its
/// `param → [joint]` fan-out, both off the compiled IR. `stamps` carries the
/// instance-stamped channels ([`assembly_animations`]); a stamp whose name a
/// DECLARED channel already covers is dropped, matching the reference's
/// "channels declared here win" rule.
fn resolve_channels(
    body: &[Stmt],
    env: &mut Env,
    rig_names: &BTreeSet<String>,
    drivers: &BTreeMap<String, Vec<String>>,
    stamps: Vec<(String, RawAnim)>,
) -> Vec<Channel> {
    let params = param_metas(body, env);
    let mats = material_drivers(body);
    let mut anims = shape_animations(body, env);
    let declared: BTreeSet<String> = anims.iter().map(|a| a.name.clone()).collect();
    anims.extend(
        stamps
            .into_iter()
            .filter(|(n, _)| !declared.contains(n))
            .map(|(_, a)| a),
    );
    let mut out = Vec::with_capacity(anims.len());
    for a in anims {
        let (kind, pdom) = params.get(&a.name).cloned().unwrap_or((None, None));
        // `{**param_meta, **animate_line}`: the animate line's own range wins;
        // an ABSENT range lets the param's declared domain survive.
        let domain = a.domain.or(pdom);
        let meta = ChannelMeta {
            kind,
            domain,
            mode: Some(a.mode.clone()),
        };
        let (bucket, targets) = if rig_names.contains(&a.name) {
            (Bucket::JointKeyed, vec![a.name.clone()])
        } else if let Some(ds) = drivers.get(&a.name) {
            let targets: Vec<String> = ds
                .iter()
                .filter(|d| rig_names.contains(*d))
                .cloned()
                .collect();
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
        out.push(Channel {
            name: a.name,
            bucket,
            targets,
            meta,
            period: a.period,
            ease: a.ease,
            trajectory: a.trajectory,
            ease_fn: a.ease_fn,
        });
    }
    out
}

/// The shared loop period over a channel set — the rational lcm of the declared
/// periods, `None` when none of them declares one.
impl Channel {
    /// A direct pingpong trajectory reverses after one authored period, so
    /// its repeatable clip lasts TWO periods. Other channels retain their
    /// historical timebase, preserving existing easing/parity semantics.
    fn effective_period(&self) -> Option<f64> {
        let period = self.period?;
        if self.trajectory.is_some() && self.meta.mode.as_deref() == Some("pingpong") {
            Some(period * 2.0)
        } else {
            Some(period)
        }
    }
}

pub fn loop_secs(channels: &[&Channel]) -> Option<f64> {
    let ps: Vec<f64> = channels.iter().filter_map(|c| c.effective_period()).collect();
    rigmath::loop_timebase(&ps)
}

/// The compile inputs of a coupled channel's per-key re-entry: everything but
/// the one bound channel.
///
/// `params` is the session's slider binding. Each key binds `params` plus the
/// channel, so the key compiles the design that the caller sees. A key that
/// bound the channel alone would compile every other param at its default.
struct PhaseArgs<'a> {
    params: &'a Params,
    shape: &'a str,
    body: &'a [Stmt],
    src: &'a str,
    source: Option<&'a str>,
    program: &'a [Stmt],
    base_dir: Option<&'a Path>,
    resolver: &'a crate::modules::Resolver,
}

/// The joint rests of the shape compiled with ONE channel bound to one value,
/// memoized by that binding (live-edit plan, step 2).
///
/// A memo serves ONE bake, and a bake has ONE param binding (`PhaseArgs::params`).
/// The key therefore holds the channel and the value only. Do not share a memo
/// between two bakes of different bindings.
///
/// A coupled channel re-enters the compile once per key. A compile is a pure
/// function of its input, so two keys that bind the same value get the same
/// IR: the closing key of a seamless loop repeats the first one, and a
/// ping-pong curve visits each value twice. The memo key is the value's f64
/// BIT pattern, so a hit is an identical input and the output stays the same
/// bit for bit (plan §7). A key with a new value compiles as before.
#[derive(Default)]
struct PhaseMemo {
    rests: HashMap<(String, u64), HashMap<String, f64>>,
}

impl PhaseMemo {
    fn rests(
        &mut self,
        a: &PhaseArgs<'_>,
        channel: &str,
        value: f64,
    ) -> Result<&HashMap<String, f64>, String> {
        let key = (channel.to_string(), value.to_bits());
        if !self.rests.contains_key(&key) {
            let binding = bound(a.params, channel, value);
            let phased = crate::compile::compile_static_with_params(
                a.shape, a.body, a.src, a.source, &binding, a.program, a.base_dir, a.resolver,
            )?;
            let dv: HashMap<String, f64> = phased
                .joints
                .iter()
                .map(|j| (j.id.clone(), j.rest))
                .collect();
            self.rests.insert(key.clone(), dv);
        }
        Ok(&self.rests[&key])
    }
}

/// The binding of one key: the session's `params` and the channel at `value`.
/// The channel wins over a slider of the same name, because the key is the
/// value that the animation gives to that param.
fn bound(params: &Params, channel: &str, value: f64) -> Params {
    let mut binding = params.clone();
    binding.insert(channel.to_string(), crate::exactnum::Num::from(value));
    binding
}

/// Bake one asset's full animation record — the `aitna anim --json` contract.
///
/// The bake binds no param, so every param takes its default: the CLI has no
/// slider. A coupled channel re-enters the compile once per phase with its
/// driver bound, which is how a nested or imported coupled DOF resolves in its
/// OWN scope rather than the caller's.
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
        env.add_module(alias, &m.nodes);
    }
    let stamps = assembly_animations(body, program, &imports, &ir);
    let channels = resolve_channels(body, &mut env, &rig_names, &ir.drivers, stamps);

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
        .map(|jn| {
            (
                jn.clone(),
                vec![rest_map.get(jn).copied().unwrap_or(0.0); N_PHASES],
            )
        })
        .collect();

    let args = PhaseArgs {
        params: &empty,
        shape,
        body,
        src,
        source,
        program,
        base_dir,
        resolver,
    };
    let mut memo = PhaseMemo::default();
    for c in &channels {
        if c.bucket == Bucket::Geom {
            continue; // a geom channel reaches no node and is not sampled
        }
        let cyc = channel_cycles(c.effective_period(), t);
        // Quantized: see [`round9`] — the coupled re-assembly below must read
        // exactly the driver value this record publishes.
        let curve: Vec<f64> = sample_channel_with_env(c, cyc, N_PHASES, false, &mut env)?
            .into_iter()
            .map(round9)
            .collect();
        channel_cyc.insert(c.name.clone(), cyc);
        match c.bucket {
            Bucket::JointKeyed => {
                dof_tracks.insert(c.name.clone(), curve.clone());
            }
            Bucket::Coupled => {
                // Re-assemble at each phase's driver value and read every target
                // joint's actuated DOF (`render.drive_rig`'s coupled branch).
                let mut tracks: HashMap<&str, Vec<f64>> = c
                    .targets
                    .iter()
                    .map(|jn| (jn.as_str(), Vec::new()))
                    .collect();
                for s in &curve {
                    let dv = memo.rests(&args, &c.name, *s)?;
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
                joint_curves
                    .get_mut(jn)
                    .expect("an actuated curve")
                    .push(m.m.to_vec());
            }
        }
    }

    let rest_jw = rigmath::joint_worlds(&joints, &rest_map);
    let rest_pose: BTreeMap<String, Vec<f64>> = rest_jw
        .iter()
        .map(|(k, m)| (k.clone(), m.m.to_vec()))
        .collect();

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
}

/// Sample every COUPLED channel's driven joints across the channel's domain —
/// the port of `aitna/service.py::channel_tracks`.
///
/// The sampling axis is the DRIVER's own domain, not the animation phase
/// [`bake`] walks: the IDE scrubs a driver slider and needs the pose at that
/// value. `samples` values span `[lo, hi]` inclusive, and each one re-enters
/// [`crate::compile::compile_static_in_with_resolver`] with the driver bound,
/// which is how a nested or imported coupled DOF resolves in its OWN scope.
/// That is the same re-entrant compile `bake`'s coupled branch runs.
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
/// step 2). The per-sample compiles with the driver bound still run.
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
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    let rig_names: BTreeSet<String> = ir.joints.iter().map(|j| j.id.clone()).collect();
    let rest_map: HashMap<String, f64> = ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect();

    let imports = crate::compile::Imports::load(program, base_dir, resolver);
    let mut env = Env::from_body(body);
    env.add_file_lets(program);
    for (alias, m) in imports.iter() {
        env.add_module(alias, &m.nodes);
    }
    let stamps = assembly_animations(body, program, &imports, ir);
    let channels = resolve_channels(body, &mut env, &rig_names, &ir.drivers, stamps);

    let rig_key = tracks_rig_key(rel_path, ir, samples);

    let mut out: BTreeMap<String, ChannelTrack> = BTreeMap::new();
    for c in &channels {
        // Only a channel the IR names as a DRIVER gets a table — `service.py`'s
        // `if ch.name not in asset.drivers: continue`.
        let Some(targets) = ir.drivers.get(&c.name) else {
            continue;
        };
        let (lo, hi) = c
            .meta
            .domain
            .unwrap_or(if c.meta.kind.as_deref() == Some("angle") {
                (0.0, 2.0 * std::f64::consts::PI)
            } else {
                (0.0, 1.0)
            });
        let n = samples.max(2);
        let values: Vec<f64> = (0..n)
            .map(|i| lo + (hi - lo) * (i as f64) / ((n - 1) as f64))
            .collect();
        let mut joints: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for v in &values {
            let binding = bound(params, &c.name, *v);
            let phased = crate::compile::compile_static_with_params(
                shape, body, src, source, &binding, program, base_dir, resolver,
            )?;
            let dv: HashMap<&str, f64> = phased
                .joints
                .iter()
                .map(|j| (j.id.as_str(), j.rest))
                .collect();
            for jn in targets {
                let x = dv
                    .get(jn.as_str())
                    .copied()
                    .unwrap_or_else(|| rest_map.get(jn).copied().unwrap_or(0.0));
                joints.entry(jn.clone()).or_default().push(round9(x));
            }
        }
        out.insert(
            c.name.clone(),
            ChannelTrack {
                domain: [lo, hi],
                values,
                joints,
            },
        );
    }
    Ok(ChannelTracks {
        rig_key,
        samples,
        channels: out,
    })
}

/// `service.py::channel_tracks`'s cache key, byte for byte: the sha256 of a
/// `json.dumps(..., sort_keys=True)` over the path, the shape, the sample
/// count, every joint's rig record, every channel record, and the sorted driver
/// names — truncated to 24 hex characters.
fn tracks_rig_key(rel_path: &str, ir: &AssetIR, samples: usize) -> String {
    let joints: Vec<serde_json::Value> = ir
        .joints
        .iter()
        .map(|j| serde_json::json!([j.id, j.kind, j.dof, j.rest, j.domain, j.drivers,]))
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
        let member_joints: BTreeSet<String> = group
            .iter()
            .flat_map(|c| c.targets.iter().cloned())
            .collect();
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

/// Keyframes per animated property, per cycle of the shared loop. 24 is the
/// Python export path's own `--frames` default.
///
/// The clip emits `DEFAULT_KEYS + 1` keys: the extra one closes the seam at
/// `t = duration`, where the phase has advanced a WHOLE number of cycles and the
/// value equals key 0 again. A player then loops `0 → duration` with no jump.
/// The `i / n` law still holds — the wrap key is the loop point, not an
/// off-by-one.
pub const DEFAULT_KEYS: usize = 24;

/// One joint's animated node properties. A property this joint never moves is
/// `None` — a hinge rotates about a fixed pivot, a slide translates without
/// rotating, and only a travel joint moves both.
#[derive(Clone, Debug)]
pub struct JointTrack {
    /// The RAW joint id — the name the rig manifest and the glTF node share.
    pub joint: String,
    /// Node-LOCAL translation per key.
    pub translation: Option<Vec<[f64; 3]>>,
    /// Node-LOCAL rotation per key, `(w, x, y, z)`.
    pub rotation: Option<Vec<rigmath::Quat>>,
}

/// One seamless loop over the shared timebase, as node-local TRS tracks.
#[derive(Clone, Debug)]
pub struct GltfClip {
    /// The glTF animation name. [`bake_clip`] names the single whole-asset loop
    /// `loop`; [`bake_named_clips`] names each clip after its `--clip NAME`.
    pub name: String,
    /// Seconds for one full loop — [`clip_duration`].
    pub duration: f64,
    /// Key times in SECONDS, `0 … duration` inclusive.
    pub times: Vec<f64>,
    /// The original authored DOF samples, before conversion to node TRS.
    /// Corrective pose drivers read these exact joint values, not an angle
    /// inferred by trying to reverse exported quaternions.
    pub joint_dofs: BTreeMap<String, Vec<f64>>,
    pub tracks: Vec<JointTrack>,
    /// The REST-HOLD tracks of a named clip: every joint the clip does NOT
    /// drive, at its rest node-local TRS, ONE key. This is what makes a runtime
    /// cross-fade to another clip return those joints to rest instead of
    /// freezing them mid-motion (`export.py::bake_clips`'s `_restore_hold`).
    /// [`bake_clip`]'s whole-asset loop leaves it empty — a single clip has no
    /// other clip to fade from.
    pub rest_hold: Vec<JointTrack>,
    /// `W-ANIM-DEAD` per channel that never moves (R2: the channel is still
    /// emitted in full; this only reports it).
    ///
    /// ASSET-level, not clip-level: one bake reports the same advisories on
    /// every clip it returns, so a consumer reads them once.
    pub advisories: Vec<Advisory>,
    /// Channels that reach no node at all — an appearance channel (glTF core
    /// has no material animation) and a transform channel with no joint behind
    /// it (it would need the mesh rebuilt per frame). ASSET-level, like
    /// [`GltfClip::advisories`].
    pub material: Vec<String>,
    pub geom: Vec<String>,
}

impl GltfClip {
    /// True when the asset moves at least one NODE — i.e. there is an animation
    /// to write. False for an asset whose only channels are appearance or
    /// geometry ones, which still carries advisories.
    pub fn animates(&self) -> bool {
        !self.tracks.is_empty()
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
        JointKind::Travel => (j.pivot, rigmath::track_z_y(j.axis)),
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
    keys: usize,
) -> Result<GltfClip, String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    let ctx = clip_ctx(body, params, program, base_dir, resolver, ir);
    bake_from_ctx(
        shape, body, src, source, program, base_dir, resolver, &ctx, "loop", None, keys,
    )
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
    keys: usize,
    specs: &[(String, Vec<String>)],
) -> Result<(Vec<GltfClip>, Vec<String>), String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    let ctx = clip_ctx(body, params, program, base_dir, resolver, ir);
    let rig_channels: BTreeSet<String> = ctx
        .channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled))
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
            if !slot.contains(c) {
                slot.push(c.clone());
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
        let members: BTreeSet<String> = want
            .iter()
            .filter(|c| rig_channels.contains(*c))
            .cloned()
            .collect();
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
        clips.push(bake_from_ctx(
            shape,
            body,
            src,
            source,
            program,
            base_dir,
            resolver,
            &ctx,
            name,
            Some(&members),
            keys,
        )?);
    }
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
struct ClipCtx {
    joints: Vec<Joint>,
    rig_names: BTreeSet<String>,
    rest_map: HashMap<String, f64>,
    channels: Vec<Channel>,
    material: Vec<String>,
    geom: Vec<String>,
    /// The per-key compiles of the coupled channels, shared by every clip of
    /// one bake ([`PhaseMemo`]).
    phase_memo: std::cell::RefCell<PhaseMemo>,
    /// The slider binding of the bake. Each key binds it, plus the channel.
    params: Params,
}

fn clip_ctx(
    body: &[Stmt],
    params: &Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &AssetIR,
) -> ClipCtx {
    let joints = joints_of(ir);
    let rig_names: BTreeSet<String> = joints.iter().map(|j| j.id.clone()).collect();
    let rest_map: HashMap<String, f64> = joints.iter().map(|j| (j.id.clone(), j.rest)).collect();

    let imports = crate::compile::Imports::load(program, base_dir, resolver);
    let mut env = Env::from_body(body);
    env.add_file_lets(program);
    for (alias, m) in imports.iter() {
        env.add_module(alias, &m.nodes);
    }
    let stamps = assembly_animations(body, program, &imports, ir);
    let channels = resolve_channels(body, &mut env, &rig_names, &ir.drivers, stamps);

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
        joints,
        rig_names,
        rest_map,
        channels,
        material,
        geom,
        phase_memo: Default::default(),
        params: params.clone(),
    }
}

/// Bake ONE clip out of a resolved [`ClipCtx`].
///
/// `members` selects the channels that drive this clip: `None` is the
/// whole-asset loop ([`bake_clip`]), `Some(set)` a named clip whose loop and
/// tracks come from those channels alone and whose other joints rest-hold.
#[allow(clippy::too_many_arguments)]
fn bake_from_ctx(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ctx: &ClipCtx,
    name: &str,
    members: Option<&BTreeSet<String>>,
    keys: usize,
) -> Result<GltfClip, String> {
    let ClipCtx {
        joints,
        rig_names,
        rest_map,
        channels,
        material,
        geom,
        params,
        ..
    } = ctx;
    let is_member = |c: &Channel| members.is_none_or(|m| m.contains(&c.name));

    let timed: Vec<&Channel> = channels
        .iter()
        .filter(|c| matches!(c.bucket, Bucket::JointKeyed | Bucket::Coupled))
        .filter(|c| is_member(c))
        .collect();
    let t = loop_secs(&timed);
    let duration = clip_duration(t);
    // A shared rational-LCM loop can be vastly longer than any individual
    // channel period. Sampling only the caller's requested key count silently
    // aliases fast joints (e.g. 1.95s / 2.3s / 2.65s -> ~79 minute loop).
    // Preserve the authored period, but require at least 16 intervals per
    // shortest declared cycle. Reject impractical exports rather than emit
    // a visually incorrect animation or allocate an unbounded buffer.
    let shortest = timed.iter().filter_map(|c| c.effective_period()).fold(f64::INFINITY, f64::min);
    let required = if shortest.is_finite() && shortest > 0.0 {
        (duration / shortest * 16.0).ceil()
    } else {
        0.0
    };
    const MAX_GLTF_INTERVALS: usize = 4096;
    if !duration.is_finite() || !required.is_finite() || required > MAX_GLTF_INTERVALS as f64 {
        return Err(format!(
            "E-ANIM-GLTF-TIMEBASE: shared loop {duration:.3}s requires {required:.0} intervals \\
             to resolve the shortest joint period ({shortest:.3}s); limit is \\
             {MAX_GLTF_INTERVALS}. Export named shorter clips or revise periods"
        ));
    }
    let n = keys.max(1).max(required as usize);
    if n > MAX_GLTF_INTERVALS {
        return Err(format!(
            "E-ANIM-GLTF-TIMEBASE: requested {n} animation intervals exceeds \\
             the {MAX_GLTF_INTERVALS} interval export limit"
        ));
    }
    let samples = n + 1; // the extra key closes the loop seam

    let mut dof_tracks: HashMap<String, Vec<f64>> = rig_names
        .iter()
        .map(|jn| {
            (
                jn.clone(),
                vec![rest_map.get(jn).copied().unwrap_or(0.0); samples],
            )
        })
        .collect();
    let mut curves: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut actuated: BTreeSet<String> = BTreeSet::new();

    let args = PhaseArgs {
        params,
        shape,
        body,
        src,
        source,
        program,
        base_dir,
        resolver,
    };
    let mut memo = ctx.phase_memo.borrow_mut();
    let imports = crate::compile::Imports::load(program, base_dir, resolver);
    let mut anim_env = Env::from_body(body);
    anim_env.add_file_lets(program);
    for (alias, module) in imports.iter() {
        anim_env.add_module(alias, &module.nodes);
    }
    for c in channels {
        if c.bucket == Bucket::Geom || !is_member(c) {
            continue;
        }
        let cyc = channel_cycles(c.effective_period(), t);
        let curve = sample_channel_with_env(c, cyc, n, true, &mut anim_env)?;
        curves.insert(c.name.clone(), curve.clone());
        match c.bucket {
            Bucket::JointKeyed => {
                dof_tracks.insert(c.name.clone(), curve);
                actuated.insert(c.name.clone());
            }
            Bucket::Coupled => {
                let mut tracks: HashMap<&str, Vec<f64>> = c
                    .targets
                    .iter()
                    .map(|jn| (jn.as_str(), Vec::new()))
                    .collect();
                for s in &curve {
                    let dv = memo.rests(&args, &c.name, *s)?;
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
                    actuated.insert(jn.to_string());
                }
            }
            _ => {}
        }
    }
    let by: HashMap<&str, &Joint> = joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let mut tracks = Vec::new();
    for jn in &actuated {
        let Some(j) = by.get(jn.as_str()).copied() else {
            continue;
        };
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

    // No track means no animation to write; the times axis goes with it, and
    // `GltfClip::animates` reads empty. The advisories still travel.
    let times: Vec<f64> = if tracks.is_empty() {
        Vec::new()
    } else {
        (0..samples)
            .map(|i| (i as f64 / n as f64) * duration)
            .collect()
    };
    Ok(GltfClip {
        name: name.to_string(),
        duration,
        times,
        joint_dofs: dof_tracks.into_iter().collect(),
        tracks,
        rest_hold,
        advisories: dead_channels(
            &channels
                .iter()
                .filter(|c| c.bucket != Bucket::Geom)
                .collect::<Vec<_>>(),
        ),
        material: material.clone(),
        geom: geom.clone(),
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
            crate::finish::mat_identity(m),
            MaterialSample {
                emission,
                strength: f("emission_strength"),
                flow: f("flow"),
            },
        );
    };
    for fin in &ir.finishes {
        if let Some(m) = fin.get("material") {
            take(m);
        }
        for m in fin
            .get("cycle")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            take(m);
        }
    }
    out
}

/// Bake the APPEARANCE clip: every material of `ir`, at every key of the
/// appearance channels' own loop.
///
/// `Ok(None)` means the asset declares no material channel, which is the case
/// for all but a handful of corpus assets — the caller then does no extra work
/// at all.
///
/// One re-compile per key covers EVERY material channel at once: the channels
/// share the loop, so the asset has one appearance state per key, not one per
/// channel. That is `keys + 1` compiles for an asset that animates a material,
/// the same price the coupled-DOF branch of [`bake_from_ctx`] already pays.
#[allow(clippy::too_many_arguments)]
pub fn bake_material_clip(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    params: &Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
    ir: &AssetIR,
    keys: usize,
) -> Result<Option<MaterialClip>, String> {
    let _t = crate::timings::span(crate::timings::Stage::Animate);
    let ctx = clip_ctx(body, params, program, base_dir, resolver, ir);
    let chans: Vec<&Channel> = ctx
        .channels
        .iter()
        .filter(|c| c.bucket == Bucket::Material)
        .collect();
    if chans.is_empty() {
        return Ok(None);
    }
    let t = loop_secs(&chans);
    let duration = clip_duration(t);
    let n = keys.max(1);
    let samples = n + 1;
    let curves: Vec<(String, Vec<f64>)> = chans
        .iter()
        .map(|c| {
            (
                c.name.clone(),
                sample_channel_closed(c, channel_cycles(c.effective_period(), t), n),
            )
        })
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
            mats.entry(mid)
                .or_insert_with(|| Vec::with_capacity(samples))
                .push(s);
        }
    }
    // A material only SOME keys produced cannot be animated coherently — a
    // conditional finish is a structure change, not a curve — so it is dropped
    // rather than emitted with a short sampler.
    mats.retain(|_, v| v.len() == samples);

    let mut channels: Vec<String> = curves.into_iter().map(|(n, _)| n).collect();
    channels.sort();
    Ok(Some(MaterialClip {
        channels,
        duration,
        times: (0..samples)
            .map(|i| (i as f64 / n as f64) * duration)
            .collect(),
        mats,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_trajectory_sampling_refines_nonlinear_coordinates() {
        let (times, values) = trajectory_adaptive_samples(
            1.0, 1.0, "once", (0.0, 1.0), 0.001, 12, 1024,
            |t| Ok(t * t),
        ).unwrap();
        assert!(times.len() > 2);
        assert_eq!(times.first(), Some(&0.0));
        assert_eq!(times.last(), Some(&1.0));
        assert!(trajectory_linear_midpoint_error(
            &times, &values, 1.0, "once", (0.0, 1.0), |t| Ok(t * t)
        ).unwrap() <= 0.001);
        let (linear_times, _) = trajectory_adaptive_samples(
            1.0, 1.0, "once", (0.0, 1.0), 0.0, 12, 1024, Ok
        ).unwrap();
        assert_eq!(linear_times, vec![0.0, 1.0]);
        assert!(trajectory_adaptive_samples(
            1.0, 1.0, "once", (0.0, 1.0), 0.001, 2, 1024,
            |t| Ok(t * t)
        ).is_err());
        assert!(trajectory_adaptive_samples(
            1.0, 1.0, "once", (0.0, 1.0), 0.001, 12, 2,
            |t| Ok(t * t)
        ).is_err());
    }

    #[test]
    fn trajectory_midpoint_fidelity_detects_nonlinear_motion() {
        use super::{trajectory_linear_midpoint_error, trajectory_samples};
        let keys = [0.0, 0.5, 1.0];
        let quadratic = |t: f64| Ok(t * t);
        let values = trajectory_samples(&keys, 1.0, "once", (0.0, 1.0), quadratic).unwrap();
        let error = trajectory_linear_midpoint_error(
            &keys, &values, 1.0, "once", (0.0, 1.0), quadratic
        ).unwrap();
        assert!((error - 0.0625).abs() < 1e-12);
        let linear = trajectory_linear_midpoint_error(
            &keys, &[0.0, 0.5, 1.0], 1.0, "once", (0.0, 1.0), |t| Ok(t)
        ).unwrap();
        assert!(linear < 1e-12);
        assert!(trajectory_linear_midpoint_error(
            &keys, &values[..2], 1.0, "once", (0.0, 1.0), quadratic
        ).is_err());
    }

    #[test]
    fn trajectory_pingpong_rejects_doubled_period_overflow() {
        let huge = f64::MAX * 0.75;
        assert!(huge.is_finite());
        assert!(trajectory_local_time(1.0, huge, "pingpong")
            .unwrap_err().contains("doubled period"));
        // Other modes never double the period and remain well-defined.
        assert_eq!(trajectory_local_time(1.0, huge, "once").unwrap(), 1.0);
        assert_eq!(trajectory_local_time(1.0, huge, "loop").unwrap(), 1.0);
        assert_eq!(trajectory_local_time(1.5, 1.0, "pingpong").unwrap(), 0.5);
    }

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
            trajectory: None,
            ease_fn: None,
        };
        let c = sample_channel(&ch, 1, N_PHASES);
        assert_eq!(c.len(), N_PHASES);
        let want = (N_PHASES - 1) as f64 / N_PHASES as f64;
        assert!(
            (c[N_PHASES - 1] - want).abs() < 1e-12,
            "{}",
            c[N_PHASES - 1]
        );
        assert!(
            (c[N_PHASES - 1] - 1.0).abs() > 1e-6,
            "reached the hi endpoint"
        );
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
            trajectory: None,
            ease_fn: None,
        }
    }

    /// Source-level regression: the same parsed unary Aitna function must be
    /// invoked with seconds for a trajectory and normalized progress for ease.
    /// Exercise the production sampler, not only its numeric helper.
    #[test]
    fn authored_functions_reach_the_production_channel_sampler() {
        let src = "s = shape {\n  fn motion(t: Number): Number = t * (2 - t)\n  \\
                   param a: ratio in 0..1 = 0\n  param b: ratio in 0..1 = 0\n  \\
                   part body = box((0,0,0),(1,1,1))\n  \\
                   animate a once period:2 trajectory:motion\n  \\
                   animate b once period:2 ease:motion\n}\n";
        let program = crate::parse(src).expect("authored driver source parses");
        let body = program.iter().find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body.as_slice()),
            _ => None,
        }).expect("shape body");
        let mut env = Env::from_body(body);
        let raw = shape_animations(body, &mut env);
        let trajectory = raw.iter().find(|a| a.name == "a").expect("trajectory");
        let ease = raw.iter().find(|a| a.name == "b").expect("ease");
        assert_eq!(trajectory.trajectory.as_deref(), Some("motion"));
        assert_eq!(ease.ease_fn.as_deref(), Some("motion"));
        let mut ch_a = chan("a", 0.0, 1.0);
        ch_a.period = trajectory.period;
        ch_a.meta.mode = Some("once".into());
        ch_a.trajectory = trajectory.trajectory.clone();
        let mut ch_b = chan("b", 0.0, 1.0);
        ch_b.period = ease.period;
        ch_b.meta.mode = Some("once".into());
        ch_b.ease_fn = ease.ease_fn.clone();
        let a = sample_channel_with_env(&ch_a, 1, 4, true, &mut env).unwrap();
        let b = sample_channel_with_env(&ch_b, 1, 4, true, &mut env).unwrap();
        assert!((a[1] - 0.75).abs() < 1e-12, "trajectory at 0.5 seconds");
        assert!((b[1] - 0.4375).abs() < 1e-12, "ease at normalized 0.25");
        assert_eq!(a[4], 0.0); // overridden below
    }

    #[test]
    fn production_sampler_rejects_invalid_timebases_and_conflicting_drivers() {
        let mut channel = chan("a", 0.0, 2.0);
        let mut env = Env::from_body(&[]);
        assert!(sample_channel_with_env(&channel, 1, 0, true, &mut env).is_err());
        assert!(sample_channel_with_env(&channel, 0, 4, true, &mut env).is_err());
        assert!(sample_channel_with_env(&channel, -1, 4, false, &mut env).is_err());
        channel.period = Some(f64::NAN);
        assert!(sample_channel_with_env(&channel, 1, 4, true, &mut env).is_err());
        channel.period = Some(f64::MAX);
        channel.meta.mode = Some("pingpong".into());
        channel.trajectory = Some("motion".into());
        assert!(sample_channel_with_env(&channel, 1, 4, true, &mut env).is_err());
        channel.period = Some(2.0);
        channel.ease_fn = Some("other".into());
        assert!(sample_channel_with_env(&channel, 1, 4, true, &mut env).is_err());
        channel.ease_fn = None;
        channel.ease = Some(crate::easing::family("sine", "inOut").unwrap());
        assert!(sample_channel_with_env(&channel, 1, 4, true, &mut env).is_err());
        channel.trajectory = None;
        channel.ease_fn = Some("other".into());
        assert!(sample_channel_with_env(&channel, 1, 4, true, &mut env).is_err());
        channel.ease_fn = None;
        channel.ease = None;
        channel.meta.mode = Some("once".into());
        channel.period = Some(f64::MAX);
        assert!(sample_channel_with_env(&channel, 2, 4, true, &mut env).is_err());
        channel.period = Some(2.0);
        assert!(sample_channel_with_env(&channel, 1, usize::MAX, true, &mut env).is_err());
    }

    #[test]
    fn authored_pingpong_trajectory_exports_full_forward_and_reverse_cycle() {
        let src = "s = shape {\n  fn motion(t: Number): Number = t\n  \\
                   param a: ratio in 0..2 = 0\n  \\
                   part body = box((0,0,0),(1,1,1))\n  \\
                   animate a pingpong period:2 trajectory:motion\n}\n";
        let program = crate::parse(src).expect("authored pingpong source parses");
        let body = program.iter().find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body.as_slice()),
            _ => None,
        }).expect("shape body");
        let mut env = Env::from_body(body);
        let raw = shape_animations(body, &mut env);
        let mut channel = chan("a", 0.0, 2.0);
        channel.period = raw[0].period;
        channel.meta.mode = Some("pingpong".into());
        channel.trajectory = raw[0].trajectory.clone();
        assert_eq!(loop_secs(&[&channel]), Some(4.0));
        let values = sample_channel_with_env(&channel, 1, 4, true, &mut env).unwrap();
        assert_eq!(values, vec![0.0, 1.0, 2.0, 1.0, 0.0]);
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
        let anims = shape_animations(&body, &mut env);
        let ease = |n: &str| {
            anims
                .iter()
                .find(|a| a.name == n)
                .and_then(|a| a.ease.clone())
                .expect("an ease")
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
                assert!(
                    (ca(t) - cv).abs() <= 1e-15,
                    "clamp at {t}: {} vs {cv}",
                    ca(t)
                );
            }
            assert!(
                (cc(t) - sv).abs() <= 1e-15,
                "smoothstep at {t}: {} vs {sv}",
                cc(t)
            );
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
                   param c: ratio in 0..1 = 0\n  let quad: Ease = bezier(0.1, 0, 0.2, 1)\n  \
                   let tame: Ease = quad\n  \
                   part body = box((0, 0, 0), (1, 1, 1)) |> move((a, b, c))\n  \
                   animate a once period: 2 ease: quad\n  \
                   animate b once period: 2 ease: (quad.in |> clamp(0, 0.4))\n  \
                   animate c once period: 2 ease: tame\n}\n";
        let prog = crate::parse(src).expect("fixture parses");
        let body = prog
            .into_iter()
            .find_map(|st| match st.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("a shape");
        let mut env = Env::from_body(&body);
        let anims = shape_animations(&body, &mut env);
        let ease = |n: &str| {
            anims
                .iter()
                .find(|a| a.name == n)
                .and_then(|a| a.ease.clone())
                .expect("an ease")
        };
        let quad = crate::easing::family("quad", "inOut").unwrap();
        let quad_in = crate::easing::family("quad", "in").unwrap();
        let bez = crate::easing::bezier(0.1, 0.0, 0.2, 1.0);
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert_eq!(ease("a")(t), quad(t), "`ease: quad` is the family at {t}");
            assert_eq!(
                ease("b")(t),
                quad_in(t).clamp(0.0, 0.4),
                "the piped family at {t}"
            );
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
