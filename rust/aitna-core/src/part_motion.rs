//! The motion of a PART that no joint moves: an animated param that a `move`, a
//! `rot*`, a `scale` or an `align` reads, as the TRS of one glTF node (DECISIONS,
//! "Animation lowers to node-TRS + morph weights").
//!
//! The compiled geometry of a part is a chain of `Xf` nodes over a CORE. Let `M(v)` be
//! the product of that chain at the value `v` of the channel. Where the core is the same
//! at each value, the form at `v` is `D(v) = M(v)·M(v₀)⁻¹` times the form at the rest
//! value `v₀`, whose mesh the file holds. `D(v)` is all that moves, so the mesh is never
//! built again (E-ANIM). Where the core changes, the channel changes the SHAPE, and a
//! node cannot carry that.
//!
//! A glTF node holds `T·R·S`, and `D(v)` can stretch along axes that are not those of the
//! file: `x |> scale((1, s, 1)) |> rotz(0.3)`. So the node gets a FRAME `B`, one rigid
//! motion for the whole clip: `D(v)·B = T(v)·R(v)·S(v)`, and a child node with `B⁻¹`
//! holds the mesh, whose vertices stay as they are. The columns of the rotation of `B`
//! are eigenvectors of `AᵀA`, for the linear part `A` of each `D(v)`. If no rotation
//! serves all the values, the motion shears, and the part is refused with that reason.
//!
//! The origin of `B` is the point that the motion moves least. For a scale that is its
//! pivot, so the translation stays constant and a player that reads two keys gives the
//! exact form between them.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::geo::Curve;
use crate::ir::AssetIR;
use crate::mat4::Mat4;
use crate::rigmath::{quat_to_mat4, Quat};

/// One pose of a node: `T(t)·R(q)·S(s)`. `q` is `(w, x, y, z)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trs {
    pub t: [f64; 3],
    pub q: Quat,
    pub s: [f64; 3],
}

impl Trs {
    pub fn matrix(&self) -> Mat4 {
        Mat4::translate(self.t).matmul(&quat_to_mat4(self.q)).matmul(&Mat4::scale(self.s))
    }
}

/// The node of one part.
#[derive(Clone, Debug)]
pub struct PartTrack {
    /// The RAW part id, as in the IR.
    pub part: String,
    /// `B`, the pose of the node at rest. Its scale is 1.
    pub frame: Trs,
    pub poses: Vec<Trs>,
}

impl PartTrack {
    pub fn moves(&self) -> [bool; 3] {
        let p = &self.poses;
        [
            p.iter().any(|k| k.t != p[0].t),
            p.iter().any(|k| k.q != p[0].q),
            p.iter().any(|k| k.s != p[0].s),
        ]
    }
}

/// What one compile says about the parts, against the compile at rest.
#[derive(PartialEq)]
pub struct Snapshot {
    /// `D` of each part that is not where it is at rest.
    pub moved: BTreeMap<String, Mat4>,
    /// Why a part, or the asset, is more than moved.
    pub lost: BTreeMap<String, &'static str>,
    /// The geometry and the curves of each part that has another SHAPE, at the place where
    /// it is at rest. Morph targets can hold it ([`crate::shape_motion`]).
    pub shaped: BTreeMap<String, (Value, Vec<Curve>)>,
    /// The decals of each part of `shaped`, as the finishes give them: the `decal` records, at
    /// the place where the part is at rest.
    pub marks: BTreeMap<String, Vec<Value>>,
    /// A material changes too.
    pub painted: bool,
}

pub const SHAPE: &str = "its shape changes, and not only its place, turn or size";
pub const CUT: &str = "a boolean, a weld or a hull has a part of it, and its triangles change";
pub const EDGE: &str = "a bevel, a shell or an offset is over it, and its triangles change";
pub const PIECES: &str = "the number of its pieces changes with it";
pub const VANISHES: &str = "it has no mesh at a value of it";
pub const FLAT: &str = "its size is zero at rest, so the file has no mesh to scale";
pub const SHEAR: &str = "the scale and a turn together shear it, and one node cannot shear";
pub const PIVOT: &str = "the pivot, the axis or the rail of a joint changes with it";
pub const QUICK: &str = "it is quicker than the most keys of a clip can show";
pub const BROKEN: &str = "the program does not compile at a value of it";
pub const PARTS: &str = "the list of the parts changes with it";

