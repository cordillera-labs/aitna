//! A rail with an arc at each corner: `sweep(…, corner: fillet(r))` (op-sem §3.6). `rounded.py` is
//! the twin.

use crate::curve::{canonical_steps, piece_end, piece_length, piece_start, sample_pieces};
use crate::geo::Piece;
use crate::mat4::Vec3;
use crate::sweep_law::place;
use crate::vecnorm::dist3;
use crate::{frame_law, normal_field as nf, shade};

/// The path `pieces` with an arc of the radius `r` at each corner (`sweep(…, corner: fillet(r))`,
/// `rounded.py`). The arc touches the two legs at `r·tan(θ/2)` from the corner, where `θ` is the turn
/// there. A closed path with a corner at its seam starts at the end of that arc. The error names a
/// corner where the arc does not fit.
pub fn rounded(pieces: &[Piece], r: f64) -> Result<Vec<Piece>, String> {
    if !(r.is_finite() && r > 0.0) {
        return Err(format!("the radius of `corner: fillet(r)` must be more than 0, not {r}"));
    }
    let (n, mut at, mut starts) = (pieces.len(), 0, std::collections::HashMap::new());
    for (i, pc) in pieces.iter().enumerate() {
        starts.insert(at, i);
        at += canonical_steps(pc);
    }
    let pts = sample_pieces(pieces);
    let mut legs: Vec<[Vec3; 2]> = pieces.iter().map(|pc| [piece_start(pc), piece_end(pc)]).collect();
    let line = |i: usize| matches!(pieces[i], Piece::Line { .. });
    struct Corner {
        at: Vec3,
        t: [Vec3; 2],
        turn: f64,
        trim: f64,
    }
    let mut arcs = std::collections::BTreeMap::new();
    for (k, t0, t1) in frame_law::corners(&pts, &shade::path_sides(pieces, &pts)) {
        let i = starts.get(&k).copied().filter(|&i| line((i + n - 1) % n) && line(i)).ok_or_else(|| {
            format!(
                "`corner: fillet(r)` rounds a corner between two straight legs, and the corner at ({}) has a \
                 curve beside it. Draw the arc in the path itself",
                place(&pts[k])
            )
        })?;
        let turn = libm::atan2(shade::len(nf::cross(t0, t1)), shade::dot(t0, t1));
        let trim = r * libm::sin(turn / 2.0) / libm::cos(turn / 2.0).max(1e-12);
        arcs.insert(i, Corner { at: pts[k], t: [t0, t1], turn, trim });
    }
    for (i, pc) in pieces.iter().enumerate() {
        let cut: Vec<&Corner> = [i, i + 1].iter().filter_map(|j| arcs.get(&(j % n))).collect();
        let need: f64 = cut.iter().map(|c| c.trim).sum();
        let long = if cut.is_empty() { 0.0 } else { piece_length(pc) };
        if need > long * (1.0 + 1e-9) {
            return Err(format!(
                "`corner: fillet({r})` does not fit at the corner ({}) of the rail: the arcs need {} of the leg \
                 beside it, which is {} long. Make the radius smaller, or the leg longer",
                place(&cut[0].at),
                place(&[need]),
                place(&[long])
            ));
        }
    }
    let mut round = std::collections::HashMap::new();
    for (&i, c) in &arcs {
        let [t0, t1] = c.t;
        let a: Vec3 = std::array::from_fn(|k| c.at[k] - c.trim * t0[k]);
        legs[(i + n - 1) % n][1] = a;
        legs[i][0] = std::array::from_fn(|k| c.at[k] + c.trim * t1[k]);
        let d = shade::dot(t0, t1);
        let side = nf::unit(std::array::from_fn(|k| t1[k] - t0[k] * d));
        round.insert(i, Piece::Arc {
            center: std::array::from_fn(|k| a[k] + r * side[k]),
            radius: r,
            a0: 0.0,
            a1: c.turn,
            u: side.map(|c| -c),
            v: t0,
        });
    }
    let mut out = Vec::new();
    for (i, (pc, [a, b])) in pieces.iter().zip(legs).enumerate() {
        out.extend(round.get(&i).filter(|_| i > 0).cloned());
        if !line(i) {
            out.push(pc.clone());
        } else if dist3(a, b) > 1e-9 * piece_length(pc) {
            out.push(Piece::Line { a, b });
        }
    }
    out.extend(round.remove(&0));
    Ok(out)
}
