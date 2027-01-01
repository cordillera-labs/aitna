//! The joints that two channels of one clip drive (AF-496).
//!
//! `-> s = amount * (1 + cos(tau * clock))` is a function of two params. So the track of its
//! joint is the DOF with BOTH at their values of each moment, and no track of one channel holds
//! it. A [`Mix`] is such a set of channels. [`PhaseMemo`] takes it for one more channel, whose
//! value is the moment of the clip ([`code`]).
use super::*;

/// The channels of one clip that share a joint, directly or through another one of them.
pub(super) struct Mix {
    /// The name in the memo. It holds the clip and the cycles, because the values of the
    /// channels at a moment follow from them.
    pub name: String,
    pub lines: Vec<(Channel, f64)>,
    /// Each joint that one of the channels drives.
    pub targets: Vec<String>,
}

/// The sets of `timed` with two or more channels. A clip where no two channels share a joint
/// has none, and each channel then has its own rests.
pub(super) fn mixes(timed: &[&Channel], t: Option<f64>, once: bool) -> Vec<Mix> {
    let mut sets: Vec<Vec<&Channel>> = Vec::new();
    for c in timed.iter().filter(|c| c.bucket == Bucket::Coupled) {
        let shares = |s: &Vec<&Channel>| s.iter().any(|m| m.targets.iter().any(|j| c.targets.contains(j)));
        let (with, mut apart): (Vec<_>, Vec<_>) = sets.into_iter().partition(shares);
        let mut set: Vec<&Channel> = with.into_iter().flatten().collect();
        set.push(c);
        apart.push(set);
        sets = apart;
    }
    sets.retain(|s| s.len() > 1);
    sets.into_iter()
        .map(|set| {
            let lines: Vec<(Channel, f64)> =
                set.iter().map(|c| ((*c).clone(), clip_cycles(c, t, once))).collect();
            let of = |(c, n): &(Channel, f64)| format!("{:?} {:x}", c.key(), n.to_bits());
            let targets: BTreeSet<&String> = set.iter().flat_map(|c| &c.targets).collect();
            Mix {
                name: format!("together: {}", lines.iter().map(of).collect::<Vec<_>>().join(", ")),
                targets: targets.into_iter().cloned().collect(),
                lines,
            }
        })
        .collect()
}

/// A moment as the value of a [`Mix`]: its share of the clip, and below 0 for the END of an old
/// cycle. The start of a clip is no end, so 0 has one meaning.
pub(super) fn code(m: Moment) -> f64 {
    if m.before { -m.u } else { m.u }
}

/// The value of each line at the moment that `code` names.
pub(super) fn values_at(lines: &[(Channel, f64)], code: f64) -> Vec<f64> {
    let m = if code < 0.0 { Moment::end(-code) } else { Moment::at(code) };
    lines.iter().map(|(c, cycles)| channel_at(c, *cycles, m).0).collect()
}

impl Mix {
    /// The value at a moment, and one signature for each `ease:` together.
    pub fn at(&self, m: Moment) -> (f64, u64) {
        let notes = self.lines.iter().map(|(c, cycles)| channel_at(c, *cycles, m).1);
        (code(m), notes.fold(0, |all: u64, n| all.rotate_left(7).wrapping_mul(0x100_0000_01b3) ^ n))
    }

    /// The shares of the clip where a line starts its next cycle.
    pub fn restarts(&self) -> Vec<f64> {
        let mut out: Vec<f64> = self.lines.iter().flat_map(|(c, n)| restarts_of(c, *n)).collect();
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        out
    }

    pub fn holds(&self, c: &Channel) -> bool {
        self.lines.iter().any(|(l, _)| l.key() == c.key())
    }
}

/// The shares of the clip where `c` starts its next cycle, when it jumps back there.
pub(super) fn restarts_of(c: &Channel, cycles: f64) -> Vec<f64> {
    if !rigmath::restarts(&c.meta) {
        return Vec::new();
    }
    (1..cycles.ceil() as i64).map(|j| j as f64 / cycles).collect()
}

/// The joint rests with the params `names` at each step of their `curves`, which have one length.
pub(super) fn rests(
    a: &PhaseArgs<'_>,
    names: &[&str],
    curves: &BTreeMap<String, Vec<f64>>,
) -> Result<Vec<HashMap<String, f64>>, String> {
    let n = curves[names[0]].len();
    let rows: Vec<Vec<crate::exactnum::Num>> =
        (0..n).map(|k| names.iter().map(|c| curves[*c][k].into()).collect()).collect();
    let mut out: Vec<HashMap<String, f64>> = Vec::new();
    while out.len() < n {
        // one compile for all of them, or one for each
        let ask = if out.is_empty() { &rows[..] } else { &rows[out.len()..=out.len()] };
        out.extend(crate::compile::joint_rests_together(
            a.shape, a.body, a.src, a.source, a.params, a.program, a.base_dir, a.resolver, names, ask,
        )?);
    }
    Ok(out)
}