impl Snapshot {
    /// The parts that are not as at rest.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.moved.keys().chain(self.shaped.keys()).chain(self.lost.keys()).map(String::as_str)
    }

    /// The program has no parts at this value.
    pub fn broken() -> Snapshot {
        Snapshot {
            moved: BTreeMap::new(),
            lost: BTreeMap::from([(String::new(), BROKEN)]),
            shaped: BTreeMap::new(),
            marks: BTreeMap::new(),
            painted: false,
        }
    }
}

/// The `decal` records of the finishes of `part`.
pub fn marks_of(ir: &AssetIR, part: &str) -> Vec<Value> {
    let of = ir.finishes.iter().map(|f| &f["target"]).filter(|t| t[1] == part);
    of.filter_map(|t| t[2].get("decal").cloned()).collect()
}

/// A `decal` record, moved by `m`.
fn moved_marks(mut rec: Value, m: &Mat4) -> Value {
    crate::compile::pose_decal(&mut rec, m);
    rec
}

/// The chain of placements of a part as one matrix, and the core below it.
fn peel(mut geo: &Value) -> (Mat4, &Value) {
    let mut m = Mat4::IDENT;
    while geo["$"] == "Xf" {
        let entries: Option<Vec<f64>> =
            geo["mat"]["m"].as_array().and_then(|a| a.iter().map(Value::as_f64).collect());
        let Some(Ok(k)) = entries.map(<[f64; 16]>::try_from) else { break };
        m = m.matmul(&Mat4::of(k));
        geo = &geo["child"];
    }
    (m, geo)
}

/// Does the look of a part change between two compiles? A finish names a region of a part,
/// and a region that moves with its part, or lies on a part with another size, changes no colour.
fn repaints(rest: &AssetIR, ir: &AssetIR, now: &Snapshot) -> bool {
    let paint = |f: &Value| (f["material"].clone(), f["cycle"].clone(), f["uv"].clone());
    let vec3 = |v: &Value| -> Option<[f64; 3]> {
        Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
    };
    // Is the plane `b` the plane `a`, moved by `m`?
    let follows = |a: &Value, b: &Value, m: &Mat4| {
        let plane = |v: &Value| Some((vec3(&v["point"])?, vec3(&v["normal"])?));
        let (Some((p, _)), Some((q, n))) = (plane(a), plane(b)) else { return true };
        let at = m.xform_point(p);
        let size = at.iter().chain(&q).fold(1.0f64, |s, x| s.max(x.abs()));
        (0..3).map(|i| n[i] * (at[i] - q[i])).sum::<f64>().abs() < 1e-9 * size
    };
    // The marks of a decal ride the surface of a part that changes its size. Marks with another
    // number or another size are another picture.
    let same_marks = |a: &Value, b: &Value| {
        let sizes = |v: &Value| -> Vec<[Value; 4]> {
            let marks = v["decal"]["marks"].as_array().into_iter().flatten();
            marks.map(|m| ["kind", "hw", "hh", "loops"].map(|k| m[k].clone())).collect()
        };
        sizes(a) == sizes(b)
    };
    rest.finishes.len() != ir.finishes.len()
        || rest.finishes.iter().zip(&ir.finishes).any(|(a, b)| {
            let (x, y) = (&a["target"], &b["target"]);
            let part = x[1].as_str().unwrap_or_default();
            paint(a) != paint(b)
                || x != y
                    && !(x[0] == y[0]
                        && x[1] == y[1]
                        && (now.moved.get(part).is_some_and(|m| follows(&x[2], &y[2], m))
                            || now.shaped.contains_key(part) && same_marks(&x[2], &y[2])))
        })
}

/// `geo` with another core below its chain of placements.
fn with_core(geo: &Value, core: &Value) -> Value {
    if geo["$"] != "Xf" {
        return core.clone();
    }
    let mut out = geo.clone();
    out["child"] = with_core(&geo["child"], core);
    out
}

fn is_flat(geo: &Value) -> bool {
    match geo["$"].as_str() {
        Some("Prim") => geo["kind"].as_str().is_some_and(crate::sem::is_flat_kind),
        Some("Xf" | "Bevel" | "Offset") => is_flat(&geo["child"]),
        _ => false,
    }
}

