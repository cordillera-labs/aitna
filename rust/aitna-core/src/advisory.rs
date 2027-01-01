//! A finding of the review, and the one rule that an export of a clip asks too.

use crate::ir::AssetIR;

/// One advisory. `parts` is the advisory's SUBJECT set, which is what the
/// differential grades; `msg` is prose for an author and is not graded.
#[derive(Clone, Debug, PartialEq)]
pub struct Advisory {
    pub code: String,
    pub parts: Vec<String>,
    pub msg: String,
}

impl Advisory {
    /// The stage that produced the finding. A code names a defect and its severity
    /// only (DECISIONS, "A diagnostic code names a DEFECT CLASS"): `W-DETACH` and
    /// `I-CARRY` come from the checker (`check`) and from this review (`review`).
    /// `E-DROP` reports a part that the build refused.
    pub fn stage(&self) -> &'static str {
        if self.code == "E-DROP" { "build" } else { "review" }
    }

    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "code": self.code, "stage": self.stage(), "parts": self.parts, "msg": self.msg,
        })
    }
}

/// The reference's object name for an IR part id — `render.build` flattens the
/// namespace separator (`realize_parts` in `aitna-cli` makes the same map).
pub(crate) fn obj_name(id: &str) -> String {
    id.replace("::", "__")
}

/// `W-RAIL-SCALE` — a pose scales a `travel` rail that bends by different factors, so the
/// carriage is right at the rest pose alone. The reference is
/// `render.py::rail_scale_advisories`. An export of a clip gives the same row.
pub fn rail_scale_advisories(ir: &AssetIR) -> Vec<Advisory> {
    ir.joints
        .iter()
        .filter(|j| j.rail_uneven)
        .map(|j| Advisory {
            code: "W-RAIL-SCALE".into(),
            parts: j.part.iter().map(|p| obj_name(p)).collect(),
            msg: format!(
                "joint '{}': an uneven scale stretches its rail, so what rides it has the right \
                 shape and place at the rest pose only. Keep the rail even: scale the shape by \
                 one factor, as in `|> scale(2)`. For an uneven size, scale the profile inside \
                 the shape, as in `sweep(disc(0.02) |> scale((1, 2, 1))) along rail`",
                j.id
            ),
        })
        .collect()
}
