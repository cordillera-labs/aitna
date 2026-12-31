//! Pure rig pose math — the runtime animation contract's evaluation core, a
//! faithful port of `aitna/rigmath.py`. Given a joint tree ([`Joint`] records)
//! and per-joint DOF values, it computes every joint's and part's WORLD matrix.
//! The Blender realizer and the JS/wasm runtime all consume these poses; the
//! golden vectors in `aitna/golden/rigmath_golden.json` are the conformance
//! contract (see `tests/rig_golden.rs`).
//!
//! Frame laws:
//! - hinge  — local = T(pivot) · R(axis, dof)
//! - slide  — local = T(pivot + axis·dof)
//! - travel — local = T(P(t)) · R(track_z_y(T'(t))), (P, T') = the exact
//!   point and tangent of the rail (`curve::PathRead`), as `@ t` reads them
//!
//! Composition (Blender parenting parity):
//! - world(j) = world(parent) · T(-pivot_parent) · local(j); a TRAVEL parent
//!   uses the identity parent-inverse instead (its children ride the curve
//!   frame rigidly).
//! - part on hinge/slide j: world(part) = world(j) · T(-pivot_j)
//! - part on travel j:      world(part) = world(j)
//! - unowned part: identity (the transform is baked into vertices).
//!
//! Quaternions are `(w, x, y, z)`.

use std::collections::HashMap;

use crate::curve::PathRead;
use crate::mat4::{Mat4, Vec3};

/// A quaternion `(w, x, y, z)`.
pub type Quat = [f64; 4];

/// The joint kind — a hinge/slide/travel/spin distinction. `spin` shares the
/// hinge frame law (rotation about an axis); only hinge/slide/travel differ.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum JointKind {
    Hinge,
    Spin,
    Slide,
    Travel,
}

impl JointKind {
    fn is_travel(&self) -> bool {
        matches!(self, JointKind::Travel)
    }
}

impl From<&str> for JointKind {
    /// Parse the IR `kind` string. Unknown kinds fall back to hinge (the
    /// reference treats anything not slide/travel as the rotation law).
    fn from(s: &str) -> JointKind {
        match s {
            "slide" => JointKind::Slide,
            "travel" => JointKind::Travel,
            "spin" => JointKind::Spin,
            _ => JointKind::Hinge,
        }
    }
}

/// A joint node — the pose-relevant subset of the IR `JointNode` (the rest of
/// the IR record is metadata the pose math never reads).
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Joint {
    pub id: String,
    pub kind: JointKind,
    pub pivot: Vec3,
    pub axis: Vec3,
    /// The travel rail's EXACT curve in world space (wire 3.0); None for
    /// hinge/slide/spin. The pose is a point ON it (`curve::PathRead`, opsem §5).
    pub path_pieces: Option<Vec<crate::geo::Piece>>,
    /// The rotation that the pose of an instance gave to the rail
    /// ([`crate::ir::JointNode::rail_turn`]).
    pub rail_turn: Option<Turn>,
    pub parent: Option<String>,
    pub rest: f64,
}

// --------------------------------------------------------------------------- //
//  quaternions                                                                 //
// --------------------------------------------------------------------------- //

/// The rotation quaternion for `angle` about `axis` (auto-normalized).
pub fn quat_axis_angle(axis: Vec3, angle: f64) -> Quat {
    let [x, y, z] = axis;
    let n = (x * x + y * y + z * z).sqrt();
    if n < 1e-12 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let s = libm::sin(angle / 2.0) / n;
    [libm::cos(angle / 2.0), x * s, y * s, z * s]
}

/// Hamilton product `a · b`.
pub fn quat_mul(a: Quat, b: Quat) -> Quat {
    let [aw, ax, ay, az] = a;
    let [bw, bx, by, bz] = b;
    [
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by + ay * bw + az * bx - ax * bz,
        aw * bz + az * bw + ax * by - ay * bx,
    ]
}

