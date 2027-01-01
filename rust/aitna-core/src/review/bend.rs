//! `I-BEND-LONG`: a solid that is longer than the path of its `bend`, so its ends go on straight.
//!
//! ```text
//! [lo, hi] = the X range of the box of the straight solid, with x = 0 at the middle of the path
//! I-BEND-LONG  ⟺  lo or hi is off the path by more than [`SLACK`] of its length
//! ```
//!
//! The form is right, and an author can want it: a chair bow has straight ends. The note says the
//! two lengths, because a solid that is a little too long looks like one that fits.

use crate::geo::{self, Geo};
use crate::ir::AssetIR;

use super::{obj_name, Advisory};

/// A solid of `length(path)` can be longer by the rounding.
const SLACK: f64 = 1e-6;

/// One row for each bend, with the parts that hold it.
pub(super) fn long(ir: &AssetIR) -> Vec<Advisory> {
    let mut rows: Vec<Advisory> = Vec::new();
    for part in &ir.parts {
        let Ok(root) = geo::decode(&part.geo) else { continue };
        let mut todo = vec![&root];
        while let Some(g) = todo.pop() {
            todo.extend(g.children());
            let Geo::Bend { child: Some(child), path, at, .. } = g else { continue };
            let length = crate::rail::length(path);
            let Some((lo, hi)) = crate::geom::geo_aabb(child) else { continue };
            let (before, after) = (-(lo[0] + at), hi[0] + at - length);
            if before.max(after) <= SLACK * length {
                continue;
            }
            let ends = [(before, "before the start"), (after, "after the end")]
                .into_iter()
                .filter(|(d, _)| *d > SLACK * length)
                .map(|(d, place)| format!("{} {place}", short(d)))
                .collect::<Vec<_>>()
                .join(" and ");
            let msg = format!(
                "the solid of this `bend` is {} long and its path is {}, so it goes on straight: {ends}. For a \
                 solid that ends with the path, make its X size `length(path)`",
                short(hi[0] - lo[0]),
                short(length),
            );
            let name = obj_name(&part.id);
            match rows.iter_mut().find(|r| r.msg == msg) {
                Some(row) if !row.parts.contains(&name) => row.parts.push(name),
                Some(_) => {}
                None => rows.push(Advisory { code: "I-BEND-LONG".into(), parts: vec![name], msg }),
            }
        }
    }
    rows
}

fn short(x: f64) -> f64 {
    format!("{x:.3e}").parse().unwrap_or(x)
}