/// Why the mesh of `a` can have other triangles than that of `b`, or `None` for two forms
/// that keep them: the heads of `vocab.RESIZES`, and a group. A step below which nothing
/// changes keeps its triangles too, so a boolean that only moves is no reason. The fit
/// compares the triangles again.
fn remeshes(a: &Value, b: &Value) -> Option<&'static str> {
    if a == b {
        return None;
    }
    if a["$"] != b["$"] {
        return Some(SHAPE);
    }
    let below = |k: &str| remeshes(&a[k], &b[k]);
    let all = |k: &str| match (a[k].as_array(), b[k].as_array()) {
        (Some(x), Some(y)) if x.len() == y.len() => {
            x.iter().zip(y).find_map(|(x, y)| remeshes(x, y))
        }
        _ => Some(PIECES),
    };
    match a["$"].as_str() {
        Some("Prim") => (a["kind"] != b["kind"]).then_some(SHAPE),
        Some("Xf") => below("child"),
        Some("Extrude") => below("profile"),
        Some("Group") => all("items"),
        Some("Loft") => below("a").or_else(|| below("b")),
        Some("LoftN") => all("sections"),
        Some("Op" | "Weld" | "Smin" | "Hull") => Some(CUT),
        // The corners of a flat region keep their triangles, and the edges of a solid do not.
        Some("Bevel" | "Offset") if is_flat(&a["child"]) => below("child"),
        Some("Bevel" | "Shell" | "Offset") => Some(EDGE),
        _ => Some(SHAPE),
    }
}

/// Compare the compile `ir` with the compile `rest` of the same shape. With `shapes`, a
/// part whose shape changes can be `shaped`; without, it is lost.
pub fn snapshot(rest: &AssetIR, ir: &AssetIR, shapes: bool) -> Snapshot {
    let mut out = Snapshot {
        moved: BTreeMap::new(),
        lost: BTreeMap::new(),
        shaped: BTreeMap::new(),
        marks: BTreeMap::new(),
        painted: false,
    };
    let same_parts = rest.parts.len() == ir.parts.len()
        && rest.parts.iter().zip(&ir.parts).all(|(a, b)| a.id == b.id && a.owner == b.owner);
    if !same_parts {
        out.lost.insert(String::new(), PARTS);
        return out;
    }
    let same_rig = rest.joints.len() == ir.joints.len()
        && rest.joints.iter().zip(&ir.joints).all(|(a, b)| {
            // The pivot and the axis of a `travel` are the place on its rail at the value of
            // its DOF, so they move with each driver. The rail is what must stay.
            let rides = a.kind == "travel";
            (&a.id, &a.kind, &a.parent, &a.path_pieces, &a.rail_turn)
                == (&b.id, &b.kind, &b.parent, &b.path_pieces, &b.rail_turn)
                && (rides || (&a.pivot, &a.axis) == (&b.pivot, &b.axis))
        });
    if !same_rig {
        out.lost.insert(String::new(), PIVOT);
        return out;
    }
    for (a, b) in rest.parts.iter().zip(&ir.parts) {
        if a.geo == b.geo && a.curves == b.curves {
            continue;
        }
        let ((ma, ca), (mb, cb)) = (peel(&a.geo), peel(&b.geo));
        // The curves of a part are in the frame of the asset, so they move with it.
        // They give the shading normals of the mesh, and the mesh is the one at rest.
        let why = (ca != cb).then(|| {
            if shapes { remeshes(ca, cb) } else { Some(SHAPE) }
        });
        if let Some(Some(why)) = why {
            out.lost.insert(a.id.clone(), why);
            continue;
        }
        if ma.linear_det().abs() < 1e-15 {
            out.lost.insert(a.id.clone(), FLAT);
            continue;
        }
        if ca != cb {
            // The curves of a sweep are in the frame of the core, below the chain.
            out.shaped.insert(a.id.clone(), (with_core(&a.geo, cb), b.curves.clone()));
        }
        if ma != mb {
            out.moved.insert(a.id.clone(), Mat4::of(mb.m).matmul(&Mat4::of(ma.m).inverse()));
        }
    }
    for part in out.shaped.keys() {
        let place = out.moved.get(part);
        if place.is_some_and(|m| m.linear_det().abs() < 1e-15) {
            continue;
        }
        let back = place.map(Mat4::inverse);
        let recs = marks_of(ir, part).into_iter();
        let recs: Vec<Value> =
            recs.map(|r| back.as_ref().map_or(r.clone(), |m| moved_marks(r, m))).collect();
        if !recs.is_empty() {
            out.marks.insert(part.clone(), recs);
        }
    }
    out.painted = repaints(rest, ir, &out);
    out
}

type M3 = [[f64; 3]; 3];

fn linear(m: &Mat4) -> M3 {
    let r = m.rows();
    [[r[0][0], r[0][1], r[0][2]], [r[1][0], r[1][1], r[1][2]], [r[2][0], r[2][1], r[2][2]]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn col(m: &M3, j: usize) -> [f64; 3] {
    [m[0][j], m[1][j], m[2][j]]
}

fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| dot(a[i], col(b, j))))
}

