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
//! Two rules give a row at a tier that does NOT ask for them. The first is `W-OVERLAP` at `standard`,
//! with [`Reason::Tier`], when two unrelated parts meet. Without the row a report with
//! no finding reads as "no part goes through another part" (AF-240). "Meet" counts a
//! contact, and a contact is a matter of rounding: on two files of the corpus
//! (`archive_drawers`, `stewart_platform`) one kernel names a flush pair that the other
//! does not. No golden grades the row.
//!
//! `W-CLASH` gives such a row too, below `mechanism`: it names each DOF with a range that the
//! tier does not sweep (AF-432). At `standard` that is each one, and at `animation` each one that no
//! channel moves. No golden grades this row either.
//!
//! A rule with no subject gives NO row. An asset without a joint cannot clash,
//! so its silence is an answer. This keeps the field empty on a complete
//! review, and an empty field is the claim a consumer reads.

use std::collections::HashSet;
use std::path::Path;

use crate::anim::{Bucket, Channel};
use crate::ast::Stmt;
use crate::compile::Params;
use crate::frame_reads::Read;
use crate::ir::{AssetIR, JointNode};

use super::Tier;

/// Why a rule gave no complete answer. The JSON envelope carries
/// [`Reason::word`], so a consumer can switch on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The rule needs the source program, and the caller gave only the IR.
    NoSource,
    /// The work ceiling of the tier refused a part of the measurement.
    Budget,
    /// A DOF declares no domain, so its reachable range is unknown.
    NoDomain,
    /// The measurement itself failed.
    Error,
    /// The tier does not run the rule, and the asset has a subject for it.
    Tier,
    /// The review did not get to the rule yet ([`super::Early`]).
    Unfinished,
}

impl Reason {
    /// The wire word.
    pub fn word(self) -> &'static str {
        match self {
            Reason::NoSource => "no-source",
            Reason::Budget => "budget",
            Reason::NoDomain => "no-domain",
            Reason::Error => "error",
            Reason::Tier => "tier",
            Reason::Unfinished => "unfinished",
        }
    }

    /// The rule gave a verdict on a part of its subject.
    fn partial(self) -> bool {
        matches!(self, Reason::Budget | Reason::NoDomain)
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
    /// The reads of the frame law of that compile ([`crate::frame_reads::collect`]), where the
    /// caller has them. `W-FRAME-JUMP` compiles the program once more without them.
    pub reads: Option<&'a [Read]>,
}

impl Motion<'_> {
    /// Every `animate` channel of the asset, resolved.
    pub(super) fn channels(&self, ir: &AssetIR) -> Vec<Channel> {
        crate::anim::resolved_channels(self.body, self.program, self.base_dir, self.resolver, ir)
    }

    /// The reads of the frame law at other values of the params named in `values`.
    pub(super) fn frame_reads(&self, values: &[(&str, f64)]) -> Result<Vec<Read>, String> {
        let (built, reads) = crate::frame_reads::collect(|| self.compile(values));
        built.map(|_| reads)
    }

    /// The program at other values of the params named in `values`.
    pub(super) fn compile(&self, values: &[(&str, f64)]) -> Result<AssetIR, String> {
        self.compile_exact(values.iter().map(|(n, v)| (*n, crate::exactnum::Num::from(*v))))
    }

    /// [`Motion::compile`] at exact numbers, so that a trace can follow them.
    pub(super) fn compile_exact<'n>(
        &self,
        values: impl IntoIterator<Item = (&'n str, crate::exactnum::Num)>,
    ) -> Result<AssetIR, String> {
        let mut binding = self.params.clone();
        binding.extend(values.into_iter().map(|(n, v)| (n.to_string(), v)));
        crate::compile::compile_static_with_params(
            self.shape, self.body, self.src, self.source, &binding, self.program, self.base_dir,
            self.resolver,
        )
    }
}

/// The joints that an `animate` line of the entry shape names: by the name of the joint, or
/// by the name of its DOF when no param and no joint has that name
/// (`anim::animated_joint`; a joint of an instance has no DOF name here).
pub(super) fn named_joints(ir: &AssetIR) -> HashSet<&str> {
    let lines: HashSet<&str> = ir.channels.iter().map(|c| c.name.as_str()).collect();
    let taken = |n: &str| ir.params.get(n).is_some() || ir.joints.iter().any(|j| j.id == n);
    let by_dof = |j: &JointNode| {
        !j.id.contains("::")
            && j.dof.as_deref().is_some_and(|d| lines.contains(d) && !taken(d))
    };
    let named = |j: &&JointNode| lines.contains(j.id.as_str()) || by_dof(j);
    ir.joints.iter().filter(named).map(|j| j.id.as_str()).collect()
}

