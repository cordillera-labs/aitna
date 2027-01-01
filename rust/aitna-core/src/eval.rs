//! The Geo expression evaluator — the semantic core of `compile_ir`, a port of
//! the value/geometry half of `aitna/bpy/evaluator.py`. It evaluates an Aitna
//! expression (against a shape's `let`/`part` bindings) to a value; the
//! geometry-valued results are typed [`geo::Geo`] trees identical to the ones
//! the reference evaluator builds (and `ir.py` serializes into the wire).
//!
//! Scope (this pass): the STATIC geometry subset — the primitive builtins, the
//! pipe transforms (move / bevel / extrude / …), boolean set ops, and scalar/
//! vector arithmetic, with `let`/`part` name resolution. This is the part that
//! turns `cube((1.2,1.2,0.4)) |> bevel(0.06)` into the right `Geo` tree; it is
//! validated against the goldens' part geo in `tests/ir_wire.rs`. The assembly-
//! graph harvest (part ordering / ownership / mounts → the `AssetIR` envelope),
//! joints, instancing, and charts are the remaining `compile_ir` layers.
//!
//! Geo trees carry NO source provenance on the wire (the reference `_prov` is a
//! plain attribute, never serialized), so this evaluator reproduces them
//! byte-for-byte — no modulo. Only available with the `serde` feature.

pub(crate) mod ease;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use serde_json::{json, Value};

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::chart;
use crate::curve;
use crate::geo::{line_pieces, Geo, Piece};
use crate::exactnum::{Exact, Num, NumVec};
use crate::fn_memo::{self, FnMemo, Frame, Locals};
use crate::tape::{self, Op};
use crate::mat4::{DirLaw, Mat4};
use crate::outline2::{self, Shape};
use crate::relief::{self, MarkGeom};
use crate::sweep_law;
use crate::signatures::{CornerForm, built_count, needs_error, call_parts, fn_args_error, lone_list_error, signature_error, strut_error, two_sizes, UserCall, LONE_LIST,
    word_error, connect_error, minus_error, INSET_SIZE, number_for_vector, rotate_axis_error, MIRROR_AXIS, WITH_STRUT,
};
use crate::vocab;

/// One `emboss`/`engrave` graft: wrap the owner part's geo in `Op(op, host, mesh)`
/// (`_apply_single_relief`). `op` is `"union"` (emboss) or `"diff"` (engrave).
#[derive(Clone, Debug)]
pub struct ReliefWrap {
    pub owner: String,
    pub op: String,
    pub mesh: Geo,
}

/// `_placed_marks`: `(chart, mark, sticker)` for each anchor of `mark` on the face `ch`. A face
/// with a flat development holds all of them in one chart. On a cone or a sphere each anchor has
/// its own, and the place of the shape about its anchor is in metres there.
pub fn placed_marks(
    ch: &chart::Chart,
    mark: &Mark,
    name: &str,
    relief: bool,
) -> Result<Vec<(Option<chart::Sticker>, MarkGeom)>, String> {
    if ch.metric {
        return Ok(mark.instances(ch).iter().map(|m| (None, m.geom())).collect());
    }
    let mut out = Vec::new();
    let who = if name == "?" { "a mark".into() } else { format!("the mark '{name}'") };
    for (i, (u, v)) in mark.positions().into_iter().enumerate() {
        let st = chart::Sticker::new(ch, u, v).ok_or_else(|| relief::no_mark_here(ch))?;
        let m = mark.at_anchor(i).instances(&st.chart()).swap_remove(0).geom();
        let fp = relief::relief_footprint(&st.chart(), &m, 0.0, "emboss");
        let pts: Vec<relief::P2> = relief::loops_on_sticker(&fp, &st).into_iter().flatten().collect();
        let far = pts.iter().map(|p| crate::vecnorm::hypot2(p.0, p.1)).fold(0.0, f64::max);
        if st.is_tube() {
            if !pts.iter().all(|p| st.fits(p.0, p.1, 1.0)) {
                return Err(format!(
                    "E-CAP: {who} goes more than half way round this tube and would meet \
                     itself, or the rail has a corner below it. Half of the way round is {:.3} m. \
                     Make the mark smaller, or move its anchor (§3.9)",
                    st.reach
                ));
            }
        } else if far > 0.999 * st.reach {
            return Err(format!(
                "E-CAP: {who} reaches {far:.3} m from its anchor and would meet itself on \
                 this face, where at most {:.3} m fits. Make it smaller, or lay a row of marks \
                 around the body (§3.9)",
                st.reach
            ));
        }
        if relief && !pts.iter().all(|p| st.holds(p.0, p.1)) {
            return Err(format!(
                "E-CAP: {who} goes past the edge of its face, and a relief has no \
                 surface there. Move its anchor, or make it smaller (§3.9)"
            ));
        }
        out.push((Some(st), m));
    }
    Ok(out)
}

/// A resolved relief record used across the §3.9 pass (`_resolve_relief` output):
/// the mark's chart/profile/footprint + host + accumulated source spans.
struct GroupRec {
    name: String,
    kind: String,
    owner: String,
    ch: crate::chart::Chart,
    mg: MarkGeom,
    depth: f64,
    fp: relief::Footprint,
    /// `mark.host` — the surface value (`same_host` group-frame test).
    host: Geo,
    /// accumulated `_span_of` source spans (`[l,c,el,ec]`).
    spans: Vec<Value>,
}

/// `_mark_poly_2d`: a mark's footprint outline about (cx, cy) — a disc's realized 48-gon, a
/// quad's four corners, or the loops of a region. The turn of the mark in its chart
/// turns the outline. In a cross-selector FLAT group (`frame = Some((fp, tu0,
/// tv0))`) the mark's OWN tangent axes project into the group frame.
fn mark_poly_2d(
    mk: &MarkGeom,
    cx: f64,
    cy: f64,
    frame: Option<(&relief::Footprint, [f64; 3], [f64; 3])>,
) -> relief::Loops {
    use std::f64::consts::TAU;
    if mk.kind == "disc" {
        let r = mk.r;
        let at = |i: usize| {
            let a = TAU * (i as f64) / 48.0;
            (cx + r * libm::cos(a), cy + r * libm::sin(a))
        };
        return vec![(0..48).map(at).collect()];
    }
    let (ax, ay) = match frame {
        None => {
            let (cs, sn) = mk.turn;
            ((cs, sn), (-sn, cs))
        }
        Some((f, tu0, tv0)) => {
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            ((dot(f.tu, tu0), dot(f.tu, tv0)), (dot(f.tv, tu0), dot(f.tv, tv0)))
        }
    };
    if let Some(g) = &mk.region {
        let to = |&(x, y): &(f64, f64)| (cx + x * ax.0 + y * ay.0, cy + x * ax.1 + y * ay.1);
        return g.coarse.iter().map(|c| c.iter().map(to).collect()).collect();
    }
    let (hw, hh) = (0.5 * mk.w, 0.5 * mk.h);
    if frame.is_none() && mk.turn.1 == 0.0 && mk.turn.0.abs() == 1.0 {
        return vec![vec![
            (cx - hw, cy - hh),
            (cx + hw, cy - hh),
            (cx + hw, cy + hh),
            (cx - hw, cy + hh),
        ]];
    }
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let to = |(sx, sy): (f64, f64)| {
        (cx + sx * hw * ax.0 + sy * hh * ay.0, cy + sx * hw * ax.1 + sy * hh * ay.1)
    };
    vec![corners.into_iter().map(to).collect()]
}

/// The `_maybe_distributed_mark` refusals for a mark body that carries its OWN
/// `on <face>`/`@ (u,v)`. The reference raises TWO subtly different strings — the
/// index-0 probe says "in S's chart", the per-index loop does not — so both are
/// reproduced verbatim rather than folded into one.
const NESTED_MARK_PROBE: &str =
    "a mark inside a `<layout> on S of {…}` distribution must NOT carry its own \
     `on <face>`/`@ (u,v)` — the layout hosts it in S's chart (§3.9)";
const NESTED_MARK_IDX: &str =
    "a mark inside a `<layout> on S of {…}` distribution must NOT carry its own \
     `on <face>`/`@ (u,v)` — the layout hosts it (§3.9)";

/// One anchor's shape and its place, `(kind, params, at)` of the reference's
/// `_as_mark_profile`. Two shapes are the same by float equality, so `-0.0 == 0.0` holds.
pub type MarkProfile = (Shape, [f64; 3]);

/// A charted mark (`<shape> on <face> [@ (u%,v%)]`, §3.9) — a flat shape embedded in a
/// host face's chart. Not a Geo node: `emboss`/`engrave` consume it (`Val::Mark`).
/// Mirrors the reference `ChartedMark` (the byte-exact-relevant fields).
///
/// A mark may DISTRIBUTE over its host chart — `<grid|linear|ring|radial> … on S
/// of { <shape> }` (§3.9, §4) lays several chart anchors and ONE mark
/// instantiates at each. `anchors`/`variants`/`thetas` carry that distribution;
/// every consumer iterates [`Mark::instances`] rather than reading `u`/`v`/`theta`
/// directly, so the single-anchor and distributed spellings share one code path.
#[derive(Clone, Debug)]
pub struct Mark {
    pub shape: Shape,
    /// `(dx, dy, turn)`: where the shape lies about its anchor, in metres of the chart.
    pub at: [f64; 3],
    /// The evaluated host surface value (charted by `surface_chart`).
    pub host: Box<Geo>,
    pub u: f64,
    pub v: f64,
    /// Chart anchors of a distribution, in LAYOUT order (= `coords` order).
    /// `None` (and, matching Python truthiness, an empty vec) ⇒ the single `(u,v)`.
    pub anchors: Option<Vec<(f64, f64)>>,
    /// Per-anchor profile, parallel to `anchors` — only present when the
    /// distribution is NOT uniform. `None` ⇒ every anchor reuses `(shape, at)`.
    pub variants: Option<Vec<MarkProfile>>,
    /// Per-anchor in-plane orientation θ (radians) from a `ring` layout, parallel
    /// to `anchors`. `None` ⇒ each copy stands upright ([`crate::relief::upright`]).
    pub thetas: Option<Vec<f64>>,
    /// The turn `(cos, sin)` of an instance from the axes of the chart (set by `instances`).
    pub turn: (f64, f64),
}

impl Mark {
    pub fn positions(&self) -> Vec<(f64, f64)> {
        self.anchors.clone().unwrap_or_else(|| vec![(self.u, self.v)])
    }

    /// `ChartedMark.instances` (`evaluator.py:60`): one fully-resolved
    /// single-anchor mark per position — `(kind, params, u, v, θ)` all pinned.
    /// A UNIFORM distribution reuses `(kind, params)`; a varying one reads its
    /// per-anchor `variants`. An empty list of these two behaves as `None`. The turn of the copy — that of its layout,
    /// or the one that stands it upright — turns the whole shape, so it turns `at` too.
    pub fn instances(&self, ch: &crate::chart::Chart) -> Vec<Mark> {
        let pos = self.positions();
        let variants = self.variants.as_ref().filter(|v| !v.is_empty());
        let thetas = self.thetas.as_ref().filter(|t| !t.is_empty());
        pos.into_iter()
            .enumerate()
            .map(|(i, (u, v))| {
                let mut m = self.clone();
                if let Some(vs) = variants {
                    (m.shape, m.at) = vs[i].clone();
                }
                m.u = u;
                m.v = v;
                let (_, n, tu, tv) = ch.sample(u, v);
                let of = |a: f64| (libm::cos(a), libm::sin(a));
                let th = thetas.map(|ts| ts[i]);
                m.turn = th.map_or_else(|| crate::relief::upright(n, tu, tv), of);
                if m.at != [0.0; 3] {
                    let (cs, sn) = m.turn;
                    let guard = |e: f64| if e.abs() > 1e-9 { e } else { 1e-9 };
                    let [dx, dy, turn] = std::mem::take(&mut m.at);
                    m.u = u + (dx * cs - dy * sn) / guard(ch.e_u);
                    m.v = v + (dx * sn + dy * cs) / guard(ch.e_v);
                    let (ca, sa) = of(turn);
                    m.turn = match th {
                        Some(th) => of(th + turn),
                        None => (cs * ca - sn * sa, sn * ca + cs * sa),
                    };
                }
                m.anchors = None;
                m.variants = None;
                m.thetas = None;
                m
            })
            .collect()
    }

    /// The mark of the anchor `i` alone, at the corner `(0, 0)` of a chart of its own.
    pub fn at_anchor(&self, i: usize) -> Mark {
        let one = |k: Option<&Vec<f64>>| k.filter(|t| !t.is_empty()).map(|t| vec![t[i]]);
        let vary = self.variants.as_ref().filter(|t| !t.is_empty()).map(|t| vec![t[i].clone()]);
        let mut m = self.clone();
        (m.u, m.v, m.anchors) = (0.0, 0.0, None);
        (m.variants, m.thetas) = (vary, one(self.thetas.as_ref()));
        m
    }

    /// The mark's `MarkGeom` — the profile fields the relief/decal footprint math
    /// reads. Call on an INSTANCE (`instances()`), never on a distribution head.
    pub fn geom(&self) -> crate::relief::MarkGeom {
        let (kind, w, h, r) = match &self.shape {
            Shape::Disc { r } => ("disc", 2.0 * r, 2.0 * r, *r),
            Shape::Quad { w, h } => ("quad", *w, *h, 0.0),
            Shape::Region(g) => ("region", 2.0 * g.hw, 2.0 * g.hh, 0.0),
        };
        crate::relief::MarkGeom {
            kind: kind.into(),
            w,
            h,
            r,
            region: match &self.shape {
                Shape::Region(g) => Some(g.clone()),
                _ => None,
            },
            u: self.u,
            v: self.v,
            turn: self.turn,
        }
    }
}

/// An evaluated value.
#[derive(Clone, Debug)]
pub enum Val {
    /// A scalar: an exact value with its lowering, or an INEXACT f64
    /// (`exactnum::Num`; `W-ZFIGHT` Part 2). It dereferences to its f64.
    Num(Num),
    /// A tuple/vector of scalars (`(a, b, c)`); it dereferences to the f64
    /// lowerings of its components.
    Vec(NumVec),
    Str(String),
    Geo(Box<Geo>),
    /// A charted mark (`<shape> on <face>`, §3.9) — the value `emboss`/
    /// `engrave` consume. Carries no free-standing geometry.
    Mark(Box<Mark>),
    /// A seated Frame `("frame", origin, normal, up, right)` — a point of
    /// attachment plus an orthonormal basis (a `surf @ (u,v)` seat). `move(frame)`
    /// reads its ORIGIN (`_v3`); orientation rides through `align`/`attach` (later).
    Frame {
        origin: [f64; 3],
        normal: [f64; 3],
        up: [f64; 3],
        right: [f64; 3],
        /// The EXACT `[origin, normal, up, right]` when the frame is exact
        /// (ruling Q15, `evaluator.py::XFrame`); the four arrays above are its
        /// lowering. A transform of the frame drops it.
        x: Option<Rc<[[Exact; 3]; 4]>>,
    },
    /// A `G.FrameSet` (`_frames_for`): the per-copy placement frames a stamping
    /// combinator lays down, carried as each frame's composed `Frame.mat()`
    /// (`translate(pos) @ rot`). A bare `ring`/`radial`/`linear`/`grid` call (no
    /// `of` block) evaluates to one, which is exactly what `place`'s operand
    /// consumes — so `place (ring …)` and `place <let-bound name>` are the SAME
    /// path, as in the reference.
    FrameSet(Vec<Mat4>),
    /// A rotation line `("axis", origin, dir)` (`_call_axis`, evaluator.py:1129):
    /// `origin` is a POINT on the line (a `segment` argument's MIDPOINT; the
    /// world origin otherwise), `dir` a (not necessarily unit) direction. This is
    /// the anchor-declaration `axis(...)` builtin, widened to a general Val so an
    /// INLINE `by:(axis(...))` (no named `anchor`) reaches `source_handle` the
    /// same way a named `axis` anchor does (`compile::eval_anchor`'s `"axis"`
    /// arm) — see RESEARCH.md, the by:-inline-axis kernel-divergence entry.
    Axis { origin: [f64; 3], dir: [f64; 3] },
    /// The name of a list `[a, b]` that a block binds. A list has no value here: a site
    /// that takes one reads its items through [`Env::follow`] (AF-25).
    List,
}

impl Val {
    /// What this value is, in the author's words, for a message.
    pub(crate) fn noun(&self) -> &'static str {
        match self {
            Val::Num(_) => "a number",
            Val::Vec(v) if v.len() == 2 => "a pair of numbers",
            Val::Vec(_) => "a vector",
            Val::Str(_) => "a text",
            Val::Mark(_) => "a mark on a surface",
            Val::Frame { .. } => "a Frame",
            Val::FrameSet(_) => "a FrameSet",
            Val::Axis { .. } => "an Axis",
            Val::List => "a list",
            Val::Geo(g) => match &**g {
                Geo::Path { .. } | Geo::Edges { .. } => "a Path",
                Geo::MaterialDef { .. } => "a Material",
                Geo::TextureDef { .. } | Geo::TexOp { .. } => "a Texture",
                Geo::Group { .. } => "a Group",
                g if is_surface_value(g) || crate::loft::is_region(g) => "a Surface",
                _ => "a Solid",
            },
        }
    }

    /// Coerce to a scalar (reference `float(val)`; a 1-vector is not a scalar).
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    fn as_f64(&self) -> Result<f64, String> {
        match self {
            Val::Num(n) => Ok(n.f()),
            _ => Err(format!("expected a number, got {}", self.noun())),
        }
    }
    /// An axis value where a vector is needed: its direction (`f.normal * 0.1`, `f.up.z`).
    /// Another value stays as it is (`evaluator.py::_direction`).
    fn direction(self) -> Val {
        match self {
            Val::Axis { dir, .. } => Val::Vec(NumVec::from(dir.to_vec())),
            v => v,
        }
    }
    /// [`Val::as_f64`] for a number of a material, whose record keeps the mark
    /// ([`crate::link`]).
    fn out(&self) -> Result<f64, String> {
        self.as_num().map(|n| tape::out(&n))
    }
    /// [`Val::v3`] for a colour of a material, as [`Val::out`].
    fn colour_out(&self) -> Result<Value, String> {
        // one number is a grey colour
        if let Val::Num(n) = self {
            let grey = tape::out(n);
            return Ok(json!([grey, grey, grey]));
        }
        if matches!(self, Val::Vec(t) if t.count() == 3) {
            let [r, g, b] = self.v3x()?;
            return Ok(json!([tape::out(&r), tape::out(&g), tape::out(&b)]));
        }
        Ok(vec_json(self.v3()?))
    }
    /// Coerce to a value-layer scalar, exact when it is exact.
    pub(crate) fn as_num(&self) -> Result<Num, String> {
        match self {
            Val::Num(n) => Ok(n.clone()),
            _ => Err(format!("expected a number, got {}", self.noun())),
        }
    }
    /// `_v3` (STRICT — ratified DECISIONS.md 2026-07-29, "strict vector arity"):
    /// one number has no direction, so it is E-SORT; a Frame (used where a POINT is wanted, e.g.
    /// `move(seat)`) yields its origin; a tuple must be EXACTLY 3 components —
    /// any other arity is a loud error, never silently padded/truncated. The
    /// message matches `evaluator.py::_v3`'s word-for-word (the fuzz_sem/
    /// same_source_equiv harnesses compare surfaces). The instrumented 281-asset
    /// corpus sweep grounding this decision found exactly TWO call sites that
    /// legitimately see a non-3-arity tuple (both a documented 2-tuple arity):
    /// `chart_anchor`'s charted `at:` and `grid_gap`'s bare-grid `gap:` — both
    /// pad LOCALLY instead of delegating here.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub(crate) fn v3(&self) -> Result<[f64; 3], String> {
        match self {
            Val::Num(_) => Err(format!("E-SORT: {}", number_for_vector(""))),
            Val::Vec(t) if t.len() == 3 => Ok([t[0], t[1], t[2]]),
            Val::Vec(t) => Err(format!("a vector has exactly 3 components — got {}", t.len())),
            Val::Frame { origin, .. } => Ok(*origin),
            Val::Axis { dir, .. } => Ok(*dir),
            _ => Err(format!("expected a vector, got {}", self.noun())),
        }
    }
    /// [`Val::v3`] where one number is each component: the `at:` of a layout on a face
    /// (`evaluator.py::_uniform3`).
    pub(crate) fn uniform3(&self) -> Result<[f64; 3], String> {
        match self {
            Val::Num(n) => Ok([n.f(); 3]),
            v => v.v3(),
        }
    }
    /// `_v3x` (`evaluator.py`): [`Val::v3`] with each EXACT component kept
    /// exact — the vector coercion of the sites whose values stay exact in the
    /// first scope of `W-ZFIGHT` Part 2 (a transform's parameters, a prim's
    /// size, a layout's offset).
    pub(crate) fn v3x(&self) -> Result<[Num; 3], String> {
        match self {
            Val::Vec(t) if t.count() == 3 => Ok([t.num(0), t.num(1), t.num(2)]),
            Val::Frame { x: Some(x), .. } => Ok(crate::exactnum::nums3(&x[0])),
            _ => {
                let [x, y, z] = self.v3()?;
                Ok([Num::from(x), Num::from(y), Num::from(z)])
            }
        }
    }
    /// Coerce to a geometry tree (errors on a non-geo value).
    pub fn geo(self) -> Result<Geo, String> {
        match self {
            Val::Geo(g) => Ok(*g),
            other => Err(format!("expected geometry, got {}", other.noun())),
        }
    }
}

fn vec_json(v: [f64; 3]) -> Value {
    json!([v[0], v[1], v[2]])
}

// ---------------------------------------------------------------------------
//  Material identity — the `mid` token
// ---------------------------------------------------------------------------
// A backend gives ONE material, and therefore ONE GLB slot name, to a set of
// finishes. The reference used to partition the finishes by `id(mdef)` — Python
// OBJECT identity — which no other backend can observe. `mid` replaces that:
// the evaluator mints one token per `MaterialDef` it BUILDS, the token rides the
// IR wire, and every backend partitions on it.
//
// The token is `"<line>:<col>:<end_line>:<end_col>#<k>"` — the source span of the
// expression that minted the material, then an ORDINAL counting the earlier
// mints from that same span in this compile. The span says WHICH `material(…)`
// expression the value came from, so the token stays readable in a wire diff.
// The ordinal separates repeated evaluations of one expression: a
// `linear(count: n) of { i: index -> … }` body evaluates n times and mints n
// materials, while a `mirror(axis: y) of { … }` body evaluates ONCE and its one
// material rides every copy.
//
// A backend must treat the token as OPAQUE and compare it only for equality.
// See `spec/aitna_asset_ir.md` § "Material identity".
/// One mint-table key: the copy scope, then the span `(line, col, end_line,
/// end_col)` of the `material(…)` expression.
type MidKey = (String, i64, i64, i64, i64);

thread_local! {
    static MID_MINT: std::cell::RefCell<HashMap<MidKey, u32>> =
        std::cell::RefCell::new(HashMap::new());
    /// The source text a `material(…)` span is measured against — pushed by the
    /// compile driver around the evaluation of one shape body, so an IMPORTED
    /// shape's material takes line/col in ITS OWN file (the reference reads the
    /// span off that file's AST).
    static MID_SRC: std::cell::RefCell<Vec<std::rc::Rc<str>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The COPY SCOPE stack — see [`MidScope::enter_copy`].
    static MID_KEY: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// How many `mid` scopes are open. `1` inside the OUTERMOST compile, more inside
/// a sub-shape's, so a pass that must run once per asset can gate on it.
pub fn mid_depth() -> usize {
    MID_DEPTH.with(|d| d.get())
}

/// Is `src` the text of the file that the outermost open compile reads?
pub(crate) fn in_entry_file(src: &str) -> bool {
    MID_SRC.with(|s| s.borrow().first().is_none_or(|first| std::ptr::eq(&**first, src) || **first == *src))
}

/// Drop the mint table. The top-level compile entry calls this, so the same
/// program compiled twice mints the same tokens.
pub fn reset_material_ids() {
    MID_MINT.with(|m| m.borrow_mut().clear());
}

thread_local! {
    /// How many `mid` scopes are open — see [`MidScope`].
    static MID_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One compile's `mid` scope. [`MidScope::enter`] names the source text the spans
/// are measured against; the guard pops it on drop. The OUTERMOST scope owns the
/// mint table and drops it on entry, so the same program compiled twice mints the
/// same tokens; a nested scope (a sub-shape, an imported shape) mints into the
/// same compile. The field records whether this scope also pushed a copy-scope
/// key.
pub struct MidScope {
    keyed: bool,
}

impl MidScope {
    /// How many scopes are open: 0 outside a compile.
    pub(crate) fn depth() -> usize {
        MID_DEPTH.with(|d| d.get())
    }

    /// Push `src` as the current `mid` source and take the scope.
    pub fn enter(src: &str) -> MidScope {
        Self::push(src, None)
    }

    /// Push `src` AND a COPY SCOPE `key`.
    ///
    /// The reference evaluates a shape body once per EVALUATION and shares the
    /// resulting `MaterialDef` objects with every copy that evaluation feeds. An
    /// index-free copy block — `mirror(axis: y) of { bracket(…) }` — evaluates its
    /// body ONCE, so its copies all carry the one material. An INDEXED body —
    /// `linear(count: n) of { i: index -> marker(…) }` — evaluates per copy and
    /// mints a material each. This port re-enters the sub-shape per copy either
    /// way, so the caller names the scope: one key for a shared block, one key
    /// PER COPY for an indexed one. Nested blocks stack, so a sub-sub-shape's
    /// material is keyed by its whole copy path.
    pub fn enter_copy(src: &str, key: &str) -> MidScope {
        Self::push(src, Some(key))
    }

    fn push(src: &str, key: Option<&str>) -> MidScope {
        if MID_DEPTH.with(|d| d.get()) == 0 {
            reset_material_ids();
        }
        MID_DEPTH.with(|d| d.set(d.get() + 1));
        MID_SRC.with(|s| s.borrow_mut().push(crate::source_text::shared(src)));
        if let Some(k) = key {
            let scope = MID_KEY.with(|s| {
                let mut s = s.borrow_mut();
                s.push(k.to_string());
                s.concat()
            });
            // Re-entering a scope REWINDS its ordinals. A shared copy block gives
            // every copy the same key, and this port re-evaluates the body per
            // copy; the rewind makes copy 1 mint the tokens copy 0 minted, which
            // is what the reference's ONE evaluation does. Ordinals under a
            // different scope are untouched, so nothing collides.
            MID_MINT.with(|m| m.borrow_mut().retain(|(sc, ..), _| !sc.starts_with(&scope)));
        }
        MidScope { keyed: key.is_some() }
    }
}

impl Drop for MidScope {
    fn drop(&mut self) {
        MID_SRC.with(|s| {
            s.borrow_mut().pop();
        });
        if self.keyed {
            MID_KEY.with(|s| {
                s.borrow_mut().pop();
            });
        }
        MID_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// The next `mid` for a `MaterialDef` minted by the expression at `span`.
pub fn mint_material_id(span: crate::token::Span) -> Value {
    let (l, c, el, ec) = MID_SRC.with(|s| match s.borrow().last() {
        Some(src) => {
            let (l, c) = crate::compile::byte_to_linecol(src, span.start);
            let (el, ec) = crate::compile::byte_to_linecol(src, span.end);
            (l, c, el, ec)
        }
        None => (0, 0, 0, 0),
    });
    let scope = MID_KEY.with(|s| s.borrow().concat());
    let k = MID_MINT.with(|m| {
        let mut m = m.borrow_mut();
        let e = m.entry((scope.clone(), l, c, el, ec)).or_insert(0);
        let k = *e;
        *e += 1;
        k
    });
    json!(format!("{scope}{l}:{c}:{el}:{ec}#{k}"))
}

/// `v` as the value of the `let` or the `fn` `name`: a NEW material takes the
/// name as its `label`.
///
/// The OUTERMOST name wins, so a block and a `fn` label a material again. A `let` of a file or
/// of a shape is the last one (`last`): `let b = a` is a second name of one material, which
/// keeps the label `a` (`evaluator.py::_called`).
pub(crate) fn called(mut v: Val, name: &str, last: bool) -> Val {
    if let Val::Geo(g) = &mut v {
        if let Geo::MaterialDef { label, held: held @ false, .. } = &mut **g {
            *label = json!(crate::vocab::plain(name));
            *held = last;
        }
    }
    v
}

/// A user `fn` declaration — the reference's `FnVal` (`evaluator.py:92`), which
/// pairs the AST with the **defining** `Env` (a closure). The port keeps ONE flat
/// `Env` per shape, so the closure environment is recorded as a flag instead: a
/// file-level fn resolves names against the FILE scope, never the calling shape's
/// body (`call_fn`, `evaluator.py:608–612` — "an imported fn resolves its own
/// module's siblings, not the caller's"). `Rc` so `maybe_fn` hands back a cheap
/// owned handle that outlives the `&self` borrow.
pub(crate) struct FnDecl {
    pub(crate) params: Vec<(String, Option<String>)>,
    pub(crate) body: Expr,
    /// declared at file level ⇒ its defining scope is the file scope.
    pub(crate) file: bool,
    /// The identity of a shape-level or file-level declaration inside its
    /// environment. `None` for a block-local one: each evaluation of the block
    /// makes a new declaration.
    pub(crate) id: Option<usize>,
}

/// The `fn` declarations of one file. Each instance of a shape makes an environment with
/// such a table, and most of the `fn`s of a file are not called there. So the table holds
/// the statements, and it copies a body at the first call alone (AF-467).
#[derive(Default)]
struct FileFns<'a>(HashMap<&'a str, FileFn<'a>>);

struct FileFn<'a> {
    params: &'a [(String, Option<String>)],
    body: &'a Expr,
    id: usize,
    decl: std::cell::OnceCell<Rc<FnDecl>>,
}

impl FileFns<'_> {
    fn get(&self, name: &str) -> Option<Rc<FnDecl>> {
        let f = self.0.get(name)?;
        let decl = f.decl.get_or_init(|| {
            Rc::new(FnDecl { params: f.params.to_vec(), body: f.body.clone(), file: true, id: Some(f.id) })
        });
        Some(decl.clone())
    }
}

impl FnDecl {
    /// Does a parameter take the name of a built-in head? The call then reads the
    /// SYNTAX of the argument (E-SHADOW-HEAD).
    pub(crate) fn has_head_param(&self) -> bool {
        self.params.iter().any(|(p, _)| fn_memo::is_head(p))
    }
}

/// The runtime half of the `axis(…)` argument rule; `sem.rs` holds the static
/// half. The Python twin is `evaluator.py::AXIS_ARG_MSG`.
pub(crate) const AXIS_ARG_MSG: &str =
    "axis(…) needs a straight line — a `segment(a, b)` or a direction `(x, y, z)`";

/// `evaluator.py::STRUT_ARG_MSG`.
const PART_OF_PATH: &str = "E-CAP: `@ lo..hi` takes a part of a Path. For a part of a tube cut its rail: \
                            `sweep(p) along (rail @ 0.3..0.7)`";

/// The limits of `path @ lo..hi`, or the refusal of a range that does not go up inside 0..1.
fn in_order([lo, hi]: [f64; 2]) -> Result<[f64; 2], String> {
    if 0.0 <= lo && lo < hi && hi <= 1.0 {
        return Ok([lo, hi]);
    }
    Err(format!("E-ARG: `@ {lo}..{hi}` of a path: the range goes up, inside 0..1"))
}

/// `∂ region`: the outline of a flat region, a closed Path of its own.
fn rim_of_region(region: &Geo) -> Result<Val, String> {
    let (pieces, mat) = match chart::geo_path_pieces(region) {
        Some(got) => got,
        None => crate::loft::section(region).map_err(crate::loft::no_rim)?,
    };
    let pieces = curve::transform_pieces(&pieces, &mat);
    let pts = curve::sample_pieces(&pieces).iter().map(|p| p.to_vec()).collect();
    Ok(Val::Geo(Box::new(Geo::Path { pts, pieces, seg: None })))
}

/// `path @ lo..hi`, a Path of its own (op-sem §3.7.1, "A part of a path").
fn part_of_path(base: &Geo, [lo, hi]: [f64; 2]) -> Result<Val, String> {
    let mut inner = base;
    while let Geo::Xf { child: Some(c), .. } = inner {
        inner = c;
    }
    let got = if matches!(inner, Geo::Sweep { .. }) { None } else { chart::geo_path_pieces(base) };
    if got.is_none() {
        return Err(PART_OF_PATH.into());
    }
    if [lo, hi] == [0.0, 1.0] {
        return Ok(Val::Geo(Box::new(base.clone())));
    }
    let pieces = curve::sub_pieces(got, lo, hi).ok_or(PART_OF_PATH)?;
    let pts = curve::sample_pieces(&pieces).iter().map(|p| p.to_vec()).collect();
    // a part of a segment is a segment
    let seg = matches!(base, Geo::Path { seg: Some(_), .. }).then(|| std::rc::Rc::new(crate::geo::SegEnds(None)));
    Ok(Val::Geo(Box::new(Geo::Path { pts, pieces, seg })))
}

/// Is `err` the refusal of an argument that a site cannot read? The reference raises
/// each of these with the same text, so the compile drops the part and records a skip
/// row, as the reference does.
pub fn is_argument_refusal(err: &str) -> bool {
    err.contains(crate::vocab::TOO_NESTED)
        || err.contains(crate::vocab::TOO_LARGE)
        || err.contains("`strut` takes the word ")
        || err.contains(WITH_STRUT)
        || err == AXIS_ARG_MSG
        || err.contains("(…) needs a plane — ")
        || err.contains(": `on` needs a face selector, ")
}

pub use crate::depth::set_stack_budget;
pub(crate) use crate::depth::{nested, stack_level};

/// The scope that an expression is written in: what its names resolve in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Scope {
    /// The shape body (or the file scope that is evaluating now) and the first
    /// `n` local frames.
    Locals(usize),
    /// The top level of the file, from inside a shape body.
    File,
    /// The top level of an imported file ([`crate::modules::Module::id`]).
    Module(usize),
}

/// An expression that [`Env::follow`] reached: one of the AST, or the kept `let`
/// of a block.
pub(crate) enum Written<'e> {
    Ast(&'e Expr),
    Block(Rc<Expr>),
}

impl std::ops::Deref for Written<'_> {
    type Target = Expr;
    fn deref(&self) -> &Expr {
        match self {
            Written::Ast(e) => e,
            Written::Block(e) => e,
        }
    }
}

/// A shape's evaluation environment: `let`/`part` bindings, `param` declarations
/// (resolved to their compile-time binding or default), and a stack of local
/// scopes, with on-demand resolution and memoization (mirrors `Env`).
pub struct Env<'a> {
    defs: HashMap<&'a str, &'a Expr>,
    /// The shape body statements, in source order — scanned by `find_cut_host`
    /// (`faces from <halfspace>`) for the `solid ∩|∖ cutter` a halfspace feeds.
    body: &'a [Stmt],
    /// param name → its declared default expression (None = no default → 0).
    params: HashMap<&'a str, Option<&'a Expr>>,
    /// compile-time param binding (empty = every param takes its default).
    binding: HashMap<String, Num>,
    cache: HashMap<String, Val>,
    resolving: Vec<String>,
    locals: Locals,
    /// Non-fatal evaluation notes raised from the VALUE side (today: `W-LAYOUT`
    /// overflow from a charted stamp, `_layout_overflow`). The harvest path
    /// supplies its own `&mut Vec<String>`; a raw-geo stamp has no such caller,
    /// so it drains here and `compile_static` folds it into the asset's skips.
    skips: Vec<String>,
    /// User `fn` declarations reachable from the SHAPE scope, innermost scope last
    /// (index 0 = the shape body; a block body pushes one, `_ev_Block`). Swapped
    /// out for the duration of a FILE-level fn body, which sees only `file_fns` —
    /// the reference's separate file `Env` object.
    fn_scopes: Vec<HashMap<String, Rc<FnDecl>>>,
    /// Top-level `fn` declarations — the file scope's own (`_file_scope`,
    /// `evaluator.py:3383`), reached by `_maybe_fn`'s `outer` fallthrough.
    fn_file: FileFns<'a>,
    /// Top-level `let`/`def` bindings kept UNMERGED (they are ALSO folded into
    /// `defs` with body priority). A file-level fn body must read the FILE
    /// binding even when the calling shape shadows the name.
    defs_file: HashMap<String, &'a Expr>,
    /// The file scope's own memo table (the reference file `Env.cache`), kept
    /// apart from `cache` for exactly the same shadowing reason.
    cache_file: HashMap<String, Val>,
    /// `> 0` while a FILE-level fn body is evaluating: `lookup` then sees only the
    /// call frame, the file scope's defs, and the built-in constants — no shape
    /// param, `let`, or local.
    file_depth: usize,
    /// `Env._relief_footprints` (`evaluator.py:3870`): the §3.9 additive height
    /// field. EMPTY until `eval_reliefs` has run, which is why part-expression
    /// evaluation charts the ORIGINAL analytic host; every chart sample taken
    /// AFTER the relief pass (an attach `to:` target, a joint anchor) lands on
    /// the RELIEVED surface through `relieved`. Append order is wire-visible — the
    /// height fold is naive, not compensated — so this list is grown group by
    /// group exactly as the reference's `fps += [m["fp"] for m in members]`.
    relief_footprints: Vec<relief::Footprint>,
    /// The DERIVED bindings of this shape body — `let` / `anchor` / `surface`,
    /// never `part`. Only these are eligible for the phase-boundary invalidation
    /// ([`Env::invalidate_moved_memos`]): a part memo IS the bake's own output.
    derived: HashSet<String>,
    /// Memo dependency record: name → the set of this scope's def names its
    /// evaluation touched, transitively ([`Env::note_dep`] /
    /// [`Env::invalidate_moved_memos`]).
    deps: HashMap<String, HashSet<String>>,
    /// One entry per resolution in flight; [`Env::note_dep`] writes into all of
    /// them. Empty except inside `resolve_def`, so a shape with no derived
    /// binding pays nothing.
    dep_stack: Vec<HashSet<String>>,
    /// `instance name → its port record` — the value-level `rig.anchors` a
    /// `<inst>.<port>` field read resolves in (`_ev_FieldAcc`,
    /// `evaluator.py:266`). The reference carries the record ON the instance
    /// value, so a plain `env.eval` reaches it; this port carries a harvested
    /// instance structurally, so `compile_static` publishes the record here as
    /// each boundary is harvested and re-publishes it after the attach bake
    /// poses it.
    inst_ports: HashMap<String, crate::compile::PortRec>,
    /// `import alias → the imported module's FILE scope`. An imported `fn` runs in
    /// ITS OWN module's scope, never the importer's (`_lookup_import_fn` +
    /// `Env(module_nodes)`, `evaluator.py`), so the whole file-scope triple —
    /// declarations, bindings, memo — is swapped for the duration of the call.
    mod_scopes: HashMap<String, ModScope<'a>>,
    /// `part → seat host` (`relations::seat_host_map`), resolved once on first
    /// use and only while an instance-record collector is open — the default
    /// path never pays for it. [`Env::part_seat_host`] reads it.
    seat_hosts: Option<HashMap<String, String>>,
    /// The top-level statements of the file this environment evaluates, set by
    /// [`Env::add_file_lets`]; the shape body stands in when none is set.
    file_program: Option<&'a [Stmt]>,
    /// The decode elaboration (`texdecode`) of the file whose code is evaluating
    /// now, built on first use. A call into an imported module's `fn` swaps it for
    /// that module's. Decode is a property of one file's own uses, so no imports
    /// are needed to compute it.
    tex_cur: Option<Rc<crate::texdecode::Elab>>,
    /// The value of each numeric literal TEXT this environment has evaluated:
    /// plain, under `°`, and under `◌` (the slots of [`LitUnit`]). The value of a
    /// literal depends on its text alone, so an entry never goes stale. The table
    /// holds at most one row per distinct literal of the program.
    lits: HashMap<String, [Option<Num>; 3]>,
    /// The results of repeated `fn` calls (see [`crate::fn_memo`]).
    memo: FnMemo,
    /// The number of declarations that have an [`FnDecl::id`].
    fn_ids: usize,
    /// The number of block-local `fn` declarations in `fn_scopes`. While it is
    /// not 0, an inner call can reach another declaration than the one the memo
    /// read, so [`Env::call_user_fn`] does not use the memo.
    local_fns: usize,
    /// The further values of the shape's params that the harvest evaluates the
    /// arguments of an instance at.
    pub(crate) lanes: Option<Rc<Lanes>>,
    /// The clocks of the instances that the compile of this shape met.
    pub(crate) clocks: Vec<crate::clock::Clock>,
}

/// More values of some params of a shape, one LANE for each. A compile gives the
/// rest of each joint at each lane beside the compile itself
/// ([`crate::compile::joint_rests`]).
pub(crate) struct Lanes {
    pub(crate) params: Vec<String>,
    /// The values that the compile itself binds.
    pub(crate) first: Vec<Num>,
    /// Per lane, the value of each of `params`.
    pub(crate) more: Vec<Vec<Num>>,
    /// The `let`s of the shape that read one of `params`.
    pub(crate) lets: HashSet<String>,
    /// `params`, `lets`, and the `fn`s that read one of them.
    pub(crate) reads: crate::dof_reach::Reads,
}

/// The angle unit a literal carries: the slot of its value in [`Env::lits`].
#[derive(Clone, Copy)]
enum LitUnit {
    Plain = 0,
    Degrees = 1,
    Turns = 2,
}

/// One imported module's file scope: its top-level `fn` declarations, its
/// top-level `let`/`def` bindings, and that scope's own memo table.
#[derive(Default)]
struct ModScope<'a> {
    fns: FileFns<'a>,
    defs: HashMap<String, &'a Expr>,
    cache: HashMap<String, Val>,
    /// The module's OWN source text and path — the authoring file of every
    /// expression its `fn` bodies evaluate. See
    /// [`crate::instance_records::push_file`].
    src: Option<String>,
    path: Option<String>,
    /// The module's top-level statements, for its decode elaboration.
    nodes: &'a [Stmt],
    /// The module's decode elaboration, built on first use.
    tex: Option<Rc<crate::texdecode::Elab>>,
    /// The module's OWN imports, not yet registered. [`Env::in_module`] moves
    /// them to `mods` on the first entry.
    imports: Option<&'a std::collections::BTreeMap<String, Rc<crate::modules::Module>>>,
    /// The file scopes of the module's own imports, by the MODULE's aliases.
    mods: HashMap<String, ModScope<'a>>,
}

/// The aliases from the current file to the module `id` ([`crate::modules::Module::id`]).
fn module_path(mods: &HashMap<String, ModScope<'_>>, id: usize) -> Option<Vec<String>> {
    fn unread(mods: &BTreeMap<String, Rc<crate::modules::Module>>, id: usize) -> Option<Vec<String>> {
        mods.iter().find_map(|(alias, m)| {
            let rest = if m.id() == id { Some(Vec::new()) } else { unread(&m.imports, id) };
            rest.map(|r| [vec![alias.clone()], r].concat())
        })
    }
    mods.iter().find_map(|(alias, m)| {
        let rest = if m.nodes.as_ptr() as usize == id {
            Some(Vec::new())
        } else {
            m.imports.and_then(|i| unread(i, id)).or_else(|| module_path(&m.mods, id))
        };
        rest.map(|r| [vec![alias.clone()], r].concat())
    })
}

impl<'a> Env<'a> {
    /// Build an environment from a shape body at its default param binding.
    pub fn from_body(body: &'a [Stmt]) -> Env<'a> {
        Env::from_body_with_params(body, HashMap::new())
    }

    /// Build an environment from a shape body with an explicit compile-time param
    /// binding (params absent from `binding` take their declared default).
    pub fn from_body_with_params(body: &'a [Stmt], binding: HashMap<String, Num>) -> Env<'a> {
        let mut defs = HashMap::new();
        let mut params = HashMap::new();
        let mut fns = HashMap::new();
        let mut fn_ids = 0;
        let mut derived: HashSet<String> = HashSet::new();
        for st in body {
            match &st.kind {
                StmtKind::Let { name, value, .. } => {
                    defs.insert(name.as_str(), value);
                    derived.insert(name.clone());
                }
                StmtKind::Named { tag, name, value } => {
                    defs.insert(name.as_str(), value);
                    if *tag != NamedTag::Part {
                        derived.insert(name.clone());
                    }
                }
                StmtKind::Param { name, default, .. } => {
                    params.insert(name.as_str(), default.as_ref());
                }
                // A `fn` is a VALUE binding in the reference (`VALUE_DEFS`,
                // evaluator.py:77) but never a resolvable *value* here — no corpus
                // fn is passed around as one — so it lands in its own table.
                StmtKind::Fn { name, params: ps, body: b, .. } => {
                    let d = FnDecl { params: ps.clone(), body: b.clone(), file: false, id: Some(fn_ids) };
                    fn_ids += 1;
                    fns.insert(name.clone(), Rc::new(d));
                }
                _ => {}
            }
        }
        Env {
            defs,
            body,
            params,
            binding,
            cache: HashMap::new(),
            resolving: Vec::new(),
            locals: Locals::default(),
            skips: Vec::new(),
            fn_scopes: vec![fns],
            fn_file: FileFns::default(),
            defs_file: HashMap::new(),
            cache_file: HashMap::new(),
            file_depth: 0,
            relief_footprints: Vec::new(),
            derived,
            deps: HashMap::new(),
            dep_stack: Vec::new(),
            inst_ports: HashMap::new(),
            mod_scopes: HashMap::new(),
            seat_hosts: None,
            file_program: None,
            tex_cur: None,
            lits: HashMap::new(),
            memo: FnMemo::default(),
            fn_ids,
            local_fns: 0,
            lanes: None,
            clocks: Vec::new(),
        }
    }

    /// The values that the caller gives to clocks of instances ([`crate::clock::Clock`]).
    pub(crate) fn clock_values(&self) -> impl Iterator<Item = (&String, &Num)> {
        self.binding.iter().filter(|(n, _)| crate::vocab::is_clock_name(n))
    }

    /// The value of a numeric literal under `unit`, parsed on the first use of
    /// its text. A bad literal is not stored, so each use reports it.
    fn literal(&mut self, text: &str, unit: LitUnit) -> Result<Num, String> {
        if let Some(n) = self.lits.get(text).and_then(|row| row[unit as usize].as_ref()) {
            return Ok(n.clone());
        }
        let plain = parse_lit(text)?;
        let n = match unit {
            LitUnit::Plain => plain,
            LitUnit::Degrees => crate::exactnum::deg_num(&plain),
            LitUnit::Turns => crate::exactnum::turns_num(&plain),
        };
        self.lits.entry(text.to_string()).or_default()[unit as usize] = Some(n.clone());
        Ok(n)
    }

    /// The decode elaboration of the file that is evaluating now (see
    /// [`Env::tex_cur`]).
    fn tex_elab(&mut self) -> Rc<crate::texdecode::Elab> {
        if self.tex_cur.is_none() {
            let stmts = self.file_program.unwrap_or(self.body);
            self.tex_cur = Some(Rc::new(crate::texdecode::elaborate(
                stmts,
                &HashMap::new(),
                "",
                None,
            )));
        }
        self.tex_cur.clone().unwrap()
    }

    /// The seat host to file on `name`'s instance-record part scope, or `None`.
    /// The reference twin is `Env._part_seat_host` (`evaluator.py`).
    fn part_seat_host(&mut self, name: &str) -> Option<String> {
        if !crate::instance_records::active() {
            return None;
        }
        if self.seat_hosts.is_none() {
            self.seat_hosts = Some(crate::relations::seat_host_map(self.body));
        }
        self.seat_hosts.as_ref().unwrap().get(name).cloned()
    }

    /// A file-level `fn` declaration with its identity.
    fn file_fn(&mut self, params: &'a [(String, Option<String>)], body: &'a Expr) -> FileFn<'a> {
        self.fn_ids += 1;
        FileFn { params, body, id: self.fn_ids - 1, decl: Default::default() }
    }

    /// Register one imported module's top-level bindings under its alias, so
    /// `alias.fn(…)` resolves (see [`Env::mod_scopes`]).
    pub fn add_module(&mut self, alias: &str, nodes: &'a [Stmt]) {
        let sc = self.module_scope(nodes);
        self.mod_scopes.insert(alias.to_string(), sc);
    }

    /// Register one RESOLVED import: its bindings, its own source text and path,
    /// and its own imports. An imported `fn` body runs in ITS module's file scope,
    /// so an instance record collected inside it measures its spans against that
    /// text and reports that path — the reference gets the same from its
    /// per-module `Env(..., source_path=…)`.
    pub fn add_import(&mut self, alias: &str, m: &'a crate::modules::Module) {
        let sc = self.import_scope(m);
        self.mod_scopes.insert(alias.to_string(), sc);
    }

    fn import_scope(&mut self, m: &'a crate::modules::Module) -> ModScope<'a> {
        let mut sc = self.module_scope(&m.nodes);
        sc.src = Some(m.src.clone());
        sc.path = m.path.to_str().map(str::to_string);
        sc.imports = Some(&m.imports);
        sc
    }

    fn module_scope(&mut self, nodes: &'a [Stmt]) -> ModScope<'a> {
        let mut sc = ModScope { nodes, ..ModScope::default() };
        for st in nodes {
            match &st.kind {
                StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                    sc.defs.insert(name.clone(), value);
                }
                StmtKind::Fn { name, params, body, .. } => {
                    sc.fns.0.insert(name, self.file_fn(params, body));
                }
                _ => {}
            }
        }
        sc
    }

    /// `units::declared_kind` of a name of the file of this shape, or of an imported one.
    pub(crate) fn outside_kind(&self, alias: Option<&str>, name: &str) -> Option<Option<String>> {
        let stmts = match alias {
            None => self.file_program?,
            Some(a) => self.mod_scopes.get(a)?.nodes,
        };
        crate::units::declared_kind(stmts, name)
    }

    /// Publish one harvested instance boundary's port record (see
    /// [`Env::inst_ports`]). Replaces any earlier record for the same boundary,
    /// which is what the attach bake does when it poses the ports.
    pub(crate) fn set_inst_ports(&mut self, inst: &str, rec: crate::compile::PortRec) {
        self.inst_ports.insert(inst.to_string(), rec);
    }

    /// `_relieved` (`evaluator.py:437`) bound to this environment's §3.9 height
    /// field. Identity until `eval_reliefs` has populated it.
    pub fn relieved(&self, o: [f64; 3], n: [f64; 3]) -> [f64; 3] {
        relief::relieved(&self.relief_footprints, o, n)
    }

    /// Drain the value-side skip sink (see [`Env::skips`]).
    pub fn take_skips(&mut self) -> Vec<String> {
        std::mem::take(&mut self.skips)
    }

    /// Register the program's TOP-LEVEL `let`/`def` bindings as a file scope (the
    /// reference `_file_scope`), so a shape body can reference a top-level
    /// `let steel = material(…)`. Body bindings keep priority (only fills names
    /// not already defined).
    pub fn add_file_lets(&mut self, program: &'a [Stmt]) {
        // the names gain declarations, so what the memo read is out of date
        self.memo = FnMemo::default();
        self.file_program = Some(program);
        for st in program {
            match &st.kind {
                StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                    self.defs.entry(name.as_str()).or_insert(value);
                    // …and again UNSHADOWED, for a file-level fn body (see `defs_file`).
                    self.defs_file.insert(name.clone(), value);
                }
                // A top-level `fn` is reached only after the shape body's own
                // (`_maybe_fn`'s `outer` fallthrough, evaluator.py:594), so it lives
                // in a separate table rather than shadowing `fn_scopes[0]`.
                StmtKind::Fn { name, params, body, .. } => {
                    let d = self.file_fn(params, body);
                    self.fn_file.0.insert(name, d);
                }
                _ => {}
            }
        }
    }

    /// Publish a part's SEATED value into the memo (`env.cache[name] = …`,
    /// `evaluator.py:4265`), so every statement that runs after the attach bake —
    /// `surface`, `finish`, a joint anchor — charts the **seated** geometry.
    ///
    /// This is a MEMO write, not a scope push: [`Env::push_local`] would shadow the
    /// name only until the matching `pop_local`, and the reference's write-back is
    /// permanent for the rest of the shape. It lands in `cache` because [`Env::lookup`]
    /// probes `cache` ABOVE `defs`/`resolve_def`, so a pre-seeded entry wins over
    /// re-evaluating the part's declaration (which would hand back the UN-seated
    /// value and silently diverge — hazard 3 of the C4a plan).
    pub fn seat(&mut self, name: &str, v: Val) {
        self.memo.forget_scoped();
        self.cache.insert(name.to_string(), v);
    }

    /// Drop a memo entry, so the next `lookup` re-derives the name from its
    /// declaration. The finish pass uses this to undo [`Env::seat`]: the reference
    /// evaluates materials in a FRESH `Env` (`evaluator.py:5155`), i.e. one that has
    /// never seen the attach bake, and then composes the seat explicitly through
    /// `_seat_plane`. Charting the already-seated geo instead would apply the seat
    /// twice by a different float route.
    pub fn unseat(&mut self, name: &str) {
        self.memo.forget_scoped();
        self.cache.remove(name);
    }

    /// The DECLARING expression of a shape-body / file-scope `let`, `def`,
    /// `part`, `anchor` or `surface` binding — the syntax tree, not its value.
    ///
    /// [`Env::eval`] answers with a [`Val`], and an `Ease` is not a `Val` (no
    /// corpus construct passes a curve around as a value). The animation baker
    /// therefore walks the ease EXPRESSION itself (`ease::eval_ease`),
    /// and needs to follow `ease: punch_ease` back to the `let punch_ease: Ease
    /// = bezier(…)` that declares it. This is that hop.
    pub fn def_expr(&self, name: &str) -> Option<&'a Expr> {
        if self.file_depth > 0 {
            return self.defs_file.get(name).copied();
        }
        self.defs.get(name).copied()
    }

    /// Run `f` on the expression that `name` binds, in the scope that it is written in.
    /// `None` when nothing binds the name.
    pub(crate) fn at_def<R>(&mut self, name: &str, f: impl FnOnce(&mut Self, &'a Expr) -> R) -> Option<R> {
        let def = self.def_expr(name)?;
        Some(self.in_scope(self.scope_of_def(name, def), |env| f(env, def)))
    }

    /// [`Env::at_def`] for `alias.name`, a binding of an imported module.
    pub(crate) fn at_module_def<R>(
        &mut self,
        alias: &str,
        name: &str,
        f: impl FnOnce(&mut Self, &'a Expr) -> R,
    ) -> Option<R> {
        let def = self.module_def_expr(alias, name)?;
        self.in_module(alias, |env| Ok(env.in_scope(Scope::File, |env| f(env, def)))).ok()
    }

    /// The scope of `expr`, which [`Env::def_expr`] gave for `name`. `defs` also holds each
    /// file-level name that the body does not bind, and that one sees the file alone.
    fn scope_of_def(&self, name: &str, expr: &Expr) -> Scope {
        match self.defs_file.get(name) {
            Some(f) if self.file_depth == 0 && std::ptr::eq(*f, expr) => Scope::File,
            _ => Scope::Locals(0),
        }
    }

    /// The declaring expression a NAME resolves to in the current scope, in
    /// [`Env::lookup`]'s order: `None` when a call-frame local or a param holds
    /// the name, since those are values with no syntax tree to follow. The
    /// `texture` arm uses it to reach a bound `colours:` list, which has no
    /// [`Val`] form.
    pub(crate) fn bound_def_expr(&self, name: &str) -> Option<&'a Expr> {
        if self.locals.get(name).is_some() {
            return None;
        }
        if self.file_depth > 0 {
            return self.defs_file.get(name).copied();
        }
        if self.params.contains_key(name) {
            return None;
        }
        self.defs.get(name).copied()
    }

    /// The text of the shape that a cut or a bevel starts from, in the words of the author
    /// (`_before`).
    fn shape_before(&mut self, e: &Expr, no: crate::extent::No) -> Option<String> {
        use crate::extent::No;
        let (node, _) = self.follow(e);
        let from = match &node.kind {
            ExprKind::Bin(op, a, _) if no == No::Cut && matches!(op.as_str(), "∖" | "difference") => a,
            ExprKind::Pipe(a, _) if no == No::Bevel => a,
            ExprKind::Call { head, pos, .. } => {
                let ExprKind::Name(head) = &head.kind else { return None };
                let ours = match no {
                    No::Cut => head == "difference",
                    No::Bevel => matches!(head.as_str(), "bevel" | "round"),
                    _ => false,
                };
                return crate::ast::text_of(pos.first().filter(|_| ours)?);
            }
            _ => return None,
        };
        crate::ast::text_of(from)
    }

    /// The expression that `e` stands for, through each `let` (and each `anchor`,
    /// `surface` and `part`) name, and the scope to evaluate its pieces in
    /// ([`Env::in_scope`]). A parameter or a binder has no expression, so the walk
    /// stops there.
    ///
    /// This is the ONE way from a name to its expression. A site that reads the
    /// syntax of an argument (`halfspace(plane(…))`, `strut(…)`, `panel … on
    /// planar(…)`) calls it first, because a name does not change a result (the
    /// naming law, `aitna/test_naming_law.py`). `evaluator.py::Scope.follow` is the
    /// Python twin.
    pub(crate) fn follow<'e>(&mut self, e: &'e Expr) -> (Written<'e>, Scope)
    where
        'a: 'e,
    {
        let here = Scope::Locals(self.locals.len());
        self.follow_from(Written::Ast(e), here)
    }

    /// [`Env::follow`] for an expression that is written in the scope `at`.
    pub(crate) fn follow_from<'e>(&mut self, e: Written<'e>, at: Scope) -> (Written<'e>, Scope)
    where
        'a: 'e,
    {
        let (mut e, mut at) = (e, at);
        for _ in 0..64 {
            let ExprKind::Name(id) = &e.kind else { break };
            let id = id.clone();
            let depth = if let Scope::Locals(n) = at { n } else { 0 };
            if let Some((depth, def)) = self.locals.definition(&id, depth) {
                let Some(def) = def else { break };
                (e, at) = (Written::Block(def), Scope::Locals(depth));
                continue;
            }
            let file = self.defs_file.get(&id).copied();
            let def = if at == Scope::File || self.file_depth > 0 {
                file
            } else if self.params.contains_key(id.as_str()) {
                None
            } else {
                self.defs.get(id.as_str()).copied()
            };
            let Some(def) = def else { break };
            if self.file_depth == 0 && at != Scope::File {
                self.note_dep(&id);
                // `defs` also holds each file-level name that the body does not bind
                at = match file {
                    Some(f) if std::ptr::eq(f, def) => Scope::File,
                    _ => Scope::Locals(0),
                };
            } else if at != Scope::File {
                at = Scope::Locals(0);
            }
            e = Written::Ast(def);
        }
        (e, at)
    }

    /// The last name of a chain of `let a = b` in the shape body: two names of one
    /// part have the same last name.
    pub(crate) fn let_name(&self, name: &str) -> String {
        crate::sem::last_name(name, &crate::sem::letmap(self.body)).to_string()
    }

    /// Run `f` with the names that the scope `at` sees.
    pub(crate) fn in_scope<R>(&mut self, at: Scope, f: impl FnOnce(&mut Self) -> R) -> R {
        match at {
            Scope::Locals(n) if n == self.locals.len() => f(self),
            Scope::Locals(n) => {
                let above = self.locals.split_off(n);
                // the top scope sees no block-local `fn`; the shape's own come first
                let own = usize::from(self.file_depth == 0);
                let hidden = (n == 0).then(|| {
                    (self.fn_scopes.split_off(own.min(self.fn_scopes.len())),
                     std::mem::take(&mut self.local_fns))
                });
                let out = f(self);
                if let Some((fns, count)) = hidden {
                    self.fn_scopes.extend(fns);
                    self.local_fns = count;
                }
                self.locals.extend(above);
                out
            }
            Scope::Module(id) => {
                let path = module_path(&self.mod_scopes, id).expect("a module that this file imports");
                let (mut f, mut out) = (Some(f), None);
                self.in_file_of(&path, &mut |env| {
                    out = f.take().map(|f| env.in_scope(Scope::File, f));
                });
                out.expect("the module scope opens")
            }
            Scope::File => {
                self.file_depth += 1;
                let saved = (
                    self.locals.take(),
                    std::mem::take(&mut self.fn_scopes),
                    std::mem::take(&mut self.local_fns),
                );
                let out = f(self);
                self.locals.restore(saved.0);
                self.fn_scopes = saved.1;
                self.local_fns = saved.2;
                self.file_depth -= 1;
                out
            }
        }
    }

    /// Run `f` in the file that the aliases `path` lead to.
    fn in_file_of(&mut self, path: &[String], f: &mut dyn FnMut(&mut Self)) {
        let Some((alias, rest)) = path.split_first() else { return f(self) };
        let run = self.in_module(alias, |env| {
            env.in_file_of(rest, f);
            Ok(())
        });
        debug_assert!(run.is_ok());
    }

    /// The value of `e` in the scope `at`.
    pub(crate) fn eval_in(&mut self, at: Scope, e: &Expr) -> Result<Val, String> {
        self.in_scope(at, |env| env.eval(e))
    }

    /// The declaring expression of one imported module's top-level binding —
    /// the `alias.member` half of [`Env::def_expr`] (`ease: fx.breathe`).
    pub fn module_def_expr(&self, alias: &str, name: &str) -> Option<&'a Expr> {
        self.mod_scopes.get(alias)?.defs.get(name).copied()
    }

    /// Record `name` (and everything ITS evaluation touched) in every resolution
    /// currently in flight — `Env._note_dep` (`evaluator.py`). Transitive by
    /// construction: a name's own dep set is complete before any reader notes it.
    fn note_dep(&mut self, name: &str) {
        if self.dep_stack.is_empty() {
            return;
        }
        let own = self.deps.get(name).cloned();
        for frame in &mut self.dep_stack {
            frame.insert(name.to_string());
            if let Some(o) = &own {
                frame.extend(o.iter().cloned());
            }
        }
    }

    /// THE PHASE BOUNDARY — `_invalidate_moved_memos` (`evaluator.py`). Drop every
    /// DERIVED memo whose evaluation touched a part the bake MOVED, so the next
    /// read re-derives it against the seated geometry.
    ///
    /// The seat pass reads names BEFORE the bake, by design: a seat is computed in
    /// the HOST's local frame and the world fold applies the parents afterwards. So
    /// a name it touched is memoized against UN-SEATED geometry. That is right for
    /// the seat and wrong for the joint pass, which derives a pivot and wants WORLD
    /// truth. A memo that touched NO moved part survives untouched.
    ///
    /// This SUBSUMES [`Env::memo_snapshot`] for the classification probe's own
    /// stale writes: whatever the probe pins pre-bake, the boundary drops if the
    /// bake moved it. The snapshot stays because a probe must also leave no trace
    /// on the reads the seat pass itself makes, which all run BEFORE this point.
    pub fn invalidate_moved_memos(&mut self, moved: &HashSet<String>) {
        if moved.is_empty() {
            return;
        }
        let stale: Vec<String> = self
            .cache
            .keys()
            .filter(|n| self.derived.contains(*n))
            .filter(|n| {
                self.deps.get(*n).is_some_and(|d| !d.is_disjoint(moved))
            })
            .cloned()
            .collect();
        self.memo.forget_scoped();
        for name in stale {
            self.cache.remove(&name);
            self.deps.remove(&name);
        }
    }

    /// Snapshot both memo tables, so a SPECULATIVE evaluation leaves no trace.
    ///
    /// The seat pass classifies a bare joint by EVALUATING its `to:` target (the
    /// one-seating-law dispatches on the target's sort), and it runs BEFORE the
    /// world seats are baked. Without this, the probe pins the UN-SEATED face in
    /// the memo and the joint pass then reads a pivot in the host's local frame —
    /// see the reference's `_bare_joint_seats` and the RESEARCH.md entry.
    pub fn memo_snapshot(&self) -> (HashMap<String, Val>, HashMap<String, Val>) {
        (self.cache.clone(), self.cache_file.clone())
    }

    /// Give the params of `l` the values of one lane. The memo entries of
    /// [`Lanes::lets`] go. The rest of the environment stays, so the caller must know
    /// that nothing else read the old values ([`crate::dof_reach::dof_only`]).
    pub(crate) fn rebind(&mut self, l: &Lanes, values: &[Num]) {
        for (n, v) in l.params.iter().zip(values) {
            self.binding.insert(n.clone(), v.clone());
        }
        self.memo.forget_scoped();
        for n in &l.lets {
            self.cache.remove(n);
        }
    }

    /// How many memo entries stay valid when the params of `l` change.
    pub(crate) fn kept_entries(&self, l: &Lanes) -> usize {
        self.cache.keys().filter(|n| !l.lets.contains(*n)).count() + self.cache_file.len()
    }

    /// Bind `name` again in the local frame `at`, and return the old value.
    pub(crate) fn rebind_local(&mut self, at: usize, name: &str, v: Val) -> Option<Val> {
        self.locals.rebind(at, name, v)
    }

    /// Restore a [`Env::memo_snapshot`].
    pub fn memo_restore(&mut self, snap: (HashMap<String, Val>, HashMap<String, Val>)) {
        self.memo.forget_scoped();
        self.cache = snap.0;
        self.cache_file = snap.1;
    }

    /// Bind a single local (`push`/`pop` a one-name scope) — used to bind a
    /// combinator closure's copy-index `i` while evaluating a copy's args.
    pub fn push_local(&mut self, name: &str, v: Val) {
        self.locals.push(Frame::from_iter([(name.to_string(), v)]));
    }
    /// [`Env::push_local`] with zero or one name.
    pub(crate) fn push_frame(&mut self, bound: Option<(&str, Val)>) {
        self.locals.push(bound.into_iter().map(|(n, v)| (n.to_string(), v)).collect());
    }
    pub fn pop_local(&mut self) {
        self.locals.pop();
    }

    fn lookup(&mut self, name: &str) -> Result<Val, String> {
        if let Some(v) = self.locals.get(name) {
            return Ok(v.clone());
        }
        // Inside a FILE-level fn body we ARE the file `Env` (`call_fn` evaluates the
        // body in `fn.env`): its `params` is empty and its `defs`/`cache` are the
        // file's, so the shape's params/lets/locals are invisible and a file-level
        // binding of the same name wins. `locals` above is the call frame only — it
        // was swapped out on entry.
        if self.file_depth > 0 {
            if let Some(v) = self.cache_file.get(name) {
                return Ok(v.clone());
            }
            if self.defs_file.contains_key(name) {
                return self.resolve_file_def(name);
            }
            if let Some(c) = const_num(name) {
                return Ok(Val::Num(c));
            }
            return tape::open_value(name).map(Val::Vec).ok_or_else(|| format!("unbound name '{name}'"));
        }
        if let Some(n) = self.binding.get(name) {
            return Ok(Val::Num(n.clone()));
        }
        if let Some(v) = self.cache.get(name) {
            let v = v.clone();
            self.note_dep(name);
            return Ok(v);
        }
        if self.params.contains_key(name) {
            return self.resolve_param(name);
        }
        if self.defs.contains_key(name) {
            let v = self.resolve_def(name);
            self.note_dep(name);
            return v;
        }
        if let Some(c) = const_num(name) {
            return Ok(Val::Num(c));
        }
        tape::open_value(name).map(Val::Vec).ok_or_else(|| format!("unbound name '{name}'"))
    }

    /// Resolve a `param` to its default value (the reference `_resolve_def` for a
    /// `ParamStmt`: the binding wins, else the default, else 0).
    fn resolve_param(&mut self, name: &str) -> Result<Val, String> {
        let _in = nested()?;
        let default = *self.params.get(name).unwrap();
        let v = match default {
            Some(e) => self.eval_in(Scope::Locals(0), e)?,
            None => Val::Num(Num::int(0)),
        };
        self.cache.insert(name.to_string(), v.clone());
        Ok(v)
    }

    /// `_maybe_fn` (`evaluator.py:586`) — the user `fn` bound to `name`: innermost
    /// declaring scope first, then the file scope (the `outer` fallthrough). The
    /// reference's step (a) — a local holding an `FnVal` — has no analogue: no
    /// `Val::Fn` exists, because no corpus fn is ever passed as a value.
    fn maybe_fn(&self, name: &str) -> Option<Rc<FnDecl>> {
        for sc in self.fn_scopes.iter().rev() {
            if let Some(d) = sc.get(name) {
                return Some(Rc::clone(d));
            }
        }
        self.fn_file.get(name)
    }

    /// The user `fn` that the name `head` calls in the shape, or in the file alone (`file`).
    pub(crate) fn fn_named(&self, head: &str, file: bool) -> Option<Rc<FnDecl>> {
        if file {
            return self.fn_file.get(head);
        }
        self.maybe_fn(head)
    }

    /// Is `e` a fn VALUE — a name of a user `fn`, or of a `let` whose value is
    /// one (transitively)? This evaluator has no `Val::Fn`, so it reads the
    /// syntax (`checker.py::_fn_valued` is the static twin).
    fn fn_valued(&self, e: &Expr, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        let ExprKind::Name(id) = &e.kind else { return false };
        if self.maybe_fn(id).is_some() {
            return true;
        }
        self.bound_def_expr(id).is_some_and(|d| self.fn_valued(d, depth + 1))
    }

    /// E-SHADOW-HEAD at a use (RATIFIED by Alex 2026-10-21): a call or a pipe of
    /// a head name refuses a callable binding of that name — a user `fn`, or a
    /// `let` whose value is a fn — rather than pick the builtin or the binding.
    /// The compile refuses a `fn`/`shape` declaration earlier
    /// ([`refuse_callable_decls`]); this covers every other entry point.
    fn refuse_callable_shadow(&self, head: &str) -> Result<(), String> {
        if crate::sem::OPERATOR_HEADS.binary_search(&head).is_err() {
            return Ok(());
        }
        if self.maybe_fn(head).is_some() {
            return refuse_callable_head("fn", head);
        }
        if self.bound_def_expr(head).is_some_and(|d| self.fn_valued(d, 0)) {
            return refuse_callable_head("let", head);
        }
        Ok(())
    }

    /// `call_fn` (`evaluator.py:598`). Arguments evaluate in the CALLER's scope,
    /// iterating the params in DECLARATION order — a named arg beats the positional
    /// slot, a missing one is a hard error (so *which* arg is reported depends on
    /// declaration order, which is observable through the skip list). The body then
    /// evaluates in the fn's DEFINING scope, which for a file-level fn is the file
    /// scope: `locals`/`fn_scopes` are swapped for empty ones and `file_depth` gates
    /// `lookup` onto the file tables.
    ///
    /// `subject` carries a pipe's left-hand value, which the reference splices in as
    /// positional arg 0 via an already-evaluated `_Lit` node (`evaluator.py:1645`).
    fn call_user_fn(
        &mut self,
        name: &str,
        decl: &FnDecl,
        subject: Option<Val>,
        pos: &[Expr],
        named: &[(String, Expr)],
    ) -> Result<Val, String> {
        let args = self.bind_args(name, decl, subject, pos, named)?;
        self.run_fn(name, decl, args)
    }

    /// The arguments of a call in declaration order, evaluated in the CALLER's
    /// scope.
    fn bind_args(
        &mut self,
        name: &str,
        decl: &FnDecl,
        subject: Option<Val>,
        pos: &[Expr],
        named: &[(String, Expr)],
    ) -> Result<Vec<Val>, String> {
        let off = usize::from(subject.is_some());
        let names: Vec<&str> = decl.params.iter().map(|(p, _)| p.as_str()).collect();
        let given: Vec<&str> = named.iter().map(|(k, _)| k.as_str()).collect();
        let (npos, params, named_keys) = (pos.len() + off, &names[..], &given[..]);
        let call = UserCall { kind: "fn", name, params, npos, named: named_keys, ..Default::default() };
        if let Some(msg) = fn_args_error(&call) {
            return Err(format!("E-ARG: {msg}"));
        }
        let mut args: Vec<Val> = Vec::with_capacity(decl.params.len());
        for (i, (pname, _ann)) in decl.params.iter().enumerate() {
            // a parameter named after a head that receives a fn is callable in the
            // body: refused (E-SHADOW-HEAD, `call_fn`). This evaluator has no fn
            // value, so it reads the argument's syntax.
            if crate::sem::OPERATOR_HEADS.binary_search(&pname.as_str()).is_ok() {
                let arg = named
                    .iter()
                    .find(|(k, _)| k == pname)
                    .map(|(_, e)| e)
                    .or_else(|| if i >= off { pos.get(i - off) } else { None });
                if arg.is_some_and(|a| self.fn_valued(a, 0)) {
                    return refuse_callable_head("fn arg", pname);
                }
            }
            let v = if let Some((_, e)) = named.iter().find(|(k, _)| k == pname) {
                self.eval(e)?
            } else if i == 0 && off == 1 {
                subject.clone().unwrap()
            } else if i >= off && i - off < pos.len() {
                self.eval(&pos[i - off])?
            } else {
                return Err(format!("fn '{name}' missing arg '{pname}'"));
            };
            args.push(v);
        }
        Ok(args)
    }

    /// A call whose arguments are values: the kept result, or the body.
    fn run_fn(&mut self, name: &str, decl: &FnDecl, args: Vec<Val>) -> Result<Val, String> {
        #[cfg(test)]
        if self.memo.mode == fn_memo::Mode::Naive {
            if let Some(v) = fn_memo::naive::get(name, &args) {
                return Ok(v);
            }
            let v = self.call_body(name, decl, args.clone())?;
            fn_memo::naive::put(name, &args, &v);
            return Ok(v);
        }
        let Some((facts, key)) = self.memo_key(decl, &args) else {
            return self.call_body(name, decl, args);
        };
        if let Some(v) = self.memo.get(&facts, &key) {
            if self.memo.mode == fn_memo::Mode::Verify {
                return self.verify_kept(name, decl, &facts, args, v);
            }
            self.replay_reads(&facts);
            return Ok(v);
        }
        let v = self.call_body(name, decl, args)?;
        self.memo.put(&facts, key, &v);
        Ok(v)
    }

    /// The body half of [`Env::call_user_fn`]: `args` in declaration order.
    fn call_body(&mut self, name: &str, decl: &FnDecl, args: Vec<Val>) -> Result<Val, String> {
        let _in = nested()?;
        let saved = decl.file.then(|| {
            self.file_depth += 1;
            (
                self.locals.take(),
                std::mem::take(&mut self.fn_scopes),
                std::mem::take(&mut self.local_fns),
            )
        });
        self.locals.push(decl.params.iter().map(|(p, _)| p.clone()).zip(args).collect());
        let out = self.eval(&decl.body);
        self.locals.pop();
        if let Some((l, f, n)) = saved {
            self.locals.restore(l);
            self.fn_scopes = f;
            self.local_fns = n;
            self.file_depth -= 1;
        }
        out.map(|v| called(v, name, false))
    }

    /// What the memo reads in the body of `decl`. No block declares a `fn` here, so
    /// [`Env::maybe_fn`] reaches the shape's own table and then the file's. A
    /// file-level body sees the file's alone.
    fn memo_facts(&mut self, decl: &FnDecl) -> Option<Rc<fn_memo::FnFacts>> {
        let (scopes, file_fns) = (&self.fn_scopes, &self.fn_file);
        self.memo.facts.get(decl, &|h, file| {
            let own = if file { None } else { scopes.first().and_then(|s| s.get(h)) };
            own.map(Rc::clone).or_else(|| file_fns.get(h))
        })
    }

    /// The memo's facts and key of a call, `None` when the memo does not hold it.
    fn memo_key(&mut self, decl: &FnDecl, args: &[Val]) -> Option<(Rc<fn_memo::FnFacts>, fn_memo::Key)> {
        // a kept result makes no notes
        if self.memo.mode == fn_memo::Mode::Off || self.local_fns > 0 || crate::branch::recording() {
            return None;
        }
        let facts = self.memo_facts(decl)?;
        let key = self.memo.key(decl, &facts, args, &self.locals)?;
        Some((facts, key))
    }

    #[cfg(test)]
    pub(crate) fn memo_hits(&self) -> usize {
        self.memo.hits
    }
    #[cfg(test)]
    pub(crate) fn memo_limits(&mut self, bytes: usize, min_cost: usize) {
        self.memo.set_limits(bytes, min_cost);
    }
    /// Does the memo accept the `fn` that `name` reaches from the shape body?
    #[cfg(test)]
    pub(crate) fn memo_accepts(&mut self, name: &str) -> bool {
        let decl = self.maybe_fn(name).expect("a fn");
        self.memo_facts(&decl).is_some()
    }

    /// What an evaluation of the body does beside its result: it notes each name
    /// that it reads from the shape's memo table ([`Env::lookup`]).
    fn replay_reads(&mut self, facts: &fn_memo::FnFacts) {
        if self.dep_stack.is_empty() {
            return;
        }
        for n in &facts.free {
            if self.locals.get(n).is_none() && !self.binding.contains_key(n) && self.cache.contains_key(n) {
                self.note_dep(n);
            }
        }
    }

    /// [`fn_memo::Mode::Verify`]: evaluate a call that has a kept result, and
    /// compare the result, the noted names, the notes and the minted materials.
    fn verify_kept(
        &mut self,
        name: &str,
        decl: &FnDecl,
        facts: &fn_memo::FnFacts,
        args: Vec<Val>,
        kept: Val,
    ) -> Result<Val, String> {
        let mints = || MID_MINT.with(|m| m.borrow().values().sum::<u32>());
        let before = (self.skips.len(), mints());
        self.dep_stack.push(HashSet::new());
        self.replay_reads(facts);
        let replayed = self.dep_stack.pop();
        self.dep_stack.push(HashSet::new());
        let out = self.call_body(name, decl, args);
        let read = self.dep_stack.pop();
        let v = out.unwrap_or_else(|e| panic!("fn memo: '{name}' has a kept result and now fails: {e}"));
        assert!(FnMemo::same(&v, &kept), "fn memo: '{name}' kept {kept:?} and now gives {v:?}");
        assert_eq!(replayed, read, "fn memo: '{name}' reads other names");
        assert_eq!(before, (self.skips.len(), mints()), "fn memo: '{name}' has a side effect");
        fn_memo::note_verified();
        Ok(v)
    }

    /// `call_fn` on an IMPORTED fn. The arguments evaluate in the CALLER's scope,
    /// before the module's scope goes in ([`Env::in_module`]).
    fn call_module_fn(
        &mut self,
        alias: &str,
        name: &str,
        decl: &FnDecl,
        subject: Option<Val>,
        pos: &[Expr],
        named: &[(String, Expr)],
    ) -> Result<Val, String> {
        let args = self.bind_args(name, decl, subject, pos, named)?;
        self.in_module(alias, |env| env.run_fn(name, decl, args))
    }

    /// The value of a top-level `let`/`def` of an imported module (`alias.name`):
    /// `menv.lookup(name)` in `_ev_FieldAcc`. The module's scope is a file scope,
    /// so the locals of the reader are not visible to it.
    fn module_value(&mut self, alias: &str, name: &str) -> Result<Val, String> {
        self.in_module(alias, |env| {
            let locals = env.locals.take();
            let fn_scopes = std::mem::take(&mut env.fn_scopes);
            let local_fns = std::mem::take(&mut env.local_fns);
            env.file_depth += 1;
            let out = env.lookup(name);
            env.file_depth -= 1;
            env.local_fns = local_fns;
            env.fn_scopes = fn_scopes;
            env.locals.restore(locals);
            out
        })
    }

    /// Run `f` in the file scope of an imported module: its `fn` declarations, its
    /// `let`/`def` bindings, its memo and its OWN imports replace the current ones,
    /// and then go back with the memo retained. The reference gets this for free by
    /// holding one `Env` per module file (`_find_module`); this port holds one
    /// `Env` and lends it the scope.
    fn in_module<T>(
        &mut self,
        alias: &str,
        f: impl FnOnce(&mut Env<'a>) -> Result<T, String>,
    ) -> Result<T, String> {
        let Some(mut sc) = self.mod_scopes.remove(alias) else {
            return Err(format!("unbound import alias '{alias}'"));
        };
        for (a, m) in sc.imports.take().into_iter().flatten() {
            let child = self.import_scope(m);
            sc.mods.insert(a.clone(), child);
        }
        // The module's own file, for the duration of the call.
        let _rec_file = sc
            .src
            .as_ref()
            .map(|src| crate::instance_records::push_file(src, sc.path.as_deref()));
        // The module's own decode elaboration, for the duration of the call.
        let mod_tex = sc.tex.take().unwrap_or_else(|| {
            Rc::new(crate::texdecode::elaborate(sc.nodes, &HashMap::new(), "", None))
        });
        let saved_tex = self.tex_cur.replace(mod_tex);
        // The names in flight belong to the reader's file.
        let resolving = std::mem::take(&mut self.resolving);
        let swap = |env: &mut Env<'a>, sc: &mut ModScope<'a>| {
            std::mem::swap(&mut env.fn_file, &mut sc.fns);
            std::mem::swap(&mut env.defs_file, &mut sc.defs);
            std::mem::swap(&mut env.cache_file, &mut sc.cache);
            std::mem::swap(&mut env.mod_scopes, &mut sc.mods);
        };
        swap(self, &mut sc);
        let out = f(self);
        swap(self, &mut sc);
        self.resolving = resolving;
        sc.tex = std::mem::replace(&mut self.tex_cur, saved_tex);
        self.mod_scopes.insert(alias.to_string(), sc);
        out
    }

    /// `_ev_Block` (`evaluator.py:355`) — a `{ … result … }` body used as a value.
    /// ONE scope is pushed; `let` and nested `fn` locals bind SEQUENTIALLY (a later
    /// local sees the earlier ones); then `result` is evaluated and the scope pops.
    fn eval_block(&mut self, blk: &crate::ast::Block) -> Result<Val, String> {
        self.open_block(&blk.locals, |_| true)?;
        let out = self.eval(&blk.result);
        self.close_block();
        out
    }

    /// Push the scope of a block and bind its locals. A `let` whose value `is_value`
    /// refuses is not bound: the instance harvest reads such a `let` (a sub-shape
    /// call) by its expression. An error leaves no scope open.
    pub(crate) fn open_block(
        &mut self,
        locals: &[Stmt],
        is_value: impl Fn(&Expr) -> bool,
    ) -> Result<(), String> {
        self.locals.push(Frame::default());
        self.fn_scopes.push(HashMap::new());
        let out = self.bind_block(locals, is_value);
        if out.is_err() {
            self.close_block();
        }
        out
    }

    /// Pop the scope that [`Env::open_block`] pushed.
    pub(crate) fn close_block(&mut self) {
        let fns = self.fn_scopes.pop().map_or(0, |s| s.len());
        self.local_fns -= fns;
        self.locals.pop();
    }

    fn bind_block(
        &mut self,
        locals: &[Stmt],
        is_value: impl Fn(&Expr) -> bool,
    ) -> Result<(), String> {
        for st in locals {
            match &st.kind {
                StmtKind::Let { value, .. } if !is_value(value) => {}
                StmtKind::Let { name, value, .. } => {
                    // a block-local `let <head> = <fn>` is callable: refused
                    // (E-SHADOW-HEAD, `_ev_Block`)
                    if crate::sem::OPERATOR_HEADS.binary_search(&name.as_str()).is_ok()
                        && self.fn_valued(value, 0)
                    {
                        return refuse_callable_head("let", name);
                    }
                    let v = match &value.kind {
                        ExprKind::List(_) => Val::List,
                        _ => called(self.eval(value)?, name, false),
                    };
                    self.locals.bind_let(name, v, value);
                }
                StmtKind::Fn { name, params, body, .. } => {
                    // A block-local fn named after a head is refused (E-SHADOW-HEAD).
                    if crate::sem::OPERATOR_HEADS.binary_search(&name.as_str()).is_ok() {
                        return refuse_callable_head("fn", name);
                    }
                    // A block-local fn closes over the SAME env (`FnVal(st, self)`),
                    // so it is never a file-scope fn.
                    let d = Rc::new(FnDecl {
                        params: params.clone(),
                        body: body.clone(),
                        file: false,
                        id: None,
                    });
                    if self.fn_scopes.last_mut().unwrap().insert(name.clone(), d).is_none() {
                        self.local_fns += 1;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// `_resolve_def` on the FILE `Env` — a top-level `let`/`def` resolved (and
    /// memoized) in the file scope's own tables. The cycle guard is keyed apart
    /// from the shape's so a shadowed name cannot false-trip it.
    fn resolve_file_def(&mut self, name: &str) -> Result<Val, String> {
        let key = format!("file:{name}");
        if self.resolving.contains(&key) {
            return Err(format!("cyclic definition '{name}'"));
        }
        let _in = nested()?;
        let expr = *self.defs_file.get(name).unwrap();
        self.resolving.push(key);
        let out = self.eval_in(Scope::Locals(0), expr);
        self.resolving.pop();
        let v = called(out?, name, true);
        self.cache_file.insert(name.to_string(), v.clone());
        Ok(v)
    }

    fn resolve_def(&mut self, name: &str) -> Result<Val, String> {
        if self.resolving.iter().any(|n| n == name) {
            return Err(format!("cyclic definition '{name}'"));
        }
        let _in = nested()?;
        let expr = *self.defs.get(name).unwrap();
        // A `part` statement is evaluated from TWO sites: the compile's own part
        // pass, and here, on demand, when another expression names it. An
        // instance record's path must root at the part that DECLARES the copy
        // either way, so both sites open the same scope (`RESEARCH.md`, "One
        // shape body is evaluated SEVERAL times per build"). `derived` holds
        // every non-part definition, so its complement inside `defs` is exactly
        // the part statements.
        let rec_host = (!self.derived.contains(name))
            .then(|| self.part_seat_host(name))
            .flatten();
        let _rec_part = (!self.derived.contains(name))
            .then(|| crate::instance_records::part_scope(name, rec_host.as_deref()));
        self.resolving.push(name.to_string());
        self.dep_stack.push(HashSet::new());
        // The definition sees its own scope alone. A caller's binder or block `let`
        // can have the name of something that the definition reads.
        // The file evaluates each of its names one time, as the outer `Env` of the reference
        // does: `finish a with: red inside: pine` and `let skin = material(…, inside: pine)`
        // hold ONE material, with one `mid`.
        let scope = self.scope_of_def(name, expr);
        let held = (scope == Scope::File).then(|| self.cache_file.get(name).cloned()).flatten();
        let out = match held {
            Some(v) => Ok(v),
            None => self.eval_in(scope, expr).map(|v| called(v, name, true)),
        };
        if let (Scope::File, Ok(v)) = (scope, &out) {
            self.cache_file.insert(name.to_string(), v.clone());
        }
        let frame = self.dep_stack.pop().unwrap();
        self.deps.insert(name.to_string(), frame);
        self.resolving.pop();
        let v = out?;
        self.cache.insert(name.to_string(), v.clone());
        Ok(v)
    }

    /// Evaluate an expression.
    pub fn eval(&mut self, e: &Expr) -> Result<Val, String> {
        let _in = stack_level()?;
        match &e.kind {
            ExprKind::Num(s) => Ok(Val::Num(self.literal(s, LitUnit::Plain)?)),
            ExprKind::Str(s) => Ok(Val::Str(s.clone())),
            // ∅ is the empty group: the identity of ∪, and a part with no geometry
            ExprKind::Empty(_) => Ok(Val::Geo(Box::new(Geo::Group {
                items: vec![],
                rig: None,
                stamps: vec![],
            }))),
            ExprKind::Name(id) => self.lookup(id),
            ExprKind::Vec(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(self.eval(it)?.as_num()?);
                }
                Ok(Val::Vec(NumVec::from_nums(out)))
            }
            ExprKind::Unary(op, x) => {
                if let ("∂", ExprKind::Vec(items)) = (op.as_str(), &x.kind) {
                    // `boundary(a, b)`
                    if let Some(msg) = signature_error("boundary", items.len(), &[], &[]) {
                        return Err(format!("E-ARG: {msg}"));
                    }
                }
                if let ExprKind::Num(s) = &x.kind {
                    match op.as_str() {
                        "°" => return Ok(Val::Num(self.literal(s, LitUnit::Degrees)?)),
                        "◌" => return Ok(Val::Num(self.literal(s, LitUnit::Turns)?)),
                        _ => {}
                    }
                }
                let v = self.eval(x)?;
                match op.as_str() {
                    // `-x` is `x * -1` for each value that has the multiplication
                    "-" | "neg" => match v.direction() {
                        Val::Num(n) => Ok(Val::Num(n.neg())),
                        v if is_texture_val(&v) => {
                            tex_op("mul", vec![tex_arg(v)?, tex_arg(Val::Num(Num::int(-1)))?])
                        }
                        v @ Val::Vec(_) => num_or_vec("*", &v, &Val::Num(Num::int(-1)), |x, y| x.mul(y)),
                        _ => Err(format!("E-SORT: {}", minus_error("another value"))),
                    },
                    // `√ x` → `math.sqrt` (`_ev_Unary`, evaluator.py:304). The
                    // prefix-glyph spelling of the `sqrt` builtin; IEEE-exact on the
                    // domain, and RAISES on a negative like CPython (`sqrt(-0.0)` is
                    // NOT negative, so it passes through as `-0.0`).
                    "√" => Ok(Val::Num(sqrt_num(&v.as_num()?)?)),
                    // the postfix angle units: `45°` = deg(45), `(1/7)◌` = turns(1/7)
                    "°" => Ok(Val::Num(crate::exactnum::deg_num(&v.as_num()?))),
                    "◌" => Ok(Val::Num(crate::exactnum::turns_num(&v.as_num()?))),
                    // `∂ x` — BOUNDARY (`_ev_Unary`, evaluator.py:306): the rim of a
                    // FACE selector becomes real edge geometry (a Group of Paths).
                    // Anything else — a closed solid, an already-edge value — passes
                    // through UNCHANGED; the checker forbids `∂` of a closed shell
                    // (no single boundary), so this is not a silent no-op.
                    "∂" => match v {
                        Val::Geo(g)
                            if matches!(*g, Geo::SurfaceSel { .. } | Geo::Faces { .. }) =>
                        {
                            Ok(Val::Geo(Box::new(Geo::Edges {
                                child: Some(g),
                                by: "boundary".into(),
                                vec: None,
                                other: None,
                                index: None,
                                span: None,
                            })))
                        }
                        Val::Geo(g) if crate::loft::is_region(&g) => rim_of_region(&g),
                        other => Ok(other),
                    },
                    _ => Err(format!("unsupported unary '{op}'")),
                }
            }
            ExprKind::Bin(op, l, r) => self.eval_bin(op, l, r),
            // A range `lo..hi` evaluates to its 2-tuple of bounds (mirrors
            // `evaluator.py::_domain_range` for a literal `A.Range`), so a domain
            // node — a bare `lo..hi` or a name bound to one — reads as `(lo, hi)`.
            ExprKind::Range(lo, hi) => {
                Ok(Val::Vec(NumVec::from_nums(vec![self.eval(lo)?.as_num()?, self.eval(hi)?.as_num()?])))
            }
            ExprKind::Pipe(l, r) => {
                let rhs = match &r.kind {
                    ExprKind::Clause { head, .. } => head,
                    _ => r,
                };
                if clause_head_name(rhs).is_some_and(|h| POSE_HEADS.contains(&h)) {
                    let subj = self.eval(l)?;
                    return self.apply_transform(subj, r);
                }
                // `x |> f(a)` is `f(x, a)`
                self.eval(&piped_call(l, r).ok_or("pipe rhs must be a transform call")?)
            }
            ExprKind::Call { head, pos, named } => {
                // `alias.member(…)` — an IMPORTED `fn`, called like a local
                // (`_lookup_import_fn`). Its body runs in the MODULE's file scope,
                // so a sibling `let` in the library resolves to the LIBRARY's
                // binding even when the importer shadows the name.
                if let ExprKind::Field(base, member) = &head.kind {
                    if let ExprKind::Name(alias) = &base.kind {
                        if let Some(decl) =
                            self.mod_scopes.get(alias).and_then(|m| m.fns.get(member))
                        {
                            return self.call_module_fn(alias, member, &decl, None, pos, named);
                        }
                    }
                }
                let name = head_name(head)?;
                // `_stamp_or_frames` (`evaluator.py:2982`) with NEITHER an `of {…}`
                // block nor an `of [list]` yields the bare `FrameSet` — that is how
                // `let r: FrameSet = ring …` and `place`'s operand get their value.
                // (`place`/`map` are excluded: both REQUIRE an `of` and raise without
                // one, so a bare call keeps erroring exactly as the reference does.)
                // (No `maybe_fn(name)` guard: a user fn named after one of these
                // heads is refused, E-SHADOW-HEAD, so the head is always the
                // builtin here.)
                if matches!(name, "grid" | "linear" | "ring" | "radial") {
                    self.refuse_callable_shadow(name)?;
                    let mut skips = Vec::new();
                    let mats = crate::compile::combinator_stamps(e, self, &mut skips)?;
                    self.skips.append(&mut skips);
                    return Ok(Val::FrameSet(mats));
                }
                self.eval_call(name, pos, named, e.span)
            }
            // `subject @ coord` (opsem §3.8/§3.9): a `surf @ (u,v)` seats a Frame via
            // the surface's chart; `surf @ (a..b,c..d)` restricts to a SubSurf.
            ExprKind::At(base, coord) => self.eval_at(base, coord),
            // A trailing relation clause. The static geo subset only consumes
            // `<selector> on <solid>` → a `SurfaceSel` mount value.
            // `<layout> on S` with no body is the FrameSet of its seats, for `place`
            ExprKind::Clause { word, .. }
                if (word == "on" && crate::compile::chart_mount_of(e).is_some())
                    || crate::compile::rail_mount_of(e).is_some() =>
            {
                let mut skips = Vec::new();
                let mats = crate::compile::combinator_stamps(e, self, &mut skips)?;
                self.skips.append(&mut skips);
                Ok(Val::FrameSet(mats))
            }
            ExprKind::Clause { .. } => self.eval_clause(e),
            // A parameterless `{ … result … }` is a BLOCK BODY (the reference parses
            // it as `A.Block`, evaluated by `_ev_Block`) — the shape a `fn f() = {…}`
            // body takes here, since `fn_stmt` parses its body with plain `expr()`.
            // A closure WITH binders (`{ i -> … }`) is a combinator body: its host
            // consumes the AST directly and it is never evaluated as a value.
            ExprKind::Closure { params, body } if params.is_empty() => self.eval_block(body),
            // `<instance>.<port>` (`_ev_FieldAcc`, `evaluator.py:266`) — a rigged
            // instance's own mount handle read as a VALUE, which is what
            // `inst.face @ (u, v)` needs. A FRAME port is a seat; a REGION port is
            // the posed Surface the `@` charts. An AXIS or POINT port has no `Val`
            // of its own here, so it keeps the fallthrough error: the seat pass
            // reads those two through `instance_port_geom`, on the `to:` arm.
            ExprKind::Field(base, member) => {
                if let ExprKind::Name(id) = &base.kind {
                    // `alias.member` — a `let`/`def` of an imported module, in the
                    // module's own scope
                    if self.mod_scopes.get(id).is_some_and(|m| m.defs.contains_key(member)) {
                        return self.module_value(id, member);
                    }
                    match self.inst_ports.get(id).and_then(|r| r.mount(member)) {
                        Some(crate::compile::AnchorGeom::Frame { origin, normal, up, right }) => {
                            return Ok(Val::Frame {
                                origin: *origin,
                                normal: *normal,
                                up: *up,
                                right: *right, x: None,
                            })
                        }
                        Some(
                            crate::compile::AnchorGeom::Region(g)
                            | crate::compile::AnchorGeom::Rail(g),
                        ) => return Ok(Val::Geo(g.clone())),
                        Some(&crate::compile::AnchorGeom::Segment { a, b }) => {
                            return Ok(segment_val(a, b, None))
                        }
                        _ => {}
                    }
                }
                // Frame-basis selector on a LOCAL binding — `deck.origin`,
                // `pf.normal` — mirrors `_ev_FieldAcc`'s 5-tuple dispatch
                // (`evaluator.py:344–353`): evaluate the base and, if it is a
                // seated Frame (an `anchor`/`let` built from `frame`/`pivot`/a
                // charted `@ center`/…), read the member off it. AF-21: this was
                // previously handled ONLY at the joint `to:` top level
                // (`compile::eval_joint_target`/`mate_target`), so a Field access
                // nested inside another expression — `deck.origin + (…)` building
                // a second anchor — fell through to the instance-port arm above
                // and failed even though `deck` itself evaluates fine. `.origin`/
                // `.pos` is a plain point; `.normal`/`.axis`/`.up`/`.right` is an
                // axis, and a vector position reads its direction (AF-414).
                if matches!(member.as_str(), "origin" | "pos") {
                    if let Ok(Val::Frame { origin, x, .. }) = self.eval(base) {
                        // an exact frame gives its exact origin (ruling Q15)
                        if let Some(x) = x {
                            return Ok(Val::Vec(NumVec::from_nums(crate::exactnum::nums3(&x[0]).to_vec())));
                        }
                        return Ok(Val::Vec(NumVec::from(origin.to_vec())));
                    }
                }
                let base = match (self.eval(base)?, member.as_str()) {
                    (Val::Frame { origin, normal: dir, .. }, "normal" | "axis")
                    | (Val::Frame { origin, up: dir, .. }, "up")
                    | (Val::Frame { origin, right: dir, .. }, "right") => {
                        return Ok(Val::Axis { origin, dir })
                    }
                    (v, _) => v.direction(),
                };
                match (base, member.as_str()) {
                    // a component of a point or a vector, exact when it is exact
                    (Val::Vec(v), "x" | "y" | "z") if v.count() == 3 => {
                        let i = usize::from(member.as_bytes()[0] - b'x');
                        Ok(Val::Num(v.nums()[i].clone()))
                    }
                    // a named side of a surface (§3.8)
                    (Val::Geo(g), "front" | "back") if is_surface_value(&g) => {
                        Ok(Val::Geo(Box::new(Geo::SideRef { base: Some(g), side: member.clone() })))
                    }
                    _ => Err(format!("cannot evaluate member access '.{member}'")),
                }
            }
            _ => Err(format!("{} is not a value in this position", crate::sem::phrase(e))),
        }
    }

    /// `_ev_At` (`evaluator.py:373`), flat slice: `surf @ (u,v)` → a seated Frame
    /// (or a SubSurf for a range coord). Derived `@ center`/`@ axis` anchors and
    /// `path @ t` are outside this slice.
    fn eval_at(&mut self, base: &Expr, coord: &Expr) -> Result<Val, String> {
        // Derived anchors: `<base> @ center|centre|centroid|axis` MEASURE the geometry
        // → a Frame (`_ev_At`, evaluator.py:373). Ported slice: `@ center|centre` on a
        // charted surface (the face-centre seat — IDENTICAL to `surf @ (0.5,0.5)`) and a
        // charted mark's centre. `@ centroid`/`@ axis` (the flattened-centroid / geo-axis
        // frames) stay outside the flat-chart slice.
        if let ExprKind::Name(id) = &coord.kind {
            if matches!(id.as_str(), "center" | "centre" | "centroid" | "axis") {
                let baseval = self.eval(base)?;
                // `<mark> @ center` — anchor a charted mark at its chart centre.
                if let Val::Mark(m) = &baseval {
                    let mut nm = m.clone();
                    nm.u = 0.5;
                    nm.v = 0.5;
                    return Ok(Val::Mark(nm));
                }
                // A surface's `center` = its chart (0.5,0.5) seat: real face normal +
                // in-plane tangents (up = t_v, right = t_u), matching the reference
                // 5-tuple `("frame", o, nrm, tv, tu)`. A degenerate zero-normal sample
                // falls through to the un-ported centroid frame (→ Err).
                if matches!(id.as_str(), "center" | "centre") {
                    if let Val::Geo(g) = &baseval {
                        if is_surface_value(g) && !chart::is_solid_loft(g) {
                            let ch = chart::surface_chart(g);
                            if !ch.charted {
                                return Err(format!(
                                    "E-CAP: surface is not charted — {}",
                                    ch.reason
                                ));
                            }
                            let (o, n, tu, tv) = ch.sample(0.5, 0.5);
                            if n[0] * n[0] + n[1] * n[1] + n[2] * n[2] > 1e-12 {
                                // §3.9: land the seat on the RELIEVED surface
                                // (`evaluator.py:399`). Identity during part-expr eval
                                // (no footprints yet); LIVE for an attach `to:` target
                                // or a joint anchor evaluated after the relief pass —
                                // this is the path `control_pedestal`'s `attach housing
                                // to:(column_top @ center)` takes.
                                let o = self.relieved(o, n);
                                return Ok(Val::Frame {
                                    origin: o,
                                    normal: n,
                                    up: tv,
                                    right: tu, x: None,
                                });
                            }
                        }
                    }
                }
                // `@ axis` — the geo's generating axis (local +Z of a cyl/cone/…)
                // measured through the transform stack, as a Frame seated at the
                // axis origin. `@ centroid`/`@ center` on a non-surface geo, and an
                // `@ axis` with no measurable axis, fall back to the AABB-centroid
                // frame (`_ev_At`, evaluator.py:401–405).
                if let Val::Geo(g) = &baseval {
                    if id.as_str() == "axis" {
                        if let Some((o, d)) = crate::geom::geo_axis(g) {
                            return Ok(make_frame_val(o, d));
                        }
                    }
                    // the exact centroid of exact bounds (ruling Q15)
                    let c = crate::extent::centre(g);
                    return make_frame_num(&c, &[Num::int(0), Num::int(0), Num::int(1)], None);
                }
                return Err(
                    "`@ center` and `@ axis` need geometry before the `@`".into(),
                );
            }
        }
        let baseval = self.eval(base)?;
        // `<mark> @ (u%,v%)` — anchor a charted mark in its host chart (§3.9). A
        // LAYOUT distribution (`@ (linear/grid/…)`) is deferred (the profile-first
        // form is retired in the reference anyway; layout-first is the live path).
        if let Val::Mark(m) = &baseval {
            if let Some((u, v)) = self.mark_anchor(coord)? {
                let mut nm = m.clone();
                nm.u = u;
                nm.v = v;
                return Ok(Val::Mark(nm));
            }
            return Err(
                "a charted mark anchors at a POINT — `@ (u%,v%)` or `@ center` (§3.9)".into(),
            );
        }
        if let Val::Geo(g) = &baseval {
            if is_surface_value(g) {
                if let Some(f) = self.surface_at(g, coord)? {
                    return Ok(f);
                }
            }
            // `path @ t` / `tube @ t` (`_ev_At`, `evaluator.py:425–431`) — a SCALAR
            // fraction along a 1-D spine → an oriented Frame (point + unit tangent).
            // `@ 0.5` is the midpoint.
            //
            // The reference guards on `not isinstance(n.coord, A.Range)` and then
            // falls through to `return base` when the value has no spine or the
            // coord is not a number. This port keeps its OWN fall-through (the Err
            // below) for those cases: `return base` would silently pass an unported
            // `@` construct through as its own base, forging a wire the reference
            // never emits on the constructs that ARE still missing. Only the branch
            // that actually samples is ported, and it is byte-identical.
            //
            // Landed with the joint layer's `mount_kind:"path-sample"` /
            // `"surface-sample"` classification (`ir.py:1054`/`:1080`) — alone this
            // moves `coolant_loop` and `seat_joint_probe` SKIP→FAIL, because those
            // shapes then compile but their joint mount stays unclassified.
            if !matches!(coord.kind, ExprKind::Range(..)) {
                if let Some(pts) = chart::geo_path_pts(g) {
                    if !pts.is_empty() {
                        if let Val::Num(t) = self.eval(coord)? {
                            // the exact `@ t` (spec §3.7.1), with the sampled
                            // polyline as the fallback (`Env::_path_at`).
                            let exact = curve::path_sample_at(chart::geo_path_pieces(g), t.f());
                            if let Some((p, tan)) =
                                exact.or_else(|| crate::pathmath::sample_polyline(&pts, t.f()))
                            {
                                // the law stands in the frame of a posed sweep's own rail
                                let (body, _) = chart::peel_xf(g);
                                let swept = matches!(body, Geo::Sweep { .. });
                                let rail: &Geo = if swept { body } else { g };
                                let own = chart::geo_path_pts(rail).unwrap_or_default();
                                if !matches!(body, Geo::Sweep { up: Some(_), .. }) {
                                    if let Some(t) = rail_direction(rail, &own) {
                                        let at = crate::token::Span { end: coord.span.end, ..base.span };
                                        crate::frame_reads::note(crate::frame_reads::Kind::Rail, at, t);
                                    }
                                }
                                return Ok(rail_frame(g, &pts, t.f(), p, tan));
                            }
                        }
                    }
                }
            }
        }
        // `edge @ lo..hi` — a part of an edge of a solid. The range can have a name.
        let node = self.follow(coord).0;
        let (is_vec, is_range) =
            (matches!(node.kind, ExprKind::Vec(_)), matches!(node.kind, ExprKind::Range(..)));
        if let Val::Geo(g) = &baseval {
            if let Geo::Edges { child, by, vec, other, index, span } = &**g {
                let part = match self.eval(coord)? {
                    Val::Vec(v) if !is_vec && v.len() == 2 => [v[0], v[1]],
                    _ => {
                        return Err("`edge @ t` as a POINT is not built: only the mesh knows where \
                                    the edge is. A range is a selector, `edge @ 0.3..0.7`; for a \
                                    point use a face, `top @ (u, v)`"
                            .into())
                    }
                };
                let [lo, hi] = in_order(part)?;
                let [a, b] = span.unwrap_or([0.0, 1.0]);        // a part of a part
                return Ok(Val::Geo(Box::new(Geo::Edges {
                    child: child.clone(),
                    by: by.clone(),
                    vec: *vec,
                    other: other.clone(),
                    index: *index,
                    span: Some([a + (b - a) * lo, a + (b - a) * hi]),
                })));
            }
            if is_range {
                let Val::Vec(v) = self.eval(coord)? else { return Err(PART_OF_PATH.into()) };
                return part_of_path(g, in_order([v[0], v[1]])?);
            }
        }
        Err(format!(
            "`@` with a coordinate needs a Surface or a Path before it, and this is {}. For a \
             face of a solid write `(planar(normal: (0, 0, 1)) on s) @ (u, v)`",
            baseval.noun()
        ))
    }

    /// `_coord_pair` (`evaluator.py`): the two components of an `@` coordinate, or
    /// `None` if it is not a pair: a literal `(u, v)`, or an expression whose value
    /// is two numbers. A `lo..hi` also has the value of a pair, so a range is told
    /// by its syntax.
    fn coord_pair(&mut self, coord: &Expr) -> Result<Option<Vec<Val>>, String> {
        let (node, at) = self.follow(coord);
        match &node.kind {
            ExprKind::Vec(items) if items.len() == 2 => self
                .in_scope(at, |env| items.iter().map(|it| env.eval(it)).collect::<Result<_, _>>())
                .map(Some),
            ExprKind::Vec(_) | ExprKind::Range(..) => Ok(None),
            _ if matches!(
                clause_head_name(&node),
                Some("linear" | "grid" | "ring" | "radial")
            ) =>
            {
                Ok(None)
            }
            _ => Ok(match self.eval(coord)? {
                Val::Vec(t) if t.len() == 2 => {
                    Some(vec![Val::Num(t.num(0)), Val::Num(t.num(1))])
                }
                _ => None,
            }),
        }
    }

    /// `_surface_at` (`evaluator.py:491`): `surf @ (u,v)` → Frame; `surf @ (a..b,c..d)`
    /// → SubSurf. `None` if the coord is not a 2-tuple (let the caller fall through).
    fn surface_at(&mut self, surf: &Geo, coord: &Expr) -> Result<Option<Val>, String> {
        let Some(vals) = self.coord_pair(coord)? else {
            return Ok(None);
        };
        let is_range = |v: &Val| matches!(v, Val::Vec(t) if t.len() == 2);
        let ranges: Vec<bool> = vals.iter().map(is_range).collect();
        if ranges.iter().all(|&r| r) {
            let (u0, u1) = match &vals[0] {
                Val::Vec(t) => (t[0], t[1]),
                _ => unreachable!(),
            };
            let (v0, v1) = match &vals[1] {
                Val::Vec(t) => (t[0], t[1]),
                _ => unreachable!(),
            };
            return Ok(Some(Val::Geo(Box::new(Geo::SubSurf {
                base: Some(Box::new(surf.clone())),
                u0,
                u1,
                v0,
                v1,
            }))));
        }
        if !ranges.iter().any(|&r| r) {
            let u = vals[0].as_f64()?;
            let v = vals[1].as_f64()?;
            require_finite_uv(u, v)?;
            let ch = chart::surface_chart(surf);
            if !ch.charted {
                return Err(format!("E-CAP: surface is not charted — {}", ch.reason));
            }
            let (o, n, tu, tv) = ch.sample(u, v);
            // reference `("frame", o, nrm, tv, tu)`: up = t_v, right = t_u, with the
            // origin landed on the RELIEVED surface (`evaluator.py:512`) — identity
            // during part-expr eval, live once the §3.9 pass has published footprints.
            let o = self.relieved(o, n);
            return Ok(Some(Val::Frame {
                origin: o,
                normal: n,
                up: tv,
                right: tu, x: None,
            }));
        }
        Err("surface @ — give a point `(u,v)` or a sub-range `(a..b,c..d)`".into())
    }

    /// `_mark_anchor` (`evaluator.py:821`): `(u,v)` if `coord` is a mark anchor — a
    /// 2-point `(u,v)` (percents/floats, no range) or the word `center` — else None.
    fn mark_anchor(&mut self, coord: &Expr) -> Result<Option<(f64, f64)>, String> {
        if let ExprKind::Name(id) = &coord.kind {
            if id == "center" || id == "centre" {
                return Ok(Some((0.5, 0.5)));
            }
        }
        match self.coord_pair(coord)?.as_deref() {
            Some([Val::Num(u), Val::Num(v)]) => {
                require_finite_uv(u.f(), v.f())?;
                Ok(Some((u.f(), v.f())))
            }
            _ => Ok(None),
        }
    }

    /// `_relief_owner` (`evaluator.py:3736`): the PART a mark's host chain lands on.
    /// Walk `subject` → its mark defn → the mark's `on <face>` host → chase name
    /// bindings + `on`-clause hosts to a declared part (max 16 hops).
    fn relief_owner(&self, subject: &Expr, part_names: &std::collections::HashSet<&str>) -> Option<String> {
        let mut node = subject;
        for _ in 0..16 {
            match &node.kind {
                ExprKind::At(base, _) => node = base,
                ExprKind::Pipe(base, _) => node = base,
                // `<layout> … on <host> of { profile }` — a DISTRIBUTED mark. The
                // reference AST is ONE `A.Call` whose `clause_expr["on"]` is read
                // directly; the Rust AST nests `of` OUTSIDE `on`, so descend through
                // the `of` clause to reach the same `on`.
                ExprKind::Clause { word, head, .. } if word == "of" => node = head,
                // `<sel> on <host>` — descend to the host (unwrap an inner `@`).
                ExprKind::Clause { word, arg, .. } if word == "on" => {
                    node = match &arg.kind {
                        ExprKind::At(b, _) => b,
                        _ => arg,
                    };
                }
                ExprKind::Name(id) => {
                    if part_names.contains(id.as_str()) {
                        return Some(id.clone());
                    }
                    node = self.defs.get(id.as_str())?;
                }
                _ => return None,
            }
        }
        None
    }

    /// The §3.9 relief pass (`_apply_reliefs`), FULL: `_resolve_relief` records →
    /// `_merge_identical_marks` (identical outlines sum depth) → coincident-outline
    /// refusal → interaction grouping (transitive closure of "not disjoint" per host
    /// part). A single-member group grafts one `Op(union|diff, host, MeshData)` via
    /// `_relief_mesh` (the conform-grid path); a multi-member group runs the exact
    /// 2-D region arrangement (`_apply_relief_group` → `arrange.region_meshes`),
    /// yielding ≤2 solids (a RAISED union + a CUT difference). Wraps are returned in
    /// group order, so the caller nests the `Op`s deterministically. `src` feeds the
    /// byte→line/col mapper for the group path's per-face `MeshData` spans.
    pub fn eval_reliefs(
        &mut self,
        part_names: &[String],
        src: &str,
    ) -> Result<Vec<ReliefWrap>, String> {
        let names: std::collections::HashSet<&str> =
            part_names.iter().map(String::as_str).collect();
        let mut recs: Vec<GroupRec> = Vec::new();
        // reborrow: iterate a snapshot of the relief statements (self.body is 'a).
        // `span` rides along for the group path's per-face `MeshData` spans.
        let reliefs: Vec<(&str, &Expr, Option<&Expr>, crate::token::Span)> = self
            .body
            .iter()
            .filter_map(|st| match &st.kind {
                StmtKind::Relief {
                    kind,
                    subject,
                    depth,
                    ..
                } => Some((kind.as_str(), subject, depth.as_ref(), st.span)),
                _ => None,
            })
            .collect();
        for (kind, subject, depth_expr, span) in reliefs {
            let mark = match self.eval(subject)? {
                Val::Mark(m) => *m,
                Val::Geo(g) if crate::loft::is_empty(&g) => continue, // a layout of ∅
                _ => {
                    return Err(format!(
                        "{kind} target must be a charted mark (`surface m = disc(r) on <face> @ (u%,v%)`)"
                    ))
                }
            };
            let owner = self.relief_owner(subject, &names).ok_or_else(|| {
                format!("{kind}: the mark's `on <face>` selector must reference a declared part")
            })?;
            let ch = relief::chart_host(&mark.host);
            if !ch.charted {
                return Err(format!("E-CAP: cannot mark this face — {}", ch.reason));
            }
            let depth = self
                .eval(depth_expr.ok_or_else(|| format!("{kind} needs depth:"))?)?
                .as_f64()?;
            if depth <= 0.0 {
                return Err(format!("{kind} depth must be positive"));
            }
            // `_span_of(st)` = (line, col, end_line, end_col) via the byte→line/col
            // mapper (matches `ir.py::_src`), the group path's per-face `MeshData` span.
            let (l, c) = crate::compile::byte_to_linecol(src, span.start);
            let (el, ec) = crate::compile::byte_to_linecol(src, span.end);
            // `_resolve_relief` yields ONE record PER ANCHOR (a per-anchor mark clone),
            // all sharing the statement span so `finish <mark>` still paints every copy
            // — the §3.9 region law composes them. A single-anchor mark yields exactly
            // one instance, so this is the old path unchanged.
            let name = match &subject.kind {
                ExprKind::Name(n) => n.as_str(),
                _ => "?",
            };
            for (sticker, mg) in placed_marks(&ch, &mark, name, true)? {
                // `Chart` boxes its sample/contains closures and so is not `Clone`; it is a
                // pure function of the host Geo and of the anchor, so each record charts the
                // SAME host again (the reference shares one object, with equal values)
                let own = || match &sticker {
                    Some(st) => st.chart(),
                    None => relief::chart_host(&mark.host),
                };
                let mut fp = relief::relief_footprint(&own(), &mg, depth, kind);
                fp.sticker = sticker.clone();
                recs.push(GroupRec {
                    name: name.to_string(),
                    kind: kind.to_string(),
                    owner: owner.clone(),
                    ch: own(),
                    mg,
                    depth,
                    fp,
                    host: (*mark.host).clone(),
                    spans: vec![json!([l, c, el, ec])],
                });
            }
        }

        // `_merge_identical_marks`: reliefs whose footprints have IDENTICAL outlines
        // (same mark embossed AND engraved, or re-raised) merge into one record —
        // dz sums, spans concatenate; records whose merged |dz| ≤ 1e-12 drop.
        {
            let mut out: Vec<usize> = Vec::new();
            let mut drop = vec![false; recs.len()];
            for i in 0..recs.len() {
                let mut merged = false;
                for &oi in &out {
                    let (a, b) = (&recs[oi], &recs[i]);
                    if a.owner != b.owner {
                        continue;
                    }
                    let fa = &a.fp;
                    let fb = &b.fp;
                    if fa.kind == fb.kind
                        && (fa.hw - fb.hw).abs() < 1e-12
                        && (fa.hh - fb.hh).abs() < 1e-12
                        && match (&fa.region, &fb.region) {
                            (Some(g), Some(h)) => g.coarse == h.coarse,
                            _ => true,
                        }
                        && (fa.kind == "disc"
                            || (0..3).all(|k| (fa.tu[k] - fb.tu[k]).abs() < 1e-9))
                        && (0..3).all(|k| (fa.o[k] - fb.o[k]).abs() < 1e-9)
                        && (0..3).all(|k| (fa.n[k] - fb.n[k]).abs() < 1e-9)
                    {
                        let dz = recs[i].fp.dz;
                        let sp = recs[i].spans.clone();
                        recs[oi].fp.dz += dz;
                        recs[oi].spans.extend(sp);
                        drop[i] = true;
                        merged = true;
                        break;
                    }
                }
                if !merged {
                    out.push(i);
                }
            }
            for i in 0..recs.len() {
                if recs[i].fp.dz.abs() <= 1e-12 {
                    drop[i] = true;
                }
            }
            // rebuild recs in original order, minus dropped (stable).
            let mut kept: Vec<GroupRec> = Vec::new();
            for (i, r) in recs.into_iter().enumerate() {
                if !drop[i] {
                    kept.push(r);
                }
            }
            recs = kept;
        }

        // Coincident-outline refusal (`_apply_reliefs`): two marks whose edges run
        // together within the coincidence band make a degenerate step wall — strict
        // mode rejects (this evaluator is strict, matching `compile_ir`).
        for i in 0..recs.len() {
            for j in (i + 1)..recs.len() {
                if recs[i].owner == recs[j].owner
                    && relief::fp_relation(&recs[i].fp, &recs[j].fp, recs[i].host == recs[j].host)
                        == relief::Relation::Coincident
                {
                    return Err(
                        "E-CAP: the outlines of two marks run together — coincident \
                         edges make a degenerate step wall; inset or move one of them"
                            .to_string(),
                    );
                }
            }
        }

        // Interaction groups: transitive closure of "not disjoint" per host part
        // (`_apply_reliefs`). A single-member group is the fast conform-grid path;
        // a multi-member group is the DEFERRED region arrangement.
        let n = recs.len();
        let mut group_of = vec![usize::MAX; n];
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in 0..n {
            let gi = if group_of[i] == usize::MAX {
                let gi = groups.len();
                groups.push(vec![i]);
                group_of[i] = gi;
                gi
            } else {
                group_of[i]
            };
            for j in (i + 1)..n {
                if recs[j].owner != recs[i].owner || group_of[j] != usize::MAX {
                    continue;
                }
                if relief::fp_relation(&recs[i].fp, &recs[j].fp, recs[i].host == recs[j].host) != relief::Relation::Disjoint {
                    groups[gi].push(j);
                    group_of[j] = gi;
                }
            }
        }

        let mut wraps = Vec::new();
        for g in &groups {
            if g.len() == 1 && recs[g[0]].mg.region.is_none() && recs[g[0]].fp.sticker.is_none() {
                // Solitary mark: the fast conform-grid path (`_apply_single_relief`).
                let r = &recs[g[0]];
                // the record's OWN statement span — `_span_of(r["st"])`, which is
                // the FIRST span when `_merge_identical_marks` folded two marks
                // into one record, so the reference's `_prov` and the wire agree.
                let span = r.spans.first().cloned().unwrap_or(Value::Null);
                let mesh = relief::relief_mesh(&r.ch, &r.mg, r.depth, &r.kind, 0.0, &span);
                let op = if r.kind == "emboss" { "union" } else { "diff" };
                wraps.push(ReliefWrap {
                    owner: r.owner.clone(),
                    op: op.to_string(),
                    mesh,
                });
            } else {
                // Interacting marks: the exact §3.9 region arrangement
                // (`_apply_relief_group` → `arrange.region_meshes`) → ≤2 solids.
                for w in Self::apply_relief_group(&recs, g)? {
                    wraps.push(w);
                }
            }
            // `_apply_reliefs` (`evaluator.py:3870`): a group that BUILT publishes
            // its members' footprints into the env's additive height field — in
            // group order, then member order — so every chart sample taken after
            // this pass lands on the relieved surface (`_relieved`). The reference
            // appends only on success (a raising group `continue`s past this in
            // non-strict mode); this port is strict, so a failure has already
            // returned `Err` and the distinction cannot be observed.
            self.relief_footprints
                .extend(g.iter().map(|&i| recs[i].fp.clone()));
        }
        Ok(wraps)
    }

    /// `_apply_relief_group` (`evaluator.py:3911`): interacting marks share a common
    /// 2-D frame (the SAME host surface value, or coplanar flat faces); the exact
    /// footprint arrangement produces ≤2 solids for the whole group (a RAISED union
    /// and a CUT difference), each a `MeshData` lifted back through the chart.
    fn apply_relief_group(
        recs: &[GroupRec],
        g: &[usize],
    ) -> Result<Vec<ReliefWrap>, String> {
        use relief::Fp2d;
        let m0 = &recs[g[0]];
        let owner = m0.owner.clone();
        let same_host = g.iter().all(|&i| recs[i].host == m0.host);

        // (fps2d, lift). `lift(x,y,z)` maps a proto point back to world space.
        let e_guard = |e: f64| if e.abs() > 1e-9 { e } else { 1e-9 };
        let mut fps2d: Vec<Fp2d> = Vec::new();
        // the 2-D frame of a shared chart starts at the first mark when a region is in the
        // group, so the span below is the size of the marks and not how far they are from the
        // corner of the chart
        let sticker = match m0.fp.sticker {
            Some(_) if same_host => {
                let of = |&i: &usize| (recs[i].name.as_str(), &recs[i].fp);
                Some(relief::group_sticker(&g.iter().map(of).collect::<Vec<_>>())?)
            }
            _ => None,
        };
        let shared = sticker.map(|st| st.chart());
        let region = sticker.is_some() || g.iter().any(|&i| recs[i].mg.region.is_some());
        let (ox, oy) = if sticker.is_some() {
            (0.0, 0.0)
        } else if region {
            (m0.mg.u * e_guard(m0.ch.e_u), m0.mg.v * e_guard(m0.ch.e_v))
        } else {
            (0.0, 0.0)
        };
        // lift is chosen per branch; captured data differs, so box it. Borrows the
        // shared chart on the same_host branch, hence the elided lifetime.
        let lift: Box<dyn Fn(f64, f64, f64) -> [f64; 3] + '_> = if let Some(st) = sticker {
            for &i in g {
                fps2d.push(Fp2d {
                    any: true,
                    loops: relief::loops_on_sticker(&recs[i].fp, st),
                    dz: recs[i].fp.dz,
                    spans: recs[i].spans.clone(),
                });
            }
            Box::new(move |x: f64, y: f64, z: f64| -> [f64; 3] {
                let (o, nrm, _tu, _tv) = st.sample(x, y);
                [o[0] + nrm[0] * z, o[1] + nrm[1] * z, o[2] + nrm[2] * z]
            })
        } else if same_host {
            let ch = &m0.ch;
            let e_u = e_guard(ch.e_u);
            let e_v = e_guard(ch.e_v);
            let periodic = ch.domain_u == crate::chart::Domain::Periodic;
            let u0 = m0.mg.u;
            let unwrap = move |u: f64| -> f64 {
                if !periodic {
                    u
                } else {
                    let du = (u - u0) - ((u - u0) + 0.5).floor();
                    u0 + du
                }
            };
            for &i in g {
                let mk = &recs[i].mg;
                let cx = unwrap(mk.u) * e_u - ox;
                let cy = mk.v * e_v - oy;
                fps2d.push(Fp2d {
                    any: mk.region.is_some(),
                    loops: mark_poly_2d(mk, cx, cy, None),
                    dz: recs[i].fp.dz,
                    spans: recs[i].spans.clone(),
                });
            }
            // SAFETY of the borrow: `ch` outlives the arrangement call (region_meshes
            // returns owned protos before lift runs). Re-derive e_u/e_v inside.
            let ch2 = &m0.ch;
            let eu = e_guard(ch2.e_u);
            let ev = e_guard(ch2.e_v);
            Box::new(move |x: f64, y: f64, z: f64| -> [f64; 3] {
                let (o, nrm, _tu, _tv) = ch2.sample((x + ox) / eu, (y + oy) / ev);
                [o[0] + nrm[0] * z, o[1] + nrm[1] * z, o[2] + nrm[2] * z]
            })
        } else {
            // Different selectors: only COPLANAR FLAT faces share a frame exactly.
            let f0 = &m0.fp;
            let (o0, n0, tu0, tv0) = (f0.o, f0.n, f0.tu, f0.tv);
            for &i in &g[1..] {
                let f = &recs[i].fp;
                let ndot = f.n[0] * n0[0] + f.n[1] * n0[1] + f.n[2] * n0[2];
                let d = [f.o[0] - o0[0], f.o[1] - o0[1], f.o[2] - o0[2]];
                let zoff = d[0] * n0[0] + d[1] * n0[1] + d[2] * n0[2];
                if ndot < 0.99999 || zoff.abs() > 1e-6 || f.ztol > 1e-4 || f0.ztol > 1e-4 {
                    return Err(
                        "overlapping marks must share ONE surface — declare a single \
                         `surface` handle for the face and put both marks on it \
                         (cross-selector overlap is exact only on a shared chart or a \
                         flat face)"
                            .to_string(),
                    );
                }
            }
            for &i in g {
                let f = &recs[i].fp;
                let d = [f.o[0] - o0[0], f.o[1] - o0[1], f.o[2] - o0[2]];
                let cx = d[0] * tu0[0] + d[1] * tu0[1] + d[2] * tu0[2];
                let cy = d[0] * tv0[0] + d[1] * tv0[1] + d[2] * tv0[2];
                fps2d.push(Fp2d {
                    any: recs[i].mg.region.is_some(),
                    loops: mark_poly_2d(&recs[i].mg, cx, cy, Some((f, tu0, tv0))),
                    dz: recs[i].fp.dz,
                    spans: recs[i].spans.clone(),
                });
            }
            Box::new(move |x: f64, y: f64, z: f64| -> [f64; 3] {
                [
                    o0[0] + tu0[0] * x + tv0[0] * y + n0[0] * z,
                    o0[1] + tu0[1] * x + tv0[1] * y + n0[1] * z,
                    o0[2] + tu0[2] * x + tv0[2] * y + n0[2] * z,
                ]
            })
        };

        let span2d = {
            let mut mx = 0.0_f64;
            for fp in &fps2d {
                for p in fp.loops.iter().flatten() {
                    mx = mx.max(p.0.abs().max(p.1.abs()));
                }
            }
            let v = mx * 2.0;
            if v == 0.0 {
                1.0
            } else {
                v
            }
        };

        // curvature: sink sagitta + subdivision depth, from the shared chart.
        let (mut sag, mut subdiv, mut strip) = (0.0_f64, 0_i64, 0.0_f64);
        if same_host {
            let ch = shared.as_ref().unwrap_or(&m0.ch);
            let cavg_u = crate::compile::neumaier_sum(fps2d.iter().map(|f| f.loops[0][0].0))
                / (fps2d.len() as f64);
            let e_u = e_guard(ch.e_u);
            let radius = if sticker.is_some() {
                let near: Vec<(f64, f64)> =
                    fps2d.iter().flat_map(|f| f.loops.iter().flatten()).copied().collect();
                near.iter()
                    .step_by((near.len() / 16).max(1))
                    .flat_map(|&(x, y)| {
                        [(0.1, 0.0), (0.0, 0.1)].map(|(i, j)| {
                            relief::curv_radius(ch, x, y, (i * span2d, j * span2d))
                        })
                    })
                    .flatten()
                    .reduce(f64::min)
            } else {
                relief::curv_radius(ch, (cavg_u + ox) / e_u, 0.5, (0.25 * span2d / e_u, 0.0))
            };
            // an edge of the section of a tube is no curvature: `off_chord` below measures it. And next
            // to an edge a flat side is no large curve
            let round = sticker.as_ref().map_or(0.0, |st| st.round());
            let edge = sticker.as_ref().is_some_and(|st| {
                let pts: Vec<_> = fps2d.iter().flat_map(|f| f.loops.iter().flatten()).copied().collect();
                st.is_tube() && st.off_chord(&pts, 0.25 * span2d) > 1e-6 * span2d
            });
            let most = sticker.as_ref().filter(|_| edge).map_or(f64::INFINITY, |st| st.most_round());
            let radius = radius.or(edge.then_some(0.0));
            if let Some(r) = radius.map(|r| r.max(round).min(most)) {
                sag = r * (1.0 - sticker.as_ref().map_or_else(relief::facet_cos, |st| relief::sticker_facet_cos(st)));
                if let Some(l) = sticker.as_ref().and_then(|st| st.size()) {
                    // a side that hardly bends: no facet is longer than the body
                    sag = sag.min(l * l / (8.0 * r));
                }
                let per_turn = if sticker.is_some() { 48.0 } else { 96.0 };
                let step = r * (std::f64::consts::TAU / per_turn);
                let raw = (span2d / 8.0 / step).max(1e-9).log2().ceil() as i64;
                subdiv = raw.clamp(0, 4);
                strip = step;
            }
        }
        // a corner of the section of a tube stands off the flat cells of the relief: the cells
        // get smaller until that is half of the depth, and the sink reaches past it
        let mut off = 0.0;
        if let (Some(st), true) = (sticker.as_ref(), strip > 0.0) {
            let pts: Vec<(f64, f64)> =
                fps2d.iter().flat_map(|f| f.loops.iter().flatten()).copied().collect();
            let shallow = fps2d.iter().map(|f| f.dz.abs()).fold(f64::INFINITY, f64::min);
            loop {
                off = st.off_chord(&pts, std::f64::consts::SQRT_2 * strip);
                if off <= (2.0 * sag).max(0.5 * shallow) || span2d > 12.0 * strip {
                    break;
                }
                strip *= 0.5;
            }
            if off > (2.0 * sag).max(0.9 * shallow) {
                return Err(format!(
                    "E-CAP: a relief lies over a sharp edge of this body, and it is not deep enough to go \
                     round it. Make it at least {:.2} mm deep, or move it off the edge (§3.9)",
                    1000.0 * off / 0.9
                ));
            }
        }
        let maxdepth = fps2d.iter().map(|f| f.dz.abs()).fold(0.0_f64, f64::max);
        let sink = (2.0 * sag).max(off)
            + (relief::COINCIDENCE_EPS_FRAC * span2d).max(0.05 * maxdepth);

        let mut cuts = Vec::new();
        let lift: Box<dyn Fn(f64, f64, f64) -> [f64; 3] + '_> = if region && strip > 0.0 {
            // a group with a region lifts to a wall of flat strips, and the arrangement cuts
            // the cells on their edges
            subdiv = 0;
            let ends = |f: fn(&(f64, f64)) -> f64| {
                let all = || fps2d.iter().flat_map(|fp| fp.loops.iter().flatten()).map(f);
                (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max))
            };
            let ((x0, x1), (y0, y1)) = (ends(|p| p.0), ends(|p| p.1));
            let (y0, y1) = (y0 - 0.01 * span2d, y1 + 0.01 * span2d);
            let (first, last) = ((x0 / strip).floor() as i64 - 1, (x1 / strip).ceil() as i64);
            let edge = move |k: f64| (k + relief::STRIP_PHASE) * strip;
            for k in first..=last {
                let x = edge(k as f64);
                cuts.push([(x, y0), (x, y1)]);
            }
            if let Some(st) = &sticker {
                // a face with two curvatures, or with one that is not along `ŷ`: triangles
                let (x0, x1) = (x0 - 0.01 * span2d, x1 + 0.01 * span2d);
                let (ylo, yhi) = ends(|p| p.1);
                for k in (ylo / strip).floor() as i64 - 1..=(yhi / strip).ceil() as i64 {
                    let y = edge(k as f64);
                    cuts.push([(x0, y), (x1, y)]);
                }
                let (first, last) = ((y0 - x1) / strip, (y1 - x0) / strip);
                for k in first.floor() as i64..=last.ceil() as i64 {
                    let d = k as f64 * strip;
                    let (a, b) = ((x0.max(y0 - d), y0.max(x0 + d)), (x1.min(y1 - d), y1.min(x1 + d)));
                    if a.0 < b.0 {
                        cuts.push([a, b]);
                    }
                }
                let cell = |v: f64| (v / strip - relief::STRIP_PHASE).floor() as i64;
                let (xs, ys) = (ends(|p| p.0), ends(|p| p.1));
                let node = relief::ReliefNodes::new(
                    (*st).clone(),
                    Box::new(edge),
                    [-1.0, 1.0].map(|s| {
                        let far = |f: &Fp2d| if f.dz * s > 0.0 { f.dz * s } else { sink };
                        fps2d.iter().map(far).fold(0.0, f64::max)
                    }),
                    [cell(xs.0), cell(xs.1), cell(ys.0), cell(ys.1)],
                );
                let node = move |i: f64, j: f64, z: f64| node.at(i as i64, j as i64, z);
                Box::new(move |x: f64, y: f64, z: f64| -> [f64; 3] {
                    let (fx, fy) = (x / strip - relief::STRIP_PHASE, y / strip - relief::STRIP_PHASE);
                    let (i, j) = (fx.floor(), fy.floor());
                    let (t, s) = (fx - i, fy - j);
                    let (a, c) = (node(i, j, z), node(i + 1.0, j + 1.0, z));
                    let b = if t >= s { node(i + 1.0, j, z) } else { node(i, j + 1.0, z) };
                    let (hi, lo) = (t.max(s), t.min(s));
                    std::array::from_fn(|q| a[q] * (1.0 - hi) + b[q] * (hi - lo) + c[q] * lo)
                })
            } else {
            Box::new(move |x: f64, y: f64, z: f64| -> [f64; 3] {
                let k = (x / strip - relief::STRIP_PHASE).floor();
                let t = x / strip - relief::STRIP_PHASE - k;
                let (a, b) = (lift(edge(k), y, z), lift(edge(k + 1.0), y, z));
                std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
            })
            }
        } else {
            lift
        };
        let cuts = region.then_some(&cuts[..]);
        let (raised, cut) = relief::region_meshes(&fps2d, span2d, sink, subdiv, cuts, sticker.is_some());

        let mut wraps = Vec::new();
        for (proto, op) in [(raised, "union"), (cut, "diff")] {
            if proto.is_empty() {
                continue;
            }
            // vpool: dedup lifted verts by exact value (Python dict float equality —
            // −0.0 and 0.0 collide, so normalize the sign of zero before the key).
            let mut vpool: std::collections::HashMap<(u64, u64, u64), usize> =
                std::collections::HashMap::new();
            let mut verts: Vec<Value> = Vec::new();
            let mut faces: Vec<Value> = Vec::new();
            let mut spans: Vec<Value> = Vec::new();
            let key = |w: [f64; 3]| -> (u64, u64, u64) {
                let n = |x: f64| (if x == 0.0 { 0.0 } else { x }).to_bits();
                (n(w[0]), n(w[1]), n(w[2]))
            };
            for (pts, span) in &proto {
                let mut fi: Vec<usize> = Vec::with_capacity(pts.len());
                for &(x, y, z) in pts {
                    let w = lift(x, y, z);
                    let k = *vpool.entry(key(w)).or_insert_with(|| {
                        let idx = verts.len();
                        verts.push(json!([w[0], w[1], w[2]]));
                        idx
                    });
                    fi.push(k);
                }
                faces.push(json!(fi));
                spans.push(span.clone());
            }
            wraps.push(ReliefWrap {
                owner: owner.clone(),
                op: op.to_string(),
                mesh: Geo::MeshData {
                    verts: json!(verts),
                    faces: json!(faces),
                    spans: json!(spans),
                },
            });
        }
        Ok(wraps)
    }

    /// The sweep of a point is a path: the smooth curve through its places on the rail
    /// (`evaluator.py::_sweep_point`).
    fn sweep_point(
        &mut self,
        named: &[(String, Expr)],
        p: [f64; 3],
        rail: &Geo,
        pts: &[[f64; 3]],
        up: Option<[f64; 3]>,
    ) -> Result<Val, String> {
        let fr = sweep_law::fractions(pts);
        let mut law = self.sweep_law(named, pts, 4.0 * sweep_law::TURN, true)?;
        if law.is_empty() {
            law = vec![[0.0, 1.0, 1.0, 0.0], [1.0, 1.0, 1.0, 0.0]];
        }
        let rows = sweep_law::merge(&law, &fr);
        let poses = sweep_law::poses(&rows, &fr, &chart::rail_frames(Some(rail), pts, up));
        let ctrl: Vec<[f64; 3]> = rows
            .iter()
            .zip(&poses)
            .map(|((r, _), f)| sweep_law::ring(r, f, &[[p[0], p[1]]])[0])
            .collect();
        Ok(catmull_path(&ctrl))
    }

    /// The `up:` of a sweep. One along the rail at some point has no answer there
    /// (`evaluator.py::_sweep_up`).
    fn sweep_up(
        &mut self,
        named: &[(String, Expr)],
        (pts, ends, turns): (&[[f64; 3]], crate::frame_law::Ends, &[crate::frame_law::Corner]),
        span: crate::token::Span,
    ) -> Result<Option<[f64; 3]>, String> {
        let Some((_, up)) = named.iter().find(|(k, _)| k == "up") else { return Ok(None) };
        let up = self.eval(up)?.v3()?;
        if let Some(why) = crate::frame_law::parallel_up(pts, up, "sweep", ends, turns) {
            return Err(why);
        }
        crate::frame_reads::note_stated("sweep", span, pts, up);
        Ok(Some(up))
    }

    /// The table of `scale:` and `twist:` (`sweep_law::table`), empty with neither.
    fn sweep_law(
        &mut self,
        named: &[(String, Expr)],
        pts: &[[f64; 3]],
        turn: f64,
        point: bool,
    ) -> Result<Vec<sweep_law::Row>, String> {
        let get = |name: &str| named.iter().find(|(k, _)| k == name).map(|(_, v)| v);
        let (scale, twist) = (get("scale"), get("twist"));
        if scale.is_none() && twist.is_none() {
            return Ok(Vec::new());
        }
        let (scale, twist) = (self.rail_fn(scale)?, self.rail_fn(twist)?);
        let mut f = |s: f64| -> Result<[f64; 3], String> {
            let k = match self.law_value(&scale, s)? {
                None => [1.0, 1.0],
                Some(Val::Num(n)) => [n.f(), n.f()],
                Some(Val::Vec(v)) if v.len() == 2 => [v[0], v[1]],
                _ => return Err(RAIL_FN_SORT.into()),
            };
            match self.law_value(&twist, s)? {
                None => Ok([k[0], k[1], 0.0]),
                Some(Val::Num(n)) => Ok([k[0], k[1], n.f()]),
                _ => Err(RAIL_FN_SORT.into()),
            }
        };
        sweep_law::table(&mut f, &sweep_law::fractions(pts), turn, point)
    }

    /// The function of the position on the rail that an argument denotes: a closure, an `Ease`, or
    /// a constant.
    fn rail_fn<'e>(&mut self, e: Option<&'e Expr>) -> Result<RailFn<'e>, String> {
        Ok(match e {
            None => RailFn::None,
            Some(Expr { kind: ExprKind::Closure { params, body }, .. }) if !params.is_empty() => {
                RailFn::Closure(&params[0].0, body)
            }
            Some(e) => match ease::eval_ease(e, self, 0) {
                Some(ease) => RailFn::Ease(ease),
                None => RailFn::Value(self.eval(e)?),
            },
        })
    }

    fn law_value(&mut self, f: &RailFn, s: f64) -> Result<Option<Val>, String> {
        Ok(match f {
            RailFn::None => None,
            RailFn::Value(v) => Some(v.clone()),
            RailFn::Ease(e) => Some(Val::Num(Num::from(e(s)))),
            RailFn::Closure(name, body) => {
                self.push_local(name, Val::Num(Num::from(s)));
                let v = self.eval_block(body);
                self.pop_local();
                Some(v?)
            }
        })
    }

    /// The rail with the `corner:` of a sweep along it, and whether the profile turns at a corner.
    fn sweep_corner(&mut self, named: &[(String, Expr)], profile: &Val, rail: Geo) -> Result<(Geo, bool), String> {
        let Some((_, v)) = named.iter().find(|(k, _)| k == "corner") else { return Ok((rail, false)) };
        let wrong = || format!("E-ARG: {}", crate::vocab::SWEEP_CORNER);
        match crate::signatures::corner_form(v).ok_or_else(wrong)? {
            CornerForm::Miter => Ok((rail, false)),
            CornerForm::Pivot => match profile {
                Val::Geo(g) if !matches!(chart::peel_xf(g).0, Geo::Path { .. }) => Ok((rail, true)),
                _ => Err(format!("E-ARG: {}", crate::vocab::PIVOT_FILLED)),
            },
            CornerForm::Fillet(r) => {
                let Val::Num(r) = self.eval(r)? else { return Err(wrong()) };
                let pieces = match chart::geo_path_pieces(&rail) {
                    Some((p, m)) => curve::transform_pieces(&p, &m),
                    None => line_pieces(&chart::geo_path_pts(&rail).unwrap_or_default()),
                };
                let pieces = crate::rounded::rounded(&pieces, r.f()).map_err(|why| format!("E-ARG: {why}"))?;
                Ok((Geo::Path { pts: json!(curve::sample_pieces(&pieces)), pieces, seg: None }, false))
            }
        }
    }

    /// The path of an `along` clause (`evaluator.py::_rail`): a `Path`, or `Edges`.
    pub(crate) fn rail_value(&mut self, arg: &Expr, head: &str) -> Result<Geo, String> {
        match self.eval(arg)?.geo()? {
            rail @ Geo::Path { .. } => Ok(rail),
            // An `Edges` rail sweeps EACH assembled path (M2 — the
            // group-map rule); a single loop gives one tube. It rides
            // through UNCHANGED — taking its rim points would collapse a
            // twelve-edge wireframe to one polyline.
            rail @ Geo::Edges { .. } => Ok(rail),
            other => {
                let pts = chart::geo_path_pts(&other).ok_or_else(|| {
                    format!("{head} needs a Path rail (`along <path>`)")
                })?;
                let arr: Vec<Value> =
                    pts.iter().map(|p| json!([p[0], p[1], p[2]])).collect();
                // the exact rim, in the frame of `pts`: its samples are no corners
                let pieces = curve::baked_pieces(chart::geo_path_pieces(&other), &pts);
                Ok(Geo::Path {
                    pts: json!(arr),
                    pieces: pieces.unwrap_or_default(),
                    seg: None,
                })
            }
        }
    }

    /// A trailing relation clause. `<planar|cylindrical|conical|spherical|tubular>
    /// on <solid>` → a `SurfaceSel` mount value (`_surface_sel`, `evaluator.py:897`).
    fn eval_clause(&mut self, e: &Expr) -> Result<Val, String> {
        let ExprKind::Clause { word, head, arg } = &e.kind else { return self.eval(e) };
        // `<shape> on <face>` is a mark, and its head need not take an `on` (op-sem §3.9)
        if word == "on" {
            if let Some(m) = self.charted_mark(head, arg)? {
                return Ok(Val::Mark(Box::new(m)));
            }
        }
        check_signature(e, 0)?;
        let word = word.as_str();
        // `panel(s, rows: 2) on f` is `s |> panel(rows: 2) on f`
        if let ExprKind::Call { head: h, pos, named } = &head.kind {
            if !pos.is_empty() && matches!(&h.kind, ExprKind::Name(h) if POSE_HEADS.contains(&h.as_str())) {
                let subj = self.eval(&pos[0])?;
                let (h, pos, named) = (h.clone(), pos[1..].to_vec(), named.clone());
                let call = ExprKind::Call { head: h, pos, named }.spanned(head.span);
                let (word, head, arg) = (word.to_string(), Box::new(call), Box::new(arg.as_ref().clone()));
                let call = ExprKind::Clause { word, head, arg }.spanned(e.span);
                return self.apply_transform(subj, &call);
            }
        }
        // `sweep(profile) along <rail>` → a `Sweep` surface/solid value
        // (`_call_sweep`, `evaluator.py:1569`). The rail is a `Path` (`arc`/
        // `polyline`); a non-Path rail (a `circle`/`rect` filled prim) takes its
        // RIM as the loop (`_geo_path_pts`), matching the reference.
        if word == "along" {
            if let ExprKind::Call { head: h, pos, named } = &head.kind {
                if head_name(h)? == "sweep" {
                    let profile = self.parg(pos, named, 0, "profile")?;
                    let rail = self.rail_value(arg, "sweep")?;
                    if matches!(rail, Geo::Edges { .. }) && named.iter().any(|(k, _)| k != "profile") {
                        return Err("E-ARG: `sweep` along an edge set takes no `scale:`, no `twist:`, \
                                    no `up:` and no `corner:`; sweep along one path"
                            .into());
                    }
                    let (rail, pivot) = self.sweep_corner(named, &profile, rail)?;
                    let on = chart::geo_path_pts(&rail).unwrap_or_default();
                    let [start, end] = chart::rail_ends(Some(&rail), &on);
                    let corners = chart::rail_corners(Some(&rail), &on);
                    let up = self.sweep_up(named, (&on, [start, end], &corners), head.span)?;
                    let round = matches!(&profile, Val::Geo(g) if is_round(g));
                    if up.is_none() && !round {
                        if let Some(t) = rail_direction(&rail, &on) {
                            crate::frame_reads::note_along(crate::frame_reads::Kind::Sweep, head.span, t, &on);
                        }
                    }
                    if let Val::Vec(_) | Val::Frame { .. } = &profile {
                        return self.sweep_point(named, profile.v3()?, &rail, &on, up);
                    }
                    let mut law = self.sweep_law(named, &on, sweep_law::TURN, false)?;
                    if sweep_law::is_plain(&law) {
                        law.clear();
                    }
                    return Ok(Val::Geo(Box::new(Geo::Sweep {
                        profile: Some(Box::new(profile.geo()?)),
                        rail: Some(Box::new(rail)),
                        law,
                        up,
                        start,
                        end,
                        corners,
                        pivot,
                    })));
                }
            }
            return Err("`along` clause expects a `sweep(...)` head".into());
        }
        // `edges from <solid>` — the clause spelling of `edges <solid>`
        // (`_call_edges` reads `n.clause_expr["from"]` FIRST, falling back to
        // `n.pos[0]`). Any `direction:`/`normal:` filter rides on the head call.
        if word == "from" {
            match &head.kind {
                ExprKind::Name(id) if id == "edges" => return self.eval_edges(arg, &[]),
                ExprKind::Call { head: h, named, .. }
                    if matches!(&h.kind, ExprKind::Name(n) if n == "edges") =>
                {
                    let named = named.clone();
                    return self.eval_edges(arg, &named);
                }
                _ => {}
            }
        }
        // `connect <a> <b> with strut …` — the TRUSS combinator (`_call_connect`,
        // `evaluator.py:1610`). The reference reads the member spec off the call's
        // `clause_expr["with"]`; the frozen AST hangs it as a `with` clause on the
        // `connect(...)` head, so unwrap it here and hand both to the same code the
        // bare `connect a b` call form uses.
        if word == "with" {
            if let (Some("connect"), ExprKind::Call { pos, .. }) = (clause_head_name(head), &head.kind) {
                let pos = pos.clone();
                return self.eval_connect(&pos, Some(arg));
            }
        }
        // `mirror(axis:…) of { <raw geo> }` — a raw-geo mirror body evaluates to a
        // `Group` of the original + its reflection, NO rig (the UNIFORM tier of
        // `_call_mirror`). A SUB-SHAPE mirror body is the instance path (compile.rs
        // `combinator_of` → `mirror_stamps` → `::`-PartNodes) and is intercepted
        // before this eval fallthrough, so only a raw-geo body reaches here.
        if word == "of" && matches!(clause_head_name(head), Some("mirror")) {
            return self.eval_mirror_geo(head, arg);
        }
        // `scatter(count:… seed:…) on <surface> of { <raw geo> }` — a seeded random
        // arrangement of a raw-geo element kit over a surface chart, baking a rig-less
        // `G.Group` of posed `Xf(elem, mat)` items (`_call_scatter`, evaluator.py:2796).
        // The AST nests as `Clause{of, head: Clause{on, head: Call{scatter}, arg: S},
        // arg: closure}`, so the `of` head is itself an `on`-clause on a scatter call.
        if word == "of" {
            if let ExprKind::Clause { word: iw, head: ihead, arg: surf } = &head.kind {
                if iw == "on" {
                    if let ExprKind::Call { head: sh, named, .. } = &ihead.kind {
                        if matches!(&sh.kind, ExprKind::Name(n) if n == "scatter") {
                            return self.eval_scatter(named, surf, arg);
                        }
                    }
                }
            }
        }
        // `<grid|linear|ring|radial|place|map> … [on S] of { <raw geo> }` and its
        // `of [a, b, …]` cycle — the RAW-GEO STAMP BRIDGE. A stamp body that
        // instances a SIBLING sub-shape is intercepted upstream by the harvest
        // (`compile.rs::combinator_of` → `::`-PartNodes); everything reaching here
        // is raw geometry, which the reference bakes into a rig-less `G.Group` of
        // posed `Xf(mat, child)` items (`_stamp` → `_stamp_frames`, non-rigged
        // branch). The frames themselves are laid by the SHARED `combinator_stamps`.
        if word == "of" {
            if let Some((layout, charted)) = stamp_head_kind(head) {
                return self.eval_raw_stamp(head, layout, charted, arg);
            }
        }
        // `faces from <halfspace>` → a `Faces` planar-cut surface value
        // (`_call_faces`). The `from` operand feeds `_faces_cut_plane`.
        if word == "from" && matches!(clause_head_name(head), Some("faces")) {
            return self.eval_faces_from(arg);
        }
        if word == "on" {
            // `cap on <solid> at:start|end` / `caps on <solid>` → an END-cap
            // SurfaceSel (`_call_cap` / `_call_caps`), charted by `_cap_on_solid`.
            match clause_head_name(head) {
                Some("cap") => {
                    let host = self.eval(arg)?.geo()?;
                    let end = self.cap_end(clause_head_named(head))?;
                    return Ok(Val::Geo(Box::new(Geo::SurfaceSel {
                        kind: "cap".into(),
                        host: Some(Box::new(host)),
                        params: json!({ "end": end }),
                    })));
                }
                Some("caps") => {
                    let host = self.eval(arg)?.geo()?;
                    return Ok(Val::Geo(Box::new(Geo::SurfaceSel {
                        kind: "caps".into(),
                        host: Some(Box::new(host)),
                        params: json!({}),
                    })));
                }
                _ => {}
            }
            if let Some(kind) = selector_head(head) {
                let host = self.eval(arg)?.geo()?;
                let named: &[(String, Expr)] = match &head.kind {
                    ExprKind::Call { named, .. } => named,
                    _ => &[],
                };
                let mut params = serde_json::Map::new();
                if let Some(e) = named.iter().find(|(k, _)| k == "normal").map(|(_, e)| e) {
                    let v = self.eval(e)?.v3()?;
                    params.insert("normal".into(), vec_json(v));
                }
                if let Some(e) = named.iter().find(|(k, _)| k == "axis").map(|(_, e)| e) {
                    let v = self.eval(e)?.v3()?;
                    params.insert("axis".into(), vec_json(v));
                }
                if let Some(e) = named.iter().find(|(k, _)| k == "direction").map(|(_, e)| e) {
                    let v = self.eval(e)?.v3()?;
                    params.insert("direction".into(), vec_json(v));
                }
                // `facing:` is an enum word read literally from the AST.
                if let Some(Expr {
                    kind: ExprKind::Name(w),
                    ..
                }) = named.iter().find(|(k, _)| k == "facing").map(|(_, e)| e)
                {
                    params.insert("facing".into(), Value::String(w.clone()));
                }
                return Ok(Val::Geo(Box::new(Geo::SurfaceSel {
                    kind: kind.to_string(),
                    host: Some(Box::new(host)),
                    params: Value::Object(params),
                })));
            }
        }
        Err(format!(
            "`{} {word} …` has no meaning in this position",
            crate::sem::render_expr(head)
        ))
    }

    /// `_call_connect` (`evaluator.py:1610`): span one strut per index-paired frame
    /// between two `FrameSet`s → a rig-less `Group` of posed member prims.
    ///
    /// The member is read off the `with` operand through its names ([`Env::follow`]):
    /// `strut(box, t)` or `strut(cyl, t)`, a profile WORD and a thickness.
    fn eval_connect(&mut self, pos: &[Expr], with_arg: Option<&Expr>) -> Result<Val, String> {
        let a = self.eval(&pos[0])?;
        let b = self.eval(&pos[1])?;
        let no = |i| format!("E-SORT: {}", connect_error(i, "another value"));
        let Val::FrameSet(fa) = a else { return Err(no(0)) };
        let Val::FrameSet(fb) = b else { return Err(no(1)) };
        let (mut shape, mut thick) = ("box", 0.08);
        if let Some(w) = with_arg {
            let (w, at) = self.follow(w);
            let (wpos, wnamed) = match call_parts(&w) {
                Some((h, pos, named, _)) if matches!(&h.kind, ExprKind::Name(n) if n == "strut") => {
                    (pos, named)
                }
                _ => return Err(format!("E-ARG: {WITH_STRUT}")),
            };
            if let Some(msg) = signature_error("strut", wpos.len(), wnamed, &[]) {
                return Err(format!("E-ARG: {msg}"));
            }
            let size = wpos.get(1).or(wnamed.first().map(|(_, e)| e));
            if let Some(msg) = strut_error(&wpos[0]) {
                return Err(format!("E-ARG: {msg}"));
            }
            shape = match &wpos[0].kind {
                ExprKind::Name(id) if id == "cyl" => "cyl",
                _ => "box",
            };
            if let Some(t) = size {
                thick = self.eval_in(at, t)?.as_f64()?;
            }
        }
        // `zip` stops at the shorter FrameSet.
        let items = fa
            .iter()
            .zip(fb.iter())
            .map(|(ma, mb)| strut_geo(frame_origin(ma), frame_origin(mb), thick, shape))
            .collect();
        Ok(Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: vec![] })))
    }

    /// `_selector_normal` (`evaluator.py`): the cardinal normal a face-detail
    /// transform selects with, from the `on` operand's `normal:` (else `axis:`,
    /// else +Z). A name stands for its selector. A value that is not a face is
    /// refused: a default normal would move the detail to the top face.
    fn selector_normal(&mut self, head: &str, on: Option<&Expr>) -> Result<[f64; 3], String> {
        const UP: [f64; 3] = [0.0, 0.0, 1.0];
        let Some(on) = on else { return Ok(UP) };
        let (node, at) = self.follow(on);
        let mut sel: &Expr = &node;
        while let ExprKind::Clause { head, .. } = &sel.kind {
            sel = head;
        }
        if selector_head(sel).is_some() {
            let named = clause_head_named(sel);
            for key in ["normal", "axis"] {
                if let Some((_, e)) = named.iter().find(|(k, _)| k == key) {
                    return self.eval_in(at, e)?.v3();
                }
            }
            return Ok(UP);
        }
        if let Val::Geo(g) = self.eval(on)? {
            if let Geo::SurfaceSel { params, .. } = *g {
                let v = ["normal", "axis"].iter().find_map(|k| params.get(*k)?.as_array().cloned());
                let c = |i: usize| v.as_ref().and_then(|v| v.get(i)?.as_f64()).unwrap_or(UP[i]);
                return Ok([c(0), c(1), c(2)]);
            }
        }
        Err(format!(
            "{head}: `on` needs a face selector, e.g. `planar(normal: (0, 0, 1)) on s`"
        ))
    }

    /// `_xf_inset`: a framed plate on the subject's AABB face, four raised bars around a
    /// plate that stands at 0.4 of their depth. `size:` defaults to 0.8 of the face.
    fn xf_inset(
        &mut self,
        subj: Val,
        named: &[(String, Expr)],
        on: Option<&Expr>,
    ) -> Result<Val, String> {
        let normal = self.selector_normal("inset", on)?;
        let Val::Geo(g) = subj else { return Ok(subj) };
        let Some((axis, sign, plane, (u, v), lo, hi)) = face_rect(&g, normal) else {
            return Ok(Val::Geo(g));
        };
        let size = match named.iter().find(|(k, _)| k == "size") {
            Some((_, e)) => match self.eval(e)? {
                Val::Vec(s) if s.len() >= 3 => {
                    return Err("`inset`'s `size:` is a 2-D rect (w, h) on the face — a 3-tuple \
                                has no third axis to price; give `size:(w, h)`"
                        .into())
                }
                Val::Vec(s) if s.len() == 2 => Some((s[0], s[1])),
                Val::Num(_) => return Err(format!("E-SORT: {INSET_SIZE}")),
                _ => None,
            },
            None => None,
        };
        let (w, h) = size.unwrap_or(((hi[u] - lo[u]) * 0.8, (hi[v] - lo[v]) * 0.8));
        let bd = self.named_num(named, "border", 0.05)?.min(w / 2.0 - 1e-3).min(h / 2.0 - 1e-3);
        let depth = self.named_num(named, "depth", 0.04)?;
        let (cu, cv) = ((lo[u] + hi[u]) / 2.0, (lo[v] + hi[v]) / 2.0);
        let (u0, u1, v0, v1) = (cu - w / 2.0, cu + w / 2.0, cv - h / 2.0, cv + h / 2.0);
        let bar = |a, b, c, d, top| face_box(axis, u, v, a, b, c, d, plane, top);
        let top = plane + sign * depth;
        let items = vec![
            *g,
            bar(u0, u1, v0, v0 + bd, top),
            bar(u0, u1, v1 - bd, v1, top),
            bar(u0, u0 + bd, v0 + bd, v1 - bd, top),
            bar(u1 - bd, u1, v0 + bd, v1 - bd, top),
            bar(u0 + bd, u1 - bd, v0 + bd, v1 - bd, plane + sign * depth * 0.4),
        ];
        Ok(Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: vec![] })))
    }

    /// `_xf_panel` (`evaluator.py:1896`): raised panels tiling the subject's AABB
    /// face — `dist:grid` (rows × cols rectangles, the default) or
    /// `dist:voronoi` / `dist:poisson` (organic cells from a Voronoi diagram of the
    /// seeded scatter points). `gap:` is the seam, `depth:` the raise. Additive:
    /// the Group's first item is the SUBJECT itself, untouched.
    fn xf_panel(
        &mut self,
        subj: Val,
        named: &[(String, Expr)],
        on: Option<&Expr>,
    ) -> Result<Val, String> {
        let normal = self.selector_normal("panel", on)?;
        // `_face_rect` returning `None` (an unmeasurable subject) passes the subject
        // straight through — so a non-geo subject must NOT be a hard error here.
        let Val::Geo(g) = subj else { return Ok(subj) };
        let subj_geo = *g;
        let Some((axis, sign, plane, (u, v), lo, hi)) = face_rect(&subj_geo, normal) else {
            return Ok(Val::Geo(Box::new(subj_geo)));
        };
        let gap = self.named_num(named, "gap", 0.04)?;
        let depth = self.named_num(named, "depth", 0.04)?;
        let dist = enum_word(named, "dist", vocab::cell_dist(named));
        let mut items: Vec<Geo> = vec![subj_geo.clone()];
        if dist == "grid" {
            // `max(int(round(x)), 1)` — Python `round` is BANKER'S.
            let rows = self.named_count("panel", named, "rows", 3.0)?.max(1);
            let cols = self.named_count("panel", named, "cols", 3.0)?.max(1);
            vocab::check_copies("panel", &[rows, cols])?;
            let cw = (hi[u] - lo[u] - gap * (cols + 1) as f64) / cols as f64;
            let ch = (hi[v] - lo[v] - gap * (rows + 1) as f64) / rows as f64;
            if cw <= 1e-6 || ch <= 1e-6 {
                return Ok(Val::Geo(Box::new(subj_geo)));
            }
            for rr in 0..rows {
                for cc in 0..cols {
                    let cu = lo[u] + gap + cw / 2.0 + cc as f64 * (cw + gap);
                    let cv = lo[v] + gap + ch / 2.0 + rr as f64 * (ch + gap);
                    items.push(face_box(
                        axis,
                        u,
                        v,
                        cu - cw / 2.0,
                        cu + cw / 2.0,
                        cv - ch / 2.0,
                        cv + ch / 2.0,
                        plane,
                        plane + sign * depth,
                    ));
                }
            }
            return Ok(Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: vec![] })));
        }
        let count = self.named_count("panel", named, "count", 16.0)?.max(1);
        vocab::check_copies("panel", &[count])?;
        let seed = self.named_seed("panel", named)?;
        // `poisson` keeps its own seed distribution; ANY other non-grid word (incl.
        // `voronoi`) draws the `voronoi` relaxed seeds.
        let seed_dist = if dist == "poisson" { "poisson" } else { "voronoi" };
        let seeds = scatter_coords(count, 1.0, seed, seed_dist)?;
        for cell in voronoi_cells(&seeds, (0.0, 0.0, 1.0, 1.0)) {
            let world: Vec<(f64, f64)> = cell
                .iter()
                .map(|&(cu, cv)| (lo[u] + cu * (hi[u] - lo[u]), lo[v] + cv * (hi[v] - lo[v])))
                .collect();
            let inset = inset_convex(&world, gap * 0.5);
            if inset.len() >= 3 {
                items.push(face_poly_prism(&inset, axis, u, v, plane, sign, depth));
            }
        }
        Ok(Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: vec![] })))
    }

    /// `_call_mirror` (`evaluator.py:3857`), the non-rigged (raw-geo) tier: a
    /// `mirror(axis:…) of { … }` body evaluates to `sides = [subj, subj]` (UNIFORM,
    /// no `i:` binder), per-side (`i = 0` original, `1` reflected, when a binder
    /// is present), or per-side from an `of [a, b, …]` list (copy `i` takes
    /// `elems[i % len]`), then `reflect = _mirror_mat(head)` and the Group is
    /// `[sides[0], Xf(reflect, sides[1])]` (original, then reflected). The rigged
    /// branch (a jointed sub-shape body) is handled by the instance harvest, not
    /// here, so this always emits a rig-less, non-stamped `Group`.
    fn eval_mirror_geo(&mut self, head: &Expr, arg: &Expr) -> Result<Val, String> {
        let (side0, side1) = match &arg.kind {
            // `of [a, b]` — the instance ordinal spelled positionally: copy `i`
            // takes `elems[i % len]` (`_stamp_cycle`'s cycling law), so the two
            // sides can be DIFFERENT geometry. The sub-shape tier of the same
            // spelling is `compile::combinator_of`, which already cycles a list.
            ExprKind::List(items) if !items.is_empty() => {
                let s0 = self.eval(&items[0])?;
                let s1 = self.eval(&items[1 % items.len()])?;
                (s0, s1)
            }
            ExprKind::Closure { params, body } => {
                if let Some((name, _)) = params.first() {
                    // AF-14 records the two sides of a BINDER mirror only: a
                    // binder-free `mirror` evaluates its body once and has no
                    // per-copy context to explain. A mirror REFLECTS instead of
                    // laying frames down, so the record carries no frame, and the
                    // raw-geo tier applies no per-copy pose to record either.
                    let rec_file = crate::instance_records::current_file();
                    let side = |this: &mut Self, idx: i64| -> Result<Val, String> {
                        let mut prov = match &rec_file {
                            Some(file) => crate::compile::record_provider(
                                head,
                                params.get(..1).unwrap_or(&[]),
                                idx,
                                file,
                                2,
                                false,
                            ),
                            None => Default::default(),
                        };
                        prov.frame = None;
                        let _rec_copy = crate::instance_records::copy_scope(idx, prov);
                        this.push_local(name, Val::Num(Num::int(idx)));
                        let v = this.eval_block(body);
                        this.pop_local();
                        v
                    };
                    let s0 = side(self, 0)?;
                    let s1 = side(self, 1)?;
                    (s0, s1)
                } else {
                    let subj = self.eval_block(body)?;
                    (subj.clone(), subj)
                }
            }
            _ => return Err("mirror `of` expects a `{ … }` body or an `[a, b, …]` list".into()),
        };
        let reflect = self.mirror_mat(head)?;
        // `_apply_mat(sides[1], reflect)`: a plain geo reflects by wrapping in one
        // outer `Xf(reflect, subj)` — item order is original, then reflected.
        let mirrored = apply_mat_place(side1, reflect, true);
        Ok(Val::Geo(Box::new(Geo::Group {
            items: vec![side0.geo()?, mirrored.geo()?],
            rig: None,
            stamps: vec![],
        })))
    }

    /// The RAW-GEO STAMP BRIDGE — `_stamp_or_frames` (`evaluator.py:2982`) →
    /// `_stamp` (`:2396`) / `_stamp_cycle` (`:2428`) → `_stamp_frames` (`:2438`),
    /// NON-RIGGED branch: evaluate the `of` body once per laid frame, pose it by
    /// that frame's `Frame.mat()` (`_apply_mat` → `Xf(mat, subj)`), and return the
    /// flat `G.Group(items)` — `rig: null`, `stamps: []`. On the wire that is a
    /// PLAIN part (no `InstanceNode`, no assembly edges).
    ///
    /// The frames come from `compile::combinator_stamps`, the same code the
    /// instance harvest uses, so the two paths cannot drift.
    fn eval_raw_stamp(
        &mut self,
        head: &Expr,
        layout: &str,
        charted: bool,
        arg: &Expr,
    ) -> Result<Val, String> {
        if layout == "chain" {
            return self.eval_raw_chain(head, arg);
        }
        // ---- the `of` body: a `{ … }` closure, or an `[a, b, …]` cycle ----
        let body = match &arg.kind {
            // The body is the closure's whole BLOCK: `_stamp`'s `self.eval(closure.body)`
            // hits `_ev_Block`, which pushes its OWN scope over the binder scope and
            // binds the block's `let`/`fn` locals before evaluating the result. A
            // per-copy derivation (`{ i: index -> let phase = gait + i * step … }`)
            // therefore sees both the binder and its own locals.
            ExprKind::Closure { params, body } => {
                StampBody::Closure(params.as_slice(), body.as_ref())
            }
            // `_of_cycle_items` (`evaluator.py:2972`): an `of [a, b, …]` ListLit
            // cycles `elems[idx % len]` per frame, with NO binder. `map` has no
            // cycle form (`_call_map` demands a block via `_closure_arg`).
            ExprKind::List(items) if layout != "map" => {
                if items.is_empty() {
                    return Err("`of []` has no element to stamp".into());
                }
                StampBody::Cycle(items.iter().collect())
            }
            _ => {
                return Err(format!(
                    "`{layout} … of` expects a `{{ … }}` block or an `[a, b, …]` list"
                ))
            }
        };
        // `_call_map` dispatches on its first arg: a NUMBER is the indexed replicator
        // (`_frames_for`'s identity frames), and a collection is the element-wise map.
        if layout == "map" {
            if let (ExprKind::Call { pos, .. }, StampBody::Closure(params, blk)) =
                (&head.kind, &body)
            {
                if let Some(elems) = pos.first().map(|p| self.map_elements(p)).transpose()?.flatten()
                {
                    return self.map_over(elems, params, blk);
                }
            }
        }
        // A CHARTED layout runs `_maybe_distributed_mark` FIRST (`_stamp_or_frames`):
        // when the body evaluates to a bare `disc`/`quad` PROFILE the construct is a
        // DISTRIBUTED CHARTED MARK (§3.9), not a rigid seat — ONE `Val::Mark`
        // carrying every anchor, not N stamps. A Solid/part body returns `None`
        // here and falls through to rigid seat stamping below.
        if charted {
            if let Some(m) = self.maybe_distributed_mark(head, &body)? {
                return Ok(Val::Mark(Box::new(m)));
            }
        }
        // `_stamp_by_port` (`evaluator.py:2537`) — resolved BEFORE the frames, so a
        // non-bare `by:` is reported ahead of any layout fault, as in the reference.
        let by_port = crate::compile::stamp_by_port(head)?;
        // ---- the frames ----
        let mut skips = Vec::new();
        let mats = crate::compile::combinator_stamps(head, self, &mut skips)?;
        self.skips.append(&mut skips);
        // `_stamp` §7.1 (embed ≠ pose): a closure that REFERENCES a `Frame`-sorted
        // binder places its own geometry from the frame, so the stamp gives it the
        // frame but does NOT re-pose (`m = Mat4()`). Merely DECLARING an unread
        // `Frame` binder leaves `frame_placed` false — the copy is posed as usual.
        let frame_placed = match &body {
            StampBody::Closure(params, blk) => {
                let fparams: Vec<&str> = params
                    .iter()
                    .filter(|(_, sort)| sort.as_deref() == Some("Frame"))
                    .map(|(n, _)| n.as_str())
                    .collect();
                !fparams.is_empty() && {
                    // `refgraph.refd_names(closure.body)` walks the WHOLE block —
                    // a Frame binder consumed only inside a `let` local still
                    // frame-places the copy.
                    let refd = refd_names_block(blk);
                    fparams.iter().any(|n| refd.contains(n))
                }
            }
            StampBody::Cycle(_) => false,
        };
        // ---- `_stamp_frames`: pose each copy, in FRAME order ----
        // The AF-14 instance records ride the same loop: one record per laid
        // frame, opened BEFORE the body runs so a nested distribution inside the
        // body extends this copy's path. A no-op unless a caller opened a
        // collector (`crate::instance_records`).
        let rec_file = crate::instance_records::current_file();
        let rec_params: &[(String, Option<String>)] = match &body {
            StampBody::Closure(params, _) => params,
            StampBody::Cycle(_) => &[],
        };
        let mut items = Vec::with_capacity(mats.len());
        let mut total = 0;
        for (idx, f) in mats.iter().enumerate() {
            let mut prov = match &rec_file {
                Some(file) => crate::compile::record_provider(
                    head, rec_params, idx as i64, file, mats.len(), frame_placed,
                ),
                None => Default::default(),
            };
            prov.frame = Some(crate::instance_records::frame_axes(f));
            let _rec_copy = crate::instance_records::copy_scope(idx as i64, prov);
            let val = match &body {
                StampBody::Closure(params, blk) => {
                    // `_bind_stamp_params` (`evaluator.py:2382`): bind EACH declared
                    // param by its SORT — `Frame` → this copy's frame value, anything
                    // else (`index`/sort-less) → the copy index as a float.
                    let mut scope = Frame::default();
                    for (pname, psort) in params.iter() {
                        let v = if psort.as_deref() == Some("Frame") {
                            frame_value(f)
                        } else {
                            Val::Num(Num::int(idx as i64))
                        };
                        scope.insert(pname.clone(), v);
                    }
                    self.locals.push(scope);
                    let v = self.eval_block(blk);
                    self.locals.pop();
                    v?
                }
                StampBody::Cycle(elems) => self.eval(elems[idx % elems.len()])?,
            };
            // The RIGGED branch of `_stamp_frames` (a jointed sub-shape body:
            // `_namespace_rig` + per-copy rig accumulation + a `stamps` payload) is
            // deliberately unported — refuse rather than silently drop the rig.
            if let Val::Geo(g) = &val {
                if matches!(g.as_ref(), Geo::Group { rig: Some(_), .. }) {
                    return Err(
                        "an array of a jointed shape must be the whole value of its part: put \
                         the transform on the shape inside the array"
                            .into(),
                    );
                }
            }
            // `_stamp_frames`' `by:` arm (`evaluator.py:2452`): copy `idx` seats by
            // its own port. A RAW-GEO body carries no rig and so no ports at all —
            // the rigged branch bails above — so the reference's own missing-port
            // raise is the whole of this arm here.
            if let Some(port) = by_port {
                return Err(crate::compile::stamp_port_missing::<()>(
                    port,
                    idx,
                    &std::collections::BTreeMap::new(),
                ));
            }
            let m = if frame_placed { Mat4::ident() } else { f.clone() };
            crate::instance_records::set_placement(crate::instance_records::frame_axes(&m));
            let item = apply_mat_place(val, m, true).geo()?;
            total += item.copies();
            vocab::check_nested_copies(
                crate::compile::call_head_name(head).unwrap_or("place"),
                total,
            )?;
            items.push(item);
        }
        Ok(Val::Geo(Box::new(Geo::Group {
            items,
            rig: None,
            stamps: vec![],
        })))
    }

    /// `_map_elements`: the values that an element-wise `map` visits, or `None` for a
    /// NUMBER (the indexed replicator) and for a `FrameSet` (the domain of `place`).
    fn map_elements(&mut self, arg: &Expr) -> Result<Option<Vec<Val>>, String> {
        let (node, at) = self.follow(arg);
        if let ExprKind::List(items) = &node.kind {
            return items.iter().map(|e| self.eval_in(at, e)).collect::<Result<_, _>>().map(Some);
        }
        match self.eval(arg)? {
            Val::Num(_) | Val::FrameSet(_) => Ok(None),
            Val::Geo(g) => {
                let node = |g: Geo| Val::Geo(Box::new(g));
                match &*g {
                    Geo::Group { items, rig: None, .. } => {
                        Ok(Some(items.iter().cloned().map(node).collect()))
                    }
                    Geo::Group { .. } => Err("`map` over a jointed instance is not built: map \
                                              over a `group([…])` of its solids"
                        .into()),
                    // one deferred node for each face or path: the count is a
                    // measurement of the built solid, in the order that `edges.rs` states
                    Geo::Faces { child, normal, .. } => {
                        let one = |k: usize| Geo::Faces {
                            child: child.clone(),
                            index: k.into(),
                            normal: normal.clone(),
                            cut: Value::Null,
                        };
                        let n = crate::edges::face_count(&g)?;
                        Ok(Some((0..n).map(|k| node(one(k))).collect()))
                    }
                    Geo::Edges { child, by, vec, other, span, .. } => {
                        let one = |k: usize| Geo::Edges {
                            child: child.clone(),
                            by: by.clone(),
                            vec: *vec,
                            other: other.clone(),
                            index: Some(k as i64),
                            span: *span,
                        };
                        let n = crate::edges::edges_paths(&g, &Mat4::IDENT)?.len();
                        Ok(Some((0..n).map(|k| node(one(k))).collect()))
                    }
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// `_map_over`: the body once for each element, with the binder bound to the VALUE.
    /// The body places its own result, so there is no pose.
    fn map_over(
        &mut self,
        elems: Vec<Val>,
        params: &[(String, Option<String>)],
        body: &crate::ast::Block,
    ) -> Result<Val, String> {
        let mut items = Vec::with_capacity(elems.len());
        for elem in elems {
            let mut scope = Frame::default();
            if let Some((name, _)) = params.first() {
                scope.insert(name.clone(), elem);
            }
            self.locals.push(scope);
            let v = self.eval_block(body);
            self.locals.pop();
            items.push(v?.geo()?);
        }
        Ok(Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: vec![] })))
    }

    /// `_call_chain`, the NON-RIGGED branch: each copy stands on the measured top of the
    /// one before it, along +Z. The result is a plain `Group`. The rigged branch is
    /// `compile::harvest_comb_level`.
    fn eval_raw_chain(&mut self, head: &Expr, arg: &Expr) -> Result<Val, String> {
        let ExprKind::Closure { params, body } = &arg.kind else {
            return Err("'chain' needs an `of {...}` block".into());
        };
        let count = built_count("chain", "count", crate::compile::call_arg(head, 0, "count", 0.0, self)?)?;
        vocab::check_copies("chain", &[count])?;
        let gap = crate::compile::call_arg(head, usize::MAX, "gap", 0.0, self)?;
        let rec_file = crate::instance_records::current_file();
        let first = params.get(..1).unwrap_or(&[]);
        let (mut items, mut total, mut top) = (Vec::new(), 0, 0.0f64);
        for idx in 0..count.max(0) {
            let mut prov = match &rec_file {
                Some(file) => {
                    crate::compile::record_provider(head, first, idx, file, count as usize, false)
                }
                None => Default::default(),
            };
            prov.frame = None; // the pose follows the measured body
            let _rec_copy = crate::instance_records::copy_scope(idx, prov);
            let mut scope = Frame::default();
            for (name, _) in first {
                scope.insert(name.clone(), Val::Num(Num::int(idx)));
            }
            self.locals.push(scope);
            let val = self.eval_block(body);
            self.locals.pop();
            let geo = val?.geo()?;
            if matches!(geo, Geo::Group { rig: Some(_), .. }) {
                return Err("a chain of a jointed sub-shape must be the whole value of its \
                            part: put the transform on the part, not on the chain"
                    .into());
            }
            total += geo.copies();
            vocab::check_nested_copies("chain", total)?;
            let (lo, hi) = crate::extent::place_box(&geo).map_or((0.0, 0.0), |(a, b)| (a[2], b[2]));
            let m = Mat4::translate([0.0, 0.0, top - lo]);
            crate::instance_records::set_placement(crate::instance_records::frame_axes(&m));
            items.push(apply_mat_place(Val::Geo(Box::new(geo)), m, true).geo()?);
            top += (hi - lo) + gap;
        }
        Ok(Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: vec![] })))
    }

    /// `_eval_closure_body_at` (`evaluator.py:3003`) generalized over both `of`
    /// spellings: a closure body evaluated with its index binder bound to
    /// `float(idx)` (a sort-less/`index` first param — the same back-compat rule the
    /// seat stamper uses), or the `of [a, b, …]` cycle's `elems[idx % len]` (no
    /// binder). The `Frame` binder stays parts-only in v1.
    fn eval_stamp_body_at(&mut self, body: &StampBody, idx: usize) -> Result<Val, String> {
        match body {
            StampBody::Closure(params, blk) => {
                let mut scope = Frame::default();
                if let Some((pname, _)) = params.first() {
                    scope.insert(pname.clone(), Val::Num(Num::int(idx as i64)));
                }
                self.locals.push(scope);
                let v = self.eval_block(blk);
                self.locals.pop();
                v
            }
            StampBody::Cycle(elems) => self.eval(elems[idx % elems.len()]),
        }
    }

    /// `_as_mark_profile`: the shape and its place when `val` is a flat shape
    /// ([`outline2::profile`]), else `None` (a Solid/part → a rigid seat). One distribution
    /// can mix kinds.
    fn as_mark_profile(val: &Val) -> Result<Option<MarkProfile>, String> {
        let Val::Geo(g) = val else { return Ok(None) };
        outline2::profile(g).map_err(String::from)
    }

    /// `_charted_mark`: `<shape> on <face>`, or `None` when the value before `on` is no flat
    /// shape. An outer `@ (u, v)` moves it (`eval_at`).
    fn charted_mark(&mut self, head: &Expr, face: &Expr) -> Result<Option<Mark>, String> {
        if crate::sem::mark_subject(head).is_none() {
            return Ok(None);
        }
        let val = self.eval(head)?;
        // ∅ on a face is a mark with no copy, as a layout with `count: 0` is
        let empty = matches!(&val, Val::Geo(g) if crate::loft::is_empty(g));
        let (shape, at) = match Self::as_mark_profile(&val)? {
            Some(got) => got,
            None if empty => (Shape::Disc { r: 0.0 }, [0.0; 3]),
            None => return Ok(None),
        };
        let host = Box::new(self.eval(face)?.geo()?);
        Ok(Some(Mark {
            shape,
            at,
            host,
            u: 0.5,
            v: 0.5,
            anchors: empty.then(Vec::new),
            variants: None,
            thetas: None,
            turn: (1.0, 0.0),
        }))
    }

    /// `_maybe_distributed_mark` (`evaluator.py:3029`): `<grid|linear|ring|radial>
    /// … on S of { <profile> }` (or `of [p0, p1, …]`) — embed the profile(s) as ONE
    /// DISTRIBUTED charted mark (§3.9, §4), one instance per chart anchor, reusing
    /// the same chart layout that mounts seats. Returns `None` when the body is a
    /// Solid/part, so the caller falls through to rigid seat stamping.
    ///
    /// Statement order mirrors the reference exactly: host FIRST, then the index-0
    /// probe, then the chart gates, then the layout, then the per-index bodies.
    fn maybe_distributed_mark(
        &mut self,
        head: &Expr,
        body: &StampBody,
    ) -> Result<Option<Mark>, String> {
        let Some((layout, surf_expr, comb_call)) = crate::compile::chart_mount_of(head) else {
            return Ok(None);
        };
        let host = self.eval(surf_expr)?.geo()?;
        // classify by evaluating the body at index 0 (index bound so `of { i -> … }` works)
        let probe = self.eval_stamp_body_at(body, 0)?;
        if matches!(probe, Val::Mark(_)) {
            return Err(NESTED_MARK_PROBE.into());
        }
        // ∅ has no sort, so the first copy with a shape says what the layout holds
        let late = matches!(&probe, Val::Geo(g) if crate::loft::is_empty(g));
        if !late && Self::as_mark_profile(&probe)?.is_none() {
            return Ok(None); // a Solid/part → rigid seat stamping
        }
        let ch = chart::surface_chart(&host);
        if late && !(ch.charted && ch.metric) {
            return Ok(None);
        }
        if !ch.charted {
            return Err(format!("E-CAP: cannot mark this face — {}", ch.reason));
        }
        if !ch.metric && chart::Sticker::new(&ch, 0.5, 0.5).is_none() {
            return Err(relief::no_mark_here(&ch));
        }
        let mut skips = Vec::new();
        let mut coords = crate::compile::chart_mark_coords(layout, comb_call, &ch, self, &mut skips)?;
        // `variants[idx]` — index 0 reuses the probe; every later index re-evaluates.
        let mut variants: Vec<MarkProfile> = Vec::with_capacity(coords.len());
        let mut none: Vec<usize> = Vec::new();
        for (idx, _) in coords.iter().enumerate() {
            let val = if idx == 0 {
                probe.clone()
            } else {
                self.eval_stamp_body_at(body, idx)?
            };
            if matches!(val, Val::Mark(_)) {
                return Err(NESTED_MARK_IDX.into());
            }
            if matches!(&val, Val::Geo(g) if crate::loft::is_empty(g)) {
                none.push(idx);
                continue;
            }
            if late && variants.is_empty() && Self::as_mark_profile(&val)?.is_none() {
                return Ok(None); // the first copy with a shape is a Solid
            }
            let Some(p) = Self::as_mark_profile(&val)? else {
                return Err(format!(
                    "a distributed-mark body must be a flat shape at every \
                     index — index {idx} is not (§3.9)"
                ));
            };
            variants.push(p);
        }
        if late && variants.is_empty() {
            return Ok(None); // no copy has a shape: the value is ∅
        }
        self.skips.append(&mut skips);
        let mut idx = 0..;
        coords.retain(|_| !none.contains(&idx.next().unwrap_or(0)));
        // `count: 0`: a mark with no copy
        if variants.is_empty() {
            variants.extend(Self::as_mark_profile(&probe)?);
        }
        let anchors: Vec<(f64, f64)> = coords.iter().map(|&(u, v, _)| (u, v)).collect();
        let thetas: Vec<f64> = coords.iter().map(|&(_, _, t)| t).collect();
        // `all(p == variants[0] for p in variants)` — FLOAT dict equality, so a
        // signed-zero-only variance still reads uniform and the wire drops `variants`
        // entirely (every instance then takes index 0's params).
        let uniform = variants.iter().all(|p| *p == variants[0]);
        // `thetas if any(abs(t) > 1e-12 for t in thetas) else None` — the ABS and the
        // 1e-12 threshold both matter: a `radial`/`grid`/`linear` layout carries
        // exact zeros and must NOT emit `thetas`, while a `ring` roll always does.
        let any_theta = thetas.iter().any(|t| t.abs() > 1e-12);
        let (shape, at) = variants[0].clone();
        Ok(Some(Mark {
            shape,
            at,
            host: Box::new(host),
            u: anchors.first().map_or(0.5, |a| a.0),
            v: anchors.first().map_or(0.5, |a| a.1),
            anchors: Some(anchors),
            variants: if uniform { None } else { Some(variants) },
            thetas: if any_theta { Some(thetas) } else { None },
            turn: (1.0, 0.0),
        }))
    }

    /// `_call_scatter` (`evaluator.py:2796`): a seeded random arrangement of a raw-geo
    /// element kit over a surface chart. For each `(u,v)` in `_scatter_coords`, sample
    /// the chart, build a tangent-rotated basis (`yaw`: `free`|`quarter`|else 0), pose
    /// `translate(o) @ rot` (× an optional `scale` band), pick an element by hash, and
    /// wrap `Xf(elem, mat)`. Returns a rig-less, non-stamped `Group` (the realizer
    /// drops any rig; scatter geo is always a flat Group). Each sample is landed on
    /// the RELIEVED surface (`evaluator.py:2826`) before the yaw roll — identity in
    /// practice, since a scatter is a part expression and the §3.9 height field is
    /// still empty at that phase, but transcribed rather than assumed.
    fn eval_scatter(
        &mut self,
        named: &[(String, Expr)],
        surf_expr: &Expr,
        of_arg: &Expr,
    ) -> Result<Val, String> {
        use std::f64::consts::{PI, TAU};
        let surf = self.eval(surf_expr)?.geo()?;
        let ch = chart::surface_chart(&surf);
        if !ch.charted {
            return Err(format!("E-CAP: cannot scatter on this surface — {}", ch.reason));
        }
        // count:int(round(12)); density clamped [0,1]; seed is a FLOAT (hash arg).
        let count = self.named_count("scatter", named, "count", 12.0)?;
        vocab::check_copies("scatter", &[count])?;
        let density = self.named_num(named, "density", 1.0)?.clamp(0.0, 1.0);
        let seed = self.named_seed("scatter", named)?;
        let yaw = enum_word(named, "yaw", "quarter");
        let dist = enum_word(named, "dist", "jittered");
        // scale:(lo,hi) → a size band; scale:s → fixed; absent/other → 1..1 (no scale).
        // STRICT-VECTOR-ARITY decision 5 (DECISIONS.md 2026-07-29): `scale:`'s
        // documented form is the (lo, hi) PAIR — a 3rd+ component used to be
        // silently dropped (`t[0], t[1]` never read past index 1). Mirrors
        // `evaluator.py::_call_scatter`'s message word-for-word.
        let (slo, shi) = match named.iter().find(|(k, _)| k == "scale").map(|(_, e)| e) {
            Some(e) => match self.eval(e)? {
                Val::Vec(t) if t.len() > 2 => {
                    return Err(format!(
                        "scatter `scale:` is a (lo, hi) pair — got {} components",
                        t.len()
                    ));
                }
                Val::Vec(t) if t.len() >= 2 => (t[0], t[1]),
                Val::Num(x) => (x.f(), x.f()),
                _ => (1.0, 1.0),
            },
            None => (1.0, 1.0),
        };
        let elems = scatter_elements(of_arg)?;
        if elems.is_empty() {
            return Err("scatter needs an element: `of { e }` or `of [a, b, …]`".into());
        }
        let coords = scatter_coords(count, density, seed, &dist)?;
        let mut items = Vec::with_capacity(coords.len());
        let mut total = 0;
        for (i, (u, v)) in coords.iter().enumerate() {
            let (o, nrm, tu, tv) = ch.sample(*u, *v);
            let o = self.relieved(o, nrm);
            let ih = i as f64;
            let th = match yaw.as_str() {
                "free" => vocab::hash01(&[ih, seed + 5.0]) * TAU,
                "quarter" => ((vocab::hash01(&[ih, seed + 5.0]) * 4.0) as i64) as f64 * (PI / 2.0),
                _ => 0.0,
            };
            let (c_, s_) = (libm::cos(th), libm::sin(th));
            // au = tu·cos + tv·sin ; av = −tu·sin + tv·cos (in-plane rotate by θ).
            let au = [
                tu[0] * c_ + tv[0] * s_,
                tu[1] * c_ + tv[1] * s_,
                tu[2] * c_ + tv[2] * s_,
            ];
            let av = [
                -tu[0] * s_ + tv[0] * c_,
                -tu[1] * s_ + tv[1] * c_,
                -tu[2] * s_ + tv[2] * c_,
            ];
            // rot columns au | av | nrm (row-major, translation-free).
            let rot = Mat4::of([
                    au[0], av[0], nrm[0], 0.0, //
                    au[1], av[1], nrm[1], 0.0, //
                    au[2], av[2], nrm[2], 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ]);
            let mut mat = Mat4::translate(o).matmul(&rot);
            if slo != 1.0 || shi != 1.0 {
                let s = slo + (shi - slo) * vocab::hash01(&[ih, seed + 4.0]);
                mat = mat.matmul(&Mat4::scale([s, s, s]));
            }
            let pick = ((vocab::hash01(&[ih, seed + 9.0]) * elems.len() as f64) as i64) as usize
                % elems.len();
            let picked = match elems[pick] {
                // the whole block, with its `let`s; scatter supplies no binder
                Expr { kind: ExprKind::Closure { body, .. }, .. } => self.eval_block(body)?,
                e => self.eval(e)?,
            };
            let item = apply_mat_place(picked, mat, true).geo()?;
            total += item.copies();
            vocab::check_nested_copies("scatter", total)?;
            items.push(item);
        }
        Ok(Val::Geo(Box::new(Geo::Group {
            items,
            rig: None,
            stamps: vec![],
        })))
    }

    /// `_flatten` (`evaluator.py:3321`) over an already-evaluated value, appending
    /// leaves to `out`. THE ORDER IS LOAD-BEARING — it is the `Weld.items` order on
    /// the wire. A `Group` is recursed into (so a combinator's copies fold in place
    /// and the Group's `rig`/`stamps` are dropped, exactly as the reference does),
    /// a `FrameSet` is DROPPED ENTIRELY, everything else is a leaf.
    ///
    /// (The reference also recurses a plain Python `list`; a list LITERAL argument
    /// is expanded by the caller, since Rust's `eval` has no list value.)
    fn flatten_val(v: Val, out: &mut Vec<Geo>) -> Result<(), String> {
        match v {
            Val::FrameSet(_) => Ok(()),
            Val::Geo(g) => {
                Self::flatten_geo(*g, out);
                Ok(())
            }
            other => Err(format!("expected geometry, got {}", other.noun())),
        }
    }

    fn flatten_geo(g: Geo, out: &mut Vec<Geo>) {
        match g {
            Geo::Group { items, .. } => {
                for it in items {
                    Self::flatten_geo(it, out);
                }
            }
            leaf => out.push(leaf),
        }
    }

    /// The shared body of `weld`/`fuse` (`_call_weld`, `evaluator.py:3335`): each
    /// positional is evaluated and FLATTENED into one bundle. `fillet:` is
    /// `float(self.named(n, "fillet", 0.0) or 0.0)` — the `or` collapses a missing
    /// key and a literal `0.0` to the same 0.0, so a plain default read matches.
    fn weld_items(&mut self, pos: &[Expr]) -> Result<Vec<Geo>, String> {
        let mut items: Vec<Geo> = Vec::new();
        for p in pos {
            // `weld [a, b]` — the reference evaluates the ListLit to a Python list
            // and `_flatten` recurses it; Rust has no list value, so expand here.
            let (node, at) = self.follow(p);
            if let ExprKind::List(elems) = &node.kind {
                for it in elems {
                    let v = self.eval_in(at, it)?;
                    Self::flatten_val(v, &mut items)?;
                }
                continue;
            }
            let v = self.eval(p)?;
            Self::flatten_val(v, &mut items)?;
        }
        Ok(items)
    }

    /// A named arg of `head` that counts things.
    fn named_count(&mut self, head: &str, named: &[(String, Expr)], key: &str, default: f64) -> Result<i64, String> {
        built_count(head, key, self.named_num(named, key, default)?)
    }

    /// `_seed_of`: the number of the `seed:` of `head`. A value with a fraction is an error.
    fn named_seed(&mut self, head: &str, named: &[(String, Expr)]) -> Result<f64, String> {
        let v = self.named_num(named, "seed", 0.0)?;
        built_count(head, "seed", v).map(|_| v)
    }

    /// A named scalar arg by colon-key (`self.named(n, key, default)`), evaluated.
    fn named_num(&mut self, named: &[(String, Expr)], key: &str, default: f64) -> Result<f64, String> {
        match named.iter().find(|(k, _)| k == key).map(|(_, e)| e) {
            Some(e) => self.eval(e)?.as_f64(),
            None => Ok(default),
        }
    }

    /// `_mirror_mat` (`evaluator.py:3314`): the reflect stamp for
    /// `mirror(axis:x|y|z)` (a named principal axis) or `mirror(normal:(v))` (ANY
    /// plane orientation), optionally conjugated by `at:(p)` — a POINT on the
    /// mirror plane (`T(p)·H·T(−p)`; absent = a plane through the origin).
    ///
    /// CARDINAL planes (axis:, or a normal with exactly one non-zero component)
    /// keep the exact diagonal scale matrix — a WIRE-BYTE contract, not an
    /// optimization: a naive Householder on a cardinal n̂ writes `-0.0`
    /// off-diagonals (−2·1·0), and the sign is observable in the IR wire
    /// (pyjson prints `-0.0`; hinge_walker/mirror_probe goldens). Genuinely
    /// oblique normals take the true reflection H = I − 2n̂n̂ᵀ (det −1 — the
    /// §3.2.1 pseudovector hinge law fires); the arithmetic spelling is kept in
    /// lockstep with the reference so the two agree bit-for-bit. A ZERO normal
    /// refuses loudly (it picks no plane), and so does an axis that is no axis
    /// word. The signature gate refuses a call with no plane. `pub(crate)` because the instance tier's
    /// `compile::mirror_stamps` shares this exact map (one implementation, no
    /// tier drift).
    pub(crate) fn mirror_mat(&mut self, head: &Expr) -> Result<Mat4, String> {
        let named = clause_head_named(head);
        let mut reflect: Option<Mat4> = None;
        let plane = match &head.kind {
            ExprKind::Call { pos, .. } => pos.first(),
            _ => None,
        };
        if let Some(e) = named.iter().find(|(k, _)| k == "axis").map(|(_, e)| e).or(plane) {
            let word = matches!(&e.kind, ExprKind::Name(a) if matches!(a.as_str(), "x" | "y" | "z"));
            if !word {
                return Err(format!("E-ARG: {MIRROR_AXIS}"));
            }
            if let ExprKind::Name(a) = &e.kind {
                // the diagonal scale of integers: exact
                let d = |x: i64, y: i64, z: i64| Mat4::scale_n(&[Num::int(x), Num::int(y), Num::int(z)]);
                reflect = match a.as_str() {
                    "x" => Some(d(-1, 1, 1)),
                    "y" => Some(d(1, -1, 1)),
                    "z" => Some(d(1, 1, -1)),
                    _ => None,
                };
            }
        }
        if reflect.is_none() {
            if let Some((_, e)) = named.iter().find(|(k, _)| k == "normal") {
                let vx = self.eval(e)?.v3x()?;
                let v = [vx[0].f(), vx[1].f(), vx[2].f()];
                let live = [v[0].abs() > 1e-6, v[1].abs() > 1e-6, v[2].abs() > 1e-6];
                let nlive = live.iter().filter(|&&hit| hit).count();
                // the exact reflection of an exact normal (`W-ZFIGHT` Part 2):
                // H = I − 2nnᵀ/(n·n) is rational, with no square root
                if nlive > 0 {
                    if let (Some(a), Some(b), Some(c)) = (vx[0].ex(), vx[1].ex(), vx[2].ex()) {
                        reflect = if nlive == 1 {
                            let sg = |hit: bool| Num::int(if hit { -1 } else { 1 });
                            Some(Mat4::scale_n(&[sg(live[0]), sg(live[1]), sg(live[2])]))
                        } else {
                            Mat4::reflect_x([a.clone(), b.clone(), c.clone()])
                        };
                    }
                }
            }
        }
        if reflect.is_none() {
            if let Some((_, e)) = named.iter().find(|(k, _)| k == "normal") {
                let v = self.eval(e)?.v3()?;
                let live = [v[0].abs() > 1e-6, v[1].abs() > 1e-6, v[2].abs() > 1e-6];
                reflect = match live.iter().filter(|&&hit| hit).count() {
                    0 => {
                        // a zero vector picks no plane — refuse loudly (never
                        // emit a silent identity "mirror")
                        return Err(format!(
                            "mirror normal:({}, {}, {}) is degenerate — a zero \
                             vector does not pick a mirror plane; give a non-zero \
                             normal, or axis:x|y|z",
                            v[0], v[1], v[2]
                        ));
                    }
                    1 => {
                        // cardinal fast path: same diagonal, bit-for-bit, as ever
                        Some(Mat4::scale([
                            if live[0] { -1.0 } else { 1.0 },
                            if live[1] { -1.0 } else { 1.0 },
                            if live[2] { -1.0 } else { 1.0 },
                        ]))
                    }
                    _ => {
                        // Householder H = I − 2n̂n̂ᵀ (same op order as the reference)
                        let [x, y, z] = v;
                        let l = (x * x + y * y + z * z).sqrt();
                        let (x, y, z) = (x / l, y / l, z / l);
                        Some(Mat4::of([
                                1.0 - 2.0 * x * x,
                                -2.0 * x * y,
                                -2.0 * x * z,
                                0.0,
                                -2.0 * x * y,
                                1.0 - 2.0 * y * y,
                                -2.0 * y * z,
                                0.0,
                                -2.0 * x * z,
                                -2.0 * y * z,
                                1.0 - 2.0 * z * z,
                                0.0,
                                0.0,
                                0.0,
                                0.0,
                                1.0,
                            ]))
                    }
                };
            }
        }
        let mut reflect = reflect
            .unwrap_or_else(|| Mat4::scale_n(&[Num::int(-1), Num::int(1), Num::int(1)]));
        if let Some((_, e)) = named.iter().find(|(k, _)| k == "at") {
            let p = self.eval(e)?.v3x()?;
            reflect = Mat4::translate_n(&p)
                .matmul(&reflect)
                .matmul(&Mat4::translate_n(&[p[0].neg(), p[1].neg(), p[2].neg()]));
        }
        Ok(reflect)
    }

    /// `_cap_end` (`evaluator.py:945`): which end a `cap … at:` names — `start`/
    /// `begin`/`0` → "start", else "end" (the default). `at:` is an enum word (or
    /// 0/1), never a variable reference.
    fn cap_end(&mut self, named: &[(String, Expr)]) -> Result<String, String> {
        let at = named.iter().find(|(k, _)| k == "at").map(|(_, e)| e);
        Ok(match at {
            Some(Expr { kind: ExprKind::Name(id), .. }) => {
                if id == "start" || id == "begin" {
                    "start".into()
                } else {
                    "end".into()
                }
            }
            Some(e) => match self.eval(e).and_then(|v| v.as_f64()) {
                Ok(x) if x < 0.5 => "start".into(),
                _ => "end".into(),
            },
            None => "end".into(),
        })
    }

    /// `_call_faces` (`evaluator.py:2216`) for the `faces from <halfspace>` form: a
    /// `Faces` surface value whose `cut` carries the analytic planar-cut data so the
    /// SAME selector both finishes AND mounts (§10). `child = eval(operand)` rides
    /// for round-trip completeness (never serialized / charted).
    fn eval_faces_from(&mut self, from_expr: &Expr) -> Result<Val, String> {
        let cut = self.faces_cut_plane(from_expr)?;
        let child = self.eval(from_expr)?.geo()?;
        Ok(Val::Geo(Box::new(Geo::Faces {
            child: Some(Box::new(child)),
            index: Value::Null,
            normal: Value::Null,
            cut,
        })))
    }

    /// `_faces_cut_plane` (`evaluator.py:2232`): `(N_out, P, aabb)` (as a JSON array)
    /// for `faces from <halfspace>` — else a string E-CAP reason, or Null. Reads the
    /// halfspace's `normal:`/`at:` from its binding + scans the body for the `∩`/`∖`
    /// it feeds (`find_cut_host`), sign-correcting the outward normal (∩ keeps +N →
    /// outward −N; ∖ keeps −N → outward +N).
    fn faces_cut_plane(&mut self, frm: &Expr) -> Result<Value, String> {
        // an INLINE halfspace has no name to key provenance on → steer to a `let`
        if let ExprKind::Call { head, .. } = &frm.kind {
            if matches!(&head.kind, ExprKind::Name(n) if n == "halfspace") {
                return Ok(json!(
                    "mounting on `faces from <halfspace>` needs the halfspace bound to a \
                     NAME used in BOTH the cut and the selector — `let cutter = halfspace \
                     …`, `part w = solid ∩ cutter`, then `faces from cutter`; an inline \
                     halfspace can't be tracked to its cut face"
                ));
            }
        }
        let ExprKind::Name(cname) = &frm.kind else {
            return Ok(Value::Null);
        };
        let (expr, at) = self.follow(frm);
        // the binding must be `halfspace(normal:…, at:…)`
        let (is_halfspace, hnamed): (bool, &[(String, Expr)]) = match &expr.kind {
            ExprKind::Call { head, named, .. } => (
                matches!(&head.kind, ExprKind::Name(n) if n == "halfspace"),
                named,
            ),
            _ => (false, &[]),
        };
        let normal_e = hnamed.iter().find(|(k, _)| k == "normal").map(|(_, e)| e);
        let Some(normal_e) = (if is_halfspace { normal_e } else { None }) else {
            return Ok(Value::Null);
        };
        let n = self.eval_in(at, normal_e)?.v3()?;
        let p = match hnamed.iter().find(|(k, _)| k == "at").map(|(_, e)| e) {
            Some(e) => self.eval_in(at, e)?.v3()?,
            None => [0.0, 0.0, 0.0],
        };
        let (host, intersect) = self.find_cut_host(cname);
        let Some(host) = host else {
            return Ok(json!(format!(
                "`faces from {cname}` found no `solid ∩ {cname}` / `solid ∖ {cname}` cut \
                 to mount on — the selector reads the cut face of the boolean this \
                 halfspace feeds"
            )));
        };
        let host_geo = self.eval(host)?.geo()?;
        let Some((bmin, bmax)) = crate::extent::place_box(&host_geo) else {
            return Ok(Value::Null);
        };
        let n_out = if intersect { [-n[0], -n[1], -n[2]] } else { n };
        Ok(json!([
            [n_out[0], n_out[1], n_out[2]],
            [p[0], p[1], p[2]],
            [
                [bmin[0], bmin[1], bmin[2]],
                [bmax[0], bmax[1], bmax[2]]
            ]
        ]))
    }

    /// `_find_cut_host` (`evaluator.py:2267`): the host solid a halfspace `cname`
    /// cuts + whether it's an INTERSECT. Scan the body's let/part exprs for
    /// `A ∩ cname` / `cname ∩ A` (host = the other operand) or `A ∖ cname` (host on
    /// the left), first match in source order. Two names of one cutter are the same
    /// cutter.
    fn find_cut_host(&self, cname: &str) -> (Option<&'a Expr>, bool) {
        let dm = crate::sem::defmap(self.body);
        let cutter = crate::sem::last_name(cname, &dm);
        for st in self.body {
            if let Some(e) = stmt_expr(st) {
                if let Some(got) = scan_cut(e, cutter, &dm) {
                    return got;
                }
            }
        }
        (None, false)
    }

    /// `_plane_arg` (`evaluator.py`): `(point, normal)` of the plane argument of
    /// `halfspace`: a `plane(normal:, at:)` call (a `heads` call), or a value that
    /// has a point and a normal (a Frame or an axis). Any other value is refused: a
    /// default plane would cut at the wrong place with no diagnostic.
    fn plane_arg(
        &mut self,
        e: &Expr,
        head: &str,
        heads: &[&str],
    ) -> Result<(Option<[f64; 3]>, [f64; 3]), String> {
        let (node, at) = self.follow(e);
        if let ExprKind::Call { head: h, named, .. } = &node.kind {
            if matches!(&h.kind, ExprKind::Name(n) if heads.contains(&n.as_str())) {
                let mut arg = |key: &str| {
                    let e = named.iter().find(|(k, _)| k == key).map(|(_, e)| e);
                    e.map(|e| self.eval_in(at, e)?.v3()).transpose()
                };
                let normal = arg("normal")?.unwrap_or([0.0, 0.0, 1.0]);
                return Ok((arg("at")?, normal));
            }
        }
        match self.eval(e)? {
            Val::Frame { origin, normal: dir, .. } | Val::Axis { origin, dir } => {
                Ok((Some(origin), dir))
            }
            _ => Err(format!(
                "{head}(…) needs a plane — a `plane(normal:, at:)`, a Frame or an axis"
            )),
        }
    }

    fn eval_bin(&mut self, op: &str, l: &Expr, r: &Expr) -> Result<Val, String> {
        // set ops → boolean geo
        let boolean = match op {
            "∪" => Some("union"),
            "∩" => Some("intersect"),
            "∖" => Some("diff"),
            _ => None,
        };
        if let Some(name) = boolean {
            let a = self.eval(l)?.geo()?;
            let b = self.eval(r)?.geo()?;
            // `(∂A) ∩ (∂B)` — the edges SHARED by two face rims (§10, `_ev_Bin`
            // evaluator.py:322). An EDGE value, not a solid boolean: only `∩` of two
            // edge values takes this path, every other combination is ordinary CSG.
            if name == "intersect"
                && matches!(a, Geo::Edges { .. })
                && matches!(b, Geo::Edges { .. })
            {
                return Ok(Val::Geo(Box::new(Geo::Edges {
                    child: Some(Box::new(a)),
                    by: "shared".into(),
                    vec: None,
                    other: Some(Box::new(b)),
                    index: None,
                    span: None,
                })));
            }
            return Ok(Val::Geo(Box::new(self::boolean(name, a, b))));
        }
        // scalar/vector arithmetic (num_or_vec)
        let a = self.eval(l)?;
        let b = self.eval(r)?;
        // The infix texture operations (plan §2.3, R5; step 2): a texture operand
        // makes `*`, `+`, `-` a `TexOp` (`_tex_bin`). Nothing folds.
        if is_texture_val(&a) || is_texture_val(&b) {
            let name = match op {
                "*" => "mul",
                "+" => "add",
                "-" => "sub",
                _ => return Err(format!("'{op}' isn't defined on a Texture")),
            };
            return tex_op(name, vec![tex_arg(a)?, tex_arg(b)?]);
        }
        let (a, b) = (a.direction(), b.direction());
        // Division is the one arithmetic op that can RAISE: the reference is Python
        // `x / y`, which throws `ZeroDivisionError` on a zero divisor (`_num_or_vec`,
        // evaluator.py:340). A bare `x / y` in Rust would instead yield `inf`/`NaN`
        // and serialise as JSON `null` — a wire the reference never emits. Match the
        // raise (per component, first zero wins) so `ref_eval_skip` degrades the part.
        if op == "/" {
            return num_or_vec_div(&a, &b);
        }
        // A comparison is a discrete operation (`_ev_Bin`): `1` or `0`, decided
        // on the exact values when both are exact, else on the f64 (ruling Q9;
        // TECH_DEBT "The Rust evaluator refuses a comparison operator", closed
        // by `W-ZFIGHT` Part 2).
        if matches!(op, "<" | ">" | "<=" | ">=" | "==" | "!=") {
            let (Val::Num(x), Val::Num(y)) = (&a, &b) else {
                return Err(format!("unsupported binary op '{op}'"));
            };
            use std::cmp::Ordering::*;
            let c = x.cmp_num(y);
            crate::branch::note(|| c.map_or(2.0, |c| c as i8 as f64));
            let t = match op {
                "<" => c == Some(Less),
                ">" => c == Some(Greater),
                "<=" => matches!(c, Some(Less | Equal)),
                ">=" => matches!(c, Some(Greater | Equal)),
                "==" => c == Some(Equal),
                _ => c != Some(Equal),
            };
            return Ok(Val::Num(Num::int(t as i64)));
        }
        let f: fn(&Num, &Num) -> Num = match op {
            "+" => |x, y| x.add(y),
            "-" => |x, y| x.sub(y),
            "*" => |x, y| x.mul(y),
            _ => return Err(format!("unsupported binary op '{op}'")),
        };
        num_or_vec(op, &a, &b, f)
    }

    /// The pivot point p a rotation's `about:` names, or None (no `about:`) —
    /// `_about_pivot` (evaluator.py). `origin` → (0,0,0); `center`/`centre` →
    /// the subject's OWN centroid at application time (the SAME AABB-centre
    /// `subj @ center` measures, `extent::centre`); anything else evaluates
    /// as a point expression (`v3`, so a Frame yields its origin). Ratified
    /// DECISIONS.md 2026-08-15.
    fn about_pivot(
        &mut self,
        subj: &Val,
        named: &[(String, Expr)],
    ) -> Result<Option<[Num; 3]>, String> {
        let Some((_, ab)) = named.iter().find(|(k, _)| k == "about") else {
            return Ok(None);
        };
        let f3 = |p: [f64; 3]| [Num::from(p[0]), Num::from(p[1]), Num::from(p[2])];
        if let ExprKind::Name(id) = &ab.kind {
            match id.as_str() {
                "origin" => return Ok(Some(f3([0.0, 0.0, 0.0]))),
                "center" | "centre" => {
                    return match subj {
                        Val::Geo(g) => Ok(Some(crate::extent::centre(g))),
                        _ => Err("`about: center` measures the piped subject's own \
                                  centroid — this subject carries no geometry to \
                                  measure; give an explicit point instead"
                            .into()),
                    };
                }
                _ => {}
            }
        }
        Ok(Some(self.eval(ab)?.v3x()?))
    }

    /// Apply a rotation about a pivot as EXACTLY the pre-centering idiom —
    /// T(p) · R · T(−p), composed by the same three `apply_mat` steps
    /// `move((-p)) |> rot |> move(p)` takes, so the result is byte-identical to
    /// the manual spelling (`_rot_about`, evaluator.py; opsem §3.2). p = (0,0,0)
    /// (and no `about:` at all) is the world-origin default, unchanged.
    fn rot_about(
        &mut self,
        subj: Val,
        named: &[(String, Expr)],
        rmat: Mat4,
        pivot: Option<[Num; 3]>,
    ) -> Result<Val, String> {
        let p = match pivot {
            Some(p) => Some(p),
            None => self.about_pivot(&subj, named)?,
        };
        match p {
            None => Ok(apply_mat(subj, rmat)),
            // matches by ==, so a -0.0 component still counts as the origin
            // (same as the reference's tuple equality)
            Some(p) if p.iter().all(|c| c.f() == 0.0) => Ok(apply_mat(subj, rmat)),
            Some(p) => {
                let s = apply_mat(subj, Mat4::translate_n(&[p[0].neg(), p[1].neg(), p[2].neg()]));
                let s = apply_mat(s, rmat);
                Ok(apply_mat(s, Mat4::translate_n(&p)))
            }
        }
    }

    /// The gate for an expression that the build reads and does not evaluate (an `ease:` curve, a
    /// `finish` target): E-ARG for a call in it that its signature does not allow.
    pub(crate) fn check_calls(&self, e: &Expr) -> Result<(), String> {
        self.check_piped(e, 0)
    }

    fn check_piped(&self, e: &Expr, piped: usize) -> Result<(), String> {
        match &e.kind {
            ExprKind::Pipe(l, r) => {
                self.check_piped(l, 0)?;
                self.check_piped(r, 1)?;
                // the subject is an operand, so the call form shows a list beside another one
                return match &piped_call(l, r).map(|c| c.kind) {
                    Some(ExprKind::Call { head, pos, .. }) => match &head.kind {
                        ExprKind::Name(h) if self.maybe_fn(h).is_none() => refuse_list_beside(h, pos),
                        _ => Ok(()),
                    },
                    _ => Ok(()),
                };
            }
            ExprKind::At(l, _) | ExprKind::Field(l, _) => return self.check_piped(l, 0),
            ExprKind::Clause { word, arg, .. } if word != "from" => self.check_piped(arg, 0)?,
            _ => {}
        }
        let Some((head, pos, _, words)) = call_parts(e) else { return Ok(()) };
        if matches!(&e.kind, ExprKind::Name(_)) && piped == 0 && words.is_empty() {
            return Ok(()); // a value
        }
        if !matches!(&head.kind, ExprKind::Name(h) if self.maybe_fn(h).is_some()) {
            check_signature(e, piped)?;
        }
        pos.iter().try_for_each(|p| self.check_piped(p, 0))
    }

    pub(crate) fn apply_transform(&mut self, subj: Val, right: &Expr) -> Result<Val, String> {
        // A trailing clause on the pipe RHS (`x |> panel on <face> rows:…`) is ONE
        // `A.Call` in the reference, with the operand hung on `clause_expr[word]`;
        // the frozen AST wraps the call in a `Clause` node instead. Unwrap it so the
        // transform dispatch sees the same head/pos/named, and carry the `on`
        // operand for the face-selecting transforms (`_selector_normal`).
        let (call, on): (&Expr, Option<&Expr>) = match &right.kind {
            ExprKind::Clause { word, head, arg } => {
                (head.as_ref(), (word == "on").then(|| arg.as_ref()))
            }
            _ => (right, None),
        };
        let (head, pos, named): (&str, &[Expr], &[(String, Expr)]) = match &call.kind {
            ExprKind::Name(id) => (id.as_str(), &[], &[]),
            ExprKind::Call { head, pos, named } => (head_name(head)?, pos, named),
            _ => return Err("pipe rhs must be a transform call".into()),
        };
        // before the transform arms below run the builtin and hide a callable
        // binding of the same name (E-SHADOW-HEAD)
        self.refuse_callable_shadow(head)?;
        check_signature(right, 1)?;
        // the checker does not know the sort of a closure binder (AF-221)
        if let (true, Val::Num(_) | Val::Vec(_)) = (
            matches!(head, "move" | "rotx" | "roty" | "rotz" | "rotate" | "scale" | "align"),
            &subj,
        ) {
            let noun = if matches!(subj, Val::Num(_)) { "a number" } else { "a Vec" };
            return Err(format!("E-SORT: {}", crate::sem::transform_subject_error(head, noun)));
        }
        match head {
            // `move`/`rot*`/`rotate`/`scale` keep exact parameters exact (the IR
            // 6.0 switch ON): the matrix carries its chain (`W-ZFIGHT` Part 2).
            "move" => {
                let v = self.eval(&pos[0])?.v3x()?;
                Ok(apply_mat(subj, Mat4::translate_n(&v)))
            }
            "rotx" | "roty" | "rotz" => {
                let a = self.eval(&pos[0])?.as_num()?;
                let axis = head.chars().last().unwrap();
                let rmat = Mat4::rot_n(axis, &a);
                self.rot_about(subj, named, rmat, None)
            }
            "rotate" => {
                let a = self.eval(&pos[0])?.as_num()?;
                // `rotate(angle, <frame>)` rotates about the frame's AXIS LINE —
                // the line (F.origin, F.normal), the same (pivot, axis) reading a
                // joint gives a frame — as the composed T(o)·R(n̂,a)·T(−o)
                // (`_xf_rotate`, evaluator.py; opsem §3.2).
                let axv = self.eval(&pos[1]).map_err(|err| match &pos[1].kind {
                    ExprKind::Name(w)
                        if matches!(w.as_str(), "x" | "y" | "z") && err.starts_with("unbound name") =>
                    {
                        format!("E-SORT: {}", rotate_axis_error(w))
                    }
                    _ => err,
                })?;
                if matches!(axv, Val::Num(_)) {
                    return Err(format!("E-SORT: {}", rotate_axis_error("Scalar")));
                }
                if let Val::Frame { origin, normal, x, .. } = axv {
                    if named.iter().any(|(k, _)| k == "about") {
                        return Err("`rotate(angle, <frame>)` already pivots about \
                                    the frame's origin — drop `about:`"
                            .into());
                    }
                    let f3 = |p: [f64; 3]| [Num::from(p[0]), Num::from(p[1]), Num::from(p[2])];
                    // an exact frame rotates about its exact axis line (ruling Q15)
                    let (nrm, org) = match &x {
                        Some(x) => (crate::exactnum::nums3(&x[1]), crate::exactnum::nums3(&x[0])),
                        None => (f3(normal), f3(origin)),
                    };
                    let rmat = Mat4::axis_angle_n(&nrm, &a);
                    self.rot_about(subj, named, rmat, Some(org))
                } else {
                    let rmat = Mat4::axis_angle_n(&axv.v3x()?, &a);
                    self.rot_about(subj, named, rmat, None)
                }
            }
            "scale" => {
                let v = self.eval(&pos[0])?;
                let m = match v {
                    Val::Vec(_) => Mat4::scale_n(&v.v3x()?),
                    _ => {
                        let n = v.as_num()?;
                        Mat4::scale_n(&[n.clone(), n.clone(), n])
                    }
                };
                Ok(apply_mat(subj, m))
            }
            "bevel" | "round" => {
                // GLOBAL `bevel r` (all edges) OR SELECTIVE `bevel <edges> radius:r`
                // (`_xf_bevel`, evaluator.py:2022). Dispatch on pos[0]: an `Edges`
                // value → selective, width from `radius:` (alias `fillet:`); a scalar
                // → the global width. With NO positional at all the width still comes
                // from `radius:`, so `bevel radius:0.03` is not silently 0.02.
                let size = named.iter().find(|(k, _)| k == "radius" || k == "fillet");
                let size = size.map(|(_, e)| self.eval(e)?.as_f64()).transpose()?;
                let mut picked = Vec::new();
                let (sel, w) = match pos.first().map(|e| self.eval(e)).transpose()? {
                    None => (None, size.unwrap_or(0.02)),
                    Some(Val::Geo(g)) if crate::edges::edge_set(&g, &mut picked) && !picked.is_empty() => {
                        let sel = Box::new(match picked.len() {
                            1 => picked.remove(0),
                            _ => Geo::Group { items: picked, rig: None, stamps: Vec::new() },
                        });
                        (Some(sel), size.unwrap_or(0.02))
                    }
                    Some(Val::Geo(_)) => {
                        return Err(format!(
                            "`{head}` cuts the edges of a solid: its selector is an edge \
                             `(∂ a) ∩ (∂ b)`, `edges(s, …)`, `∂ face`, or a `group` of them"
                        ))
                    }
                    Some(_) if size.is_some() => {
                        return Err(format!("E-ARG: {}", two_sizes(head)));
                    }
                    Some(v) => (None, v.as_f64()?),
                };
                // A `bevel` is one flat cut, or `segments:` (`cuts:`) flat cuts. A `round`
                // is an arc, and it takes no count: the checker refuses one.
                let count = |k: &str| head == "bevel" && (k == "segments" || k == "cuts");
                let default_seg: i64 = if head == "bevel" { 1 } else { 4 };
                let segments = match named.iter().find(|(k, _)| count(k)) {
                    Some((k, e)) => built_count("bevel", k, self.eval(e)?.as_f64()?)?.max(1),
                    None => default_seg,
                };
                let subj = subj.geo()?;
                if crate::loft::is_region(&subj) && head == "bevel" && sel.is_none() {
                    return Ok(Val::Geo(Box::new(subj))); // no edge to cut (W-BEVEL-FLAT)
                }
                if crate::loft::is_region(&subj) && head == "round"
                {
                    if sel.is_some() || w < 0.0 {
                        return Err(crate::loft::NO_ROUND.into());
                    }
                    return Ok(Val::Geo(Box::new(crate::loft::round_region(subj, w)?)));
                }
                Ok(Val::Geo(Box::new(Geo::Bevel {
                    width: w,
                    child: Some(Box::new(subj)),
                    sel,
                    segments,
                    faces: (head == "bevel" && segments > 1).then_some(crate::geo::CutFaces::Flat),
                })))
            }
            // `|> panel on <face> …` (`_xf_panel`, evaluator.py:1896) — raised panels
            // tiling one AABB face, as SUGAR: the result is a plain `Group` whose
            // first item is the untouched subject and whose rest are additive box /
            // extruded-polygon prims. No boolean, no realizer hook.
            "panel" => self.xf_panel(subj, named, on),
            "inset" => self.xf_inset(subj, named, on),
            // `|> fracture dist: count: nx: ny: nz: gap: seed:` (`_xf_fracture`,
            // evaluator.py:1938) — destructively split a solid into a Group of
            // fragment solids. PIPE-ONLY: there is no `_call_fracture`.
            //
            // `dist:voronoi|poisson` does NOT drag in the seeded Voronoi cell
            // machinery — that lives in `_xf_panel` and the realizer. This transform
            // only RECORDS its parameters, so byte-exactness here is param copying.
            // The counts go through Python's BANKER'S `round`, and `dist` comes from
            // `_enum_word`: a literal AST `Name`, NEVER resolved through the
            // environment (so `dist:` bound to a string variable falls back to the
            // default). `seed` is `float(...)` in the reference, hence f64.
            "fracture" => {
                let child = Some(Box::new(subj.geo()?));
                Ok(Val::Geo(Box::new(self.fracture(child, named)?)))
            }
            // `align <frame>` (`_xf_align`, evaluator.py:2003): the GEOMETRIC half of
            // `attach` — pose the subject AT a frame (local +Z → the frame normal,
            // origin → the frame origin) as a pure Mat4 baked into the part. NO
            // relation edge: unlike `attach` the part does not become the target's
            // child, so it is a resting pose, not tree membership.
            "align" => {
                let tgt = self.eval(&pos[0])?;
                let Val::Frame { origin, normal, up, right, .. } = tgt else {
                    return Err(
                        "E-SORT: `align` needs a Frame (e.g. `surf @ (u,v)`, `pivot`, \
                         `part @ center`); for a plain translate use `move`"
                            .into(),
                    );
                };
                // src = `_make_frame((0,0,0), (0,0,1), (0,1,0))` — the part's own
                // default frame. Every step is exact on these unit vectors:
                //   n = norm3((0,0,1)) = (0,0,1);  ref = up = (0,1,0)
                //   right = norm3(cross(ref, n)) = (1,0,0)
                //   u     = cross(n, right)       = (0,1,0)
                // (NOT `make_frame_val`, which picks its OWN reference axis — for
                // n=(0,0,1) that is (1,0,0) and yields a 90°-rotated basis.)
                //
                // `_frame_inv(src)` is the identity EXCEPT for a `-0.0` translation
                // column (`-dot3(x, (0,0,0))`), so the product is NOT simply
                // `frame_mat(tgt)` — the matmul launders a `-0.0` frame origin into
                // `+0.0`. Spell both matrices out and multiply, in this order.
                let src = ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
                let mat = frame_mat(origin, normal, up, right).matmul(&frame_inv(src.0, src.1, src.2, src.3));
                // it puts a finished solid into a frame, so the grain goes along (AF-492)
                Ok(apply_mat_place(subj, mat, true))
            }
            other => Err(format!("unsupported transform '{other}'")),
        }
    }

    /// A texture head with its first operand already evaluated (`first`) and
    /// the rest as source: `mix(first, b, mask: m)` or `<h>(first, lo, hi)`.
    /// The call form and the pipe form both land here.
    fn tex_head(
        &mut self,
        h: &str,
        first: Val,
        rest: &[Expr],
        named: &[(String, Expr)],
    ) -> Result<Val, String> {
        if h == "mix" {
            let mask = named.iter().find(|(n, _)| n == "mask").map(|(_, e)| e);
            let (Some(b), Some(m)) = (rest.first(), mask) else {
                return Err("mix takes two positional values and `mask:`".to_string());
            };
            let b = self.eval(b)?;
            let m = self.eval(m)?;
            return tex_op("mix", vec![tex_arg(first)?, tex_arg(b)?, tex_arg(m)?]);
        }
        // the map of a number is a number. A tuple is one value, not a field (FIELD FIRST, DECISIONS
        // 2026-10-21): the checker's E-SORT, at evaluation (`_tex_fn`)
        if let (Val::Num(x), [lo, hi]) = (&first, rest) {
            let (lo, hi) = (self.eval(lo)?.as_num()?, self.eval(hi)?.as_num()?);
            if h == "smoothstep" && lo.f() == hi.f() {
                return Err("smoothstep needs lo ≠ hi — an edge of zero width has no ramp".into());
            }
            return Ok(Val::Num(x.mapped(h, &lo, &hi)));
        }
        if matches!(first, Val::Num(_) | Val::Vec(_)) {
            return Err(format!("E-SORT: the field of {h} must be a texture"));
        }
        if h == "remap" && !is_texture_val(&first) {
            return Err("unsupported head 'remap'".to_string());
        }
        let (Some(lo), Some(hi)) = (rest.first(), rest.get(1)) else {
            return Err(format!("{h} takes a field and two numbers"));
        };
        let lo = self.eval(lo)?.out()?;
        let hi = self.eval(hi)?.out()?;
        if h == "smoothstep" && lo == hi {
            return Err("smoothstep needs lo ≠ hi — an edge of zero width has no ramp".to_string());
        }
        tex_op(h, vec![tex_arg(first)?, json!(lo), json!(hi)])
    }

    /// A primitive/builtin argument by position or colon-name (`_parg`).
    /// `_call_edges` (`evaluator.py:2301`), shared by the `edges x` call form and
    /// the `edges from x` clause form. `direction:` wins over `normal:` (an
    /// `elif`), and `other`/`index` stay null — a `by:"shared"` set only comes from
    /// `(∂A) ∩ (∂B)`, an `index` only from an `edges(x)[k]` subscript.
    fn eval_edges(&mut self, src: &Expr, named: &[(String, Expr)]) -> Result<Val, String> {
        let pick = |key: &str| named.iter().find(|(k, _)| k == key).map(|(_, e)| e.clone());
        let (by, vec) = if let Some(e) = pick("direction") {
            ("direction", Some(self.eval(&e)?.v3()?))
        } else if let Some(e) = pick("normal") {
            ("normal", Some(self.eval(&e)?.v3()?))
        } else {
            ("all", None)
        };
        let child = self.eval(src)?.geo()?;
        Ok(Val::Geo(Box::new(Geo::Edges {
            child: Some(Box::new(child)),
            by: by.to_string(),
            vec,
            other: None,
            index: None,
            span: None,
        })))
    }

    fn parg(&mut self, pos: &[Expr], named: &[(String, Expr)], i: usize, name: &str) -> Result<Val, String> {
        if i < pos.len() {
            return self.eval(&pos[i]);
        }
        if let Some((_, e)) = named.iter().find(|(k, _)| k == name) {
            return self.eval(e);
        }
        Err(format!("missing argument '{name}'"))
    }

    /// [`Env::parg`] of an operand that the call can leave out.
    fn opt_arg(&mut self, pos: &[Expr], named: &[(String, Expr)], i: usize, name: &str) -> Result<Option<Val>, String> {
        let given = i < pos.len() || named.iter().any(|(k, _)| k == name);
        given.then(|| self.parg(pos, named, i, name)).transpose()
    }

    fn eval_call(
        &mut self,
        head: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
        // The call's own source span — `material(…)` mints its `mid` from it.
        span: crate::token::Span,
    ) -> Result<Val, String> {
        // A user `fn` (`call`, evaluator.py:533–555). Dispatch order is load-bearing:
        // a sibling/imported SHAPE of the same name WINS over a fn — that resolution
        // happens upstream (`compile.rs::part_instance`), never reaching here — while
        // a fn WINS over the builtins it may shadow (a user `fn sin(...)`). A fn
        // named after an operator head (`fn disc`) is refused instead
        // (E-SHADOW-HEAD, `refuse_callable_shadow`). Hence: first thing in this
        // function, ahead of the whole match.
        self.refuse_callable_shadow(head)?;
        if let Some(decl) = self.maybe_fn(head) {
            return self.call_user_fn(head, &decl, None, pos, named);
        }
        // A prim's params hold the lowering of each value; with the IR 6.0
        // switch ON, each exact param also rides in `$x` (`Env._prim`).
        let prim = |kind: &str, ps: Vec<(&str, P)>| Ok(Val::Geo(Box::new(prim_geo(kind, ps))));
        // a call with a body does not come here, and a layout on a face or a path can come
        // without its clause
        if let Some(msg) = signature_error(head, pos.len(), named, &[])
            .or_else(|| word_error(head, named))
            .or_else(|| needs_error(head, pos.len(), named, &["on", "along"]))
        {
            return Err(format!("E-ARG: {msg}"));
        }
        refuse_list_beside(head, pos)?;
        match head {
            "cube" => {
                let a = self.parg(pos, named, 0, "size")?;
                let [dx, dy, dz] = match a {
                    Val::Vec(_) => a.v3x()?,
                    _ => {
                        let s = a.as_num()?;
                        [s.clone(), s.clone(), s]
                    }
                };
                let two = Num::int(2);
                let half = |d: &Num| d.div(&two);
                let nhalf = |d: &Num| d.neg().div(&two);
                prim(
                    "box",
                    vec![
                        ("min", P::V(vec![nhalf(&dx), nhalf(&dy), nhalf(&dz)])),
                        ("max", P::V(vec![half(&dx), half(&dy), half(&dz)])),
                    ],
                )
            }
            "box" => {
                let min = self.parg(pos, named, 0, "min")?.v3x()?;
                let max = self.parg(pos, named, 1, "max")?.v3x()?;
                prim("box", vec![("min", P::V(min.to_vec())), ("max", P::V(max.to_vec()))])
            }
            "cyl" => {
                let r = self.parg(pos, named, 0, "radius")?.as_num()?;
                let h = self.parg(pos, named, 1, "height")?.as_num()?;
                prim("cyl", vec![("r", P::S(r)), ("h", P::S(h))])
            }
            "cone" => {
                let r0 = self.parg(pos, named, 0, "radius_base")?.as_num()?;
                let h = self.parg(pos, named, 1, "height")?.as_num()?;
                let r1 = match self.opt_arg(pos, named, 2, "radius_top")? {
                    Some(v) => v.as_num()?,
                    None => Num::int(0),
                };
                prim("cone", vec![("r0", P::S(r0)), ("r1", P::S(r1)), ("h", P::S(h))])
            }
            "sphere" => {
                let r = self.parg(pos, named, 0, "radius")?.as_num()?;
                prim("sphere", vec![("r", P::S(r))])
            }
            "disc" => {
                let r = self.parg(pos, named, 0, "radius")?.as_num()?;
                prim("disc", vec![("r", P::S(r))])
            }
            // `annulus inner outer` — a flat washer (`_call_annulus`,
            // `evaluator.py:847`). NOT simply connected (`PRIM_TRAITS`): the hole
            // means a mount on it is E-CAP, and `annulus |> extrude` is the hollow
            // band the `cylindrical` selector splits into outer/inner walls.
            "annulus" => {
                let i = self.parg(pos, named, 0, "inner")?.as_num()?;
                let o = self.parg(pos, named, 1, "outer")?.as_num()?;
                if i.f() > o.f() {
                    return Err(format!("E-ARG: {}", crate::signatures::RING_RADII)); // the face is upside down
                }
                prim("annulus", vec![("inner", P::S(i)), ("outer", P::S(o))])
            }
            // `sector radius [a0] [a1]` — a filled pie wedge (`_call_sector`,
            // `evaluator.py:852`). `a0`/`a1` are the `?`-optional params of
            // `vocab.PRIM_PARAMS["sector"]`, so they take NAMED args too and default
            // to 0 / τ (`std::f64::consts::TAU` is bit-identical to `2*math.pi`).
            "sector" => {
                let r = self.parg(pos, named, 0, "radius")?.as_num()?;
                let a0 = match self.opt_arg(pos, named, 1, "a0")? {
                    Some(v) => v.as_num()?,
                    None => Num::int(0),
                };
                let a1 = match self.opt_arg(pos, named, 2, "a1")? {
                    Some(v) => v.as_num()?,
                    None => full_turn(),
                };
                prim("sector", vec![("r", P::S(r)), ("a0", P::A(a0)), ("a1", P::A(a1))])
            }
            // `ngon sides radius` — a filled regular polygon (`_call_ngon`,
            // `evaluator.py:858`). `sides` goes through Python's BANKER'S `round`.
            "ngon" => {
                let sides = self.parg(pos, named, 0, "sides")?.as_num()?;
                let r = self.parg(pos, named, 1, "radius")?.as_num()?;
                prim("ngon", vec![("sides", P::I(sides.count("ngon", "sides")?)), ("r", P::S(r))])
            }
            // `polygon [p0, p1, …]` — a filled irregular 2-D polygon
            // (`_call_polygon`, `evaluator.py:862`). The points are read in the
            // canonical XY plane and **z is forced to 0** (coplanar by
            // construction), so a 3-component point's z is DISCARDED. The list is an
            // AST-level read (`Val` has no list variant) — the `polyline` precedent.
            //
            // NOT routed through `.v3()`: the reference reads `p[0]`/`p[1]` by plain
            // indexing, tolerant of ANY tuple length ≥ 2 (a genuine 2-D point list,
            // not a 3-vector coercion — `geo_prim2d_probe`'s `blade` point list is
            // deliberately mixed 2-/3-tuple, exercising this z-forced-to-0 read). Strict
            // `.v3()` (2026-07-29, "strict vector arity") would wrongly refuse the
            // 2-tuple points here; this call site was never a `_v3` consumer on the
            // Python side, so it stays out of that contract entirely. A 3-tuple point's
            // z must be a literal 0 (or the point a bare 2-tuple) — a non-zero/
            // non-literal z is checker-refused (E-POLYGON-FLAT, promoted from a
            // warning 2026-07-31) before it ever reaches this evaluator arm, so
            // `blade`'s committed 3-tuple point carries an explicit `0`, not the
            // dropped non-zero value this comment used to cite.
            "polygon" => {
                let written = pos.first().map(|e| self.follow(e));
                let Some((ExprKind::List(items), at)) = written.as_ref().map(|(e, at)| (&e.kind, *at)) else {
                    return Err("polygon needs a point list: polygon [p0, p1, …]".into());
                };
                let mut pts = Vec::with_capacity(items.len());
                for it in items {
                    let v = self.eval_in(at, it)?;
                    let (x, y) = match &v {
                        Val::Vec(t) if t.len() >= 2 => (t.num(0), t.num(1)),
                        other => {
                            return Err(format!("a polygon point is (x, y) or (x, y, z), and this is {}", other.noun()))
                        }
                    };
                    pts.push(vec![x, y, Num::int(0)]);
                }
                prim("polygon", vec![("pts", P::Pts(pts))])
            }
            // `circle r` — a closed OUTLINE (a Path), NOT a filled disc
            // (`_call_circle`, `evaluator.py:872`). The Path/Surface split is
            // load-bearing: extruding a Path gives a Surface shell, a Surface a
            // Solid — `disc` is the filled sibling. 49 points (`seg = 48`, the
            // last repeating the first) so it closes exactly.
            //
            // `TAU * i / seg` associates as `(TAU * i) / seg`, and
            // `std::f64::consts::TAU == 2.0 * PI` exactly, so this is the same
            // bit-for-bit as `chart::prim_rim("disc")` — deliberately the SAME
            // expression, since a `circle` rail and a `disc` rim must sample the
            // identical ring.
            "circle" => {
                let r = self.parg(pos, named, 0, "radius")?.as_f64()?;
                let seg = 48usize;
                let pts: Vec<Value> = (0..=seg)
                    .map(|i| {
                        let a = std::f64::consts::TAU * (i as f64) / (seg as f64);
                        json!([r * libm::cos(a), r * libm::sin(a), 0.0])
                    })
                    .collect();
                Ok(Val::Geo(Box::new(Geo::Path {
                    pts: json!(pts),
                    pieces: vec![Piece::Arc {
                        center: [0.0, 0.0, 0.0],
                        radius: r,
                        a0: 0.0,
                        a1: std::f64::consts::TAU,
                        u: [1.0, 0.0, 0.0],
                        v: [0.0, 1.0, 0.0],
                    }],
                    seg: None,
                })))
            }
            // `arc((cx,cy,cz), r, a0, a1)` — an open circular arc in a Z-plane,
            // sampled as a 25-point polyline (`_call_arc`, `steps=24`). A sweep RAIL.
            // The angle order `a0 + (a1-a0)*i/steps` is the reference's exact form
            // (matches `compile.rs::eval_path_pts` — travel_probe byte-exact).
            "arc" => {
                let c = self.parg(pos, named, 0, "center")?.v3()?;
                let r = self.parg(pos, named, 1, "radius")?.as_f64()?;
                let a0 = self.parg(pos, named, 2, "a0")?.as_f64()?;
                let a1 = self.parg(pos, named, 3, "a1")?.as_f64()?;
                let steps = crate::pathmath::ARC_STEPS;
                let pts: Vec<Value> = (0..=steps)
                    .map(|i| {
                        let ang = a0 + (a1 - a0) * (i as f64) / (steps as f64);
                        json!([c[0] + r * libm::cos(ang), c[1] + r * libm::sin(ang), c[2]])
                    })
                    .collect();
                Ok(Val::Geo(Box::new(Geo::Path {
                    pts: json!(pts),
                    pieces: vec![Piece::Arc {
                        center: c,
                        radius: r,
                        a0,
                        a1,
                        u: [1.0, 0.0, 0.0],
                        v: [0.0, 1.0, 0.0],
                    }],
                    seg: None,
                })))
            }
            // `polyline([p0, p1, …])` — an open sampled polyline (`_call_polyline`).
            // A sweep RAIL or an OPEN sweep PROFILE (a ruled ribbon's cross-section).
            "polyline" => {
                let items = match pos.first().map(|e| &e.kind) {
                    Some(ExprKind::List(items)) => items.as_slice(),
                    _ => return Err("polyline() needs a list of points".into()),
                };
                let mut pts = Vec::with_capacity(items.len());
                let mut v3s: Vec<[f64; 3]> = Vec::with_capacity(items.len());
                for it in items {
                    let p = self.eval(it)?.v3()?;
                    pts.push(json!([p[0], p[1], p[2]]));
                    v3s.push(p);
                }
                Ok(Val::Geo(Box::new(Geo::Path {
                    pts: json!(pts),
                    pieces: line_pieces(&v3s),
                    seg: None,
                })))
            }
            // `catmull [p0, p1, …]` — the SMOOTH sibling of `polyline`: a uniform
            // Catmull-Rom spline THROUGH the control points; a closed list is a smooth loop
            // (`_call_catmull`, `evaluator.py:1517`). The reference delegates the
            // math to `pathmath.catmull_rom` so the checker reasons about the SAME
            // curve the realizer builds; this delegates to the port of that
            // function for the same reason — a `travel` riding a `catmull` rail
            // then samples it through the shared `pathmath::sample_polyline`.
            "catmull" => {
                let items = match pos.first().map(|e| &e.kind) {
                    Some(ExprKind::List(items)) => items.as_slice(),
                    _ => return Err("catmull() needs a list of points".into()),
                };
                let mut ctrl = Vec::with_capacity(items.len());
                for it in items {
                    ctrl.push(self.eval(it)?.v3()?);
                }
                Ok(catmull_path(&ctrl))
            }
            // `elbow from:a via:c to:b [fillet:r]` — a corner path (`_call_elbow`,
            // `evaluator.py:1540`). Bare: the 3 points verbatim. With `fillet:`:
            // the legs are TRIMMED back to `min(fillet, L/2)` from the corner and
            // a 9-point quadratic Bézier (`steps = 8`) rounds between them, so the
            // result is 11 points. The corpus only ever takes the bare path, but
            // both are ported so a future `fillet:` author is not silently wrong.
            //
            // FLOAT HAZARD: `_trim`'s `L = math.sqrt(sum(x * x for x in d))` is
            // the BUILTIN `sum()` ⇒ Neumaier-compensated, not a naive fold — and
            // NOT `math.dist` either (so `vecnorm::dist3` would be wrong here).
            "elbow" => {
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                let arg = |s: &mut Self, k: &str| -> Result<[f64; 3], String> {
                    match g(k) {
                        Some(e) => s.eval(e)?.v3(),
                        None => Ok([0.0, 0.0, 0.0]),
                    }
                };
                let a = arg(self, "from")?;
                let b = arg(self, "via")?;
                let c = arg(self, "to")?;
                let fillet = match g("fillet") {
                    Some(e) => self.eval(e)?.as_f64()?,
                    None => 0.0,
                };
                if fillet <= 0.0 {
                    let pts = json!([
                        [a[0], a[1], a[2]],
                        [b[0], b[1], b[2]],
                        [c[0], c[1], c[2]],
                    ]);
                    return Ok(Val::Geo(Box::new(Geo::Path {
                        pts,
                        pieces: vec![Piece::Line { a, b }, Piece::Line { a: b, b: c }],
                        seg: None,
                    })));
                }
                let trim = |p: [f64; 3]| -> [f64; 3] {
                    let d = [p[0] - b[0], p[1] - b[1], p[2] - b[2]];
                    let l = crate::pathmath::neumaier_sum(d.iter().map(|x| x * x)).sqrt();
                    let l = if l == 0.0 { 1.0 } else { l };
                    let t = fillet.min(l * 0.5) / l;
                    [b[0] + d[0] * t, b[1] + d[1] * t, b[2] + d[2] * t]
                };
                let (p1, p2) = (trim(a), trim(c));
                let steps = 8usize;
                let mut pts = Vec::with_capacity(steps + 3);
                pts.push(json!([a[0], a[1], a[2]]));
                for i in 0..=steps {
                    let t = (i as f64) / (steps as f64);
                    let q: Vec<f64> = (0..3)
                        .map(|k| {
                            (1.0 - t) * (1.0 - t) * p1[k]
                                + 2.0 * (1.0 - t) * t * b[k]
                                + t * t * p2[k]
                        })
                        .collect();
                    pts.push(json!([q[0], q[1], q[2]]));
                }
                pts.push(json!([c[0], c[1], c[2]]));
                // the fillet is a QUADRATIC Bézier and stays one — see
                // `Piece::QuadBez`'s note on degree elevation.
                Ok(Val::Geo(Box::new(Geo::Path {
                    pts: json!(pts),
                    pieces: vec![
                        Piece::Line { a, b: p1 },
                        Piece::QuadBez { p0: p1, p1: b, p2 },
                        Piece::Line { a: p2, b: c },
                    ],
                    seg: None,
                })))
            }
            // `quad w h?` — a filled planar rectangle (`_call_quad`); `h` defaults
            // to `w`. A mountable flat Surface prim.
            "quad" => {
                let w = self.parg(pos, named, 0, "width")?.as_num()?;
                let h = match self.opt_arg(pos, named, 1, "height")? {
                    Some(v) => v.as_num()?,
                    None => w.clone(),
                };
                prim("quad", vec![("w", P::S(w)), ("h", P::S(h))])
            }
            // `rect w h?` — a closed rectangular OUTLINE (a Path); `quad` is the
            // filled sibling (`_call_rect`, `evaluator.py:882`). `h` is the
            // `?`-optional second param (`vocab.SIGNATURES`)
            // and defaults to `w` (a square). Five literal corners, the last
            // repeating the first — no trig, no summation, so no float risk.
            "rect" => {
                let w = self.parg(pos, named, 0, "width")?.as_f64()?;
                let h = match self.opt_arg(pos, named, 1, "height")? {
                    Some(v) => v.as_f64()?,
                    None => w,
                };
                let (w, h) = (w / 2.0, h / 2.0);
                let pts = json!([
                    [-w, -h, 0.0],
                    [w, -h, 0.0],
                    [w, h, 0.0],
                    [-w, h, 0.0],
                    [-w, -h, 0.0],
                ]);
                Ok(Val::Geo(Box::new(Geo::Path {
                    pts,
                    pieces: line_pieces(&[
                        [-w, -h, 0.0],
                        [w, -h, 0.0],
                        [w, h, 0.0],
                        [-w, h, 0.0],
                        [-w, -h, 0.0],
                    ]),
                    seg: None,
                })))
            }
            // `revolve(profile, angle?)` — an open meridian lathed about Z into a
            // Surface shell (`_call_revolve`); `angle` is POSITIONAL (defaults τ).
            // Routes through `_revolve_or_fold` (a centered axis-symmetric flat
            // disc/annulus/sector folds to its swept flat region).
            "revolve" => {
                let prof = self.eval(arg(pos, 0, "revolve")?)?.geo()?;
                let angle = match self.opt_arg(pos, named, 1, "angle")? {
                    Some(v) => v.as_num()?,
                    None => full_turn(),
                };
                Ok(Val::Geo(Box::new(revolve_or_fold(prof, &angle))))
            }
            // `loft(a, b)` — a skinned band/solid between two profiles
            // (`_call_loft`). Two OPEN profiles chart to a ruled ribbon Surface.
            "loft" => {
                if let [Expr { kind: ExprKind::List(items), .. }] = pos {
                    return self.loft_through(items, named);
                }
                check_loft_args(pos.len(), None, named)?;
                let a = self.eval(&pos[0])?.geo()?;
                let b = self.eval(&pos[1])?.geo()?;
                let secs = [a, b];
                refuse_flat_loft(&secs)?;
                let [a, b] = secs.map(|s| Some(Box::new(s)));
                Ok(Val::Geo(Box::new(Geo::Loft { a, b })))
            }
            "hull" => self.eval_hull(&pos.iter().collect::<Vec<_>>(), named),
            // `extrude(profile, height)` (`_call_extrude`, evaluator.py:2091) — the
            // pipe form `|> extrude h` is the same node.
            "extrude" => {
                let profile = self.eval(arg(pos, 0, "extrude")?)?.geo()?;
                let h = self.parg(pos, named, 1, "height")?.as_num()?;
                Ok(Val::Geo(Box::new(extrude_geo(profile, &h))))
            }
            // `thicken(profile, t?)` (`_call_thicken`, evaluator.py:2180) — an
            // Extrude with the sheet-metal default thickness 0.04.
            "thicken" => {
                let profile = self.eval(arg(pos, 0, "thicken")?)?.geo()?;
                let t = match self.opt_arg(pos, named, 1, "thickness")? {
                    Some(v) => v.as_num()?,
                    None => Num::from(0.04),
                };
                Ok(Val::Geo(Box::new(extrude_geo(profile, &t))))
            }
            "skin" | "field" => Err(format!("E-NAME: {}", vocab::retired(head))),
            "fill" => {
                let child = self.eval(arg(pos, 0, "fill")?)?.geo()?;
                Ok(Val::Geo(Box::new(Geo::Fill { child: Some(Box::new(child)) })))
            }
            // `section(solid, plane?)` (`_call_section`)
            "section" => {
                let solid = self.eval(arg(pos, 0, "section")?)?.geo()?;
                let (point, normal) = match pos.get(1) {
                    Some(p) => self.plane_arg(p, "section", &["plane", "halfspace"])?,
                    None => (None, [0.0, 0.0, 1.0]),
                };
                Ok(Val::Geo(Box::new(Geo::Section { solid: Some(Box::new(solid)), point, normal })))
            }
            // `bounds(s)` (`_call_bounds`): the exact box of a shape, or an error
            "bounds" => {
                let e = arg(pos, 0, "bounds")?;
                let g = self.eval(e)?.geo()?;
                let what = crate::ast::text_of(e).unwrap_or_else(|| "…".into());
                let (lo, hi) = match crate::extent::bounds(&g) {
                    Ok(Some(b)) => b,
                    Ok(None) => return Ok(Val::Geo(Box::new(g))), // the box of nothing is nothing
                    Err((axis, sign, no)) => {
                        let before = self.shape_before(e, no);
                        return Err(crate::extent::refusal(&what, axis, sign, no, before.as_deref()));
                    }
                };
                let size = (0..3).fold(0.0f64, |m, k| m.max(hi[k] - lo[k]));
                if let Some(k) = (0..3).find(|k| hi[*k] - lo[*k] <= 1e-9 * size) {
                    return Err(crate::extent::flat(&what, k));
                }
                // an exact value of the same place, where there is one
                let x = crate::geom::geo_aabb_x(&g);
                let side = |v: [f64; 3], x: Option<[Exact; 3]>| {
                    (0..3)
                        .map(|k| match &x {
                            Some(x) if (x[k].lower() - v[k]).abs() <= 1e-12 * size => Num::exact(x[k].clone()),
                            _ => Num::from(v[k]),
                        })
                        .collect::<Vec<_>>()
                };
                let (xlo, xhi) = x.map_or((None, None), |(a, b)| (Some(a), Some(b)));
                prim("box", vec![("min", P::V(side(lo, xlo))), ("max", P::V(side(hi, xhi)))])
            }
            // `faces(solid, normal:)` (`_call_faces`). The `from` clause, which can also
            // name the face of a cut, is `faces_from`.
            "faces" => {
                let child = self.eval(arg(pos, 0, "faces")?)?.geo()?;
                let along = ["normal", "axis"].iter().find_map(|k| named.iter().find(|(n, _)| n == k));
                let normal = match along {
                    Some((_, e)) => json!(self.eval(e)?.v3()?),
                    None => Value::Null,
                };
                Ok(Val::Geo(Box::new(Geo::Faces {
                    child: Some(Box::new(child)),
                    index: Value::Null,
                    normal,
                    cut: Value::Null,
                })))
            }
            // `shell(x, t?)` (`_call_shell`, evaluator.py:2185) — hollow a solid to a
            // wall; `t` defaults to 0.04.
            "shell" => {
                let child = self.eval(arg(pos, 0, "shell")?)?.geo()?;
                let t = match self.opt_arg(pos, named, 1, "thickness")? {
                    Some(v) => v.as_f64()?,
                    None => 0.04,
                };
                Ok(Val::Geo(Box::new(Geo::Shell {
                    child: Some(Box::new(child)),
                    thickness: t,
                })))
            }
            // `bend(x, along: path, up: v?)` (`evaluator.py::_call_bend`)
            "bend" => {
                let child = self.eval(arg(pos, 0, "bend")?)?.geo()?;
                let (_, along) =
                    named.iter().find(|(k, _)| k == "along").ok_or(crate::vocab::BEND_NEEDS_PATH)?;
                let rail = self.eval(along)?.geo()?;
                let on = match &rail {
                    Geo::Edges { .. } => None,
                    rail => chart::geo_path_pts(rail),
                }
                .ok_or(crate::vocab::BEND_NEEDS_PATH)?;
                let path = curve::baked_pieces(chart::geo_path_pieces(&rail), &on)
                    .ok_or(crate::vocab::BEND_NEEDS_PATH)?;
                let up = match named.iter().find(|(k, _)| k == "up") {
                    Some((_, up)) => Some(self.eval(up)?.v3()?),
                    None => None,
                };
                if let Some(why) = up.and_then(|up| crate::frame_law::parallel_up(&on, up, "bend", chart::rail_ends(Some(&rail), &on), &[])) {
                    return Err(why);
                }
                match (up, rail_direction(&rail, &on)) {
                    (Some(up), _) => crate::frame_reads::note_stated("bend", span, &on, up),
                    (None, Some(t)) => {
                        crate::frame_reads::note_along(crate::frame_reads::Kind::Bend, span, t, &on);
                    }
                    (None, None) => {}
                }
                let at = 0.5 * crate::bend::length(&path);
                Ok(Val::Geo(Box::new(Geo::Bend { child: Some(Box::new(child)), path, at, up })))
            }
            // `bridge(a, b)` (`_call_bridge`, evaluator.py:2206) — a zero-DOF
            // auto-face loft between two built SOLIDS: no profiles, no args beyond
            // the two solids. The face pick + skin live in the realizer.
            "bridge" => {
                let a = self.eval(arg(pos, 0, "bridge")?)?.geo()?;
                let b = self.eval(arg(pos, 1, "bridge")?)?.geo()?;
                Ok(Val::Geo(Box::new(Geo::Bridge {
                    a: Some(Box::new(a)),
                    b: Some(Box::new(b)),
                })))
            }
            // `double_sided x` (`_call_double_sided`, evaluator.py:724) — marks a
            // one-sided surface two-sided. Geometrically a PASSTHROUGH: it emits NO
            // node, so the subject's tree reaches the wire unwrapped.
            "double_sided" => self.eval(arg(pos, 0, "double_sided")?),
            // `group [g0, g1, …]` (`_call_group`, evaluator.py:3254) — collect raw
            // geo into one `Group` VALUE (`rig` null, `stamps` empty — `geo_to_json`
            // walks every dataclass field, so both ride the wire regardless). A
            // NON-list argument is wrapped in a one-item Group, not passed through.
            "group" => {
                let mut items: Vec<Geo> = Vec::new();
                match pos.first() {
                    None => {}
                    Some(e) => {
                        let (node, at) = self.follow(e);
                        match &node.kind {
                            ExprKind::List(elems) => {
                                for it in elems {
                                    items.push(self.eval_in(at, it)?.geo()?);
                                }
                            }
                            _ => items.push(self.eval(e)?.geo()?),
                        }
                    }
                }
                Ok(Val::Geo(Box::new(Geo::Group {
                    items,
                    rig: None,
                    stamps: Vec::new(),
                })))
            }
            // `offset(x, d?)` (`_call_offset`, evaluator.py:2189) — POSITIONAL, and
            // `d` is evaluated BEFORE the child (the reference's argument order).
            "offset" => {
                let d = match self.opt_arg(pos, named, 1, "distance")? {
                    Some(v) => v.as_f64()?,
                    None => 0.0,
                };
                let child = self.eval(arg(pos, 0, "offset")?)?.geo()?;
                Ok(Val::Geo(Box::new(Geo::Offset {
                    child: Some(Box::new(child)),
                    distance: d,
                })))
            }
            // `smoothmin(a, b, k:)` (`_call_smoothmin`, evaluator.py:3348) — the
            // binary field blend, both operands POSITIONAL. `k` goes through the
            // `… or 0.05` read, so `k:0` is 0.05, not 0.
            "smoothmin" => {
                let a = self.eval(arg(pos, 0, "smoothmin")?)?.geo()?;
                let b = self.eval(arg(pos, 1, "smoothmin")?)?.geo()?;
                // 0.05 when the call has no `k:`. A written 0 stays 0: the plain union.
                let k = self.named_num(named, "k", 0.05)?;
                Ok(Val::Geo(Box::new(Geo::Smin {
                    a: Some(Box::new(a)),
                    b: Some(Box::new(b)),
                    k,
                })))
            }
            // `weld a b …` / `fuse a b …` (`_call_weld`, evaluator.py:3335;
            // `_call_fuse` is the SAME function). Variadic: a Group/list, loose
            // operands, or one of each — every positional is `_flatten`ed into ONE
            // bundle, so `weld (radial … of {…})` welds the combinator's copies.
            // `union` is NOT an alias: that is the infix ∪ boolean.
            "weld" | "fuse" => {
                let items = self.weld_items(pos)?;
                let fillet = self.named_num(named, "fillet", 0.0)?;
                Ok(Val::Geo(Box::new(Geo::Weld { items, fillet })))
            }
            // `edges x` (`_call_edges`, evaluator.py:2301) — a solid's edges as PATH
            // geometry (a Group of Paths, assembled by connectivity in the
            // realizer): a sweep rail / map target or a bevel selector.
            // `direction:`/`normal:` narrow to an edge family. The `edges from X`
            // spelling arrives as a `from` CLAUSE and is handled in `eval_clause`.
            "edges" => {
                let src = pos
                    .first()
                    .ok_or("edges needs a solid: `edges x` or `edges from x`")?;
                self.eval_edges(src, named)
            }
            // `square(s)` and `plane(s)`: a filled quad of one size (`_call_square`)
            "square" | "plane" => {
                let s = match self.opt_arg(pos, named, 0, "size")? {
                    Some(v) => v.as_num()?,
                    None => Num::int(1),
                };
                prim("quad", vec![("w", P::S(s.clone())), ("h", P::S(s))])
            }
            // `segment a b` (`_call_segment`, evaluator.py:961) — the simplest Path:
            // a straight 2-point spine. Both endpoints are read POSITIONALLY through
            // `_v3` (no named fallback), so this must NOT go through `parg`.
            //
            // The reference value is the bare tuple `("segment", a, b)`, so an axis or a
            // rail can read its two ends. Where a segment becomes the FIELD of a geo node
            // (a section, a profile), the reference writes `Path([a, b])`, which is the
            // form here (`evaluator.py`, `_seg_path`; AF-282).
            "segment" => {
                let a = self.eval(arg(pos, 0, "segment")?)?.v3x()?;
                let b = self.eval(arg(pos, 1, "segment")?)?.v3x()?;
                let ends = crate::compile::ex3n(&a).zip(crate::compile::ex3n(&b));
                let f3 = |p: &[Num; 3]| [p[0].f(), p[1].f(), p[2].f()];
                Ok(segment_val(f3(&a), f3(&b), ends.map(|(a, b)| [a, b])))
            }
            // `path(<axis>)` (`_call_path`): the line of an axis as a path to travel along,
            // from `pivot - dir/2` to `pivot + dir/2`. A segment is a path already.
            // `length(<path>)`: the exact arc length (op-sem §3.7.1), an INEXACT number
            "length" => {
                let at = self.eval(arg(pos, 0, "length")?)?.geo()?;
                Ok(Val::Num(Num::from(crate::edges::path_or_edge_length(&at)?)))
            }
            "path" => match self.eval(arg(pos, 0, "path")?)? {
                Val::Axis { origin: o, dir: d } => Ok(segment_val(
                    std::array::from_fn(|k| o[k] - d[k] / 2.0),
                    std::array::from_fn(|k| o[k] + d[k] / 2.0),
                    None,
                )),
                Val::Geo(g) if matches!(*g, Geo::Path { seg: Some(_), .. }) => Ok(Val::Geo(g)),
                _ => Err("`path` takes an axis: `path(axis(…))`".into()),
            },
            // `axis(<segment>|<vec>)` (`_call_axis`, evaluator.py:1129) — a rotation
            // line. A `segment` argument gives the CHORD's midpoint and direction;
            // any other argument gives a bare direction through the world origin
            // (mirrors `_v3`'s scalar/vector/Frame coercions). This is the general
            // builtin the reference dispatches everywhere `axis(...)` appears — a
            // named `anchor a = axis(...)` (ported separately, `compile::eval_anchor`)
            // AND an inline `by:(axis(...))`/`to:(axis(...))` slot both reach it.
            "axis" => {
                let arg = pos
                    .first()
                    .ok_or_else(|| "axis(): missing argument".to_string())?;
                let v = self.eval(arg)?;
                if matches!(v, Val::Axis { .. }) {
                    return Ok(v);
                }
                let spine = match &v {
                    Val::Geo(g) => chart::geo_path_pts(g),
                    _ => None,
                };
                let (origin, dir) = match spine.as_deref() {
                    Some([a, b]) => (
                        [
                            (a[0] + b[0]) / 2.0,
                            (a[1] + b[1]) / 2.0,
                            (a[2] + b[2]) / 2.0,
                        ],
                        [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                    ),
                    _ => match &v {
                        Val::Vec(_) => ([0.0, 0.0, 0.0], v.v3()?),
                        // No line can be read here. A default direction would
                        // turn the joint about the wrong line, silently.
                        _ => return Err(AXIS_ARG_MSG.into()),
                    },
                };
                Ok(Val::Axis { origin, dir })
            }
            "point" => {
                // an anchor point value: an explicit 3-vector (`point((x,y,z))` /
                // `point(pos)`) or the Q1-coerced flat form of exactly three scalars
                // (`point(x, y, z)`) — a real call grammar drops the inner tuple parens.
                // Other arities keep the lone-arg `v3` path (mirrors `_call_point`).
                if pos.len() == 3 {
                    let x = self.eval(&pos[0])?.as_f64()?;
                    let y = self.eval(&pos[1])?.as_f64()?;
                    let z = self.eval(&pos[2])?.as_f64()?;
                    Ok(Val::Vec(NumVec::from(vec![x, y, z])))
                } else {
                    let v = self.eval(&pos[0])?.v3()?;
                    Ok(Val::Vec(NumVec::from(v.to_vec())))
                }
            }
            "prism" => {
                let sides = self.parg(pos, named, 0, "sides")?.as_num()?;
                let r = self.parg(pos, named, 1, "radius")?.as_num()?;
                let h = self.parg(pos, named, 2, "height")?.as_num()?;
                prim(
                    "prism",
                    vec![("sides", P::I(sides.count("prism", "sides")?)), ("r", P::S(r)), ("h", P::S(h))],
                )
            }
            // `halfspace` (`_call_halfspace`): the Solid filling the side the plane's
            // normal points INTO, realized as a big bounded slab (±L box rotated so +Z
            // → the normal). Only reached as a `faces from <halfspace>` operand in the
            // charted subset — its exact geometry never reaches the wire (a `Faces`
            // surface value is not serialized), so it need only evaluate.
            "halfspace" => {
                use std::f64::consts::PI;
                let mut point = [0.0, 0.0, 0.0];
                let mut normal = [0.0, 0.0, 1.0];
                if let Some(pl) = pos.first() {
                    let (at, n) = self.plane_arg(pl, "halfspace", &["plane"])?;
                    (point, normal) = (at.unwrap_or(point), n);
                }
                if let Some(e) = named.iter().find(|(k, _)| k == "normal").map(|(_, e)| e) {
                    normal = self.eval(e)?.v3()?;
                }
                if let Some(e) = named.iter().find(|(k, _)| k == "at").map(|(_, e)| e) {
                    point = self.eval(e)?.v3()?;
                }
                let l = 8.0;
                let slab = Geo::Prim {
                    kind: "box".into(),
                    params: json!({
                        "min": vec_json([-l / 2.0, -l / 2.0, 0.0]),
                        "max": vec_json([l / 2.0, l / 2.0, l / 2.0]),
                    }), x: None,
                };
                let (nx, ny, nz) = (normal[0], normal[1], normal[2]);
                let nn = {
                    let m = (nx * nx + ny * ny + nz * nz).sqrt();
                    if m == 0.0 { 1.0 } else { m }
                };
                let (nx, ny, nz) = (nx / nn, ny / nn, nz / nn);
                let d = nz.clamp(-1.0, 1.0);
                let rot = if d > 1.0 - 1e-9 {
                    Mat4::IDENT
                } else if d < -1.0 + 1e-9 {
                    Mat4::rot('x', PI)
                } else {
                    Mat4::axis_angle([-ny, nx, 0.0], libm::acos(d))
                };
                let xf = Mat4::translate(point).matmul(&rot);
                Ok(apply_mat(Val::Geo(Box::new(slab)), xf))
            }
            // Scalar math builtins (a coupled DOF like `sin(swing) * 0.4`).
            // `sin`/`cos`/`tan` of an exact angle `r pi` are exact in the field
            // (`exactnum.py::cos`); any other angle is the libm f64.
            "sin" | "cos" | "tan" => {
                let x = self.parg(pos, named, 0, "x")?.as_num()?;
                let ex = x.ex().and_then(|e| match head {
                    "sin" => crate::exactnum::sin_exact(e),
                    "cos" => crate::exactnum::cos_exact(e),
                    _ => crate::exactnum::tan_exact(e),
                });
                Ok(Val::Num(match ex {
                    Some(e) => Num::exact(e),
                    None => match head {
                        "sin" => Num::follow(Op::Sin, &x, None, libm::sin(x.peek())),
                        "cos" => Num::follow(Op::Cos, &x, None, libm::cos(x.peek())),
                        _ => {
                            crate::branch::note(|| (x.peek() / std::f64::consts::PI).round());
                            Num::follow(Op::Tan, &x, None, libm::tan(x.peek()))
                        }
                    },
                }))
            }
            "abs" => Ok(Val::Num(self.parg(pos, named, 0, "x")?.as_num()?.abs())),
            // `floor`/`ceil` round toward -inf / +inf and are EXACT on a double —
            // the explicit escape hatch for integer-ish work, since `Index` is a
            // KIND rather than an integer type (DECISIONS.md 2026-08-13). They
            // decide on the exact value and return an exact integer.
            "floor" | "ceil" => {
                let x = self.parg(pos, named, 0, "x")?.as_num()?;
                let r = if head == "floor" { x.floor() } else { x.ceil() };
                crate::branch::note(|| r.peek());
                Ok(Val::Num(r))
            }
            "sqrt" => Ok(Val::Num(sqrt_num(&self.parg(pos, named, 0, "x")?.as_num()?)?)),
            "asin" | "acos" | "atan" => {
                let x = self.parg(pos, named, 0, "x")?.as_num()?;
                if head != "atan" && !(-1.0..=1.0).contains(&x.peek()) {
                    return Err(ERR_DOMAIN.to_string());
                }
                Ok(Val::Num(match head {
                    "asin" => Num::follow(Op::Asin, &x, None, libm::asin(x.peek())),
                    "acos" => Num::follow(Op::Acos, &x, None, libm::acos(x.peek())),
                    _ => Num::follow(Op::Atan, &x, None, libm::atan(x.peek())),
                }))
            }
            // `deg` is `math.radians` (`vocab.MATH1`) — degrees IN, radians out.
            // `turns` is turns IN, radians out.
            "deg" => Ok(Val::Num(crate::exactnum::deg_num(&self.parg(pos, named, 0, "x")?.as_num()?))),
            "turns" => {
                Ok(Val::Num(crate::exactnum::turns_num(&self.parg(pos, named, 0, "x")?.as_num()?)))
            }
            // `atan2(y, x)` — 0-ULP identical Rust↔CPython (RESEARCH.md:711).
            "atan2" => {
                let yn = self.parg(pos, named, 0, "y")?.as_num()?;
                let xn = self.parg(pos, named, 1, "x")?.as_num()?;
                let (y, x) = (yn.peek(), xn.peek());
                // the cut is the half-line `x < 0`, `y = 0`
                crate::branch::note(|| if x < 0.0 { 1.0 + (y < 0.0) as u8 as f64 } else { 0.0 });
                Ok(Val::Num(Num::follow(Op::Atan2, &yn, Some(&xn), libm::atan2(y, x))))
            }
            // `min`/`max` are PYTHON's builtins: ordered comparisons that keep the
            // FIRST argument on a tie, so `min(0.0, -0.0) == 0.0` and
            // `min(-0.0, 0.0) == -0.0`. `f64::min`/`f64::max` leave ±0 unspecified
            // and swallow NaN — spell the comparison out instead.
            "min" | "max" => {
                let mut a = self.eval(arg(pos, 0, head)?)?.as_num()?;
                for p in &pos[1..] {
                    a = a.pick(self.eval(p)?.as_num()?, head == "max");
                }
                Ok(Val::Num(a))
            }
            // `mod(a, b)` is Python float `%` — the remainder takes the sign of the
            // DIVISOR (`vocab.py:61`). CPython `float_rem` (Objects/floatobject.c):
            //     mod = fmod(a, b);
            //     if (mod) { if ((b < 0) != (mod < 0)) mod += b; }
            //     else     { mod = copysign(0.0, b); }
            // Rust `%` follows the DIVIDEND and `rem_euclid` follows neither, so the
            // branch is reproduced literally — including the signed-zero arm.
            // `hash(i)` / `hash(i, k)` and `rand(lo, hi, i)` / `rand(lo, hi, i, k)`
            // (`vocab.MATHV`): deterministic, pure. The evaluator reads the
            // positional arguments only (`evaluator.py`, the MATHV arm); the
            // checker owns the arity.
            "hash" | "rand" => {
                let mut args = Vec::with_capacity(pos.len());
                for e in pos {
                    args.push(self.eval(e)?.as_num()?);
                }
                if head == "hash" {
                    return Ok(Val::Num(crate::exactnum::hash01_num(&args)?));
                }
                if args.len() < 2 {
                    return Err(format!("rand() needs lo and hi, got {} argument(s)", args.len()));
                }
                Ok(Val::Num(crate::exactnum::rand_num(&args[0], &args[1], &args[2..])?))
            }
            "mod" => {
                let an = self.parg(pos, named, 0, "a")?.as_num()?;
                let bn = self.parg(pos, named, 1, "b")?.as_num()?;
                if bn.mark() == 0 && bn.is_zero() {
                    // Byte-identical to CPython's `f"{type(e).__name__}: {e}"` so
                    // `ref_eval_skip` degrades the part instead of aborting the shape.
                    return Err("ZeroDivisionError: float modulo".into());
                }
                // exact operands: `a - b floor(a / b)` (`exactnum.py::__mod__`)
                if let (Some(x), Some(y)) = (an.ex(), bn.ex()) {
                    if let Ok(r) = x.rem(y) {
                        let r = Num::exact(r);
                        crate::branch::note(|| ((an.f() - r.f()) / bn.f()).round());
                        return Ok(Val::Num(r));
                    }
                }
                let (a, b) = (an.peek(), bn.peek());
                let mut m = a % b; // Rust `%` on f64 IS C `fmod`
                if m != 0.0 {
                    if (b < 0.0) != (m < 0.0) {
                        m += b;
                    }
                } else {
                    m = 0.0f64.copysign(b);
                }
                crate::branch::note(|| ((a - m) / b).round());
                Ok(Val::Num(Num::follow(Op::Mod, &an, Some(&bn), m)))
            }
            // `frame origin: normal: up:` (`_call_frame`, evaluator.py:1498) and its
            // sugar `pivot (p) about:(v)` (`_call_pivot`, :1507) as first-class
            // VALUES. `compile_anchor` has its own copy for the anchor-NODE path;
            // this is the expression path — e.g. `align (seat)` resolving an anchor
            // name through the environment. Note the two heads default their origin
            // in OPPOSITE order (`frame` prefers `origin:`, `pivot` prefers pos[0]).
            "frame" | "pivot" => {
                // exact components stay exact: a frame of exact literals is an
                // exact frame (ruling Q15, `_call_frame` / `_call_pivot`)
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                let zero = || [Num::int(0), Num::int(0), Num::int(0)];
                let origin = if head == "frame" {
                    match g("origin") {
                        Some(e) => self.eval(e)?.v3x()?,
                        None => match pos.first() {
                            Some(e) => self.eval(e)?.v3x()?,
                            None => zero(),
                        },
                    }
                } else {
                    match pos.first() {
                        Some(e) => self.eval(e)?.v3x()?,
                        None => match g("origin") {
                            Some(e) => self.eval(e)?.v3x()?,
                            None => zero(),
                        },
                    }
                };
                let nkey = if head == "frame" {
                    g("normal")
                } else {
                    g("about").or_else(|| g("normal"))
                };
                let normal = match nkey {
                    Some(e) => self.eval(e)?.v3x()?,
                    None => [Num::int(0), Num::int(0), Num::int(1)],
                };
                // `pivot` never takes an `up:` — it is always the default reference.
                let up = match (head == "frame").then(|| g("up")).flatten() {
                    Some(e) => Some(self.eval(e)?.v3x()?),
                    None => None,
                };
                if up.is_none() {
                    let t = crate::frame_law::unit([normal[0].f(), normal[1].f(), normal[2].f()]);
                    crate::frame_reads::note(crate::frame_reads::Kind::Frame, span, t);
                }
                make_frame_num(&origin, &normal, up.as_ref())
            }
            // A PBR material (`_call_material`): a MaterialDef geo node. Colour
            // channels broadcast a scalar / hold a vec (or a Texture); scalar
            // channels hold a float (or a grayscale Texture); `name` is a string.
            "material" => {
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                // An omitted channel holds `null` (`∅`, plan §6): this arm fills no
                // default. `geo::complete` does that at each consumer.
                let base_color = self.mat_col(g("base_colour"))?;
                let metallic = self.mat_scal(g("metallic"))?;
                let roughness = self.mat_scal(g("roughness"))?;
                let emission = self.mat_col(g("emission"))?;
                let emission_strength = self.mat_num(g("emission_strength"))?;
                let transmission = self.mat_num(g("transmission"))?;
                let ior = self.mat_num(g("ior"))?;
                let alpha = self.mat_scal(g("alpha"))?;
                let normal = self.mat_tex(g("normal"))?;
                let flow = self.mat_num(g("flow"))?;
                let flow_width = self.mat_num(g("flow_width"))?;
                let density = self.mat_num(g("density"))?;
                if let Some((code, why)) = density.as_f64().and_then(crate::signatures::density_fault) {
                    if code.starts_with("E-") {
                        return Err(format!("{code}: {why}"));
                    }
                }
                let inside = match g("inside") {
                    None => None,
                    Some(_) if g("density").is_some() => {
                        return Err(format!("E-ARG: {}", crate::signatures::INSIDE_AND_DENSITY))
                    }
                    Some(e) => match crate::compile::eval_material_geo(e, self)? {
                        None => return Err("E-SORT: material 'inside' must be a Material or a Texture".into()),
                        Some(Geo::MaterialDef { inside: Some(_), .. }) => {
                            return Err(format!("E-ARG: {}", crate::signatures::INSIDE_TWICE))
                        }
                        Some(m) => Some(Box::new(m)),
                    },
                };
                let name = match g("name") {
                    Some(e) => match self.eval(e)? {
                        Val::Str(s) => json!(s),
                        _ => Value::Null,
                    },
                    None => Value::Null,
                };
                Ok(Val::Geo(Box::new(Geo::MaterialDef {
                    base_colour: base_color,
                    metallic,
                    roughness,
                    emission,
                    emission_strength,
                    transmission,
                    ior,
                    alpha,
                    normal,
                    flow,
                    flow_width,
                    name,
                    mid: mint_material_id(span),
                    density,
                    inside,
                    label: Value::Null,
                    held: false,
                })))
            }
            // A texture map (`_call_texture`): an image- or pattern-backed
            // `TextureDef`. `pattern` is an ENUM word read literally from the AST
            // (never resolved as a binding). `colours` is a list of rgb triples;
            // `range` an output remap (lo,hi); `pitch` a metric repeat.
            "texture" => {
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                let pattern = match g("pattern") {
                    Some(Expr { kind: ExprKind::Name(id), .. }) => json!(id),
                    _ => Value::Null,
                };
                let image = match g("image") {
                    Some(e) => match self.eval(e)? {
                        Val::Str(s) => json!(s),
                        _ => Value::Null,
                    },
                    None => Value::Null,
                };
                let scale = match g("scale") {
                    Some(e) => self.eval(e)?.out()?,
                    None => 1.0,
                };
                let pitch = match g("pitch") {
                    Some(e) => json!(self.eval(e)?.out()?),
                    None => Value::Null,
                };
                // A bound list (`let tones = [a, b]` then `colours: tones`) reads
                // the same as a literal one: follow the names to the list, and read its
                // items in the scope that it is written in.
                let mut colors = Vec::new();
                if let Some(e) = g("colours") {
                    let (list, at) = self.follow(e);
                    if let ExprKind::List(items) = &list.kind {
                        colors = self.in_scope(at, |env| {
                            items
                                .iter()
                                .map(|it| env.eval(it)?.colour_out())
                                .collect::<Result<_, String>>()
                        })?;
                    }
                }
                let range = match g("range") {
                    Some(e) => match self.eval(e)? {
                        Val::Vec(t) if t.count() >= 2 => json!([tape::out(&t.num(0)), tape::out(&t.num(1))]),
                        _ => Value::Null,
                    },
                    None => Value::Null,
                };
                // R15: an image leaf's decode comes from the elaboration of the file
                // the call is in; R6: its filter is an enum word read literally.
                let (decode, filter) = if image.is_null() {
                    (Value::Null, "linear".to_string())
                } else {
                    let d = self.tex_elab().leaves.get(&span.start).map_or("srgb", |l| l.decode);
                    let f = match g("filter") {
                        Some(Expr { kind: ExprKind::Name(id), .. }) if id == "nearest" => "nearest",
                        _ => "linear",
                    };
                    (json!(d), f.to_string())
                };
                let leaf = Geo::TextureDef {
                    image,
                    pattern,
                    scale,
                    colours: colors,
                    range,
                    pitch,
                    decode,
                    filter,
                    frame: self.leaf_frame(head, g("frame"))?,
                    stretch: self.leaf_stretch(head, g("stretch"))?,
                };
                self.phased(head, leaf, named)
            }
            // `pattern(kind, scale:|pitch:)` (`_call_pattern`): the RAW `[0,1]` value of
            // a procedural pattern — the colourless texture leaf with an explicit
            // range `(0,1)`. The kind is an ENUM word read literally from the AST.
            "pattern" => {
                let pattern = match pos.first() {
                    Some(Expr { kind: ExprKind::Name(id), .. }) => json!(id),
                    _ => Value::Null,
                };
                let scale = match named.iter().find(|(n, _)| n == "scale") {
                    Some((_, e)) => self.eval(e)?.out()?,
                    None => 1.0,
                };
                let pitch = match named.iter().find(|(n, _)| n == "pitch") {
                    Some((_, e)) => json!(self.eval(e)?.out()?),
                    None => Value::Null,
                };
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                let leaf = Geo::TextureDef {
                    image: Value::Null,
                    pattern,
                    scale,
                    colours: Vec::new(),
                    range: json!([0.0, 1.0]),
                    pitch,
                    decode: Value::Null,
                    filter: "linear".to_string(),
                    frame: self.leaf_frame(head, g("frame"))?,
                    stretch: self.leaf_stretch(head, g("stretch"))?,
                };
                self.phased(head, leaf, named)
            }
            // `mix(a, b, mask: m)` (`_call_mix`): `TexOp { op: "mix", args: [a, b, m] }`.
            // A texture rides as its geo Value, a number as a float and a tuple as a
            // 3-array. The size bound of plan §8.3 is checked here, where the tree
            // exists.
            "mix" => {
                let mask = named.iter().find(|(n, _)| n == "mask").map(|(_, e)| e);
                let (Some(a), Some(_), Some(_)) = (pos.first(), pos.get(1), mask) else {
                    return Err("mix takes two positional values and `mask:`".to_string());
                };
                let a = self.eval(a)?;
                self.tex_head("mix", a, &pos[1..], named)
            }
            // `smoothstep | clamp | remap (t, lo, hi)` (`_tex_fn`, plan step 2):
            // `TexOp { op: <head>, args: [t, lo, hi] }`. `remap` of an Ease is the
            // reference's Ease rescale, which this evaluator does not hold as a
            // value, so a non-texture field keeps the old refusal.
            "smoothstep" | "clamp" | "remap" if !pos.is_empty() => {
                let t = self.eval(&pos[0])?;
                self.tex_head(head, t, &pos[1..], named)
            }
            // `connect <a> <b>` with NO `with` clause — the truss defaults
            // (`box`, 0.08). The `with strut …` spelling arrives as a clause and
            // routes through `eval_clause`, but both land in the same code.
            "connect" => self.eval_connect(pos, None),
            // `round(x, r)` is `x |> round(r)`
            h if POSE_HEADS.contains(&h) && !pos.is_empty() => {
                let subj = self.eval(&pos[0])?;
                let name = ExprKind::Name(head.into()).spanned(span);
                let (pos, named) = (pos[1..].to_vec(), named.to_vec());
                let call = ExprKind::Call { head: Box::new(name), pos, named }.spanned(span);
                self.apply_transform(subj, &call)
            }
            // The reference's builtin-dispatch fallthrough (`evaluator.py:584`)
            // raises `EvalError(f"unsupported head '{h}'")`. The text is WIRE DATA:
            // a part whose expression raises this degrades to an `AssetIR.skips`
            // row carrying the message verbatim (see `compile::ref_eval_skip`), so
            // it must match the reference byte for byte.
            // AF-230: the reference reads an instance as a value here.
            other if self.is_file_shape(other) => Err(format!(
                "`{other}` is a shape, and this position needs geometry: write \
                 `part a = {other}(…)` and use `a` here"
            )),
            other => Err(format!("unsupported head '{other}'")),
        }
    }

    /// `_phased`: `phase: f` of a leaf is the operation `TexOp { op: "phase", args: [leaf, f] }`.
    fn phased(&mut self, head: &str, leaf: Geo, named: &[(String, Expr)]) -> Result<Val, String> {
        let Some((_, e)) = named.iter().find(|(n, _)| n == "phase") else {
            return Ok(Val::Geo(Box::new(leaf)));
        };
        let f = tex_arg(self.eval(e)?)?;
        if f.is_array() {
            return Err(format!("E-SORT: `{head} phase:` is a scalar field or a number"));
        }
        tex_op("phase", vec![serde_json::to_value(&leaf).map_err(|x| x.to_string())?, f])
    }

    /// `_leaf_stretch`: `stretch:` of a pattern leaf, 1 when the author states none.
    fn leaf_stretch(&mut self, head: &str, e: Option<&Expr>) -> Result<f64, String> {
        let Some(e) = e else { return Ok(1.0) };
        let s = self.eval(e)?.out()?;
        if tape::above(s, 0.0) && s.is_finite() {
            Ok(s)
        } else {
            Err(format!("`{head} stretch:` must be more than 0"))
        }
    }

    /// `_leaf_frame`: `frame:` of a pattern leaf, `[origin, normal, up]`, or `null`.
    fn leaf_frame(&mut self, head: &str, e: Option<&Expr>) -> Result<Value, String> {
        let Some(e) = e else { return Ok(Value::Null) };
        let Val::Frame { origin, normal, up, right, .. } = self.eval(e)? else {
            return Err(format!(
                "E-SORT: `{head} frame:` needs a Frame, such as `frame(normal: (0, 0, 1))` or \
                 `part @ center`"
            ));
        };
        let m = frame_mat(origin, normal, up, right).m;
        Ok(json!([3, 2, 1].map(|c| [m[c], m[4 + c], m[8 + c]])))
    }

    /// Does the file of this environment declare a shape `name`?
    fn is_file_shape(&self, name: &str) -> bool {
        self.file_program.unwrap_or(self.body).iter().any(
            |s| matches!(&s.kind, StmtKind::Shape { name: n, .. } if n == name),
        )
    }

    /// The `Geo::Fracture` of these settings; a `break` gives it no `child`.
    pub(crate) fn fracture(&mut self, child: Option<Box<Geo>>, named: &[(String, Expr)]) -> Result<Geo, String> {
        let dist = match named.iter().find(|(k, _)| k == "dist").map(|(_, e)| &e.kind) {
            Some(ExprKind::Name(id)) => id.clone(),
            _ => vocab::cell_dist(named).to_string(),
        };
        let mut cnt = |k: &str, d: f64| self.named_count("fracture", named, k, d).map(|n| n.max(1));
        let (count, nx, ny, nz) =
            (cnt("count", 12.0)?, cnt("nx", 2.0)?, cnt("ny", 1.0)?, cnt("nz", 1.0)?);
        vocab::check_copies("fracture", &[count])?;
        vocab::check_copies("fracture", &[nx, ny, nz])?;
        Ok(Geo::Fracture {
            child,
            dist,
            count,
            nx,
            ny,
            nz,
            gap: self.named_num(named, "gap", 0.0)?,
            seed: self.named_seed("fracture", named)?,
        })
    }

    /// A material COLOUR channel (`_call_material::col`): a `Texture` rides as its
    /// geo Value, a scalar/vec broadcasts to a 3-vec; absent → `null` (`∅`).
    fn mat_col(&mut self, e: Option<&Expr>) -> Result<Value, String> {
        match e {
            None => Ok(Value::Null),
            Some(e) => match self.eval(e)? {
                Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string()),
                v => v.colour_out(),
            },
        }
    }
    /// A material SCALAR channel (`::scal`): a float, or a grayscale `Texture`.
    fn mat_scal(&mut self, e: Option<&Expr>) -> Result<Value, String> {
        match e {
            None => Ok(Value::Null),
            Some(e) => match self.eval(e)? {
                Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string()),
                v => Ok(json!(v.out()?)),
            },
        }
    }
    /// A material float channel (`::num`).
    fn mat_num(&mut self, e: Option<&Expr>) -> Result<Value, String> {
        match e {
            None => Ok(Value::Null),
            Some(e) => Ok(json!(self.eval(e)?.out()?)),
        }
    }
    /// `hull(a, b, …)` (`evaluator.py::_hull`): the convex hull of the operands and of what
    /// is in them. There is at least one (`check_operands`).
    fn eval_hull(&mut self, operands: &[&Expr], named: &[(String, Expr)]) -> Result<Val, String> {
        if let Some(msg) = crate::sem::hull_arg_errors(named).first() {
            return Err(format!("E-ARG: {msg}"));
        }
        let flat = operands[0].in_plane.get();
        let (mut items, mut loose) = (Vec::new(), Vec::new());
        for e in operands {
            self.hull_items(e, &mut items, &mut loose)?;
        }
        if !loose.is_empty() {
            items.push(Geo::Path { pts: json!(loose), pieces: Vec::new(), seg: None });
        }
        let geo = Geo::Hull { items };
        match crate::hull_points::flat_points(&geo).map(|pts| crate::hull::span(&pts).0) {
            Some(0 | 1) => return Err(crate::hull_points::NO_AREA.into()),
            Some(2) if !flat => return Err(crate::hull_points::FLAT_SOLID.into()),
            Some(3) if flat => return Err(crate::hull_points::NOT_FLAT.into()),
            None if flat => return Err(crate::hull_points::NOT_SEEN.into()),
            _ => {}
        }
        Ok(Val::Geo(Box::new(geo)))
    }

    /// The items of a `hull`, in the order of the text, and its loose points.
    fn hull_items(
        &mut self,
        e: &Expr,
        items: &mut Vec<Geo>,
        loose: &mut Vec<[f64; 3]>,
    ) -> Result<(), String> {
        // a list is no value, so a name is followed to it
        let (node, at) = self.follow(e);
        if let ExprKind::List(xs) = &node.kind {
            return self.in_scope(at, |env| {
                xs.iter().try_for_each(|x| env.hull_items(x, items, loose))
            });
        }
        // a `group` value holds geometry alone, so its points are read here
        if let ExprKind::Call { head, pos, .. } = &node.kind {
            if let (ExprKind::Name(h), [x]) = (&head.kind, &pos[..]) {
                if h == "group" {
                    return self.in_scope(at, |env| env.hull_items(x, items, loose));
                }
            }
        }
        match self.eval(e)? {
            Val::Vec(v) if v.len() == 2 => loose.push([v[0], v[1], 0.0]),
            Val::Vec(v) => loose.push(Val::Vec(v).v3()?),
            Val::Geo(g) => {
                let from = items.len();
                Self::flatten_geo(*g, items);
                if items[from..].iter().any(|g| !crate::hull_points::has_points(g)) {
                    return Err(HULL_OPERAND.into());
                }
            }
            _ => return Err(HULL_OPERAND.into()),
        }
        Ok(())
    }

    /// `loft([a, b, c, …])` (`evaluator.py::_loft_through`). A list of two IS
    /// `loft(a, b)`.
    fn loft_through(&mut self, items: &[Expr], named: &[(String, Expr)]) -> Result<Val, String> {
        check_loft_args(1, Some(items.len()), named)?;
        let mut sections = Vec::with_capacity(items.len());
        for e in items {
            sections.push(self.eval(e)?.geo()?);
        }
        refuse_flat_loft(&sections)?;
        if sections.len() == 2 {
            let b = sections.pop().map(Box::new);
            let a = sections.pop().map(Box::new);
            return Ok(Val::Geo(Box::new(Geo::Loft { a, b })));
        }
        let secs: Vec<_> = sections.iter().map(crate::loft::section).collect();
        let curves = crate::loft::matched(secs)?;
        let ruled = named.iter().any(|(k, v)| {
            k == "ruled" && matches!(&v.kind, ExprKind::Name(id) if id == "true")
        });
        Ok(Val::Geo(Box::new(Geo::LoftN { sections, curves, ruled })))
    }
    /// A material TEXTURE channel (`::tex`): a `Texture` geo Value, else null.
    fn mat_tex(&mut self, e: Option<&Expr>) -> Result<Value, String> {
        match e {
            None => Ok(Value::Null),
            Some(e) => match self.eval(e)? {
                Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string()),
                _ => Ok(Value::Null),
            },
        }
    }
}

/// `_boolean`: the laws of ∅, then the broadcast of the first operand over its group, then
/// one node.
fn boolean(op: &str, a: Geo, b: Geo) -> Geo {
    match (crate::loft::is_empty(&a), crate::loft::is_empty(&b)) {
        (false, false) => {}
        // the identity of ∪, and `x ∩ ∅ = ∅`
        (true, _) if op == "union" => return b,
        (true, _) => return a,
        (false, true) => return if op == "intersect" { b } else { a },
    }
    match a {
        Geo::Group { items, .. } => Geo::Group {
            items: items.into_iter().map(|it| boolean(op, it, b.clone())).collect(),
            rig: None,
            stamps: vec![],
        },
        a => Geo::Op { op: op.to_string(), a: Some(Box::new(a)), b: Some(Box::new(b)) },
    }
}

/// `_is_surface_value` (`evaluator.py:476`): a Geo value usable as a 2-param mount
/// domain — the modeled surface kinds (a selector, a sub-patch/side, a bare planar
/// surface prim, a sweep ribbon), or an `Xf` over one.
pub(crate) fn is_surface_value(g: &Geo) -> bool {
    match g {
        Geo::SurfaceSel { .. }
        | Geo::SubSurf { .. }
        | Geo::SideRef { .. }
        | Geo::Sweep { .. }
        | Geo::Revolve { .. }
        | Geo::Loft { .. }
        | Geo::LoftN { .. }
        | Geo::Faces { .. } => true,
        Geo::Prim { kind, .. } => vocab::is_flat_surface_kind(kind),
        Geo::Xf { child: Some(c), .. } => is_surface_value(c),
        Geo::Bevel { child: Some(c), .. } if crate::loft::is_rounded(g) => is_surface_value(c),
        _ => false,
    }
}

/// The surface-selector name of a clause head (`planar(…)` / bare `cylindrical`),
/// or `None` if the head is not one of the `on <solid>` selectors.
fn selector_head(head: &Expr) -> Option<&'static str> {
    let name = match &head.kind {
        ExprKind::Name(id) => id.as_str(),
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(id) => id.as_str(),
            _ => return None,
        },
        _ => return None,
    };
    match name {
        "planar" => Some("planar"),
        "cylindrical" => Some("cylindrical"),
        "conical" => Some("conical"),
        "spherical" => Some("spherical"),
        "tubular" => Some("tubular"),
        _ => None,
    }
}

/// The bare name of a CLAUSE head — a `Name` (`faces`) or a `Call` on a `Name`
/// (`cap(at:end)` / `cylindrical(axis:…)`), else `None`.
fn clause_head_name(head: &Expr) -> Option<&str> {
    match &head.kind {
        ExprKind::Name(id) => Some(id.as_str()),
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(id) => Some(id.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// The named args of a clause head call (`cap(at:end)` → `[(at, end)]`), else `&[]`.
fn clause_head_named(head: &Expr) -> &[(String, Expr)] {
    match &head.kind {
        ExprKind::Call { named, .. } => named,
        _ => &[],
    }
}

/// The value expression of a value-binding statement (`let`/`part`/`surface`/…/`def`).
fn stmt_expr(st: &Stmt) -> Option<&Expr> {
    match &st.kind {
        StmtKind::Let { value, .. }
        | StmtKind::Named { value, .. }
        | StmtKind::Def { value, .. } => Some(value),
        _ => None,
    }
}

/// `_find_cut_host.scan` (`evaluator.py:2271`): find `A ∩ cname` / `cname ∩ A`
/// (host = the OTHER operand, INTERSECT) or `A ∖ cname` (host = left, DIFF) under
/// `e`, first match in a pre-order walk. Returns `(host, intersect)`.
fn scan_cut<'a>(
    e: &'a Expr,
    cutter: &str,
    dm: &HashMap<&str, &Expr>,
) -> Option<(Option<&'a Expr>, bool)> {
    let is_cutter = |e: &Expr| {
        matches!(&e.kind, ExprKind::Name(id) if crate::sem::last_name(id, dm) == cutter)
    };
    if let ExprKind::Bin(op, l, r) = &e.kind {
        if op == "∩" {
            for (host, other) in [(l.as_ref(), r.as_ref()), (r.as_ref(), l.as_ref())] {
                if is_cutter(other) {
                    return Some((Some(host), true));
                }
            }
        } else if op == "∖" && is_cutter(r) {
            return Some((Some(l.as_ref()), false)); // host ∖ cutter only
        }
    }
    let kids: Vec<&Expr> = match &e.kind {
        ExprKind::Unary(_, x) => vec![x],
        ExprKind::Bin(_, l, r) | ExprKind::Range(l, r) | ExprKind::At(l, r)
        | ExprKind::Pipe(l, r) | ExprKind::Subscript(l, r) => vec![l, r],
        ExprKind::Field(b, _) => vec![b],
        ExprKind::Call { head, pos, named } => {
            let mut v = vec![head.as_ref()];
            v.extend(pos.iter());
            v.extend(named.iter().map(|(_, e)| e));
            v
        }
        ExprKind::Clause { head, arg, .. } => vec![head.as_ref(), arg.as_ref()],
        ExprKind::Vec(items) | ExprKind::List(items) => items.iter().collect(),
        _ => vec![],
    };
    for k in kids {
        if let Some(got) = scan_cut(k, cutter, dm) {
            return Some(got);
        }
    }
    None
}

/// `_enum_word` (`evaluator.py`): a named arg whose value is an enum WORD (a `Name`
/// node read literally, never resolved as a binding) → its id, else `default`.
fn enum_word(named: &[(String, Expr)], key: &str, default: &str) -> String {
    match named.iter().find(|(k, _)| k == key).map(|(_, e)| e) {
        Some(Expr { kind: ExprKind::Name(id), .. }) => id.clone(),
        _ => default.to_string(),
    }
}

/// `_scatter_elements` (`evaluator.py:2782`): the element AST node(s) of a scatter —
/// a single `of { e }` closure, or the items of `of [a, b, …]`. A bare `of <e>`
/// (non-closure, non-list) is the single element.
/// The `of` body of a stamping combinator: a `{ … }` closure (its declared
/// binders + result expression) or an `[a, b, …]` cycle list.
enum StampBody<'e> {
    Closure(&'e [(String, Option<String>)], &'e crate::ast::Block),
    Cycle(Vec<&'e Expr>),
}

/// Is this `of`-clause head a FRAME-LAYING stamp combinator? → `(layout name,
/// charted)`. `charted` is true for the `… on S of {…}` form (`n.clause_expr["on"]`
/// in the reference), which additionally runs the distributed-mark classification.
/// `mirror`/`scatter` are intercepted before this (their own value tiers).
/// `chain` lays no frames, it is a SEQUENTIAL fold: [`Env::eval_raw_chain`].
fn stamp_head_kind(head: &Expr) -> Option<(&str, bool)> {
    if let Some((name, _, _)) = crate::compile::chart_mount_of(head) {
        return Some((name, true));
    }
    if crate::compile::rail_mount_of(head).is_some() {
        return Some(("linear", false));
    }
    match crate::compile::call_head_name(head) {
        Some(n @ ("grid" | "linear" | "ring" | "radial" | "place" | "map" | "chain")) => {
            Some((n, false))
        }
        _ => None,
    }
}

/// `_frame_value` (`evaluator.py:2372`): a stamping frame's composed `Frame.mat()`
/// → the `("frame", origin, normal, up, right)` value a `of { f: Frame -> … }`
/// binder reads. Basis columns of the row-major matrix: col0 = right, col1 = up,
/// col2 = normal, col3 = origin.
fn frame_value(mat: &Mat4) -> Val {
    // an exact stamp frame gives an EXACT frame value (ruling Q15)
    if let Some(e) = mat.xe() {
        let c = |a: usize, b: usize, d: usize| [e[a].clone(), e[b].clone(), e[d].clone()];
        let x = [c(3, 7, 11), c(2, 6, 10), c(1, 5, 9), c(0, 4, 8)];
        let l = crate::exactnum::lower3;
        return Val::Frame {
            origin: l(&x[0]),
            normal: l(&x[1]),
            up: l(&x[2]),
            right: l(&x[3]),
            x: Some(Rc::new(x)),
        };
    }
    let m = &mat.m;
    Val::Frame {
        origin: [m[3], m[7], m[11]],
        normal: [m[2], m[6], m[10]],
        up: [m[1], m[5], m[9]],
        right: [m[0], m[4], m[8]], x: None,
    }
}

/// A `FrameSet` member's `G.Frame.pos` — the translation column of its composed
/// `Frame.mat()` (`translate(pos) @ rot`, whose last column is `pos` exactly).
fn frame_origin(m: &Mat4) -> [f64; 3] {
    [m.m[3], m.m[7], m.m[11]]
}

/// `_align_z` (`evaluator.py:1587`): the rotation taking local +Z onto `d`.
/// `L` is `math.sqrt(sum(c * c for c in d)) or 1.0` — CPython's BUILTIN `sum()`,
/// so Neumaier-compensated, not a naive fold.
pub(crate) fn align_z(d: [f64; 3]) -> Mat4 {
    let l = crate::pathmath::neumaier_sum(d.iter().map(|c| c * c)).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    let dn = [d[0] / l, d[1] / l, d[2] / l];
    let dot = dn[2];
    if dot > 0.99999 {
        return Mat4::IDENT;
    }
    if dot < -0.99999 {
        return Mat4::rot('x', std::f64::consts::PI);
    }
    // axis = z × d
    Mat4::axis_angle([-dn[1], dn[0], 0.0], libm::acos(dot.clamp(-1.0, 1.0)))
}

/// `_strut` (`evaluator.py:1598`): one truss member spanning `p`→`q`, a `box` or
/// `cyl` prim of thickness `t` posed by `translate(mid) @ align_z(d)`. The length
/// falls back to `1e-4` (not `1.0`) for a degenerate span.
fn strut_geo(p: [f64; 3], q: [f64; 3], t: f64, shape: &str) -> Geo {
    let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
    let l = crate::pathmath::neumaier_sum(d.iter().map(|c| c * c)).sqrt();
    let l = if l == 0.0 { 1e-4 } else { l };
    let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0, (p[2] + q[2]) / 2.0];
    let mat = Mat4::translate(mid).matmul(&align_z(d));
    let prim = if shape == "cyl" {
        Geo::Prim { kind: "cyl".into(), params: json!({ "r": t / 2.0, "h": l }), x: None }
    } else {
        Geo::Prim {
            kind: "box".into(),
            params: json!({
                "min": [-t / 2.0, -t / 2.0, -l / 2.0],
                "max": [t / 2.0, t / 2.0, l / 2.0],
            }), x: None,
        }
    };
    Geo::Xf {
        mat: Box::new(Geo::Mat4 { m: mat.m.to_vec(), x: mat.x.clone() }),
        child: Some(Box::new(prim)),
        place: false,
    }
}

/// `refgraph.refd_names` (`aitna/refgraph.py:33`): every `Name` referenced anywhere
/// in an expression (one level — definitions are not followed). A CALL HEAD is not
/// a Name in the reference AST (`A.Call.head` is a bare string), so a `Name`-shaped
/// head is skipped here to match.
/// `_face_rect` (`evaluator.py:1802`): `(axis, sign, plane, (u, v), lo, hi)` of the
/// analytic-AABB face pointing along a cardinal `normal`, or `None` when the
/// subject has no bounds.
///
/// LANDMINE: `axis = max(range(3), key=…)` — Python's `max` keeps the FIRST
/// extremum, so a tie (e.g. `normal:(1, 1, 0)`) picks the LOWER index. A Rust
/// `max_by` keeps the LAST and would select the wrong face.
type FaceRect = (usize, f64, f64, (usize, usize), [f64; 3], [f64; 3]);

fn face_rect(geo: &Geo, normal: [f64; 3]) -> Option<FaceRect> {
    let (lo, hi) = crate::extent::place_box(geo)?;
    let mut axis = 0usize;
    for i in 1..3 {
        if normal[i].abs() > normal[axis].abs() {
            axis = i;
        }
    }
    let sign = if normal[axis] >= 0.0 { 1.0 } else { -1.0 };
    let plane = if sign > 0.0 { hi[axis] } else { lo[axis] };
    let us: Vec<usize> = (0..3).filter(|&i| i != axis).collect();
    Some((axis, sign, plane, (us[0], us[1]), lo, hi))
}

/// `_face_box` (`evaluator.py:1816`): an axis-aligned box prim spanning
/// `[umin,umax] × [vmin,vmax]` in the face plane and `base`→`top` along its normal.
#[allow(clippy::too_many_arguments)]
fn face_box(
    axis: usize,
    u: usize,
    v: usize,
    umin: f64,
    umax: f64,
    vmin: f64,
    vmax: f64,
    base: f64,
    top: f64,
) -> Geo {
    let mut mn = [0.0f64; 3];
    let mut mx = [0.0f64; 3];
    mn[u] = umin;
    mx[u] = umax;
    mn[v] = vmin;
    mx[v] = vmax;
    mn[axis] = base.min(top);
    mx[axis] = base.max(top);
    Geo::Prim {
        kind: "box".into(),
        params: json!({ "min": [mn[0], mn[1], mn[2]], "max": [mx[0], mx[1], mx[2]] }), x: None,
    }
}

/// `_clip_halfplane` (`evaluator.py:1824`): Sutherland–Hodgman clip of a convex
/// polygon to `{ p : (p − o)·n ≥ 0 }`. Shared by the Voronoi bisectors and the
/// inset's edge-offset planes, so both must round identically.
fn clip_halfplane(poly: &[(f64, f64)], ox: f64, oy: f64, nx: f64, ny: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let m = poly.len();
    for i in 0..m {
        let (ax, ay) = poly[i];
        let (bx, by) = poly[(i + 1) % m];
        let da = (ax - ox) * nx + (ay - oy) * ny;
        let db = (bx - ox) * nx + (by - oy) * ny;
        if da >= 0.0 {
            out.push((ax, ay));
        }
        if (da > 0.0) != (db > 0.0) {
            let t = if da - db != 0.0 { da / (da - db) } else { 0.0 };
            out.push((ax + t * (bx - ax), ay + t * (by - ay)));
        }
    }
    out
}

/// `_voronoi_cells` (`evaluator.py:1843`): each seed's cell as the bounding rect
/// clipped by every perpendicular bisector. Seed order is load-bearing — the clip
/// sequence (and its `break` on a degenerate cell) is order-sensitive.
fn voronoi_cells(seeds: &[(f64, f64)], rect2d: (f64, f64, f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let (x0, y0, x1, y1) = rect2d;
    let mut cells = Vec::new();
    for (i, &(sx, sy)) in seeds.iter().enumerate() {
        let mut cell = vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        for (j, &(tx, ty)) in seeds.iter().enumerate() {
            if j == i {
                continue;
            }
            let (mx, my) = ((sx + tx) / 2.0, (sy + ty) / 2.0); // bisector midpoint
            let (nx, ny) = (sx - tx, sy - ty); // normal toward this seed
            cell = clip_halfplane(&cell, mx, my, nx, ny);
            if cell.len() < 3 {
                break;
            }
        }
        if cell.len() >= 3 {
            cells.push(cell);
        }
    }
    cells
}

/// `_inset_convex` (`evaluator.py:1863`): shrink a convex CCW polygon inward by
/// `d` (the shrink IS the seam). `math.hypot` — the crate's proven 0-ULP
/// [`crate::vecnorm::hypot2`], not a naive `sqrt(x*x + y*y)`.
fn inset_convex(poly: &[(f64, f64)], d: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = poly.to_vec();
    let m = poly.len();
    for i in 0..m {
        let (ax, ay) = poly[i];
        let (bx, by) = poly[(i + 1) % m];
        let (ex, ey) = (bx - ax, by - ay);
        let l = crate::vecnorm::hypot2(ex, ey);
        if l < 1e-9 {
            continue;
        }
        let (nx, ny) = (-ey / l, ex / l); // left normal = inward for CCW
        out = clip_halfplane(&out, ax + nx * d, ay + ny * d, nx, ny);
        if out.len() < 3 {
            return Vec::new();
        }
    }
    out
}

/// `_face_poly_prism` (`evaluator.py:1878`): a polygon lying in the face's u/v
/// plane, extruded by `depth` and permuted into world by the cardinal axis map
/// (col0 → u, col1 → v, col2 → sign·normal, translation on the face plane).
fn face_poly_prism(
    pts: &[(f64, f64)],
    axis: usize,
    u: usize,
    v: usize,
    plane: f64,
    sign: f64,
    depth: f64,
) -> Geo {
    let arr: Vec<Value> = pts.iter().map(|&(px, py)| json!([px, py, 0.0])).collect();
    let prof = Geo::Prim { kind: "polygon".into(), params: json!({ "pts": arr }), x: None };
    let prism = Geo::Extrude { profile: Some(Box::new(prof)), height: depth, x: None };
    let mut col = [[0.0f64; 3]; 3];
    col[0][u] = 1.0;
    col[1][v] = 1.0;
    col[2][axis] = sign;
    let mut t = [0.0f64; 3];
    t[axis] = plane;
    let m = Mat4::of([
            col[0][0], col[1][0], col[2][0], t[0], //
            col[0][1], col[1][1], col[2][1], t[1], //
            col[0][2], col[1][2], col[2][2], t[2], //
            0.0, 0.0, 0.0, 1.0,
        ]);
    Geo::Xf {
        mat: Box::new(Geo::Mat4 { m: m.m.to_vec(), x: m.x.clone() }),
        child: Some(Box::new(prism)),
        place: false,
    }
}

/// `refgraph.refd_names` over a BLOCK body — the reference walks every child node
/// of `A.Block`, i.e. its `let`/`fn` locals' driving expressions AND its result.
fn refd_names_block(blk: &crate::ast::Block) -> std::collections::HashSet<&str> {
    let mut seed: Vec<&Expr> = block_exprs(blk);
    seed.push(&blk.result);
    refd_names_from(seed)
}

/// The driving expressions of a block's `let`/`fn` locals.
fn block_exprs(blk: &crate::ast::Block) -> Vec<&Expr> {
    blk.locals
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Let { value, .. } | StmtKind::Def { value, .. } => Some(value),
            StmtKind::Fn { body, .. } => Some(body),
            _ => None,
        })
        .collect()
}

fn refd_names_from(seed: Vec<&Expr>) -> std::collections::HashSet<&str> {
    let mut out = std::collections::HashSet::new();
    let mut stack: Vec<&Expr> = seed;
    while let Some(n) = stack.pop() {
        match &n.kind {
            ExprKind::Name(id) => {
                out.insert(id.as_str());
            }
            ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_) | ExprKind::Empty(_) => {}
            ExprKind::Unary(_, x) => stack.push(x),
            ExprKind::Bin(_, l, r) | ExprKind::Range(l, r) => {
                stack.push(l);
                stack.push(r);
            }
            ExprKind::At(a, b) | ExprKind::Pipe(a, b) | ExprKind::Subscript(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            ExprKind::Field(b, _) => stack.push(b),
            ExprKind::Call { head, pos, named } => {
                // a bare-Name head is the call's NAME, not a value reference.
                if !matches!(&head.kind, ExprKind::Name(_)) {
                    stack.push(head);
                }
                stack.extend(pos.iter());
                stack.extend(named.iter().map(|(_, v)| v));
            }
            ExprKind::Clause { head, arg, .. } => {
                stack.push(head);
                stack.push(arg);
            }
            ExprKind::Vec(items) | ExprKind::List(items) => stack.extend(items.iter()),
            // A nested block's `let`/`fn` locals are child nodes of `A.Block` too,
            // so `refgraph.refd_names` reaches their driving expressions.
            ExprKind::Closure { body, .. } => {
                stack.extend(block_exprs(body));
                stack.push(&body.result);
            }
        }
    }
    out
}

fn scatter_elements(of_arg: &Expr) -> Result<Vec<&Expr>, String> {
    match &of_arg.kind {
        ExprKind::List(items) => Ok(items.iter().collect()),
        _ => Ok(vec![of_arg]),
    }
}

/// `_clamp01` (`evaluator.py`): clamp into the chart-safe band `[0.02, 0.98]`
/// (keeps scattered points off the exact face edge). `clamp` matches the reference
/// `min(max(x, 0.02), 0.98)` including NaN propagation (the previous
/// `x.max(0.02).min(0.98)` chain mapped NaN → 0.02, a latent divergence). Value-
/// first bounds-clamp only — `scatter_coords` (below) already refuses a non-finite
/// coordinate via [`require_finite_uv`] before this ever runs, so this no longer
/// needs to be NaN-safe.
fn clamp01(x: f64) -> f64 {
    x.clamp(0.02, 0.98)
}

/// `_scatter_coords` (`evaluator.py`): chart `[0,1]²` samples by distribution.
/// Any word other than `poisson`/`voronoi` falls to `jittered` (the reference's
/// `else` arm), so an unknown distribution scatters rather than failing. A MINT
/// point: every coordinate is checked finite before it reaches a chart's `sample`
/// (the charted `scatter` path) or a world AABB lerp (`panel`/`fracture`'s
/// `dist:voronoi`/`dist:poisson`, which never touch a `Chart` at all) — one guard
/// covers both, matching `evaluator.py::_scatter_coords`.
fn scatter_coords(count: i64, density: f64, seed: f64, dist: &str) -> Result<Vec<(f64, f64)>, String> {
    let coords = match dist {
        "poisson" => poisson_coords(count, density, seed),
        "voronoi" => voronoi_coords(count, density, seed),
        _ => jittered_coords(count, density, seed),
    };
    for &(u, v) in &coords {
        require_finite_uv(u, v)?;
    }
    Ok(coords)
}

/// Python's `x ** 2` on a float. CPython `float_pow` has NO integer-exponent
/// shortcut — it makes a real libm `pow(x, 2.0)` call, and glibc's `pow` is not
/// correctly rounded: it differs from the (correctly-rounded) `x * x` by 1 ULP on
/// ~0.08% of inputs in `[-1, 1]`. Both scatter distributions compare squared
/// distances, so a 1-ULP drift can flip a `>=` / `<` and change the whole point set.
///
/// The `black_box` on the EXPONENT is load-bearing: with a plain literal, LLVM
/// folds `powf(2.0)` (and `powi(2)`) to `x * x`. Measured against CPython over
/// 200 000 samples in `[-1, 1]`: black-boxed exponent 0 mismatches, literal
/// exponent 170.
#[inline]
fn py_sq(x: f64) -> f64 {
    std::hint::black_box(x).powf(std::hint::black_box(2.0f64))
}

/// `_poisson_coords` (`evaluator.py:2746`): blue-noise dart-throwing — hash-drawn
/// candidates accepted only when no accepted point lies within `r = 0.72/√n`.
/// Order-sensitive: the rejection scan runs in INSERTION order over the growing
/// list and short-circuits, exactly like the reference's `all(...)` generator.
fn poisson_coords(count: i64, density: f64, seed: f64) -> Vec<(f64, f64)> {
    // `int(round(count * density))` — Python `round` is banker's rounding.
    let n = ((count as f64 * density).round_ties_even() as i64).max(1);
    let r = 0.72 / (n as f64).sqrt();
    let r2 = r * r; // a plain product in the reference, NOT `r ** 2`
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let (mut idx, mut attempts) = (0i64, 0i64);
    while (pts.len() as i64) < n && attempts < n * 40 {
        let u = clamp01(vocab::hash01(&[idx as f64, seed * 13.0 + 1.0]));
        let v = clamp01(vocab::hash01(&[idx as f64, seed * 13.0 + 2.0]));
        idx += 1;
        attempts += 1;
        if pts
            .iter()
            .all(|(pu, pv)| py_sq(u - pu) + py_sq(v - pv) >= r2)
        {
            pts.push((u, v));
        }
    }
    pts
}

/// `_voronoi_coords` (`evaluator.py:2762`): hash-seeded points relaxed toward their
/// Voronoi centroids — exactly 3 Lloyd iterations sampled on a fixed 24×24 grid.
/// Two order/precision details are load-bearing: the nearest-seed test is a STRICT
/// `<`, so the FIRST minimum wins a tie; and the centroid accumulation is a NAIVE
/// running total (the reference uses `+=`, not `sum()`), so `neumaier_sum` would be
/// WRONG here. A cell that captured no grid sample keeps its previous point.
fn voronoi_coords(count: i64, density: f64, seed: f64) -> Vec<(f64, f64)> {
    let n = ((count as f64 * density).round_ties_even() as i64).max(1) as usize;
    let mut pts: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            (
                vocab::hash01(&[i as f64, seed * 17.0 + 1.0]),
                vocab::hash01(&[i as f64, seed * 17.0 + 2.0]),
            )
        })
        .collect();
    const GR: usize = 24;
    for _ in 0..3 {
        let mut acc = vec![(0.0f64, 0.0f64, 0i64); n];
        for gi in 0..GR {
            let du = (gi as f64 + 0.5) / GR as f64;
            for gj in 0..GR {
                let dv = (gj as f64 + 0.5) / GR as f64;
                let (mut best, mut bd) = (0usize, 1e18f64);
                for (k, (pu, pv)) in pts.iter().enumerate() {
                    let d = py_sq(du - pu) + py_sq(dv - pv);
                    if d < bd {
                        bd = d;
                        best = k;
                    }
                }
                acc[best].0 += du;
                acc[best].1 += dv;
                acc[best].2 += 1;
            }
        }
        // The reference comprehension reads the OLD `pts` for the empty-cell
        // fallback, so the new list must be built before it is rebound.
        let next: Vec<(f64, f64)> = acc
            .iter()
            .enumerate()
            .map(|(k, a)| {
                if a.2 != 0 {
                    (a.0 / a.2 as f64, a.1 / a.2 as f64)
                } else {
                    pts[k]
                }
            })
            .collect();
        pts = next;
    }
    pts.iter().map(|&(u, v)| (clamp01(u), clamp01(v))).collect()
}

/// `_jittered_coords` (`evaluator.py:2734`): a `⌈√count⌉` grid, each cell
/// density-culled + jittered by hash — even, sparse, deterministic. Returns the
/// first `count` kept samples.
fn jittered_coords(count: i64, density: f64, seed: f64) -> Vec<(f64, f64)> {
    let g = ((count.max(1) as f64).sqrt().ceil() as i64).max(1);
    let cell = 1.0 / g as f64;
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut idx: i64 = 0;
    for r in 0..g {
        for c in 0..g {
            let ifx = idx as f64;
            if vocab::hash01(&[ifx, seed * 7.0 + 3.0]) <= density {
                let ju = (vocab::hash01(&[ifx, seed * 7.0 + 1.0]) - 0.5) * cell * 0.8;
                let jv = (vocab::hash01(&[ifx, seed * 7.0 + 2.0]) - 0.5) * cell * 0.8;
                out.push((
                    clamp01((c as f64 + 0.5) * cell + ju),
                    clamp01((r as f64 + 0.5) * cell + jv),
                ));
            }
            idx += 1;
        }
    }
    out.truncate(count.max(0) as usize);
    out
}

/// The builtin/transform name of a call head (the static subset only calls bare
/// `Name` heads; a field-access or computed head is out of scope here).
fn head_name(head: &Expr) -> Result<&str, String> {
    match &head.kind {
        ExprKind::Name(id) => Ok(id.as_str()),
        _ => Err(format!("cannot call `{}` here", crate::sem::render_expr(head))),
    }
}

/// Built-in math constants (`vocab.CONSTS` + `BOOLS`), resolved last — a
/// declared name at any scope shadows them.
pub(crate) fn const_val(name: &str) -> Option<f64> {
    use std::f64::consts::PI;
    Some(match name {
        "pi" | "π" => PI,
        "tau" | "τ" => 2.0 * PI,
        "phi" | "φ" => std::f64::consts::GOLDEN_RATIO,
        "euler" | "ℯ" => std::f64::consts::E,
        "plastic" => 1.324_717_957_244_746,
        "supergolden" => 1.465_571_231_876_768,
        "varpi" | "ϖ" => 2.622_057_554_292_119_8,
        "true" => 1.0,
        "false" => 0.0,
        _ => return None,
    })
}

/// A built-in constant as a value-layer number: exact where the first scope
/// holds it (`exactnum.py::const`: `pi`, `tau`,
/// `phi`, `true`, `false`), else its f64.
fn const_num(name: &str) -> Option<Num> {
    let f = const_val(name)?;
    let e = match name {
        "pi" | "π" => Some(Exact::pi()),
        "tau" | "τ" => Some(Exact::tau()),
        "phi" | "φ" => crate::exactnum::sqrt_exact(&Exact::int(5))
            .and_then(|r| r.add(&Exact::one()).ok())
            .and_then(|r| r.div(&Exact::int(2)).ok()),
        "true" => Some(Exact::one()),
        "false" => Some(Exact::zero()),
        _ => None,
    };
    if let Some(e) = e {
        return Some(Num::exact(e));
    }
    Some(Num::from(f))
}

/// A numeric literal: the exact value of its TEXT (`W-ZFIGHT` Part 2).
fn parse_lit(s: &str) -> Result<Num, String> {
    Exact::literal(s).map(Num::exact)
}

/// `sqrt` of a value-layer number: exact on a nonnegative rational in the
/// first scope (`exactnum.py::sqrt`), else the f64 square root, which RAISES
/// on a negative as CPython does.
fn sqrt_num(x: &Num) -> Result<Num, String> {
    if let Some(r) = x.ex().and_then(crate::exactnum::sqrt_exact) {
        return Ok(Num::exact(r));
    }
    sqrt_checked(x.peek()).map(|r| Num::follow(Op::Sqrt, x, None, r))
}

/// `_num_or_vec`: broadcast `f` over scalar/vector operands for `+`/`-`/`*`.
/// Op-aware (DECISIONS.md 2026-08-02 "Vector arithmetic: the documented table
/// is the language", mirrored in `sem::infer_bin`'s Vec arm): only `Vec ± Vec`
/// (component-wise) and `Scalar × Vec` / `Vec × Scalar` (scaling) compute: the
/// bit-identical zip/map code path a caller relied on before this change. Every
/// other Vec-involving shape for these three ops — `Vec × Vec`, `Vec ± Scalar`,
/// `Scalar ± Vec` — is refused; the checker already rejects them statically, so
/// reaching here means an `Any`-typed operand slipped through.
fn num_or_vec(op: &str, a: &Val, b: &Val, f: fn(&Num, &Num) -> Num) -> Result<Val, String> {
    match (a, b) {
        (Val::Vec(x), Val::Vec(y)) => {
            if op == "*" {
                return Err("E-SORT: '*' has no component-wise product — scale with \
                             `Vec × Scalar`, or build the tuple explicitly (§3.3)"
                    .to_string());
            }
            let (xs, ys) = (x.nums(), y.nums());
            Ok(Val::Vec(NumVec::from_nums(xs.iter().zip(&ys).map(|(u, v)| f(u, v)).collect())))
        }
        (Val::Vec(x), Val::Num(y)) => {
            if op == "*" {
                return Ok(Val::Vec(NumVec::from_nums(x.nums().iter().map(|u| f(u, y)).collect())));
            }
            Err(format!(
                "E-SORT: '{op}' has no Vec {op} Scalar form — add a Vec, e.g. \
                 `v {op} (d, d, d)` if a uniform shift is meant (§3.3)"
            ))
        }
        (Val::Num(x), Val::Vec(y)) => {
            if op == "*" {
                return Ok(Val::Vec(NumVec::from_nums(y.nums().iter().map(|v| f(x, v)).collect())));
            }
            Err(format!(
                "E-SORT: '{op}' has no Vec {op} Scalar form — add a Vec, e.g. \
                 `v {op} (d, d, d)` if a uniform shift is meant (§3.3)"
            ))
        }
        (Val::Num(x), Val::Num(y)) => Ok(Val::Num(f(x, y))),
        _ => Ok(Val::Num(Num::from(f64::NAN))), // non-numeric arithmetic: unreachable in the static subset
    }
}

/// A NaN/±inf chart coordinate never errors by accident of clamp spelling
/// (TODO.md "non-finite chart coordinates are silently clamped"). `u.min(1.0).
/// max(0.0)` (chart.rs's arc-length sites: `rail_at`/`open_section_at`/`sec_at`/
/// `mer_at`) used to map NaN to 1.0 (the rail end); `clamp01` (below) propagates
/// NaN. Both are silent garbage-out. The house stance (the mirror `normal:`
/// zero-vector guard, the non-coplanar boolean error) is to refuse loudly instead
/// — at every point a user-computed (u,v) is MINTED, before it ever reaches a
/// chart: `Env::surface_at`, `mate_target`, `Env::mark_anchor`,
/// `chart_mark_coords`, `scatter_coords`. Byte-identical to the Python port
/// (`evaluator.py`, `ERR_CHART_COORD_NONFINITE`) — same wording, so
/// `same_source_equiv`/`fuzz_sem` compare surfaces cleanly.
/// E-SHADOW-HEAD at evaluation (RATIFIED by Alex 2026-10-21): the refusal of a
/// CALLABLE binding named after a built-in head, as the checker refuses it, so
/// no evaluation path depends on which of the two a call resolves to. The text
/// is the checker's (`sem::shadow_head_msg`); the reference twin is
/// `evaluator.py::_refuse_callable_head`.
pub(crate) fn refuse_callable_head<T>(kind: &str, name: &str) -> Result<T, String> {
    Err(format!("E-SHADOW-HEAD: {}", crate::sem::shadow_head_msg(kind, name)))
}

/// A loft of filled sections is a solid, so they must not all lie in one plane
/// (`evaluator.py::_refuse_flat_loft`). A section whose points only the mesh knows is not read.
fn refuse_flat_loft(secs: &[Geo]) -> Result<(), String> {
    if !crate::loft::capped(secs) || secs.iter().any(crate::loft::is_empty) {
        return Ok(());
    }
    let points: Option<Vec<Vec<[f64; 3]>>> = secs.iter().map(crate::hull_points::flat_points).collect();
    match points {
        Some(p) if crate::hull::span(&p.concat()).0 < 3 => Err(format!("E-ARG: {}", crate::signatures::FLAT_LOFT)),
        _ => Ok(()),
    }
}

/// The runtime twin of the checker's E-ARG for `loft`
/// (`evaluator.py::_check_loft_args`): a third profile is never dropped.
fn check_loft_args(npos: usize, nlist: Option<usize>, named: &[(String, Expr)]) -> Result<(), String> {
    match crate::sem::loft_arg_errors(npos, nlist, named).first() {
        Some(msg) => Err(format!("E-ARG: {msg}")),
        None => Ok(()),
    }
}

/// The value of `segment(a, b)`: a path of one line, with its exact ends.
fn segment_val(a: [f64; 3], b: [f64; 3], x: Option<[[Exact; 3]; 2]>) -> Val {
    Val::Geo(Box::new(Geo::Path {
        pts: json!([vec_json(a), vec_json(b)]),
        pieces: vec![Piece::Line { a, b }],
        seg: Some(std::rc::Rc::new(crate::geo::SegEnds(x))),
    }))
}

/// The text of the error for an operand of `hull` that has no points.
const HULL_OPERAND: &str =
    "`hull` takes solids, flat regions, paths and points, in one list (§3.6)";

/// The heads that `apply_transform` builds from a value. Every other head builds as a call.
const POSE_HEADS: &[&str] = &[
    "move", "scale", "rotx", "roty", "rotz", "rotate", "align", "bevel", "round", "panel", "inset",
    "fracture",
];

/// `l |> f(a)` as the call `f(l, a)`, with the clauses of the right side.
pub(crate) fn piped_call(l: &Expr, r: &Expr) -> Option<Expr> {
    let kind = match &r.kind {
        ExprKind::Clause { word, head, arg } => {
            let head = Box::new(piped_call(l, head)?);
            ExprKind::Clause { word: word.clone(), head, arg: arg.clone() }
        }
        ExprKind::Call { head, pos, named } => {
            let pos = std::iter::once(l).chain(pos).cloned().collect();
            ExprKind::Call { head: head.clone(), pos, named: named.clone() }
        }
        ExprKind::Name(_) => {
            ExprKind::Call { head: Box::new(r.clone()), pos: vec![l.clone()], named: vec![] }
        }
        _ => return None,
    };
    Some(kind.spanned(r.span))
}

/// The build half of the gate: E-ARG for what the signature of the head of `call` does not list
/// (`evaluator.py::_check_signature`). `piped` counts the subject of a pipe.
pub(crate) fn check_signature(call: &Expr, piped: usize) -> Result<(), String> {
    check_signature_with(call, piped, &[])
}

/// [`check_signature`] for the head of a combinator whose body is no longer on `call`.
pub(crate) fn check_stamp_signature(call: &Expr) -> Result<(), String> {
    check_signature_with(call, 0, &["of"])
}

/// `apart` holds the clauses that `call` had and that its caller took off.
fn check_signature_with(call: &Expr, piped: usize, apart: &[&str]) -> Result<(), String> {
    let Some((head, pos, named, words)) = call_parts(call) else { return Ok(()) };
    let ExprKind::Name(head) = &head.kind else { return Ok(()) };
    if let Some(msg) = signature_error(head, pos.len() + piped, named, &words)
        .or_else(|| word_error(head, named))
        .or_else(|| needs_error(head, pos.len() + piped, named, &[&words, apart].concat()))
    {
        return Err(format!("E-ARG: {msg}"));
    }
    refuse_list_beside(head, pos)
}

/// E-ARG for a list beside another operand of a head of [`LONE_LIST`].
fn refuse_list_beside(head: &str, pos: &[Expr]) -> Result<(), String> {
    let list = pos.iter().any(|p| matches!(p.kind, ExprKind::List(_)));
    if list && pos.len() > 1 && LONE_LIST.contains(&head) {
        return Err(format!("E-ARG: {}", lone_list_error(head)));
    }
    Ok(())
}

/// `scale:` or `twist:` of a `sweep` ([`Env::rail_fn`]).
enum RailFn<'e> {
    None,
    Value(Val),
    Ease(crate::easing::Ease),
    Closure(&'e str, &'e crate::ast::Block),
}

const RAIL_FN_SORT: &str = "E-SORT: `scale:` of a `sweep` gives one number or a pair for X and Y, \
                            and `twist:` gives one angle";

/// The smooth curve through the points `ctrl`.
fn catmull_path(ctrl: &[[f64; 3]]) -> Val {
    let pts: Vec<Value> = crate::pathmath::catmull_rom(ctrl, 10)
        .into_iter()
        .map(|q| json!([q[0], q[1], q[2]]))
        .collect();
    let pieces = crate::pathmath::catmull_pieces(ctrl)
        .into_iter()
        .map(|(c0, c1, c2, c3, end)| Piece::Cubic { c0, c1, c2, c3, end })
        .collect();
    Val::Geo(Box::new(Geo::Path { pts: json!(pts), pieces, seg: None }))
}

/// Positional argument `i` of a call of `head`, or an error when the call does
/// not have it.
fn arg<'e>(pos: &'e [Expr], i: usize, head: &str) -> Result<&'e Expr, String> {
    pos.get(i).ok_or_else(|| {
        format!("E-ARG: `{head}` needs {} positional arg(s) (got {})", i + 1, pos.len())
    })
}

/// The declaration half of E-SHADOW-HEAD for one compile: a `fn` at file or
/// shape scope, or a file-scope `shape`, named after a head. The compile calls
/// it before any part evaluates, as the reference's `Env.__init__` refuses the
/// same declarations, so a pipe arm, a finish target or a stamp never meets one.
pub(crate) fn refuse_callable_decls(scopes: &[&[Stmt]]) -> Result<(), String> {
    for st in scopes.iter().flat_map(|s| s.iter()) {
        let (kind, name) = match &st.kind {
            StmtKind::Fn { name, .. } => ("fn", name),
            StmtKind::Shape { name, .. } => ("shape", name),
            _ => continue,
        };
        if crate::sem::OPERATOR_HEADS.binary_search(&name.as_str()).is_ok() {
            return refuse_callable_head(kind, name);
        }
    }
    Ok(())
}

pub(crate) const ERR_CHART_COORD_NONFINITE: &str =
    "a chart coordinate (u,v) must be finite — got NaN or an infinite value; check for an \
     overflow (e.g. a huge literal or product) feeding this coordinate";

/// Refuse a non-finite chart coordinate at its mint point (see
/// [`ERR_CHART_COORD_NONFINITE`]).
pub(crate) fn require_finite_uv(u: f64, v: f64) -> Result<(), String> {
    if u.is_finite() && v.is_finite() {
        Ok(())
    } else {
        Err(ERR_CHART_COORD_NONFINITE.to_string())
    }
}

/// `math.sqrt` domain: CPython raises `ValueError` for a NEGATIVE argument, but
/// `sqrt(-0.0)` returns `-0.0` (−0 is not < 0). Guard on `x < 0.0` so `-0.0`
/// passes through to `f64::sqrt` (which yields `-0.0`, matching CPython). The note
/// carries the `ValueError:` prefix so `ref_eval_skip` degrades the part.
pub(crate) const ERR_DOMAIN: &str = "ValueError: math domain error";
fn sqrt_checked(x: f64) -> Result<f64, String> {
    if x < 0.0 { Err(ERR_DOMAIN.to_string()) } else { Ok(x.sqrt()) }
}

/// The message CPython raises for `x / 0.0` — the reference lets it propagate and
/// `_eval_assembly_graph` records it as `f"{type(e).__name__}: {e}"`, so the note
/// must carry the `ZeroDivisionError:` prefix verbatim (`ref_eval_skip` passes it
/// through). Any sign of zero divides-by-zero (Python `y == 0.0` covers `-0.0`).
pub(crate) const ERR_DIV_ZERO: &str = "ZeroDivisionError: float division by zero";

/// True for a texture value: one leaf (`TextureDef`) or a composed texture
/// (`TexOp`).
fn is_texture_val(v: &Val) -> bool {
    matches!(v, Val::Geo(g) if matches!(**g, Geo::TextureDef { .. } | Geo::TexOp { .. }))
}

/// One operand of a texture operation as the `TexOp` holds it (`_tex_arg`): a
/// texture rides as its geo Value, a number as a float and a tuple as a
/// 3-array.
fn tex_arg(v: Val) -> Result<Value, String> {
    Ok(match v {
        Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string())?,
        Val::Num(n) => json!(tape::out(&n)),
        v => v.colour_out()?,
    })
}

/// `TexOp { op, args }` after the size bound of plan §8.3, which is checked
/// here, where the tree exists (`_tex_op`).
fn tex_op(op: &str, args: Vec<Value>) -> Result<Val, String> {
    let t = Geo::TexOp {
        op: op.to_string(),
        args,
    };
    let (depth, nodes) =
        crate::geo::tex_tree_size(&serde_json::to_value(&t).map_err(|x| x.to_string())?);
    if depth > crate::geo::TEXTURE_TREE_MAX_DEPTH || nodes > crate::geo::TEXTURE_TREE_MAX_NODES {
        return Err(format!(
            "{}: the texture tree is too large — depth {depth} (limit {}), {nodes} nodes (limit {})",
            crate::geo::tex_op_head(op),
            crate::geo::TEXTURE_TREE_MAX_DEPTH,
            crate::geo::TEXTURE_TREE_MAX_NODES
        ));
    }
    Ok(Val::Geo(Box::new(t)))
}

/// Division twin of [`num_or_vec`] that RAISES on a zero divisor exactly where the
/// reference's Python `/` does: componentwise, the FIRST zero divisor in output
/// order wins (a vec broadcasts the scalar divisor to every slot). Op-aware the
/// same way `num_or_vec` is: only `Vec ÷ Scalar` computes (bit-identical to
/// before this change) — `Vec ÷ Vec` and `Scalar ÷ Vec` are refused
/// (DECISIONS.md 2026-08-02 "Vector arithmetic: the documented table is the
/// language").
fn num_or_vec_div(a: &Val, b: &Val) -> Result<Val, String> {
    let div = |x: &Num, y: &Num| if y.mark() == 0 && y.is_zero() { Err(ERR_DIV_ZERO.to_string()) } else { Ok(x.div(y)) };
    match (a, b) {
        (Val::Vec(_), Val::Vec(_)) => Err("E-SORT: '/' has no component-wise Vec ÷ Vec \
             division — scale with `Vec ÷ Scalar`, or build the tuple explicitly (§3.3)"
            .to_string()),
        (Val::Vec(x), Val::Num(y)) => x
            .nums()
            .iter()
            .map(|u| div(u, y))
            .collect::<Result<Vec<_>, _>>()
            .map(|v| Val::Vec(NumVec::from_nums(v))),
        (Val::Num(_), Val::Vec(_)) => Err("E-SORT: '/' can't divide a scalar by a Vec — \
             divide a Vec by a scalar (`v / k`), not a scalar by a Vec (§3.3)"
            .to_string()),
        (Val::Num(x), Val::Num(y)) => div(x, y).map(Val::Num),
        _ => Ok(Val::Num(Num::from(f64::NAN))), // non-numeric: unreachable in the static subset
    }
}

/// `_make_frame` (`evaluator.py:1011`): orthonormal basis from origin + normal,
/// as a `Val::Frame` (up = default reference transverse to n, right completes RH).
/// Mirrors `compile::make_frame` but yields the eval-level frame value.
fn make_frame_val(origin: [f64; 3], normal: [f64; 3]) -> Val {
    // `up = None` can never hit the degeneracy check, so the unwrap is total.
    make_frame_val_up(origin, normal, None).expect("default reference axis is never degenerate")
}

/// The direction in which a sweep along `rail` starts.
pub(crate) fn rail_direction(rail: &Geo, pts: &[[f64; 3]]) -> Option<[f64; 3]> {
    curve::path_sample_at(chart::geo_path_pieces(rail), 0.0)
        .or_else(|| crate::pathmath::sample_polyline(pts, 0.0))
        .map(|p| crate::frame_law::rail_start(pts, p.1))
}

/// Is `profile` a disc or a ring about its origin? A turn of it is the same form.
fn is_round(profile: &Geo) -> bool {
    match profile {
        Geo::Prim { kind, .. } => matches!(kind.as_str(), "disc" | "annulus"),
        Geo::Path { pieces, .. } => matches!(&pieces[..], [crate::geo::Piece::Arc { center: c, a0, a1, .. }]
            if c[0] == 0.0 && c[1] == 0.0 && (a1 - a0).abs() >= std::f64::consts::TAU - 1e-9),
        _ => false,
    }
}

/// `rail @ s`: the frame that a section swept along the rail has at `s`, with the tangent as its Z.
/// A swept solid that was posed carries the frame of its own rail with it
/// (`evaluator.py::_rail_frame`).
fn rail_frame(base: &Geo, pts: &[[f64; 3]], s: f64, origin: [f64; 3], normal: [f64; 3]) -> Val {
    let (body, mat) = chart::peel_xf(base);
    let swept = matches!(body, Geo::Sweep { .. });
    let up = if let Geo::Sweep { up, .. } = body { *up } else { None };
    let own = if swept { chart::geo_path_pts(body) } else { None };
    let (body, own) = own.as_ref().map_or((base, pts), |own| (body, &own[..]));
    let tangent = curve::path_sample_at(chart::geo_path_pieces(body), s)
        .or_else(|| crate::pathmath::sample_polyline(own, s))
        .map_or(normal, |p| p.1);
    let (x, y) = if let Some(f) = up.and_then(|up| crate::frame_law::axes_up(tangent, up)) {
        f
    } else if own.len() < 3 {
        crate::frame_law::axes(tangent)
    } else {
        let frames = chart::rail_frames(Some(body), own, None);
        crate::frame_law::frame_at(own, &frames, s, tangent)
    };
    if !swept {
        return Val::Frame { origin, normal, up: y, right: x, x: None };
    }
    let right = crate::frame_law::posed(mat.xform_dir(x, crate::mat4::DirLaw::Vector), normal);
    Val::Frame { origin, normal, up: fcross3(normal, right), right, x: None }
}

/// `_make_frame` with an EXPLICIT `up:` — the authored rest-roll form. An `up`
/// parallel to the normal yields a zero in-plane basis, which the reference rejects
/// loudly rather than silently emitting a degenerate frame.
fn make_frame_val_up(
    origin: [f64; 3],
    normal: [f64; 3],
    up: Option<[f64; 3]>,
) -> Result<Val, String> {
    let n = fnorm3(normal);
    let Some(up) = up else {
        let (right, up) = crate::frame_law::axes(n);
        return Ok(Val::Frame { origin, normal: n, up, right, x: None });
    };
    let c = fcross3(up, n);
    if c[0].abs() + c[1].abs() + c[2].abs() < 1e-9 {
        return Err(
            "frame `up:` is parallel to `normal:` — the in-plane basis is degenerate. \
             Pick an `up` transverse to the normal (it sets the port's rest roll)"
                .into(),
        );
    }
    let right = fnorm3(c);
    let up = fcross3(n, right);
    Ok(Val::Frame {
        origin,
        normal: n,
        up,
        right, x: None,
    })
}

/// `_make_frame` on value-layer vectors: the EXACT frame when the inputs and
/// every step are exact (ruling Q15, `exactnum::make_frame_x`), its lowering
/// in the four arrays and the exact frame in `x`; else the f64 frame of the
/// lowered inputs, as before.
pub(crate) fn make_frame_num(o: &[Num; 3], n: &[Num; 3], up: Option<&[Num; 3]>) -> Result<Val, String> {
    use crate::exactnum::lower3;
    if let Ok(Some(x)) = crate::exactnum::make_frame_x(o, n, up) {
        return Ok(Val::Frame {
            origin: lower3(&x[0]),
            normal: lower3(&x[1]),
            up: lower3(&x[2]),
            right: lower3(&x[3]),
            x: Some(Rc::new(x)),
        });
    }
    let f = |v: &[Num; 3]| [v[0].f(), v[1].f(), v[2].f()];
    make_frame_val_up(f(o), f(n), up.map(f))
}

/// `_frame_mat` (`evaluator.py:1027`): the frame's basis as COLUMNS
/// (col0 = right, col1 = up, col2 = normal, col3 = origin), row-major.
fn frame_mat(origin: [f64; 3], normal: [f64; 3], up: [f64; 3], right: [f64; 3]) -> Mat4 {
    let (x, y, z) = (fnorm3(right), fnorm3(up), fnorm3(normal));
    Mat4::of([
            x[0], y[0], z[0], origin[0], //
            x[1], y[1], z[1], origin[1], //
            x[2], y[2], z[2], origin[2], //
            0.0, 0.0, 0.0, 1.0,
        ])
}

/// `_frame_inv` (`evaluator.py:1039`): the basis TRANSPOSED with a
/// negated-dot translation — the inverse of an ORTHONORMAL basis, not a general
/// matrix inverse. `-dot3(x, origin)` yields `-0.0` at a zero origin; that signed
/// zero is observable through a subsequent matmul, so it is not "cleaned up".
fn frame_inv(origin: [f64; 3], normal: [f64; 3], up: [f64; 3], right: [f64; 3]) -> Mat4 {
    let (x, y, z) = (fnorm3(right), fnorm3(up), fnorm3(normal));
    let dot = |a: [f64; 3]| a[0] * origin[0] + a[1] * origin[1] + a[2] * origin[2];
    Mat4::of([
            x[0], x[1], x[2], -dot(x), //
            y[0], y[1], y[2], -dot(y), //
            z[0], z[1], z[2], -dot(z), //
            0.0, 0.0, 0.0, 1.0,
        ])
}

fn fnorm3(v: [f64; 3]) -> [f64; 3] {
    // `_norm3` (evaluator.py:998): `math.sqrt(sum(c*c ...))`. CPython's `sum()` is
    // Neumaier-compensated (3.12+), so the sum-of-squares MUST go through
    // `neumaier_sum`: a naive `v0²+v1²+v2²` differs in the last ULP on ~9% of
    // 3-vectors, and this norm lands on the wire as an anchor/joint basis
    // (`tilted_mount`). Same choice as `pathmath::unit` and `Mat4::matmul`.
    let l = crate::pathmath::neumaier_sum(v.iter().map(|c| c * c)).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l, v[2] / l]
}

fn fcross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The 4×4 of a `Geo::Mat4` node (identity for anything else) — the fold's
/// transform extractor (twin of `chart::as_mat4`).
fn mat_of(node: &Geo) -> Mat4 {
    if let Geo::Mat4 { m, x } = node {
        if m.len() == 16 {
            let mut arr = [0.0f64; 16];
            arr.copy_from_slice(&m[..16]);
            // the exact form rides along (`W-ZFIGHT` Part 2)
            return Mat4 { m: arr, x: x.clone() };
        }
    }
    Mat4::IDENT
}

/// One prim param as the value layer computes it (`Env._prim`).
pub(crate) enum P {
    /// A scalar.
    S(Num),
    /// An ANGLE scalar (the 6.0 wire writes an exact one in turns).
    A(Num),
    /// An integer (a count): exact as it is.
    I(i64),
    /// A vector.
    V(Vec<Num>),
    /// A point list.
    Pts(Vec<Vec<Num>>),
}

/// A `G.Prim` whose `params` hold the f64 LOWERING of each value; each exact
/// param also rides in `$x` (`Env._prim`).
pub(crate) fn prim_geo(kind: &str, ps: Vec<(&str, P)>) -> Geo {
    let mut params = serde_json::Map::new();
    let mut xs: Vec<(&str, Option<Value>)> = Vec::new();
    let vec_low = |v: &[Num]| Value::Array(v.iter().map(|n| json!(n.f())).collect());
    for (k, v) in &ps {
        let (low, x) = match v {
            P::S(n) => (json!(n.f()), crate::wire6::px_num(n, false)),
            P::A(n) => (json!(n.f()), crate::wire6::px_num(n, true)),
            P::I(i) => (json!(i), None),
            P::V(v) => (vec_low(v), crate::wire6::px_vec(v)),
            P::Pts(pts) => (
                Value::Array(pts.iter().map(|p| vec_low(p)).collect()),
                pts.iter().map(|p| crate::wire6::px_vec(p)).collect::<Option<Vec<_>>>().map(Value::Array),
            ),
        };
        params.insert((*k).to_string(), low);
        xs.push((k, x));
    }
    Geo::Prim { kind: kind.to_string(), params: Value::Object(params), x: crate::wire6::prim_x(xs) }
}

/// A full turn, `tau`, exact (`Env._tau`).
fn full_turn() -> Num {
    Num::exact(Exact::tau())
}

/// `G.Extrude` with the height lowered; an exact height rides in `$x`
/// (`Env._extrude`).
pub(crate) fn extrude_geo(prof: Geo, h: &Num) -> Geo {
    Geo::Extrude {
        profile: Some(Box::new(prof)),
        height: h.f(),
        x: crate::wire6::px_num(h, false),
    }
}

/// `_axis_symmetric_xf` (`evaluator.py:2095`): does the COMPOSED transform keep a
/// Z-axis-centered planar prim centered on Z, in a z=const plane, and circular?
/// ẑ column ∥ ẑ (m[2]=m[6]=0), the z row has no x/y coupling (m[8]=m[9]=0), no
/// x/y translation (m[3]=m[7]=0), and the in-plane 2×2 block is a similarity
/// (orthogonal columns of equal norm). Fold-validity gate → err conservative.
fn axis_symmetric_xf(full: &Mat4) -> bool {
    let m = &full.m;
    const EPS: f64 = 1e-9;
    if m[2].abs() > EPS || m[6].abs() > EPS {
        return false; // ẑ image tilts
    }
    if m[8].abs() > EPS || m[9].abs() > EPS {
        return false; // plane leaves z=const
    }
    if m[3].abs() > EPS || m[7].abs() > EPS {
        return false; // centre leaves the axis
    }
    // an exact composed transform decides on its exact entries (the products
    // are exact, and the comparison with EPS reads their lowering)
    if let Some(e) = full.xe() {
        let ex = (|| -> Option<(f64, f64)> {
            let (a, b, c, d) = (&e[0], &e[1], &e[4], &e[5]);
            let dot = a.mul(b).ok()?.add(&c.mul(d).ok()?).ok()?;
            let n0 = a.mul(a).ok()?.add(&c.mul(c).ok()?).ok()?;
            let n1 = b.mul(b).ok()?.add(&d.mul(d).ok()?).ok()?;
            Some((dot.lower(), n0.sub(&n1).ok()?.lower()))
        })();
        if let Some((dot, dn)) = ex {
            return dot.abs() < 1e-9 && dn.abs() < 1e-9;
        }
    }
    let (a, b, c, d) = (m[0], m[1], m[4], m[5]); // in-plane block rows
    let col_dot = a * b + c * d;
    let col_n0 = a * a + c * c;
    let col_n1 = b * b + d * d;
    col_dot.abs() < 1e-9 && (col_n0 - col_n1).abs() < 1e-9
}

/// The exact value of a Prim param from its `$x` record, else its f64.
fn prim_num(params: &Value, x: &Option<Value>, k: &str) -> Num {
    if let Some(e) = x.as_ref().and_then(|x| x.get(k)).and_then(|w| Exact::from_wire(w).ok()) {
        return Num::exact(e);
    }
    Num::from(params.get(k).and_then(Value::as_f64).unwrap_or(0.0))
}

/// A `G.Revolve` with the angle lowered; an exact angle rides in `$x`, in
/// turns (`Env._revolve`).
fn revolve_geo(prof: Geo, angle: &Num) -> Geo {
    Geo::Revolve {
        profile: Some(Box::new(prof)),
        angle: angle.f(),
        axis: "z".to_string(),
        x: crate::wire6::px_num(angle, true),
    }
}

/// `_revolve_or_fold` (`evaluator.py:2118`): statically FOLD a degenerate revolve
/// of an axis-symmetric flat disc/annulus/sector centered on the Z screw axis (its
/// swept set IS the profile); a centered `sector` GROWS by the sweep angle (a full
/// wrap closes to a `disc`). Everything else — including an off-axis or tipped-up
/// profile, and any `Path` generatrix — KEEPS its `Revolve`. The folded prim is
/// re-wrapped in the peeled `Xf` stack (cosmetic `Bevel` wrappers drop).
fn revolve_or_fold(prof: Geo, angle: &Num) -> Geo {
    let revolve = |p: Geo| revolve_geo(p, angle);
    // Peel Xf (recording each mat node) AND cosmetic Bevel (dropped), outer→inner
    // — matching `_peel_xf` / the reference fold's own peel loop.
    let mut mats: Vec<Geo> = Vec::new();
    let mut marks: Vec<bool> = Vec::new();
    let mut cur = &prof;
    loop {
        match cur {
            Geo::Xf {
                mat,
                child: Some(c),
                place,
            } => {
                mats.push((**mat).clone());
                marks.push(*place);
                cur = c;
            }
            Geo::Bevel { child: Some(c), .. } => cur = c,
            _ => break,
        }
    }
    let (kind, params, px) = match cur {
        Geo::Prim { kind, params, x } if matches!(kind.as_str(), "disc" | "annulus" | "sector") => {
            (kind.clone(), params.clone(), x.clone())
        }
        _ => return revolve(prof),
    };
    // full = m0 @ m1 @ … (same compose order as `_peel_xf`); the identity is
    // exact (`G.Mat4()`).
    let mut full = Mat4::ident();
    for m in &mats {
        full = full.matmul(&mat_of(m));
    }
    if !axis_symmetric_xf(&full) {
        return revolve(prof);
    }
    let folded: Geo = if kind == "sector" {
        // a reflection flips the sector's angular orientation (grow-then-reflect ≠
        // reflect-then-grow) — keep the Revolve there.
        if full.linear_det() < 0.0 {
            return revolve(prof);
        }
        // the exact sector parameters when the sector carries them
        let g = |k: &str| prim_num(&params, &px, k);
        let (a0, a1, rr) = (g("a0"), g("a1"), g("r"));
        if a1.sub(&a0).add(angle).f() >= std::f64::consts::TAU - 1e-9 {
            Geo::Prim {
                kind: "disc".to_string(),
                params: json!({ "r": rr.f() }),
                x: crate::wire6::prim_x(vec![("r", crate::wire6::px_num(&rr, false))]),
            }
        } else {
            let a1n = a1.add(angle);
            Geo::Prim {
                kind: "sector".to_string(),
                params: json!({ "r": rr.f(), "a0": a0.f(), "a1": a1n.f() }),
                x: crate::wire6::prim_x(vec![
                    ("r", crate::wire6::px_num(&rr, false)),
                    ("a0", crate::wire6::px_num(&a0, true)),
                    ("a1", crate::wire6::px_num(&a1n, true)),
                ]),
            }
        }
    } else {
        Geo::Prim { kind, params, x: px } // disc/annulus: swept set == profile
    };
    // re-wrap the peeled Xf stack: out = Xf(m0, Xf(m1, …, folded)).
    let mut out = folded;
    for (m, place) in mats.into_iter().zip(marks).rev() {
        out = Geo::Xf {
            mat: Box::new(m),
            child: Some(Box::new(out)),
            place, // a rebuilt `Xf` keeps its placement mark
        };
    }
    out
}

/// `_apply_mat` for the static subset: wrap a geometry value in an `Xf`. (Rigged
/// groups / frame / anchor transport are later passes.)
fn apply_mat(subj: Val, mat: Mat4) -> Val {
    apply_mat_place(subj, mat, false)
}

/// `apply_mat` with the placement mark (R18): `place` is true for a stamper copy,
/// an `attach` seat, an `align` or an instance pose, false for a modelling pipe.
fn apply_mat_place(subj: Val, mat: Mat4, place: bool) -> Val {
    match subj {
        // a segment is its two ends, so it rides the transform end by end, as the
        // reference's tagged tuple does (AF-193)
        Val::Geo(g) if matches!(*g, Geo::Path { seg: Some(_), .. }) => {
            match chart::geo_path_pts(&g).as_deref() {
                Some([a, b]) => segment_val(mat.xform_point(*a), mat.xform_point(*b), None),
                _ => Val::Geo(g),
            }
        }
        Val::Geo(g) => Val::Geo(Box::new(Geo::Xf {
            mat: Box::new(Geo::Mat4 { m: mat.m.to_vec(), x: mat.x.clone() }),
            child: Some(g),
            place,
        })),
        // `_apply_mat`'s FrameSet branch: `Frame(mat · pos, linear(mat) @ rot)`. A stamp
        // is stored here as the flattened `Frame.mat()` = `translate(pos) @ rot`, so
        // `pos` is its translation column and `rot` its linear part. `rot` takes the
        // LINEAR part of `mat` only: `translate(pos')` holds the translation already
        // (AF-61).
        Val::FrameSet(frames) => {
            let lin = mat.linear();
            Val::FrameSet(
                frames
                    .iter()
                    .map(|f| {
                        // exact frames and an exact pose stay exact (`W-ZFIGHT` Part 2)
                        let exact = f.x.as_ref().and_then(|fx| {
                            mat.xform_point_x(&[fx.e[3].clone(), fx.e[7].clone(), fx.e[11].clone()])
                        });
                        let at = match exact {
                            Some(p) => Mat4::translate_x(p),
                            None => Mat4::translate(mat.xform_point(frame_origin(f))),
                        };
                        at.matmul(&lin.matmul(&f.linear()))
                    })
                    .collect(),
            )
        }
        // an anchor value rides the pose by the law of each of its members, and drops
        // its exact form, as in the reference (`_apply_mat`, the `frame` and `axis` arms)
        Val::Frame { origin, normal, up, .. } => {
            let up = mat.xform_dir(up, DirLaw::Vector);
            let normal = mat.xform_dir(normal, DirLaw::Covector);
            let right = crate::seat::cross3(up, normal);
            Val::Frame { origin: mat.xform_point(origin), normal, up, right, x: None }
        }
        Val::Axis { origin, dir } => Val::Axis {
            origin: mat.xform_point(origin),
            dir: mat.xform_dir(dir, DirLaw::Vector),
        },
        // `apply_transform` refuses a number and a vector before it gets here
        other => other,
    }
}

/// The scope of a shape body, from the imports of its file.
pub(crate) trait BodyScope {
    /// The environment of a shape body: its file's bindings and `fn`s, and the file
    /// scope of each import (`Env(sd, params, outer=_file_scope(program, base_dir))`),
    /// so `alias.member` reads the module's own binding.
    fn env<'e>(&'e self, body: &'e [Stmt], binding: HashMap<String, Num>, program: &'e [Stmt]) -> Env<'e>;
}

impl BodyScope for crate::modules::Imports {
    fn env<'e>(&'e self, body: &'e [Stmt], binding: HashMap<String, Num>, program: &'e [Stmt]) -> Env<'e> {
        let mut env = Env::from_body_with_params(body, binding);
        env.add_file_lets(program);
        for (alias, m) in self.all() {
            env.add_import(alias, m);
        }
        env
    }
}

#[cfg(test)]
mod fold_tests {
    //! `_revolve_or_fold` parity — the fold branch is exercised by NO golden (every
    //! revolve golden uses an open meridian), so these lock it against the reference
    //! `evaluator.py::_revolve_or_fold` (hand-verified via `Env._revolve_or_fold`).
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    fn disc(r: f64) -> Geo {
        Geo::Prim { kind: "disc".into(), params: json!({ "r": r }), x: None }
    }
    fn xf(mat: Mat4, child: Geo) -> Geo {
        Geo::Xf {
            mat: Box::new(Geo::Mat4 { m: mat.m.to_vec(), x: mat.x.clone() }),
            child: Some(Box::new(child)),
            place: false,
        }
    }

    #[test]
    fn centered_disc_full_folds_to_disc() {
        assert_eq!(revolve_or_fold(disc(0.4), &TAU.into()), disc(0.4));
    }

    #[test]
    fn centered_sector_partial_grows() {
        let sec = Geo::Prim {
            kind: "sector".into(),
            params: json!({ "r": 0.4, "a0": 0.0, "a1": FRAC_PI_2 }), x: None,
        };
        // (a1 - a0) + angle = π < τ → grows to a1 + angle = π.
        let got = revolve_or_fold(sec, &FRAC_PI_2.into());
        assert_eq!(
            got,
            Geo::Prim {
                kind: "sector".into(),
                params: json!({ "r": 0.4, "a0": 0.0, "a1": FRAC_PI_2 + FRAC_PI_2 }), x: None,
            }
        );
    }

    #[test]
    fn centered_sector_full_wrap_closes_to_disc() {
        let sec = Geo::Prim {
            kind: "sector".into(),
            params: json!({ "r": 0.4, "a0": 0.0, "a1": PI }), x: None,
        };
        // (a1 - a0) + angle = 2π ≥ τ → a disc.
        assert_eq!(revolve_or_fold(sec, &PI.into()), disc(0.4));
    }

    #[test]
    fn off_axis_disc_stays_revolve() {
        let moved = xf(Mat4::translate([1.0, 0.0, 0.0]), disc(0.4));
        assert!(matches!(revolve_or_fold(moved, &TAU.into()), Geo::Revolve { .. }));
    }

    #[test]
    fn scaled_centered_disc_folds_and_rewraps() {
        // a uniform scale is axis-symmetric → folds, RE-WRAPPING the Xf (the disc
        // radius rides on the transform, not baked into params).
        let scaled = xf(Mat4::scale([2.0, 2.0, 2.0]), disc(0.4));
        let got = revolve_or_fold(scaled, &TAU.into());
        match got {
            Geo::Xf { child: Some(c), .. } => assert_eq!(*c, disc(0.4)),
            other => panic!("expected a re-wrapped Xf(disc), got {other:?}"),
        }
    }

    #[test]
    fn open_path_meridian_never_folds() {
        let path = Geo::Path {
            pts: json!([[0.5, 0.0, -0.5], [0.5, 0.0, 0.5]]),
            pieces: Vec::new(),
            seg: None,
        };
        assert!(matches!(revolve_or_fold(path, &TAU.into()), Geo::Revolve { .. }));
    }
}

#[cfg(test)]
mod norm_tests {
    //! `fnorm3` (and its twin `compile::norm3`) normalize a 3-vector the way the
    //! reference `_norm3` does — `sqrt(sum(c*c ...))` with a Neumaier-compensated
    //! `sum()`. A naive `v0²+v1²+v2²` differs by 1 ULP on ~9% of vectors; the
    //! corpus asset `tilted_mount` exercises it end-to-end (anchor + joint basis),
    //! this pins it in isolation. Values MINTED FROM THE REFERENCE.
    use super::fnorm3;

    #[test]
    fn fnorm3_is_neumaier_compensated() {
        // (0.05, 0.12, 0.16): naive and compensated sums-of-squares disagree by 1 ULP.
        let got = fnorm3([0.05, 0.12, 0.16]);
        let compensated: [f64; 3] = [0.242_535_625_036_332_97, 0.582_085_500_087_199_1, 0.776_114_000_116_265_5];
        let naive: [f64; 3] = [0.242_535_625_036_333_02, 0.582_085_500_087_199_2, 0.776_114_000_116_265_6];
        for i in 0..3 {
            assert_eq!(got[i].to_bits(), compensated[i].to_bits(), "component {i}: not the reference (compensated) value");
            assert_ne!(compensated[i].to_bits(), naive[i].to_bits(), "the discriminator stopped discriminating");
        }
    }
}

#[cfg(test)]
mod degenerate_tests {
    //! The reference RAISES on degenerate float ops (÷0, √neg, mod 0) and the part
    //! is skipped; the port used to compute inf/NaN and serialise a `null` matrix
    //! slot (÷0, √neg) or abort the whole shape (mod). These lock the raise, its
    //! exact reference-format message, and the sign-of-zero edge `√(-0.0) = -0.0`.
    use super::{num_or_vec_div, sqrt_checked, Val, ERR_DIV_ZERO, ERR_DOMAIN};

    fn div_err(a: &Val, b: &Val) -> Option<String> {
        num_or_vec_div(a, b).err()
    }
    fn n(x: f64) -> Val {
        Val::Num(x.into())
    }
    fn div_num(a: f64, b: f64) -> f64 {
        match num_or_vec_div(&n(a), &n(b)) {
            Ok(Val::Num(v)) => v.f(),
            other => panic!("expected Ok(Num), got {other:?}"),
        }
    }

    #[test]
    fn division_by_zero_raises_the_reference_message() {
        assert_eq!(div_err(&n(1.0), &n(0.0)).as_deref(), Some(ERR_DIV_ZERO));
        // -0.0 divisor raises too (python `y == 0.0` covers -0.0)
        assert_eq!(div_err(&n(1.0), &n(-0.0)).as_deref(), Some(ERR_DIV_ZERO));
        // vec / 0 raises on the FIRST component, in output order
        assert_eq!(div_err(&Val::Vec(vec![2.0, 4.0].into()), &n(0.0)).as_deref(), Some(ERR_DIV_ZERO));
        // a good division still divides
        assert_eq!(div_num(6.0, 2.0), 3.0);
    }

    #[test]
    fn sqrt_raises_on_negative_but_passes_negative_zero() {
        assert_eq!(sqrt_checked(-1.0).err().as_deref(), Some(ERR_DOMAIN));
        // √(-0.0) is NOT a domain error in CPython — it returns -0.0
        let r = sqrt_checked(-0.0).expect("sqrt(-0.0) must not raise");
        assert_eq!(r, 0.0);
        assert!(r.is_sign_negative(), "sqrt(-0.0) must stay -0.0");
        assert_eq!(sqrt_checked(4.0).expect("sqrt(4) ok"), 2.0);
    }

    #[test]
    fn messages_are_byte_identical_to_cpython() {
        // These strings are compared against the reference wire — a typo here would
        // silently diverge a future probe. Pin them literally.
        assert_eq!(ERR_DIV_ZERO, "ZeroDivisionError: float division by zero");
        assert_eq!(ERR_DOMAIN, "ValueError: math domain error");
    }
}

#[cfg(test)]
mod chart_coord_tests {
    //! Non-finite chart coordinates are refused at the MINT point, not silently
    //! clamped (TODO.md "non-finite chart coordinates are silently clamped";
    //! DECISIONS.md "chart coordinates refuse non-finite u/v", 2026-07-31).
    //! [`require_finite_uv`] is the shared guard called from every mint point
    //! (`Env::surface_at`, `mate_target`, `Env::mark_anchor`,
    //! `chart_mark_coords`, `scatter_coords`).
    use super::{require_finite_uv, scatter_coords, ERR_CHART_COORD_NONFINITE};

    #[test]
    fn refuses_nan_and_both_infinities() {
        assert_eq!(require_finite_uv(f64::NAN, 0.5).err().as_deref(), Some(ERR_CHART_COORD_NONFINITE));
        assert_eq!(require_finite_uv(0.5, f64::NAN).err().as_deref(), Some(ERR_CHART_COORD_NONFINITE));
        assert_eq!(
            require_finite_uv(f64::INFINITY, 0.5).err().as_deref(),
            Some(ERR_CHART_COORD_NONFINITE)
        );
        assert_eq!(
            require_finite_uv(f64::NEG_INFINITY, 0.5).err().as_deref(),
            Some(ERR_CHART_COORD_NONFINITE)
        );
    }

    #[test]
    fn passes_any_finite_value_even_out_of_unit_range() {
        // §3.8's "wrapping is legal" contract — an ordinary out-of-[0,1] but
        // finite coordinate is untouched by this guard; a downstream clamp/wrap
        // still handles it exactly as before.
        assert!(require_finite_uv(1.5, -3.0).is_ok());
        assert!(require_finite_uv(0.0, 1.0).is_ok());
    }

    #[test]
    fn message_matches_the_python_port_byte_for_byte() {
        assert_eq!(
            ERR_CHART_COORD_NONFINITE,
            "a chart coordinate (u,v) must be finite — got NaN or an infinite value; check for an \
             overflow (e.g. a huge literal or product) feeding this coordinate"
        );
    }

    #[test]
    fn scatter_coords_hash_pipeline_saturates_rather_than_propagating_nan() {
        // A defense-in-depth guard, not a live one: `vocab::hash01`'s own
        // `as i64` conversion SATURATES a non-finite seed (Rust `as`-cast
        // semantics never panic), so a NaN seed never actually reaches
        // `clamp01`/`require_finite_uv` via the scatter distributions today —
        // unlike the Python port, whose `_hash01` RAISES on a non-finite seed
        // instead (`round()`/`int()` on NaN/inf raise in CPython) — an
        // existing, unrelated divergence, out of this fix's scope (see
        // RESEARCH.md). This just confirms the call path stays finite (and
        // hence `Ok`) either way; the guard exists for future call paths.
        let coords = scatter_coords(5, 1.0, f64::NAN, "jittered").expect("saturates, does not error");
        assert!(coords.iter().all(|&(u, v)| u.is_finite() && v.is_finite()));
    }
}

#[cfg(test)]
mod literal_tests {
    //! [`Env::literal`] keeps the value of a literal text for each unit slot. The
    //! value, its exact form and the refusal of a bad text are those of a parse
    //! at each use.
    use super::*;

    /// An instance does not pay for the `fn`s of its file that it does not call (AF-467).
    #[test]
    fn a_fn_of_the_file_is_copied_at_its_first_call_alone() {
        let program = crate::parse(
            "fn used(a: Scalar) = cube(a)\nfn other(a: Scalar) = cube(a)\ns = shape {\n  part p = used(1)\n}\n",
        )
        .unwrap();
        let body = program.iter().find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body.as_slice()),
            _ => None,
        });
        let mut env = Env::from_body(body.unwrap());
        env.add_file_lets(&program);
        env.lookup("p").unwrap();
        let copied = |n: &str| env.fn_file.0[n].decl.get().is_some();
        assert!(copied("used") && !copied("other"));
    }


    fn num(text: &str) -> Expr {
        ExprKind::Num(text.into()).bare()
    }

    #[test]
    fn each_use_reads_the_parsed_value() {
        let mut env = Env::from_body(&[]);
        for text in ["12.5", ".5", "0", "0.0", "20%", "0.1", "340282366920938463463374607431768211457"] {
            let plain = parse_lit(text).unwrap();
            let unit = |u: &str| ExprKind::Unary(u.into(), Box::new(num(text))).bare();
            // the units first and last, so no slot answers for another
            for _ in 0..2 {
                for (e, want) in [
                    (unit("°"), crate::exactnum::deg_num(&plain)),
                    (num(text), plain.clone()),
                    (unit("◌"), crate::exactnum::turns_num(&plain)),
                    (unit("-"), plain.neg()),
                ] {
                    let got = env.eval(&e).unwrap().as_num().unwrap();
                    assert_eq!(got.f().to_bits(), want.f().to_bits(), "{e:?}");
                    assert_eq!(got.wire(), want.wire(), "{e:?}");
                }
            }
        }
        assert_eq!(env.lits.len(), 7);
    }

    #[test]
    fn a_bad_literal_reports_each_time() {
        let mut env = Env::from_body(&[]);
        for text in ["1.2.3", "1e", "x%"] {
            let want = Exact::literal(text).unwrap_err();
            for e in [num(text), num(text), ExprKind::Unary("°".into(), Box::new(num(text))).bare()] {
                assert_eq!(env.eval(&e).unwrap_err(), want);
            }
        }
        assert!(env.lits.is_empty());
    }
}
