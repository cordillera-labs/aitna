//! The smooth facets and outlines that a mesh carries beside its triangles. [`crate::shade`] has the model, and it reads the
//! field. The twin of both files is `aitna/shade.py`.

use crate::mat4::{Mat4, Vec3};

/// Two unit tangents closer than this (sine of the angle, about 0.06°) are one
/// tangent: the outline is smooth at the point they share.
pub const SMOOTH_SIN: f64 = 1.0e-3;

/// Is the outline smooth where a side that ends with tangent `t0` meets a side
/// that starts with tangent `t1`?
pub fn smooth_join(t0: Vec3, t1: Vec3) -> bool {
    dot(t0, t1) > 0.0 && len(cross(t0, t1)) < SMOOTH_SIN
}

/// A stored normal must agree with the geometric normal of the face that reads
/// it by at least this cosine; otherwise the face reads its geometric normal.
const FACE_AGREE: f64 = 0.05;

/// What a facet of a [`NormalField`] samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    /// The surface that a constructor made.
    Wall,
    /// The band that a `bevel` or a `round` puts along an edge. A smooth rim has one band.
    Strip,
    /// The corner of a `round`, between the bands.
    Fill,
    /// [`crate::shade::crease`] made it: the normals are a guess, and the surface can be flat here.
    Guess,
}

/// One facet of a smooth piece: a triangle and the unit normal of the denoted
/// surface at each corner, on the side the triangle winds to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub piece: Piece,
}

/// One segment of a smooth outline, `a` to `b`, and the unit tangent of the
/// denoted curve at each end, in the direction `a` to `b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    pub a: Vec3,
    pub b: Vec3,
    pub ta: Vec3,
    pub tb: Vec3,
}

/// What a mesh knows about the smooth surfaces it samples (the docs of [`crate::shade`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NormalField {
    pub patches: Vec<Patch>,
    pub rims: Vec<Rim>,
}

pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn muls(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn len(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
/// The unit vector of `a`, or zero when `a` has no direction.
pub(crate) fn unit(a: Vec3) -> Vec3 {
    let l = len(a);
    if l > 1e-300 && l.is_finite() {
        muls(a, 1.0 / l)
    } else {
        [0.0; 3]
    }
}

/// The unit geometric normal of a triangle, or zero for a triangle with no area.
pub fn face_normal(p: [Vec3; 3]) -> Vec3 {
    unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
}

/// `n` on the side of `f`; `f` itself when `n` has no direction or does not
/// agree with `f`.
pub(crate) fn on_side(n: Vec3, f: Vec3) -> Vec3 {
    let n = unit(n);
    let d = dot(n, f);
    if d >= FACE_AGREE {
        n
    } else if d <= -FACE_AGREE {
        muls(n, -1.0)
    } else {
        f
    }
}

impl NormalField {
    /// Is there nothing to say (every face is flat)?
    pub fn is_empty(&self) -> bool {
        self.patches.is_empty() && self.rims.is_empty()
    }

    /// Take the patches and the rims of `o` as well.
    pub fn extend(&mut self, o: &NormalField) {
        self.patches.extend_from_slice(&o.patches);
        self.rims.extend_from_slice(&o.rims);
    }

    /// Carry the field through an affine map: a point by `M`, a tangent by the
    /// linear part of `M`, a normal by its inverse transpose (op-sem §3.2.1). A
    /// singular map collapses the surface, so the patches go.
    pub fn transform(&mut self, m: &Mat4) {
        if self.is_empty() {
            return;
        }
        let a = &m.m;
        let lin = |v: Vec3| {
            [
                a[0] * v[0] + a[1] * v[1] + a[2] * v[2],
                a[4] * v[0] + a[5] * v[1] + a[6] * v[2],
                a[8] * v[0] + a[9] * v[1] + a[10] * v[2],
            ]
        };
        for r in self.rims.iter_mut() {
            (r.a, r.b) = (m.xform_point(r.a), m.xform_point(r.b));
            (r.ta, r.tb) = (unit(lin(r.ta)), unit(lin(r.tb)));
        }
        if m.linear_det().abs() < 1e-300 {
            self.patches.clear();
            return;
        }
        // the cofactor matrix is det(M)·M⁻ᵀ, and `push` fixes the sign
        let (r0, r1, r2) = ([a[0], a[1], a[2]], [a[4], a[5], a[6]], [a[8], a[9], a[10]]);
        let c = [cross(r1, r2), cross(r2, r0), cross(r0, r1)];
        for q in std::mem::take(&mut self.patches) {
            self.record(
                q.p.map(|p| m.xform_point(p)),
                q.n.map(|n| [dot(c[0], n), dot(c[1], n), dot(c[2], n)]),
                q.piece,
            );
        }
    }

    /// Record one facet: the triangle `p` and the surface normals at its
    /// corners, in any length and on either side. A facet that is flat records
    /// nothing, because a face with no patch is flat already.
    pub fn push(&mut self, p: [Vec3; 3], n: [Vec3; 3]) {
        self.record(p, n, Piece::Wall);
    }

    /// [`NormalField::push`], with the piece of surface that the facet samples.
    pub(crate) fn record(&mut self, p: [Vec3; 3], n: [Vec3; 3], piece: Piece) {
        let f = face_normal(p);
        if f == [0.0; 3] {
            return;
        }
        let n = n.map(|n| on_side(n, f));
        if n.iter().all(|n| dot(*n, f) > 1.0 - 1e-14) {
            return;
        }
        self.patches.push(Patch { p, n, piece });
    }

    /// [`NormalField::record`] for a facet whose normals are known, with their side. A facet with
    /// almost no height keeps them, because its own normal is a rounding.
    pub(crate) fn record_known(&mut self, p: [Vec3; 3], n: [Vec3; 3]) {
        if face_normal(p) != [0.0; 3] {
            self.patches.push(Patch { p, n: n.map(unit), piece: Piece::Fill });
        }
    }

    /// Record one outline segment. A straight one records nothing.
    pub fn push_rim(&mut self, a: Vec3, b: Vec3, t: (Vec3, Vec3)) {
        let c = unit(sub(b, a));
        if c == [0.0; 3] || (dot(t.0, c) > 1.0 - 1e-14 && dot(t.1, c) > 1.0 - 1e-14) {
            return;
        }
        self.rims.push(Rim { a, b, ta: t.0, tb: t.1 });
    }
}