/// The unit quaternion `(w, x, y, z)` of the rotation in `m`, `w >= 0` or the largest
/// component positive: the inverse of [`quat_to_mat4`] up to the sign.
pub fn mat4_to_quat(m: &Mat4) -> [f64; 4] {
    let r = |i: usize, j: usize| m.m[4 * i + j];
    let t = r(0, 0) + r(1, 1) + r(2, 2);
    let mut q = [0.0; 4];
    if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        q = [
            0.25 * s,
            (r(2, 1) - r(1, 2)) / s,
            (r(0, 2) - r(2, 0)) / s,
            (r(1, 0) - r(0, 1)) / s,
        ];
    } else {
        // divide by the largest component, so that no half turn loses digits
        let i = (0..3).fold(0, |b, k| if r(k, k) > r(b, b) { k } else { b });
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let s = (1.0 + r(i, i) - r(j, j) - r(k, k)).sqrt() * 2.0;
        q[0] = (r(k, j) - r(j, k)) / s;
        q[1 + i] = 0.25 * s;
        q[1 + j] = (r(j, i) + r(i, j)) / s;
        q[1 + k] = (r(k, i) + r(i, k)) / s;
    }
    let n = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    q.map(|x| x / n)
}

/// The rotation matrix of a quaternion (normalizes first).
pub fn quat_to_mat4(q: Quat) -> Mat4 {
    let [mut w, mut x, mut y, mut z] = q;
    let n = {
        let n = (w * w + x * x + y * y + z * z).sqrt();
        if n == 0.0 {
            1.0
        } else {
            n
        }
    };
    w /= n;
    x /= n;
    y /= n;
    z /= n;
    Mat4::of([
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
            0.0,
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
            0.0,
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
        ])
}

/// The travel frame law: the rotation that points local +Z along `vec`, rolling
/// so local +Y faces world +Z-ish (Blender `to_track_quat("Z","Y")` parity,
/// ported verbatim from `rigmath.track_z_y`).
pub fn track_z_y(vec: Vec3) -> Quat {
    let [vx, vy, vz] = vec;
    let ln = (vx * vx + vy * vy + vz * vz).sqrt();
    if ln < 1e-12 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let (tx, ty, tz) = (vx, vy, vz);
    let (mut nx, mut ny) = (-ty, tx);
    if tx.abs() + ty.abs() < 1e-4 {
        nx = 1.0;
        ny = 0.0;
    }
    let co = (tz / ln).clamp(-1.0, 1.0);
    let q = quat_axis_angle([nx, ny, 0.0], libm::acos(co));
    let m = quat_to_mat4(q).m;
    let (fp0, fp1) = (m[2], m[6]); // rotated-Z basis x,y (column 2)
    let angle = -0.5 * libm::atan2(-fp0, -fp1);
    let si = libm::sin(angle) / ln;
    let q2 = [libm::cos(angle), tx * si, ty * si, tz * si];
    quat_mul(q2, q)
}

/// The quaternion of the rotation with the ROWS `r` — see `rigmath.py::mat3_to_quat`,
/// the reference.
fn mat3_to_quat(r: &[Vec3; 3]) -> Quat {
    let [[a, b, c], [d, e, f], [g, h, i]] = *r;
    let t = a + e + i;
    let q = if t >= a && t >= e && t >= i {
        let s = (1.0 + t).sqrt() * 2.0;
        [s / 4.0, (h - f) / s, (c - g) / s, (d - b) / s]
    } else if a >= e && a >= i {
        let s = (1.0 + a - e - i).sqrt() * 2.0;
        [(h - f) / s, s / 4.0, (b + d) / s, (c + g) / s]
    } else if e >= i {
        let s = (1.0 + e - a - i).sqrt() * 2.0;
        [(c - g) / s, (b + d) / s, s / 4.0, (f + h) / s]
    } else {
        let s = (1.0 + i - a - e).sqrt() * 2.0;
        [(d - b) / s, (c + g) / s, (f + h) / s, s / 4.0]
    };
    if q[0] < 0.0 {
        q.map(|x| -x)
    } else {
        q
    }
}

