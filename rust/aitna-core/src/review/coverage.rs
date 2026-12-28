//! What the review did NOT measure, and why.
//!
//! An empty advisory list means "clean" only when every rule that the tier asks
//! for ran. This module holds the other half of that claim: one [`NotRun`] row
//! for each rule that the tier asks for, that has a SUBJECT in this asset, and
//! that the review did not run or did not finish. A front end announces each
//! row twice: a line for a person, and the `not_run` field of the JSON envelope
//! for an automation (DECISIONS, "Zero errors and warnings is an achievable
//! state": a budget skip is not a pass).
//!
//! A rule with no subject gives NO row. An asset without a joint cannot clash,
//! so its silence is an answer. This keeps the field empty on a complete
//! review, and an empty field is the claim a consumer reads.

use std::path::Path;

use crate::anim::{Bucket, Channel};
use crate::ast::Stmt;
use crate::compile::Params;
use crate::ir::AssetIR;

use super::Tier;

/// Why a rule gave no complete answer. The JSON envelope carries
/// [`Reason::word`], so a consumer can switch on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// This core has no implementation of the rule.
    NotPorted,
    /// The rule needs the source program, and the caller gave only the IR.
    NoSource,
    /// The work ceiling of the tier refused a part of the measurement.
    Budget,
    /// The sample count reads a motion at too few of its phases.
    Sampling,
    /// A DOF declares no domain, so its reachable range is unknown.
    NoDomain,
    /// The measurement itself failed.
    Error,
}

impl Reason {
    /// The wire word.
    pub fn word(self) -> &'static str {
        match self {
            Reason::NotPorted => "not-ported",
            Reason::NoSource => "no-source",
            Reason::Budget => "budget",
            Reason::Sampling => "sampling",
            Reason::NoDomain => "no-domain",
            Reason::Error => "error",
        }
    }

    /// The rule gave a verdict on a part of its subject.
    fn partial(self) -> bool {
        matches!(self, Reason::Budget | Reason::Sampling | Reason::NoDomain)
    }
}

/// One rule that the tier asks for and the review did not complete.
#[derive(Clone, Debug, PartialEq)]
pub struct NotRun {
    /// The advisory code that the rule would report.
    pub code: String,
    /// Why there is no complete answer.
    pub reason: Reason,
    /// One sentence for a person: what was not measured, and on what subject.
    pub msg: String,
    /// The part pairs left out, when the rule is about pairs and measured some.
    pub pairs: Vec<[String; 2]>,
}

impl NotRun {
    /// The JSON row of the `not_run` field: one shape for every front end.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "code": self.code,
            "reason": self.reason.word(),
            "msg": self.msg,
            "pairs": self.pairs,
        })
    }

    /// The line a command-line front end prints on stderr.
    pub fn line(&self) -> String {
        let what = if self.reason.partial() { "NOT FULLY MEASURED" } else { "NOT MEASURED" };
        format!("{} {what} ({}): {}", self.code, self.reason.word(), self.msg)
    }
}

/// The source program behind an [`AssetIR`]: what a rule about MOTION needs and
/// the IR does not carry. The IR holds the rest pose; a channel's `ease:` curve
/// and a coupled DOF's expression live in the source, and the sweep evaluates
/// the program again at each driver value.
///
/// `ir` of the same review must be the compile of this source with these
/// `params`.
pub struct Motion<'a> {
    pub shape: &'a str,
    pub body: &'a [Stmt],
    pub src: &'a str,
    pub source: Option<&'a str>,
    pub params: &'a Params,
    pub program: &'a [Stmt],
    pub base_dir: Option<&'a Path>,
    pub resolver: &'a crate::modules::Resolver,
}

impl Motion<'_> {
    /// Every `animate` channel of the asset, resolved.
    pub(super) fn channels(&self, ir: &AssetIR) -> Vec<Channel> {
        crate::anim::resolved_channels(self.body, self.program, self.base_dir, self.resolver, ir)
    }
}

/// The joint that a channel name selects directly: the joint of that name, else
/// the joint whose DOF has that name (`animate a` on `joint sweep = hinge … ->
/// a`). A name that DRIVES a coupled joint is a driver and not a DOF, also when
/// a joint of an instanced sub-shape has a DOF of the same name.
pub(super) fn direct_joint<'a>(ir: &'a AssetIR, channel: &str) -> Option<&'a str> {
    if let Some(j) = ir.joints.iter().find(|j| j.id == channel) {
        return Some(&j.id);
    }
    if ir.drivers.contains_key(channel) {
        return None;
    }
    ir.joints
        .iter()
        .rev()
        .find(|j| j.dof.as_deref() == Some(channel))
        .map(|j| j.id.as_str())
}

/// The channels that rebuild the GEOMETRY: `B-DETACH`'s subject.
fn geometry_channels(ir: &AssetIR, channels: &[Channel]) -> Vec<String> {
    channels
        .iter()
        .filter(|c| c.bucket == Bucket::Geom && direct_joint(ir, &c.name).is_none())
        .map(|c| c.name.clone())
        .collect()
}

