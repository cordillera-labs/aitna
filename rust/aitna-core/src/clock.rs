//! The `animate` lines as data: a line, a step of a `sequence`, the line on a joint, and the clock of an instance.
//! [`crate::anim`] makes them and plays them. The compile, the evaluator and the wire only carry them.

use std::rc::Rc;

use crate::dof_reach::PartReach;
use crate::easing::Ease;

/// A channel's declaration as the `animate` line states it — `domain` keeps the
/// PRESENT/ABSENT distinction the merge with the param's own meta needs (an
/// absent range lets the param's declared domain survive; a present one wins). It is
/// the `over` range as the author writes it; a joint gives its own ([`crate::ir::JointNode::sweep`]).
#[derive(Clone)]
pub(crate) struct RawAnim {
    pub(crate) name: String,
    pub(crate) mode: String,
    pub(crate) domain: Option<(f64, f64)>,
    pub(crate) period: Option<f64>,
    pub(crate) ease: Option<Ease>,
    /// The path of the clip that holds the line: the instances from the root, and its name.
    pub(crate) clip: Option<Vec<String>>,
    /// The motions of a line that a `sequence` makes (`anim::lower_sequence`). Else empty.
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

/// An `animate` line on a joint. Its easing curve is a function, so two of them are equal
/// when the rest is equal.
#[derive(Clone)]
pub(crate) struct Stamp(pub(crate) Rc<RawAnim>);

impl PartialEq for Stamp {
    fn eq(&self, other: &Stamp) -> bool {
        let of = |s: &Stamp| (s.0.name.clone(), s.0.mode.clone(), s.0.domain, s.0.period, s.0.clip.clone());
        of(self) == of(other)
    }
}

impl Stamp {
    /// The line in the host of the instance `name`: its clip has the name of the instance too.
    pub(crate) fn of_instance(&self, name: &str) -> Stamp {
        let Some(clip) = &self.0.clip else { return self.clone() };
        let clip = std::iter::once(name.to_string()).chain(clip.iter().cloned()).collect();
        Stamp(Rc::new(RawAnim { clip: Some(clip), ..(*self.0).clone() }))
    }
}

impl std::fmt::Debug for Stamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "animate {} {} {:?} {:?}", self.0.name, self.0.mode, self.0.domain, self.0.period)
    }
}

/// A param that the shape of an instance animates, where the call gives it no value.
///
/// The `animate` line belongs to the shape, so all copies that leave the param out show one
/// motion: a clock is ONE channel of the assembly, at each depth. A compile gives it a
/// value by its name, as it does for a param of the outermost shape. The joint of a copy
/// has its line on the joint ([`crate::ir::JointNode::animate`]) and needs no clock.
///
/// A param that has a line in each of two clips is two clocks with one name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Clock {
    /// `gun.flex`, or `arms.gun.flex` for the shape `gun` of an imported file `arms.aitna`.
    pub(crate) name: String,
    pub(crate) line: Stamp,
    pub(crate) kind: Option<String>,
    pub(crate) domain: Option<(f64, f64)>,
    pub(crate) paints: bool,
    pub(crate) reach: PartReach,
    /// The meta of the param, as the wire has it for a param of the outermost shape.
    pub(crate) param: serde_json::Value,
}

impl Clock {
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