/// The rotation that the pose of an instance gave to a rail, row by row
/// ([`crate::ir::JointNode::rail_turn`]). A matrix and not a quaternion: a quarter turn is
/// exact in it.
pub type Turn = [f64; 9];

fn turn_rows(q: &Turn) -> [Vec3; 3] {
    [[q[0], q[1], q[2]], [q[3], q[4], q[5]], [q[6], q[7], q[8]]]
}

/// `Q⁻¹ · v` of a rotation with the rows `q`.
fn back(q: &[Vec3; 3], v: Vec3) -> Vec3 {
    std::array::from_fn(|i| q[0][i] * v[0] + q[1][i] * v[1] + q[2][i] * v[2])
}

fn mul3(a: &[Vec3; 3], b: &[Vec3; 3]) -> [Vec3; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j])
    })
}

fn rows3(m: &[f64; 16]) -> [Vec3; 3] {
    [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]]
}

fn mat4_of(m: &[Vec3; 3]) -> Mat4 {
    Mat4::of([
        m[0][0], m[0][1], m[0][2], 0.0, //
        m[1][0], m[1][1], m[1][2], 0.0, //
        m[2][0], m[2][1], m[2][2], 0.0, //
        0.0, 0.0, 0.0, 1.0,
    ])
}

/// The rotation of a carriage on a rail with the tangent `tangent`: `track_z_y`, in
/// the frame that `turn` gave to the rail — `Q · track_z_y(Q⁻¹ · tangent)`. The
/// reference is `rigmath.py::travel_turn`.
pub fn travel_turn(turn: Option<Turn>, tangent: Vec3) -> Quat {
    let Some(q) = turn else {
        return track_z_y(tangent);
    };
    let q = turn_rows(&q);
    quat_mul(mat3_to_quat(&q), track_z_y(back(&q, tangent)))
}

/// [`travel_turn`] as a matrix, with exact entries for a tangent along an axis. The
/// reference, with the reason, is `rigmath.py::travel_frame`.
pub fn travel_frame(turn: Option<Turn>, tangent: Vec3) -> Mat4 {
    let q = turn.map(|q| turn_rows(&q));
    let u = q.map_or(tangent, |q| back(&q, tangent));
    let mut m = rows3(&quat_to_mat4(track_z_y(u)).m);
    if u.iter().filter(|c| **c == 0.0).count() == 2 {
        m = m.map(|row| row.map(|c| if c > 0.5 { 1.0 } else if c < -0.5 { -1.0 } else { 0.0 }));
    }
    mat4_of(&q.map_or(m, |q| mul3(&q, &m)))
}

/// `(turn', K)` of a travel joint that the pose `mat` of an instance moves: `turn'` is
/// its new `rail_turn`, and `K` is the matrix that the things on the carriage take in
/// place of `mat`. The reference, with the law and its cases, is
/// `rigmath.py::pose_carriage`.
pub fn pose_carriage(turn: Option<Turn>, tangent: Vec3, mat: &Mat4) -> (Option<Turn>, Mat4) {
    let lin = rows3(&mat.m);
    let Some(s) = crate::curve::similarity_scale(mat) else {
        let old = travel_frame(turn, tangent).m;
        let ahead = std::array::from_fn(|i| {
            lin[i][0] * tangent[0] + lin[i][1] * tangent[1] + lin[i][2] * tangent[2]
        });
        let new = travel_frame(turn, ahead).m;
        let ahead_back = [[new[0], new[4], new[8]], [new[1], new[5], new[9]], [new[2], new[6], new[10]]];
        return (turn, mat4_of(&mul3(&ahead_back, &mul3(&lin, &rows3(&old)))));
    };
    let s = if (s - 1.0).abs() <= 1e-12 { 1.0 } else { s };
    let a = match turn {
        None => lin,
        Some(q) => mul3(&lin, &turn_rows(&q)),
    };
    // the SIGN of the determinant alone selects the reflection
    let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    let side = if det < 0.0 { -1.0 } else { 1.0 };
    let r = a.map(|row| [side * row[0] / s, row[1] / s, row[2] / s]);
    let still = (0..3).all(|i| (0..3).all(|j| (r[i][j] - f64::from(i == j)).abs() <= 1e-12));
    let turn = [r[0][0], r[0][1], r[0][2], r[1][0], r[1][1], r[1][2], r[2][0], r[2][1], r[2][2]];
    ((!still).then_some(turn), Mat4::scale([side * s, s, s]))
}