fn transposed(a: &M3) -> M3 {
    std::array::from_fn(|i| col(a, i))
}

const EYE: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The eigenvectors of a symmetric matrix, as the columns of a rotation (Jacobi).
fn eigenvectors(mut a: M3) -> M3 {
    let mut v = EYE;
    for _ in 0..32 {
        let (p, q) = [(0, 1), (0, 2), (1, 2)]
            .into_iter()
            .max_by(|x, y| a[x.0][x.1].abs().total_cmp(&a[y.0][y.1].abs()))
            .expect("three pairs");
        if a[p][q].abs() < 1e-300 {
            break;
        }
        let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let t = if theta == 0.0 { 1.0 } else { t };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let mut j = EYE;
        (j[p][p], j[q][q], j[p][q], j[q][p]) = (c, c, t * c, -t * c);
        a = mul(&transposed(&j), &mul(&a, &j));
        v = mul(&v, &j);
    }
    v
}

/// The largest cosine between two columns of `A·Q`: 0 where `Q` serves `A`.
fn skew(a: &M3, q: &M3) -> f64 {
    let c = mul(a, q);
    let size = (0..3).map(|j| dot(col(&c, j), col(&c, j))).fold(0.0, f64::max);
    [(0, 1), (0, 2), (1, 2)]
        .into_iter()
        .map(|(i, j)| dot(col(&c, i), col(&c, j)).abs() / size.max(1e-300))
        .fold(0.0, f64::max)
}

/// One rotation whose axes every one of `maps` stretches and turns, and never shears.
fn stretch_axes(maps: &[M3]) -> Option<M3> {
    let serves = |q: &M3| maps.iter().all(|a| skew(a, q) < 1e-9);
    if serves(&EYE) {
        return Some(EYE);
    }
    // One map can stretch two axes by one factor and leave them open. A sum of the maps
    // with unequal shares closes them, where any rotation serves all.
    let mut sum = [[0.0; 3]; 3];
    for (k, a) in maps.iter().enumerate() {
        let g = mul(&transposed(a), a);
        let share = 1.0 + 0.618_033_988_749_894_9 * k as f64 % 1.0;
        for (s, g) in sum.iter_mut().flatten().zip(g.iter().flatten()) {
            *s += share * g;
        }
    }
    let v = eigenvectors(sum);
    // Each axis in the order and the direction that is nearest to the axes of the file.
    let mut left = vec![0, 1, 2];
    let mut q = EYE;
    for i in 0..3 {
        let k = (0..left.len())
            .max_by(|x, y| v[i][left[*x]].abs().total_cmp(&v[i][left[*y]].abs()))
            .expect("an axis is left");
        let c = col(&v, left.remove(k));
        let sign = if c[i] < 0.0 { -1.0 } else { 1.0 };
        for r in 0..3 {
            q[r][i] = sign * c[r];
        }
    }
    if dot(cross(col(&q, 0), col(&q, 1)), col(&q, 2)) < 0.0 {
        for row in &mut q {
            row[2] = -row[2];
        }
    }
    serves(&q).then_some(q)
}

