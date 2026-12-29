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
//! One rule gives a row at a tier that does NOT ask for it: `W-OVERLAP` at `standard`,
//! with [`Reason::Tier`], when two unrelated parts meet. Without the row a report with
//! no finding reads as "no part goes through another part" (AF-240). "Meet" counts a
//! contact, and a contact is a matter of rounding: on two files of the corpus
//! (`archive_drawers`, `stewart_platform`) one kernel names a flush pair that the other
//! does not. No golden grades the row.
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
}

impl Motion<'_> {
    /// Every `animate` channel of the asset, resolved.
    pub(super) fn channels(&self, ir: &AssetIR) -> Vec<Channel> {
        crate::anim::resolved_channels(self.body, self.program, self.base_dir, self.resolver, ir)
    }

    /// The program at other values of the params named in `values`.
    pub(super) fn compile(&self, values: &[(&str, f64)]) -> Result<AssetIR, String> {
        let mut binding = self.params.clone();
        for (name, v) in values {
            binding.insert(name.to_string(), crate::exactnum::Num::from(*v));
        }
        crate::compile::compile_static_with_params(
            self.shape, self.body, self.src, self.source, &binding, self.program, self.base_dir,
            self.resolver,
        )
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

/// The channels that rebuild the GEOMETRY: `W-DETACH`'s subject.
pub(super) fn geometry_channels<'a>(ir: &AssetIR, channels: &'a [Channel]) -> Vec<&'a Channel> {
    channels
        .iter()
        .filter(|c| c.bucket == Bucket::Geom && direct_joint(ir, &c.name).is_none())
        .collect()
}

/// The `not_run` rows of a caller that gave no [`Motion`]: each rule about motion
/// that has a possible subject.
pub(super) fn no_source(ir: &AssetIR, tier: Tier) -> Vec<NotRun> {
    if tier < Tier::Animation {
        return Vec::new();
    }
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
    .filter(|(_, subject, _)| *subject)
    .map(|(code, _, what)| NotRun {
        code: code.into(),
        reason: Reason::NoSource,
        msg: format!("the caller gave no source program, so {what}"),
        pairs: Vec::new(),
    })
    .collect()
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

    /// `I-OVERLAP` (AF-106): one row per host, for guests that share a volume. A guest that
    /// sinks into its host is what a seat does, and guests that touch share nothing.
    #[test]
    fn two_guests_of_one_host_that_overlap_are_one_suggestion() {
        let found = |guests: &str, tier: Tier| -> Vec<(Vec<String>, String)> {
            let src = format!("bolt = shape {{
  part head = cube(0.1) |> move((0, 0, 0.05))
  part shank = cube((0.06, 0.06, 0.3))
}}
t = shape {{
  part base = cube((1, 1, 0.1))
{guests}}}");
            let r = run(&src, tier, true);
            assert!(r.advisories.iter().all(|a| a.code != "W-OVERLAP"), "{:?}", r.advisories);
            r.advisories.into_iter().filter(|a| a.code == "I-OVERLAP").map(|a| (a.parts, a.msg)).collect()
        };
        let top = "to:((planar(normal: (0, 0, 1)) on base) @ center)";
        let two = |x: f64, sink: f64| {
            format!("  part a = cube(0.2) |> move((0, 0, {z}))
  part b = cube(0.2) |> move(({x}, 0, {z}))
  attach a {top}
  attach b {top}
", z = 0.1 - sink)
        };
        let rows = found(&two(0.15, 0.0), Tier::Animation);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, ["a", "b"]);
        assert!(rows[0].1.starts_with("1 pair(s) of parts on 'base' go into each other"), "{}", rows[0].1);
        assert!(rows[0].1.contains("sinks a little into its HOST is intended"));
        assert_eq!(found(&two(0.15, 0.0), Tier::Standard), []);
        // side by side, and also sunk into the host by a quarter of their height
        for sink in [0.0, 0.05] {
            assert_eq!(found(&two(0.2, sink), Tier::Animation), [], "sink {sink}");
        }
        // the parts of one instance are one guest; two copies are two guests
        assert_eq!(found(&format!("  part a = bolt()\n  attach a {top}\n"), Tier::Animation), []);
        let circle = found(
            &format!("  part ring = radial(6) of {{ bolt() |> move((0.09, 0, 0)) }}\n  attach ring {top}\n"),
            Tier::Animation,
        );
        assert_eq!(circle.len(), 1, "one row for the bolt circle: {circle:?}");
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