// --------------------------------------------------------------------------- //
//  joint locals + world composition                                            //
// --------------------------------------------------------------------------- //

fn norm_axis(axis: Vec3) -> Vec3 {
    let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if n > 1e-9 {
        [axis[0] / n, axis[1] / n, axis[2] / n]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// The joint's LOCAL matrix at DOF value `dof` (the frame law).
pub fn joint_local(j: &Joint, dof: f64) -> Mat4 {
    let pivot = j.pivot;
    let axis = norm_axis(j.axis);
    match j.kind {
        JointKind::Slide => Mat4::translate([
            pivot[0] + axis[0] * dof,
            pivot[1] + axis[1] * dof,
            pivot[2] + axis[2] * dof,
        ]),
        JointKind::Travel => {
            match PathRead::rail(j.path_pieces.as_deref()).map(|r| r.at(dof)) {
                None => Mat4::IDENT,
                Some((pt, tang)) => Mat4::translate(pt).matmul(&travel_frame(j.rail_turn, tang)),
            }
        }
        // hinge / spin
        _ => Mat4::translate(pivot).matmul(&quat_to_mat4(quat_axis_angle(axis, dof))),
    }
}

/// The joint's LOCAL frame at DOF value `dof`, SPLIT into a translation and a
/// rotation — the same law as [`joint_local`], which is exactly
/// `translate(t) · quat_to_mat4(q)` of this pair.
///
/// glTF animates a node through its TRS properties, never through a matrix, so
/// a writer needs the factors and not the product. The split is exact: every
/// frame law here is a rigid motion with unit scale.
///
/// It also states which property MOVES, per kind:
/// hinge/spin rotate about a fixed pivot (translation constant), slide
/// translates along an axis (rotation constant), travel does both.
pub fn joint_local_trs(j: &Joint, dof: f64) -> (Vec3, Quat) {
    let pivot = j.pivot;
    let axis = norm_axis(j.axis);
    match j.kind {
        JointKind::Slide => (
            [
                pivot[0] + axis[0] * dof,
                pivot[1] + axis[1] * dof,
                pivot[2] + axis[2] * dof,
            ],
            [1.0, 0.0, 0.0, 0.0],
        ),
        JointKind::Travel => {
            match PathRead::rail(j.path_pieces.as_deref()).map(|r| r.at(dof)) {
                None => ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]),
                Some((pt, tang)) => (pt, travel_turn(j.rail_turn, tang)),
            }
        }
        _ => (pivot, quat_axis_angle(axis, dof)),
    }
}

/// WORLD matrix per joint id. `dofs` overrides per joint id; a joint absent from
/// `dofs` poses at its rest DOF.
pub fn joint_worlds(joints: &[Joint], dofs: &HashMap<String, f64>) -> HashMap<String, Mat4> {
    let by: HashMap<&str, &Joint> = joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let mut out: HashMap<String, Mat4> = HashMap::new();

    // Recursive world resolution with an immutable ancestor stack (cycle guard),
    // mirroring rigmath.joint_worlds' `world(name, stack)`.
    fn world(
        name: &str,
        by: &HashMap<&str, &Joint>,
        dofs: &HashMap<String, f64>,
        out: &mut HashMap<String, Mat4>,
        stack: &[&str],
    ) -> Mat4 {
        if let Some(w) = out.get(name) {
            return w.clone();
        }
        let j = by[name];
        let dof = dofs.get(name).copied().unwrap_or(j.rest);
        let loc = joint_local(j, dof);
        let w = match &j.parent {
            Some(p)
                if by.contains_key(p.as_str()) && !stack.contains(&p.as_str()) =>
            {
                let parent = by[p.as_str()];
                let mut next: Vec<&str> = stack.to_vec();
                next.push(name);
                let pw = world(p.as_str(), by, dofs, out, &next);
                if parent.kind.is_travel() {
                    pw.matmul(&loc)
                } else {
                    let pp = parent.pivot;
                    pw.matmul(&Mat4::translate([-pp[0], -pp[1], -pp[2]]))
                        .matmul(&loc)
                }
            }
            _ => loc,
        };
        out.insert(name.to_string(), w.clone());
        w
    }

    for j in joints {
        world(&j.id, &by, dofs, &mut out, &[]);
    }
    out
}