/// The rotation of a matrix with orthonormal columns.
fn quat_of(m: &M3) -> Quat {
    let d = [m[0][0], m[1][1], m[2][2]];
    let tr = d[0] + d[1] + d[2];
    let mut q = [0.0; 4];
    if tr > 0.0 {
        let s = 2.0 * (tr + 1.0).sqrt();
        q = [s / 4.0, (m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s];
    } else {
        let i = (0..3).max_by(|a, b| d[*a].total_cmp(&d[*b])).expect("three axes");
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let s = 2.0 * (1.0 + d[i] - d[j] - d[k]).max(0.0).sqrt();
        q[0] = (m[k][j] - m[j][k]) / s;
        q[i + 1] = s / 4.0;
        q[j + 1] = (m[j][i] + m[i][j]) / s;
        q[k + 1] = (m[k][i] + m[i][k]) / s;
    }
    let n = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    q.map(|x| x / n)
}

/// `A·Q` as a rotation and three factors. A factor may be zero or negative: of the
/// rotations that fit, this takes the one nearest to `near`, the rotation of the key
/// before, so a scale that passes through zero does not turn the part over.
fn split(a: &M3, q: &M3, near: &M3) -> (M3, [f64; 3]) {
    let c = mul(a, q);
    let len: [f64; 3] = std::array::from_fn(|j| dot(col(&c, j), col(&c, j)).sqrt());
    let big = len.iter().fold(0.0f64, |m, l| m.max(*l));
    let mut axes: [Option<[f64; 3]>; 3] = std::array::from_fn(|j| {
        (len[j] > 1e-9 * big.max(1e-300)).then(|| {
            let u = col(&c, j).map(|x| x / len[j]);
            if dot(u, col(near, j)) < 0.0 { u.map(|x| -x) } else { u }
        })
    });
    // A factor of zero leaves its axis open.
    for j in 0..3 {
        if axes[j].is_none() {
            let (k, l) = ((j + 1) % 3, (j + 2) % 3);
            let mut u = match (axes[k], axes[l]) {
                (Some(x), Some(y)) => cross(x, y),
                _ => col(near, j),
            };
            for o in axes.iter().flatten() {
                let d = dot(u, *o);
                u = std::array::from_fn(|i| u[i] - d * o[i]);
            }
            let n = dot(u, u).sqrt();
            axes[j] = Some(if n > 1e-6 { u.map(|x| x / n) } else { col(near, j) });
        }
    }
    let mut r: M3 = EYE;
    for (i, row) in r.iter_mut().enumerate() {
        *row = std::array::from_fn(|j| axes[j].expect("filled above")[i]);
    }
    // A turn of more than 90° between two keys can give a left-handed set: turn the axis
    // that is least sure.
    if dot(cross(col(&r, 0), col(&r, 1)), col(&r, 2)) < 0.0 {
        let j = (0..3)
            .min_by(|x, y| dot(col(&r, *x), col(near, *x)).abs().total_cmp(&dot(col(&r, *y), col(near, *y)).abs()))
            .expect("three axes");
        for row in &mut r {
            row[j] = -row[j];
        }
    }
    let s = std::array::from_fn(|j| dot(col(&c, j), col(&r, j)));
    (r, s)
}

/// The point that `maps` move least: `(A − A₀)·o = t₀ − t` in the least squares, and of
/// those points the one nearest to `about`.
fn pivot(maps: &[Mat4], about: [f64; 3]) -> [f64; 3] {
    let at = |m: &Mat4| m.xform_point(about);
    let (a0, p0) = (linear(&maps[0]), at(&maps[0]));
    let mut n = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for m in &maps[1..] {
        let (a, p) = (linear(m), at(m));
        let d: M3 = std::array::from_fn(|i| std::array::from_fn(|j| a[i][j] - a0[i][j]));
        let g = mul(&transposed(&d), &d);
        for i in 0..3 {
            for j in 0..3 {
                n[i][j] += g[i][j];
            }
            b[i] -= dot(col(&d, i), [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]]);
        }
    }
    // the pseudo-inverse of the normal equations
    let v = eigenvectors(n);
    let val: [f64; 3] = std::array::from_fn(|j| {
        let c = col(&v, j);
        dot(c, [dot(n[0], c), dot(n[1], c), dot(n[2], c)])
    });
    let big = val.iter().fold(0.0f64, |m, x| m.max(*x));
    let mut o = about;
    for (j, &size) in val.iter().enumerate() {
        if size > 1e-12 * big && size > 1e-24 {
            let c = col(&v, j);
            let k = dot(c, b) / size;
            o = std::array::from_fn(|i| o[i] + k * c[i]);
        }
    }
    o
}

/// The frame `B` of the node of a part that moves by `maps`. `about` is a point of the
/// part, for a motion with no pivot of its own. All the clips of an asset share it.
pub fn frame(maps: &[Mat4], about: [f64; 3]) -> Result<Trs, &'static str> {
    let linears: Vec<M3> = maps.iter().map(linear).collect();
    let q = stretch_axes(&linears).ok_or(SHEAR)?;
    Ok(Trs { t: pivot(maps, about), q: quat_of(&q), s: [1.0; 3] })
}

/// The node over `frame` of a part whose form at key `k` is `maps[k]` times the form at
/// rest.
pub fn track(part: &str, frame: Trs, maps: &[Mat4]) -> Result<PartTrack, &'static str> {
    let linears: Vec<M3> = maps.iter().map(linear).collect();
    let q = linear(&quat_to_mat4(frame.q));
    if linears.iter().any(|a| skew(a, &q) > 1e-9) {
        return Err(SHEAR);
    }
    let o = frame.t;
    let mut near = q;
    let mut poses: Vec<Trs> = Vec::with_capacity(maps.len());
    for (m, a) in maps.iter().zip(&linears) {
        let (r, s) = split(a, &q, &near);
        near = r;
        let mut quat = quat_of(&r);
        let before = poses.last().map_or(frame.q, |p| p.q);
        if (0..4).map(|i| before[i] * quat[i]).sum::<f64>() < 0.0 {
            quat = quat.map(|x| -x);
        }
        poses.push(Trs { t: m.xform_point(o), q: quat, s });
    }
    settle(&mut poses);
    Ok(PartTrack { part: part.to_string(), frame, poses })
}