/// The channels that rebuild the GEOMETRY: `W-DETACH`'s subject.
pub(super) fn geometry_channels(channels: &[Channel]) -> Vec<&Channel> {
    channels
        .iter()
        .filter(|c| c.bucket == Bucket::Geom)
        .collect()
}

/// The rules about motion that have a possible subject, each with what it needs to know.
fn motion_rules(ir: &AssetIR, tier: Tier) -> impl Iterator<Item = (&'static str, &'static str)> {
    // A joint moves at the `mechanism` rung whatever the program animates. Below
    // it, any declared channel can be the one that moves a joint.
    let animated = !ir.channels.is_empty();
    let clash = !ir.joints.is_empty() && (tier >= Tier::Mechanism || animated);
    let rails = ir.joints.iter().any(|j| matches!(j.kind.as_str(), "travel" | "slide"));
    [
        ("W-CLASH", clash, "the motion of the joints is unknown"),
        ("W-LEAN", rails, "the poses of the rails are unknown"),
        ("W-DETACH", animated, "the channels that rebuild the geometry are unknown"),
    ]
    .into_iter()
    .filter(move |(_, subject, _)| *subject && tier >= Tier::Animation)
    .map(|(code, _, what)| (code, what))
}

/// The `not_run` rows of a caller that gave no [`Motion`]: each rule about motion
/// that has a possible subject.
pub(super) fn no_source(ir: &AssetIR, tier: Tier) -> Vec<NotRun> {
    let row = |(code, what): (&str, &str)| NotRun {
        code: code.into(),
        reason: Reason::NoSource,
        msg: format!("the caller gave no source program, so {what}"),
        pairs: Vec::new(),
    };
    motion_rules(ir, tier).map(row).collect()
}

/// The `not_run` rows of a review that is not complete: the rules `at_rest` and the rules
/// about motion. `channels` says if a channel rebuilds the geometry.
pub(super) fn unfinished(
    ir: &AssetIR,
    tier: Tier,
    channels: Option<&[Channel]>,
    at_rest: &[&str],
) -> Vec<NotRun> {
    let still = channels.is_some_and(|c| geometry_channels(c).is_empty());
    let motion = motion_rules(ir, tier).map(|r| r.0).filter(|c| !(still && *c == "W-DETACH"));
    let row = |code: &str| NotRun {
        code: code.into(),
        reason: Reason::Unfinished,
        msg: "the review did not get to this check".into(),
        pairs: Vec::new(),
    };
    at_rest.iter().copied().chain(motion).map(row).collect()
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
            reads: None,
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

    /// A geometry channel is the subject of `W-DETACH`. The `standard` tier does
    /// not ask for it.
    #[test]
    fn a_geometry_channel_without_its_source_is_announced() {
        assert_eq!(rows(&run(GEOMETRY_CHANNEL, Tier::Standard, false)), vec![]);
        for tier in [Tier::Animation, Tier::Mechanism] {
            assert_eq!(rows(&run(GEOMETRY_CHANNEL, tier, true)), vec![]);
            assert_eq!(
                rows(&run(GEOMETRY_CHANNEL, tier, false)),
                vec![("W-DETACH", Reason::NoSource)]
            );
        }
    }

    /// The `standard` tier says that it does not measure an overlap, and only for two
    /// unrelated parts that meet.
    #[test]
    fn the_standard_tier_names_the_overlap_that_it_does_not_measure() {
        let src = |z: f64| {
            format!("t = shape {{
  part floor = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, {z}))
}}")
        };
        let r = run(&src(0.05), Tier::Standard, true);
        assert_eq!(rows(&r), vec![("W-OVERLAP", Reason::Tier)]);
        assert_eq!(r.not_run[0].pairs, [["floor".to_string(), "block".to_string()]]);
        assert_eq!(rows(&run(&src(0.05), Tier::Animation, true)), vec![]);
        // flush, and apart
        assert_eq!(rows(&run(&src(0.15), Tier::Standard, true)), vec![]);
        assert_eq!(rows(&run(&src(0.5), Tier::Standard, true)), vec![]);
    }

    /// The announcement reaches both readers with the same facts.
    #[test]
    fn a_row_names_its_code_and_its_reason_twice() {
        let r = run(GEOMETRY_CHANNEL, Tier::Animation, false);
        assert!(r.not_run[0].line().starts_with("W-DETACH NOT MEASURED (no-source): "));
        let env = r.envelope("t.aitna", "t", Tier::Animation);
        assert_eq!(env["not_run"][0]["code"], "W-DETACH");
        assert_eq!(env["not_run"][0]["reason"], "no-source");
    }
}