/// WORLD matrix per part id. `owner` maps part id → owning joint id; a part
/// absent from `owner` is static at identity (baked into vertices).
pub fn part_worlds(
    joints: &[Joint],
    owner: &HashMap<String, String>,
    dofs: &HashMap<String, f64>,
) -> HashMap<String, Mat4> {
    let jw = joint_worlds(joints, dofs);
    let by: HashMap<&str, &Joint> = joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let mut out: HashMap<String, Mat4> = HashMap::new();
    for (part, jid) in owner {
        let (Some(j), Some(w)) = (by.get(jid.as_str()), jw.get(jid)) else {
            continue;
        };
        if j.kind.is_travel() {
            out.insert(part.clone(), w.clone());
        } else {
            let p = j.pivot;
            out.insert(part.clone(), w.matmul(&Mat4::translate([-p[0], -p[1], -p[2]])));
        }
    }
    out
}

// --------------------------------------------------------------------------- //
//  channel sweeps (time → driver value), pure mirrors of render.py             //
// --------------------------------------------------------------------------- //

/// Channel metadata for a driver sweep.
#[derive(Clone, Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ChannelMeta {
    pub kind: Option<String>,
    /// `(lo, hi)` domain, or `None` to default per kind.
    pub domain: Option<(f64, f64)>,
    pub mode: Option<String>,
}

/// The driver's value at total phase `phase` (cycles, may exceed 1) — the
/// continuous form of `render.sweep_values`. `ease` optionally reshapes the
/// normalized progress `[0,1] → ℝ`.
pub fn sweep_value(meta: &ChannelMeta, phase: f64, ease: Option<&dyn Fn(f64) -> f64>) -> f64 {
    let kind = meta.kind.as_deref();
    let mut dom = meta.domain;
    if dom.is_none() && kind == Some("angle") {
        dom = Some((0.0, 2.0 * std::f64::consts::PI));
    }
    let mut mode = meta.mode.clone().unwrap_or_default();
    if mode.is_empty() {
        mode = if kind == Some("angle") {
            "loop".into()
        } else if dom.is_some() {
            "pingpong".into()
        } else {
            "once".into()
        };
    }
    let (lo, hi) = dom.unwrap_or((0.0, 2.0 * std::f64::consts::PI));
    let mut t = phase - phase.floor();
    if mode == "once" {
        t = phase.clamp(0.0, 1.0);
    }
    let u = if mode == "pingpong" {
        1.0 - (2.0 * t - 1.0).abs()
    } else {
        t
    };
    let u = match ease {
        Some(f) => f(u),
        None => u,
    };
    lo + (hi - lo) * u
}

/// Does the channel start again at the end of each cycle ([`sweep_value`])? Its
/// value at the end is then the one at progress 1, and the next cycle begins at 0.
pub fn restarts(meta: &ChannelMeta) -> bool {
    match meta.mode.as_deref().unwrap_or_default() {
        "" => meta.kind.as_deref() == Some("angle"),
        mode => mode != "once" && mode != "pingpong",
    }
}