/// The `not_run` rows of the rules that this core does not implement.
/// `channels` is `None` when the caller gave no [`Motion`].
pub(super) fn unported(ir: &AssetIR, tier: Tier, channels: Option<&[Channel]>) -> Vec<NotRun> {
    let mut out = Vec::new();
    let walls = distributed_wall_decals(ir);
    if walls > 0 {
        out.push(NotRun {
            code: "B-DECAL-DIST-CYL".into(),
            reason: Reason::NotPorted,
            msg: format!(
                "{walls} finish(es) distribute a decal on a cylinder wall, and this core \
                 paints nothing there and has no rule that reports it"
            ),
            pairs: Vec::new(),
        });
    }
    if tier < Tier::Animation {
        return out;
    }
    match channels {
        None => {
            // A joint moves at the `mechanism` rung whatever the program animates.
            // Below it, any declared channel can be the one that moves a joint.
            let animated = !ir.channels.is_empty();
            if !ir.joints.is_empty() && (tier >= Tier::Mechanism || animated) {
                out.push(NotRun {
                    code: "B-CLASH".into(),
                    reason: Reason::NoSource,
                    msg: "the caller gave no source program, so the motion of the joints is \
                          unknown"
                        .into(),
                    pairs: Vec::new(),
                });
            }
            if animated {
                out.push(NotRun {
                    code: "B-DETACH".into(),
                    reason: Reason::NoSource,
                    msg: "the caller gave no source program, so the channels that rebuild \
                          the geometry are unknown"
                        .into(),
                    pairs: Vec::new(),
                });
            }
        }
        Some(chs) => {
            let geom = geometry_channels(ir, chs);
            if !geom.is_empty() {
                out.push(NotRun {
                    code: "B-DETACH".into(),
                    reason: Reason::NotPorted,
                    msg: format!(
                        "channel(s) {} rebuild the geometry in each frame, and this core \
                         does not check that a moving part stays on its mount",
                        geom.join(", ")
                    ),
                    pairs: Vec::new(),
                });
            }
        }
    }
    out
}

/// The finishes that distribute a flush decal on a cylinder wall:
/// `render.py::apply_finishes` reports `B-DECAL-DIST-CYL` for each.
fn distributed_wall_decals(ir: &AssetIR) -> usize {
    fn find(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("decal").is_some_and(|d| {
                    let marks = d.get("marks").and_then(|m| m.as_array()).map_or(0, Vec::len);
                    marks > 1 && d.get("axis").is_some_and(|a| !a.is_null())
                }) || m.values().any(find)
            }
            serde_json::Value::Array(a) => a.iter().any(find),
            _ => false,
        }
    }
    ir.finishes.iter().filter(|f| find(f)).count()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::review::{review, Options, Review};

    /// Review the last shape of `src`, with or without its [`Motion`].
    pub(in crate::review) fn run(src: &str, tier: Tier, with_motion: bool) -> Review {
        run_with(src, tier, with_motion, Options::default())
    }

    /// [`run`] with the knobs of the review.
    pub(in crate::review) fn run_with(
        src: &str,
        tier: Tier,
        with_motion: bool,
        opts: Options,
    ) -> Review {
        let program = crate::parse(src).expect("fixture must parse");
        let (name, body) = program
            .iter()
            .rev()
            .find_map(|st| match &st.kind {
                crate::ast::StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
                _ => None,
            })
            .expect("fixture must hold a shape");
        let params = Params::new();
        let resolver = crate::modules::Resolver::default();
        let ir = crate::compile::compile_static_with_params(
            name, body, src, None, &params, &program, None, &resolver,
        )
        .expect("fixture must compile");
        let motion = Motion {
            shape: name,
            body,
            src,
            source: None,
            params: &params,
            program: &program,
            base_dir: None,
            resolver: &resolver,
        };
        review(&ir, body, tier, &[], with_motion.then_some(&motion), opts)
    }

    fn rows(r: &Review) -> Vec<(&str, Reason)> {
        r.not_run.iter().map(|n| (n.code.as_str(), n.reason)).collect()
    }

    const TIERS: [Tier; 3] = [Tier::Standard, Tier::Animation, Tier::Mechanism];

    const STATIC: &str = "t = shape { part a = cube((1, 1, 1)) }";

    /// `grow` moves a part and no joint, so each frame rebuilds the mesh.
    const GEOMETRY_CHANNEL: &str = "t = shape {
  param grow: ratio in 0..1 = 0
  part base = cube((1, 1, 0.1))
  part block = cube((0.2, 0.2, 0.2)) |> move((grow, 0, 0.15))
  animate grow loop
}";

    /// A rule with no subject leaves no row: the review of a static part is
    /// complete at every tier.
    #[test]
    fn a_static_asset_leaves_nothing_unmeasured() {
        for tier in TIERS {
            assert_eq!(rows(&run(STATIC, tier, true)), vec![], "{tier:?}");
            assert_eq!(rows(&run(STATIC, tier, false)), vec![], "{tier:?}");
        }
    }

    /// `B-DETACH` has the gap of `B-CLASH`: a geometry channel is its subject.
    /// The `standard` tier does not ask for it.
    #[test]
    fn a_geometry_channel_announces_the_detach_gap() {
        assert_eq!(rows(&run(GEOMETRY_CHANNEL, Tier::Standard, true)), vec![]);
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(
                rows(&run(GEOMETRY_CHANNEL, tier, true)),
                vec![("B-DETACH", Reason::NotPorted)]
            );
            assert_eq!(
                rows(&run(GEOMETRY_CHANNEL, tier, false)),
                vec![("B-DETACH", Reason::NoSource)]
            );
        }
    }

    /// The announcement reaches both readers with the same facts.
    #[test]
    fn a_row_names_its_code_and_its_reason_twice() {
        let r = run(GEOMETRY_CHANNEL, Tier::Animation, true);
        let row = &r.not_run[0];
        assert!(row.line().starts_with("B-DETACH NOT MEASURED (not-ported): "));
        assert!(row.msg.contains("grow"));
        let env = r.envelope("t.aitna", "t", Tier::Animation);
        assert_eq!(env["not_run"][0]["code"], "B-DETACH");
        assert_eq!(env["not_run"][0]["reason"], "not-ported");
    }
}