/// The track of a part through the keys of a clip, for the question how far one more pose is
/// from it ([`Way::with`]). The answer costs the same for a clip of any length.
pub struct Way {
    frame: Trs,
    /// The axes at the last key, and its rotation.
    near: M3,
    last: Quat,
    first: Option<Trs>,
    /// Does each of `t`, `q` and `s` keep its first value ([`settle`])?
    still: [bool; 3],
    far: Extent,
}

impl Way {
    /// `Err` where [`track`] has no answer.
    pub fn of(frame: Trs, maps: &[Mat4]) -> Result<Way, &'static str> {
        let near = linear(&quat_to_mat4(frame.q));
        let far = Extent { t: 0.0, s: 0.0 };
        let mut way = Way { frame, near, last: frame.q, first: None, still: [true; 3], far };
        for m in maps {
            way.push(m)?;
        }
        Ok(way)
    }

    fn push(&mut self, m: &Mat4) -> Result<Trs, &'static str> {
        let (a, q) = (linear(m), linear(&quat_to_mat4(self.frame.q)));
        if skew(&a, &q) > 1e-9 {
            return Err(SHEAR);
        }
        let (r, s) = split(&a, &q, &self.near);
        let mut quat = quat_of(&r);
        if (0..4).map(|i| self.last[i] * quat[i]).sum::<f64>() < 0.0 {
            quat = quat.map(|x| -x);
        }
        (self.near, self.last) = (r, quat);
        let pose = Trs { t: m.xform_point(self.frame.t), q: quat, s };
        let first = *self.first.get_or_insert(pose);
        self.still[0] &= within(&first.t, &pose.t);
        self.still[1] &= within(&first.q, &pose.q);
        self.still[2] &= within(&first.s, &pose.s);
        self.far.t = self.far.t.max(apart(&pose.t, &first.t));
        self.far.s = self.far.s.max(apart(&pose.s, &first.s));
        Ok(pose)
    }

    /// The last `N` poses and the extent of [`track`] at the keys and then at `more`.
    pub fn with<const N: usize>(&self, more: [&Mat4; N]) -> Result<([Trs; N], Extent), &'static str> {
        let mut way = Way { frame: self.frame, near: self.near, far: Extent { ..self.far }, ..*self };
        let mut poses = [self.frame; N];
        for (p, m) in poses.iter_mut().zip(more) {
            *p = way.push(m)?;
        }
        if let Some(first) = way.first {
            if way.still[0] {
                way.far.t = 0.0;
                poses.iter_mut().for_each(|p| p.t = first.t);
            }
            if way.still[1] {
                poses.iter_mut().for_each(|p| p.q = first.q);
            }
            if way.still[2] {
                way.far.s = 0.0;
                poses.iter_mut().for_each(|p| p.s = first.s);
            }
        }
        Ok((poses, way.far))
    }
}

/// Is `b` the value `a`, but for rounding? The bound is that of [`settle`].
fn within<const N: usize>(a: &[f64; N], b: &[f64; N]) -> bool {
    let bound = 1e-12 * a.iter().fold(1.0f64, |m, x| m.max(x.abs()));
    (0..N).all(|i| (b[i] - a[i]).abs() <= bound)
}

/// Give a value that changes by rounding alone one value, so no key track is written
/// for it. The bound is 1e-12 of the size of the value, or of one metre or one unit.
fn settle(poses: &mut [Trs]) {
    fn still<const N: usize>(p: &mut [Trs], get: impl Fn(&mut Trs) -> &mut [f64; N]) {
        let first = *get(&mut p[0]);
        let same = (0..p.len()).all(|k| within(&first, get(&mut p[k])));
        if same {
            (0..p.len()).for_each(|k| *get(&mut p[k]) = first);
        }
    }
    still(poses, |p| &mut p.t);
    still(poses, |p| &mut p.q);
    still(poses, |p| &mut p.s);
}