/// The value of a channel that [`restarts`] at the END of a cycle: the limit of
/// [`sweep_value`] from the left.
pub fn sweep_end(meta: &ChannelMeta, ease: Option<&dyn Fn(f64) -> f64>) -> f64 {
    let once = ChannelMeta { mode: Some("once".into()), ..meta.clone() };
    sweep_value(&once, 1.0, ease)
}

/// The least sample count from `n` up that shares no factor with any of `cycles`.
///
/// A channel that runs `c` cycles in a shared loop, read at `n` even samples,
/// shows `n / gcd(n, c)` phases. At this count each channel shows all of them.
/// The Python twin is `aitna/rigmath.py::fair_count`.
pub fn fair_count(n: usize, cycles: impl Iterator<Item = i64> + Clone) -> usize {
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    (n.max(1)..)
        .find(|&k| cycles.clone().all(|c| gcd(k as i64, c.max(1)) == 1))
        .expect("one more than a multiple of every cycle count is such a count")
}

/// Point `i` (from 0) of the sequence that fills the unit box of `axes` axes.
///
/// Axis `k` takes the fraction of `(i + 1)·√p_k`, where `p_k` is prime number `k`: no
/// whole-number relation holds between the roots of two primes, so the points of each two
/// axes fill their square. With steps that are multiples of ONE number, all points lie on
/// one curve. The Python twin is `aitna/rigmath.py::spread`.
pub fn spread(i: usize, axes: usize) -> Vec<f64> {
    let mut primes: Vec<u32> = Vec::with_capacity(axes);
    let mut n = 2;
    while primes.len() < axes {
        if primes.iter().all(|p| n % p != 0) {
            primes.push(n);
        }
        n += 1;
    }
    primes.iter().map(|&p| ((i + 1) as f64 * f64::from(p).sqrt()) % 1.0).collect()
}

/// Rows of ends, `true` the high one: each two of the `axes` axes have their four
/// combinations of ends in these rows.
///
/// Two axes differ in some bit of their numbers, so the row of that bit and its reverse have
/// (low, high) and (high, low), and the first two rows have the other two. That is
/// `2 + 2·⌈log₂ axes⌉` rows. The Python twin is `aitna/rigmath.py::end_rows`.
pub fn end_rows(axes: usize) -> Vec<Vec<bool>> {
    if axes < 2 {
        return Vec::new();
    }
    let mut rows = vec![vec![false; axes], vec![true; axes]];
    for bit in 0..usize::BITS - (axes - 1).leading_zeros() {
        rows.extend([false, true].map(|flip| (0..axes).map(|k| (k >> bit & 1 == 1) != flip).collect()));
    }
    rows
}

/// How many keys a baked clip gets: the `--keys-per-second` and `--keys` of the
/// exporters. The Python twin is `aitna/rigmath.py::clip_keys`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyRate {
    /// Keys for each second of the clip, and [`MIN_KEYS`] at least.
    PerSecond(f64),
    /// This count for each clip, whatever its length.
    Count(usize),
    /// [`MIN_KEYS`] even keys and nothing for a jump: the clip of a live view, which
    /// plays its own tables. The search for the jumps would hold the motion back.
    Preview,
}

impl Default for KeyRate {
    fn default() -> Self {
        KeyRate::PerSecond(24.0)
    }
}

/// The least count of a clip that a RATE sizes. One short cycle needs it to look
/// round.
pub const MIN_KEYS: usize = 24;

/// The most keys of one clip: 100 s at the default rate. Each key of a coupled
/// channel evaluates the program, and each key costs up to 28 bytes for a joint.
pub const MAX_KEYS: usize = 2400;

/// The keys of a clip of `duration` seconds, without the one that closes the loop.
///
/// `grid` is a count whose multiples put a key on each extreme of each channel
/// ([`key_grid`]). A rate takes the next multiple when that costs a quarter more
/// at most. An exact [`KeyRate::Count`] stays as it is.
pub fn clip_keys(rate: KeyRate, duration: f64, grid: usize) -> usize {
    let per_second = match rate {
        KeyRate::Count(n) => return n.clamp(1, MAX_KEYS),
        KeyRate::Preview => return MIN_KEYS,
        KeyRate::PerSecond(r) => r,
    };
    let n = ((duration * per_second - 1e-9).ceil().max(0.0) as usize).clamp(MIN_KEYS, MAX_KEYS);
    let on_grid = n.div_ceil(grid.max(1)) * grid.max(1);
    if on_grid <= (n + n / 4).min(MAX_KEYS) { on_grid } else { n }
}

/// The least count that puts a key on each extreme of each channel. `cycles` holds
/// the cycles of a channel in the shared loop, and whether it is a `pingpong`,
/// which turns in the middle of a cycle.
pub fn key_grid(cycles: impl Iterator<Item = (i64, bool)>) -> usize {
    fn gcd(a: usize, b: usize) -> usize {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    cycles.fold(1, |g, (c, pingpong)| {
        let k = c.max(1) as usize * if pingpong { 2 } else { 1 };
        (g / gcd(g, k)).saturating_mul(k)
    })
}

/// Seconds per cycle for a channel that declares neither `period:` nor
/// `rate:` — the ONE authority for a periodless clip's real-time length.
/// [`clip_duration`] is its only reader, and every export path calls that.
/// The Python twin is `aitna/rigmath.py::DEFAULT_PERIOD`.
pub const DEFAULT_PERIOD: f64 = 1.6;

/// A clip's real-time length: the shared loop period when some channel declares
/// one, else [`DEFAULT_PERIOD`] per cycle.
pub fn clip_duration(loop_secs: Option<f64>) -> f64 {
    match loop_secs {
        Some(t) if t != 0.0 => t,
        _ => DEFAULT_PERIOD,
    }
}

/// Smallest T where every period completes whole cycles (rational lcm), or
/// `None` when no periods — a mirror of `rigmath.loop_timebase` via the small
/// denominator search the JS port uses (`limit_denominator(1000)`).
pub fn loop_timebase(periods: &[f64]) -> Option<f64> {
    let ps: Vec<f64> = periods.iter().copied().filter(|p| *p != 0.0).collect();
    if ps.is_empty() {
        return None;
    }
    fn frac(x: f64) -> (i64, i64) {
        let (mut best_n, mut best_d, mut best_e) = (1i64, 1i64, f64::INFINITY);
        for d in 1..=1000i64 {
            let n = (x * d as f64).round() as i64;
            let e = (x - n as f64 / d as f64).abs();
            if e < best_e - 1e-15 {
                best_e = e;
                best_n = n;
                best_d = d;
            }
            if e < 1e-12 {
                break;
            }
        }
        (best_n, best_d)
    }
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    let (mut num, mut den) = (1i64, 0i64);
    for p in ps {
        let (n, d) = frac(p);
        num = (num * n) / gcd(num, n);
        den = gcd(den, d);
    }
    Some(num as f64 / if den == 0 { 1.0 } else { den as f64 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_of_each_two_axes_fill_their_square() {
        let pts: Vec<Vec<f64>> = (0..400).map(|i| spread(i, 8)).collect();
        for (a, b) in (0..8).flat_map(|a| (0..a).map(move |b| (a, b))) {
            for cell in 0..25 {
                let full = pts.iter().any(|p| (5.0 * p[a]) as usize * 5 + (5.0 * p[b]) as usize == cell);
                assert!(full, "axes {a} and {b} leave cell {cell} empty");
            }
        }
        assert_eq!(spread(0, 3), [0.41421356237309515, 0.7320508075688772, 0.2360679774997898]);
    }

    #[test]
    fn each_two_axes_meet_at_their_four_ends() {
        for n in 2..=40 {
            let rows = end_rows(n);
            for (a, b) in (0..n).flat_map(|a| (0..a).map(move |b| (a, b))) {
                let met: std::collections::HashSet<_> = rows.iter().map(|r| (r[a], r[b])).collect();
                assert_eq!(met.len(), 4, "axes {a} and {b} of {n}");
            }
        }
        assert_eq!([0, 1, 2, 9, 40].map(|n| end_rows(n).len()), [0, 0, 4, 10, 14]);
    }

    #[test]
    fn the_fair_count_shares_no_factor_with_a_cycle_count() {
        let at = |n, c: &[i64]| fair_count(n, c.iter().copied());
        assert_eq!((at(12, &[]), at(12, &[1, 5]), at(12, &[2])), (12, 12, 13));
        assert_eq!((at(12, &[9, 4, 12, 6]), at(12, &[13, 2]), at(8, &[3])), (13, 15, 8));
    }

    /// The Python twin is `aitna/test_rigmath.py`, "clip keys".
    #[test]
    fn the_keys_of_a_clip_follow_its_length() {
        let default = |t, grid| clip_keys(KeyRate::default(), t, grid);
        // at least 24, then 24 for each second
        assert_eq!((default(0.5, 1), default(1.6, 1), default(24.0, 1)), (24, 39, 576));
        // the next multiple of the grid, when it is near
        assert_eq!((default(1.6, 2), default(1.6, 10), default(1.6, 100)), (40, 40, 39));
        // the limit, and the exact count
        assert_eq!((default(1e4, 1), default(1e4, 7)), (MAX_KEYS, MAX_KEYS));
        assert_eq!(clip_keys(KeyRate::PerSecond(60.0), 2.0, 2), 120);
        assert_eq!((clip_keys(KeyRate::Count(7), 60.0, 2), clip_keys(KeyRate::Count(0), 1.0, 1)), (7, 1));
        assert_eq!(key_grid([(1, true), (3, false), (2, true)].into_iter()), 12);
        assert_eq!(key_grid([].into_iter()), 1);
    }

    fn jt(kind: JointKind, pivot: Vec3, axis: Vec3) -> Joint {
        Joint {
            id: "j".into(),
            kind,
            pivot,
            axis,
            path_pieces: None,
            rail_turn: None,
            parent: None,
            rest: 0.0,
        }
    }

    /// The TRS split is EXACT: `translate(t) · rot(q)` reproduces `joint_local`.
    #[test]
    fn joint_local_trs_recomposes_joint_local() {
        let cases = [
            (jt(JointKind::Hinge, [0.2, -0.4, 1.1], [0.0, 0.3, 1.0]), 0.7),
            (jt(JointKind::Spin, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), -2.3),
            (jt(JointKind::Slide, [1.0, 2.0, 3.0], [0.0, 1.0, 1.0]), 0.45),
        ];
        for (j, dof) in cases {
            let m = joint_local(&j, dof);
            let (t, q) = joint_local_trs(&j, dof);
            let re = Mat4::translate(t).matmul(&quat_to_mat4(q));
            for i in 0..16 {
                assert!(
                    (m.m[i] - re.m[i]).abs() < 1e-15,
                    "{:?} element {i}: {} vs {}",
                    j.kind,
                    m.m[i],
                    re.m[i]
                );
            }
        }
    }

    /// A hinge only ROTATES: its translation does not depend on the DOF. A
    /// slide only TRANSLATES. That is what lets the writer emit ONE animation
    /// channel per joint instead of two.
    #[test]
    fn each_kind_moves_exactly_one_property() {
        let h = jt(JointKind::Hinge, [0.2, -0.4, 1.1], [0.0, 0.0, 1.0]);
        let (t0, q0) = joint_local_trs(&h, 0.0);
        let (t1, q1) = joint_local_trs(&h, 1.2);
        assert_eq!(t0, t1);
        assert!(q0 != q1);

        let s = jt(JointKind::Slide, [1.0, 2.0, 3.0], [1.0, 0.0, 0.0]);
        let (t0, q0) = joint_local_trs(&s, 0.0);
        let (t1, q1) = joint_local_trs(&s, 0.5);
        assert_eq!(q0, q1);
        assert!(t0 != t1);
    }
}