/// The pose that a player shows at the share `f` of the way between two keys.
pub fn mix(a: &Trs, b: &Trs, f: f64) -> Trs {
    let line = |x: &[f64; 3], y: &[f64; 3]| std::array::from_fn(|i| x[i] + (y[i] - x[i]) * f);
    let w = turn(a, b) / 2.0;
    let sign = if (0..4).map(|i| a.q[i] * b.q[i]).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
    let (x, y) = if w < 1e-6 {
        (1.0 - f, f)
    } else {
        (libm::sin((1.0 - f) * w) / libm::sin(w), libm::sin(f * w) / libm::sin(w))
    };
    Trs {
        t: line(&a.t, &b.t),
        q: std::array::from_fn(|i| x * a.q[i] + sign * y * b.q[i]),
        s: line(&a.s, &b.s),
    }
}

/// How far a motion goes: the measure for a fault between two keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    t: f64,
    s: f64,
}

fn apart(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

impl Extent {
    pub fn of(poses: &[Trs]) -> Extent {
        let far = |get: fn(&Trs) -> &[f64; 3]| {
            poses.iter().map(|p| apart(get(p), get(&poses[0]))).fold(0.0, f64::max)
        };
        Extent { t: far(|p| &p.t), s: far(|p| &p.s) }
    }

    /// The distance between two poses: 1 is a turn of 10°, or 2 % of the whole change of
    /// the place or of the size.
    pub fn apart(&self, a: &Trs, b: &Trs) -> f64 {
        self.parts_of(a, b, 10f64.to_radians(), 0.02)
    }

    /// The distance between two poses: 1 is half a pixel where the whole motion, or the
    /// radius of the turn, fills 1000 pixels.
    pub fn half_pixels(&self, a: &Trs, b: &Trs) -> f64 {
        self.parts_of(a, b, 5e-4, 5e-4)
    }

    fn parts_of(&self, a: &Trs, b: &Trs, angle: f64, part: f64) -> f64 {
        let share = |d: f64, whole: f64| if whole > 1e-9 { d / (part * whole) } else { 0.0 };
        (turn(a, b) / angle)
            .max(share(apart(&a.t, &b.t), self.t))
            .max(share(apart(&a.s, &b.s), self.s))
    }
}

/// The largest difference between the maps of `parts` in two compiles.
pub fn gap<'a>(parts: impl Iterator<Item = &'a String>, a: &Snapshot, b: &Snapshot) -> f64 {
    let map = |s: &Snapshot, p: &String| s.moved.get(p).cloned().unwrap_or(Mat4::IDENT);
    parts
        .map(|p| {
            let (x, y) = (map(a, p), map(b, p));
            x.m.iter().zip(&y.m).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
        })
        .fold(0.0, f64::max)
}

/// How far the compile `m` is from the middle of the straight way between `a` and `b`: the
/// largest difference in the maps of `parts`.
pub fn bend<'a>(parts: impl Iterator<Item = &'a String>, a: &Snapshot, m: &Snapshot, b: &Snapshot) -> f64 {
    let map = |s: &Snapshot, p: &String| s.moved.get(p).cloned().unwrap_or(Mat4::IDENT);
    parts
        .map(|p| {
            let (x, y, z) = (map(a, p), map(m, p), map(b, p));
            (0..x.m.len()).map(|i| (y.m[i] - (x.m[i] + z.m[i]) / 2.0).abs()).fold(0.0, f64::max)
        })
        .fold(0.0, f64::max)
}

/// The angle in radians between two poses.
pub fn turn(a: &Trs, b: &Trs) -> f64 {
    let d = (0..4).map(|i| a.q[i] * b.q[i]).sum::<f64>().abs();
    2.0 * libm::acos(d.min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`Way::with`] gives the bits of [`track`] over the keys and the poses after them.
    #[test]
    fn a_way_gives_what_the_whole_track_gives() {
        let turn = |a: f64, s: f64, x: f64| {
            let (c, k) = (a.cos(), a.sin());
            Mat4::of([
                c * s, -k, 0.0, x, k * s, c, 0.0, 0.5, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ])
        };
        let ways: [&dyn Fn(f64) -> Mat4; 5] = [
            &|u| turn(9.0 * u, 1.0, u),
            &|u| turn(0.0, 1.0 + u, 0.25),
            &|_| turn(0.3, 1.0, 0.25),
            // still through the keys, and it moves after them
            &|u| turn(0.3, 1.0, if u > 0.9 { u } else { 0.25 }),
            // a turn with a scale along an axis that turns
            &|u| turn(u, 1.0 + u, u * u),
        ];
        for (k, at) in ways.iter().enumerate() {
            let keys: Vec<Mat4> = (0..40).map(|i| at(i as f64 * 0.02)).collect();
            let more = [0.91, 0.95, 1.0].map(at);
            let Ok(frame) = frame(&keys, [0.1, 0.2, 0.3]) else { continue };
            let all: Vec<Mat4> = keys.iter().chain(&more).cloned().collect();
            let whole = track("p", frame, &all);
            let way = Way::of(frame, &keys).and_then(|w| w.with(more.each_ref()));
            match (whole, way) {
                (Ok(t), Ok((poses, far))) => {
                    assert_eq!(t.poses[40..], poses, "{k}");
                    assert_eq!(Extent::of(&t.poses), far, "{k}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{k}"),
                _ => panic!("{k}: one of the two has an answer"),
            }
        }
    }

    fn near(a: &Mat4, b: &Mat4, by: f64) {
        for (x, y) in a.m.iter().zip(&b.m) {
            assert!((x - y).abs() < by, "{a:?}\n{b:?}");
        }
    }

    /// Each pose of the node, over its frame, is the map again.
    fn holds(maps: &[Mat4]) -> PartTrack {
        let t = track("p", frame(maps, [0.3, -0.2, 0.1]).unwrap(), maps).expect("a node carries it");
        let back = t.frame.matrix().inverse();
        for (m, p) in maps.iter().zip(&t.poses) {
            near(&p.matrix().matmul(&back), m, 1e-9);
        }
        t
    }

    fn about(c: [f64; 3], m: Mat4) -> Mat4 {
        Mat4::translate(c).matmul(&m).matmul(&Mat4::translate(c.map(|x| -x)))
    }

    const KEYS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

    #[test]
    fn a_scale_keeps_its_pivot_and_its_axes() {
        let c = [0.1, 0.2, 0.3];
        let maps = KEYS.map(|k| about(c, Mat4::scale([1.0, 1.0 + k, 1.0 - 0.5 * k])));
        let t = holds(&maps);
        assert_eq!(t.moves(), [false, false, true]);
        // x does not scale, so any x is a pivot, and the node takes the nearest one
        assert!((t.frame.t[1] - 0.2).abs() < 1e-12 && (t.frame.t[2] - 0.3).abs() < 1e-12);
        assert!((t.poses[4].s[1] - 2.0).abs() < 1e-12);
    }

    #[test]
    fn a_scale_along_turned_axes_turns_the_node_and_not_the_keys() {
        let r = Mat4::axis_angle([1.0, 2.0, 0.5], 0.7);
        let maps = KEYS.map(|k| {
            r.matmul(&Mat4::scale([1.0 + k, 1.0, 1.0 - 0.3 * k])).matmul(&r.inverse())
        });
        assert_eq!(holds(&maps).moves(), [false, false, true]);
    }

    #[test]
    fn a_turn_and_a_move_and_a_scale_together() {
        let maps = KEYS.map(|k| {
            Mat4::translate([k, 0.0, k * k])
                .matmul(&Mat4::rot('z', 3.0 * k))
                .matmul(&Mat4::scale([1.0 + k, 1.0, 1.0]))
        });
        assert_eq!(holds(&maps).moves(), [true, true, true]);
    }

    #[test]
    fn a_scale_passes_through_zero_and_below() {
        let maps = [1.0, 0.5, 0.0, -0.5, -1.0].map(|s| Mat4::scale([s, 1.0, 1.0]));
        let t = holds(&maps);
        assert_eq!(t.moves(), [false, false, true]);
        assert!((t.poses[4].s[0] + 1.0).abs() < 1e-12);
        holds(&[1.0, 0.5, 0.0].map(Mat4::scale_uniform));
    }

    #[test]
    fn a_scale_after_a_turn_that_moves_is_a_shear() {
        let maps = KEYS.map(|k| Mat4::scale([1.0 + k, 1.0, 1.0]).matmul(&Mat4::rot('z', k)));
        assert_eq!(frame(&maps, [0.0; 3]).unwrap_err(), SHEAR);
    }

    #[test]
    fn a_turn_keeps_the_pivot_of_the_author() {
        let c = [1.0, 2.0, 0.0];
        let t = holds(&KEYS.map(|k| about(c, Mat4::rot('z', k))));
        assert_eq!(t.moves(), [false, true, false]);
        assert!((t.frame.t[0] - 1.0).abs() < 1e-9 && (t.frame.t[1] - 2.0).abs() < 1e-9);
    }
}
