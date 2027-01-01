//! `Mat4` — a 4×4 row-major affine matrix, a faithful port of
//! `aitna/bpy/geo.py`'s `Mat4`. Row-major flat `[f64; 16]` (`m[i*4 + j]`),
//! identical operation order to the reference so poses match to floating
//! precision — including the compensated `sum()` the reference uses inside
//! `__matmul__`, reached here through `pathmath::neumaier_sum`. The rig/pose
//! math and (later) the IR placement transforms build on it.

use crate::exactnum::{self as XN, Exact, Num};
use crate::vecnorm::sum as neumaier_sum;
use num_rational::BigRational;
use std::rc::Rc;

/// A 3-vector.
pub type Vec3 = [f64; 3];

/// One factor of an exact matrix's CHAIN (`geo.py::Mat4.ops`): the
/// operation and its exact parameters (`W-ZFIGHT` Part 2, change 3). An
/// angle is in exact TURNS.
#[derive(Clone, Debug)]
pub enum Factor {
    Translate([Exact; 3]),
    Scale([Exact; 3]),
    Rot(char, BigRational),
    AxisAngle([Exact; 3], BigRational),
    /// Twelve exact entries (rows 0..2): an inverse or a reflection.
    Mat(Vec<Exact>),
}

/// The exact form of a matrix: its 16 entries and its chain of factors.
#[derive(Clone, Debug)]
pub struct XMat {
    pub e: Vec<Exact>,
    pub ops: Vec<Factor>,
}

impl PartialEq for XMat {
    /// Two exact forms are equal when their entries are (the chain may differ).
    fn eq(&self, o: &XMat) -> bool {
        self.e == o.e
    }
}

/// A 4×4 row-major affine matrix (`m[i*4 + j]` is row `i`, column `j`).
///
/// **The exact form (`W-ZFIGHT` Part 2, changes 3 and 4)**, the twin of
/// `geo.py::Mat4`: a matrix built from exact
/// parameters carries them in `x` (its exact entries and its chain), and `m`
/// is their LOWERING, each entry rounded once. A product of two exact
/// matrices is exact; a product with an inexact one is the f64 product, as
/// before. Two matrices compare equal when their `m` are equal.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Mat4 {
    pub m: [f64; 16],
    #[serde(skip)]
    pub x: Option<Rc<XMat>>,
}

impl PartialEq for Mat4 {
    fn eq(&self, o: &Mat4) -> bool {
        self.m == o.m
    }
}

impl Default for Mat4 {
    fn default() -> Self {
        Mat4::IDENT
    }
}

impl Mat4 {
    /// A float matrix (no exact form).
    pub const fn of(m: [f64; 16]) -> Mat4 {
        Mat4 { m, x: None }
    }

    /// The identity of the value layer (`geo.py::Mat4()`): EXACT.
    /// [`Mat4::IDENT`] is the f64 identity of the realizer and the review.
    pub fn ident() -> Mat4 {
        let e: Vec<Exact> = (0..16)
            .map(|i| if i % 5 == 0 { Exact::one() } else { Exact::zero() })
            .collect();
        Mat4::exact(e, vec![])
    }

    /// An exact matrix: its entries, its chain, and their lowering.
    pub fn exact(e: Vec<Exact>, ops: Vec<Factor>) -> Mat4 {
        let mut m = [0.0f64; 16];
        for (i, v) in e.iter().enumerate() {
            m[i] = v.lower();
        }
        Mat4 { m, x: Some(Rc::new(XMat { e, ops })) }
    }

    /// The exact translation by `v` (every component exact).
    pub fn translate_x(v: [Exact; 3]) -> Mat4 {
        let (o, l) = (Exact::zero(), Exact::one());
        let [x, y, z] = v.clone();
        Mat4::exact(
            vec![
                l.clone(), o.clone(), o.clone(), x, //
                o.clone(), l.clone(), o.clone(), y, //
                o.clone(), o.clone(), l.clone(), z, //
                o.clone(), o.clone(), o, l,
            ],
            vec![Factor::Translate(v)],
        )
    }

    /// The exact scale by `v`.
    pub fn scale_x(v: [Exact; 3]) -> Mat4 {
        let (o, l) = (Exact::zero(), Exact::one());
        let [x, y, z] = v.clone();
        Mat4::exact(
            vec![
                x, o.clone(), o.clone(), o.clone(), //
                o.clone(), y, o.clone(), o.clone(), //
                o.clone(), o.clone(), z, o.clone(), //
                o.clone(), o.clone(), o, l,
            ],
            vec![Factor::Scale(v)],
        )
    }

    /// The exact rotation by `t` turns about a principal axis, or `None`
    /// above the degree ceiling.
    pub fn rot_x(axis: char, t: &BigRational) -> Option<Mat4> {
        let (c, s) = XN::cos_sin_turns(t)?;
        let (o, l) = (Exact::zero(), Exact::one());
        let ns = s.neg();
        let e = match axis {
            'x' => vec![
                l.clone(), o.clone(), o.clone(), o.clone(), //
                o.clone(), c.clone(), ns, o.clone(), //
                o.clone(), s, c, o.clone(), //
                o.clone(), o.clone(), o, l,
            ],
            'y' => vec![
                c.clone(), o.clone(), s, o.clone(), //
                o.clone(), l.clone(), o.clone(), o.clone(), //
                ns, o.clone(), c, o.clone(), //
                o.clone(), o.clone(), o, l,
            ],
            _ => vec![
                c.clone(), ns, o.clone(), o.clone(), //
                s, c, o.clone(), o.clone(), //
                o.clone(), o.clone(), l.clone(), o.clone(), //
                o.clone(), o.clone(), o, l,
            ],
        };
        Some(Mat4::exact(e, vec![Factor::Rot(axis, t.clone())]))
    }

    /// The exact rotation by `t` turns about an exact axis (normalized by
    /// its exact norm), or `None` when the norm or an entry leaves the scope.
    pub fn axis_angle_x(axis: [Exact; 3], t: &BigRational) -> Option<Mat4> {
        let (c, s) = XN::cos_sin_turns(t)?;
        let n2 = dot3(&axis, &axis)?;
        let n = if n2.is_zero() { Exact::one() } else { XN::sqrt_exact(&n2)? };
        let x = axis[0].div(&n).ok()?;
        let y = axis[1].div(&n).ok()?;
        let z = axis[2].div(&n).ok()?;
        let t1 = Exact::one().sub(&c).ok()?;
        let m = |a: &Exact, b: &Exact| a.mul(b).ok();
        let tt = |a: &Exact, b: &Exact| m(&t1, &m(a, b)?);
        let (o, l) = (Exact::zero(), Exact::one());
        let e = vec![
            tt(&x, &x)?.add(&c).ok()?,
            tt(&x, &y)?.sub(&m(&s, &z)?).ok()?,
            tt(&x, &z)?.add(&m(&s, &y)?).ok()?,
            o.clone(),
            tt(&x, &y)?.add(&m(&s, &z)?).ok()?,
            tt(&y, &y)?.add(&c).ok()?,
            tt(&y, &z)?.sub(&m(&s, &x)?).ok()?,
            o.clone(),
            tt(&x, &z)?.sub(&m(&s, &y)?).ok()?,
            tt(&y, &z)?.add(&m(&s, &x)?).ok()?,
            tt(&z, &z)?.add(&c).ok()?,
            o.clone(),
            o.clone(),
            o.clone(),
            o,
            l,
        ];
        Some(Mat4::exact(e, vec![Factor::AxisAngle(axis, t.clone())]))
    }

    /// The exact reflection `H = I - 2nn^T/(n.n)` for an exact nonzero `n`
    /// (`geo.py::Mat4.reflect`); its chain factor is `Mat`.
    pub fn reflect_x(n: [Exact; 3]) -> Option<Mat4> {
        let n2 = dot3(&n, &n)?;
        let mut e = Vec::with_capacity(16);
        let two = Exact::int(2);
        for i in 0..3 {
            for j in 0..3 {
                let base = if i == j { Exact::one() } else { Exact::zero() };
                let t = two.mul(&n[i]).ok()?.mul(&n[j]).ok()?.div(&n2).ok()?;
                e.push(base.sub(&t).ok()?);
            }
            e.push(Exact::zero());
        }
        e.extend([Exact::zero(), Exact::zero(), Exact::zero(), Exact::one()]);
        let ops = vec![Factor::Mat(e[..12].to_vec())];
        Some(Mat4::exact(e, ops))
    }

    /// `translate` of a value-layer vector: exact when every component is.
    pub fn translate_n(v: &[Num; 3]) -> Mat4 {
        if let (Some(a), Some(b), Some(c)) = (v[0].ex(), v[1].ex(), v[2].ex()) {
            return Mat4::translate_x([a.clone(), b.clone(), c.clone()]);
        }
        Mat4::translate([v[0].f(), v[1].f(), v[2].f()])
    }

    /// `scale` of a value-layer vector: exact when every component is.
    pub fn scale_n(v: &[Num; 3]) -> Mat4 {
        if let (Some(a), Some(b), Some(c)) = (v[0].ex(), v[1].ex(), v[2].ex()) {
            return Mat4::scale_x([a.clone(), b.clone(), c.clone()]);
        }
        Mat4::scale([v[0].f(), v[1].f(), v[2].f()])
    }

    /// `rot` of a value-layer angle in radians: exact when the angle is a
    /// rational turn (plan Part 2, change 2).
    pub fn rot_n(axis: char, a: &Num) -> Mat4 {
        if let Some(t) = a.ex().and_then(XN::turns_of) {
            if let Some(m) = Mat4::rot_x(axis, &t) {
                return m;
            }
        }
        Mat4::rot(axis, a.f())
    }

    /// `axis_angle` of a value-layer axis and angle.
    pub fn axis_angle_n(axis: &[Num; 3], a: &Num) -> Mat4 {
        if let (Some(t), Some(x), Some(y), Some(z)) =
            (a.ex().and_then(XN::turns_of), axis[0].ex(), axis[1].ex(), axis[2].ex())
        {
            if let Some(m) = Mat4::axis_angle_x([x.clone(), y.clone(), z.clone()], &t) {
                return m;
            }
        }
        Mat4::axis_angle([axis[0].f(), axis[1].f(), axis[2].f()], a.f())
    }

    /// The exact entries, when this matrix is exact.
    pub fn xe(&self) -> Option<&[Exact]> {
        self.x.as_ref().map(|x| x.e.as_slice())
    }

    /// The exact image of an exact point, when this matrix is exact.
    pub fn xform_point_x(&self, p: &[Exact; 3]) -> Option<[Exact; 3]> {
        let e = self.xe()?;
        let row = |r: usize| -> Option<Exact> {
            e[r * 4]
                .mul(&p[0])
                .ok()?
                .add(&e[r * 4 + 1].mul(&p[1]).ok()?)
                .ok()?
                .add(&e[r * 4 + 2].mul(&p[2]).ok()?)
                .ok()?
                .add(&e[r * 4 + 3])
                .ok()
        };
        Some([row(0)?, row(1)?, row(2)?])
    }
}

impl Mat4 {
    /// The identity matrix.
    pub const IDENT: Mat4 = Mat4::of([
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ]);

    /// A translation matrix.
    pub fn translate(v: Vec3) -> Mat4 {
        let [x, y, z] = v;
        Mat4::of([
                1.0, 0.0, 0.0, x, //
                0.0, 1.0, 0.0, y, //
                0.0, 0.0, 1.0, z, //
                0.0, 0.0, 0.0, 1.0,
            ])
    }

    /// A (possibly non-uniform) scale matrix.
    pub fn scale(v: Vec3) -> Mat4 {
        let [x, y, z] = v;
        Mat4::of([
                x, 0.0, 0.0, 0.0, //
                0.0, y, 0.0, 0.0, //
                0.0, 0.0, z, 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ])
    }

    /// A uniform scale.
    pub fn scale_uniform(s: f64) -> Mat4 {
        Mat4::scale([s, s, s])
    }

    /// Rotation about a principal axis (`'x'`, `'y'`, or `'z'`).
    pub fn rot(axis: char, a: f64) -> Mat4 {
        let (c, s) = (libm::cos(a), libm::sin(a));
        match axis {
            'x' => Mat4::of([
                    1.0, 0.0, 0.0, 0.0, //
                    0.0, c, -s, 0.0, //
                    0.0, s, c, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ]),
            'y' => Mat4::of([
                    c, 0.0, s, 0.0, //
                    0.0, 1.0, 0.0, 0.0, //
                    -s, 0.0, c, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ]),
            _ => Mat4::of([
                    c, -s, 0.0, 0.0, //
                    s, c, 0.0, 0.0, //
                    0.0, 0.0, 1.0, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ]),
        }
    }

    /// Rotation by angle `a` about an arbitrary (auto-normalized) axis.
    pub fn axis_angle(axis: Vec3, a: f64) -> Mat4 {
        let [mut x, mut y, mut z] = axis;
        let n = (x * x + y * y + z * z).sqrt();
        let n = if n == 0.0 { 1.0 } else { n };
        x /= n;
        y /= n;
        z /= n;
        let (c, s) = (libm::cos(a), libm::sin(a));
        let t = 1.0 - c;
        Mat4::of([
                t * x * x + c,
                t * x * y - s * z,
                t * x * z + s * y,
                0.0,
                t * x * y + s * z,
                t * y * y + c,
                t * y * z - s * x,
                0.0,
                t * x * z - s * y,
                t * y * z + s * x,
                t * z * z + c,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
            ])
    }

    /// Matrix product `self @ other` — a faithful port of the reference
    /// `Mat4.__matmul__` (`bpy/geo.py:132`), which accumulates each entry with a
    /// builtin `sum()`. CPython's `sum()` over floats is Neumaier-compensated
    /// (3.12+), so this goes through the crate's [`neumaier_sum`] kernel, NOT a
    /// naive `+=` loop: the two disagree on ~87% of `frame_mat(t) @ frame_inv(s)`
    /// seat products (measured over 20 000 random pairs), and the difference is
    /// wire-observable. This is the one matmul in the crate; the seat fold used
    /// to keep a private compensated twin because this one was naive.
    pub fn matmul(&self, o: &Mat4) -> Mat4 {
        if let (Some(xa), Some(xb)) = (&self.x, &o.x) {
            if let Some(m) = exact_product(xa, xb) {
                return m;
            }
        }
        let (a, b) = (&self.m, &o.m);
        let mut r = [0.0f64; 16];
        for i in 0..4 {
            for j in 0..4 {
                r[i * 4 + j] = neumaier_sum((0..4).map(|k| a[i * 4 + k] * b[k * 4 + j]));
            }
        }
        Mat4::of(r)
    }

    /// Determinant of the 3×3 linear part (sign flags a reflection). On an
    /// exact matrix it is the lowering of the exact determinant.
    pub fn linear_det(&self) -> f64 {
        if let Some(d) = self.xe().and_then(exact_det) {
            return d.lower();
        }
        let m = &self.m;
        m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
            + m[2] * (m[4] * m[9] - m[5] * m[8])
    }

    /// This matrix without its translation: what acts on a DIRECTION
    /// (`geo.py::Mat4.linear`). Exact on an exact matrix, and the chain stays:
    /// `linear(A·B) = linear(A)·linear(B)`, so it drops each `Translate` factor and the
    /// last column of each `Mat` factor.
    pub fn linear(&self) -> Mat4 {
        if let Some(x) = &self.x {
            let keep = |e: &[Exact]| -> Vec<Exact> {
                let cell = |(i, c): (usize, &Exact)| match i {
                    3 | 7 | 11 => Exact::zero(),
                    _ => c.clone(),
                };
                e.iter().enumerate().map(cell).collect()
            };
            let ops = x
                .ops
                .iter()
                .filter_map(|f| match f {
                    Factor::Translate(_) => None,
                    Factor::Mat(e) => Some(Factor::Mat(keep(e))),
                    f => Some(f.clone()),
                })
                .collect();
            return Mat4::exact(keep(&x.e), ops);
        }
        let mut m = self.m;
        (m[3], m[7], m[11]) = (0.0, 0.0, 0.0);
        Mat4::of(m)
    }

    /// Inverse of an orthogonal-linear rigid/reflection transform (`R⁻¹ = Rᵀ`).
    /// Not valid under non-uniform scale. Exact on an exact matrix.
    pub fn ortho_inverse(&self) -> Mat4 {
        if let Some(m) = self.xe().and_then(exact_ortho_inverse) {
            return m;
        }
        let m = &self.m;
        let (r0, r1, r2) = (m[0], m[4], m[8]);
        let (r3, r4, r5) = (m[1], m[5], m[9]);
        let (r6, r7, r8) = (m[2], m[6], m[10]);
        let (tx, ty, tz) = (m[3], m[7], m[11]);
        Mat4::of([
                r0,
                r1,
                r2,
                -(r0 * tx + r1 * ty + r2 * tz),
                r3,
                r4,
                r5,
                -(r3 * tx + r4 * ty + r5 * tz),
                r6,
                r7,
                r8,
                -(r6 * tx + r7 * ty + r8 * tz),
                0.0,
                0.0,
                0.0,
                1.0,
            ])
    }

    /// True affine inverse (adjugate of the 3×3 linear part + translation).
    /// Panics on a singular linear part (mirrors the reference `ValueError`).
    pub fn inverse(&self) -> Mat4 {
        if let Some(e) = self.xe() {
            assert!(self.linear_det().abs() >= 1e-15, "Mat4.inverse: singular linear part");
            if let Some(m) = exact_inverse(e) {
                return m;
            }
        }
        let m = &self.m;
        let (a, b, c) = (m[0], m[1], m[2]);
        let (d, e, f) = (m[4], m[5], m[6]);
        let (g, h, i) = (m[8], m[9], m[10]);
        let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        assert!(det.abs() >= 1e-15, "Mat4.inverse: singular linear part");
        let ia = (e * i - f * h) / det;
        let ib = (c * h - b * i) / det;
        let ic = (b * f - c * e) / det;
        let id_ = (f * g - d * i) / det;
        let ie = (a * i - c * g) / det;
        let if_ = (c * d - a * f) / det;
        let ig = (d * h - e * g) / det;
        let ih = (b * g - a * h) / det;
        let ii = (a * e - b * d) / det;
        let (tx, ty, tz) = (m[3], m[7], m[11]);
        Mat4::of([
                ia,
                ib,
                ic,
                -(ia * tx + ib * ty + ic * tz),
                id_,
                ie,
                if_,
                -(id_ * tx + ie * ty + if_ * tz),
                ig,
                ih,
                ii,
                -(ig * tx + ih * ty + ii * tz),
                0.0,
                0.0,
                0.0,
                1.0,
            ])
    }

    /// Transform a point (applies translation).
    pub fn xform_point(&self, p: Vec3) -> Vec3 {
        let m = &self.m;
        let [x, y, z] = p;
        [
            m[0] * x + m[1] * y + m[2] * z + m[3],
            m[4] * x + m[5] * y + m[6] * z + m[7],
            m[8] * x + m[9] * y + m[10] * z + m[11],
        ]
    }

    /// The four rows as `[[f64; 4]; 4]`.
    pub fn rows(&self) -> [[f64; 4]; 4] {
        let m = &self.m;
        [
            [m[0], m[1], m[2], m[3]],
            [m[4], m[5], m[6], m[7]],
            [m[8], m[9], m[10], m[11]],
            [m[12], m[13], m[14], m[15]],
        ]
    }
}

/// The direction transformation law (see `geo.Mat4.xform_dir`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum DirLaw {
    /// `v' = M·v` — a true direction (translation / slide axis / velocity).
    Vector,
    /// `v' = det(M)·M·v` — a rotation axis (hinge/spin, any cross product).
    Pseudovector,
    /// `v' = M⁻ᵀ·v` — a plane normal (a gradient).
    Covector,
}

impl Mat4 {
    /// Transform a direction by its transformation law. Results are not
    /// normalized (scale legitimately stretches directions).
    pub fn xform_dir(&self, v: Vec3, law: DirLaw) -> Vec3 {
        let m = &self.m;
        let [x, y, z] = v;
        if law == DirLaw::Covector {
            // the f64 determinant of the f64 entries, as `geo.py::xform_dir` divides: the
            // lowering of the exact one can differ in the last bit
            let det = {
                let d = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
                    + m[2] * (m[4] * m[9] - m[5] * m[8]);
                if d == 0.0 {
                    1.0
                } else {
                    d
                }
            };
            let c00 = m[5] * m[10] - m[6] * m[9];
            let c01 = m[6] * m[8] - m[4] * m[10];
            let c02 = m[4] * m[9] - m[5] * m[8];
            let c10 = m[2] * m[9] - m[1] * m[10];
            let c11 = m[0] * m[10] - m[2] * m[8];
            let c12 = m[1] * m[8] - m[0] * m[9];
            let c20 = m[1] * m[6] - m[2] * m[5];
            let c21 = m[2] * m[4] - m[0] * m[6];
            let c22 = m[0] * m[5] - m[1] * m[4];
            return [
                (c00 * x + c01 * y + c02 * z) / det,
                (c10 * x + c11 * y + c12 * z) / det,
                (c20 * x + c21 * y + c22 * z) / det,
            ];
        }
        let out = [
            m[0] * x + m[1] * y + m[2] * z,
            m[4] * x + m[5] * y + m[6] * z,
            m[8] * x + m[9] * y + m[10] * z,
        ];
        if law == DirLaw::Pseudovector && self.linear_det() < 0.0 {
            return [-out[0], -out[1], -out[2]];
        }
        out
    }
}

fn dot3(a: &[Exact; 3], b: &[Exact; 3]) -> Option<Exact> {
    a[0].mul(&b[0]).ok()?.add(&a[1].mul(&b[1]).ok()?).ok()?.add(&a[2].mul(&b[2]).ok()?).ok()
}

/// The exact product of two exact matrices, or `None` when an entry leaves
/// the scope (`geo.py::Mat4.__matmul__`).
fn exact_product(a: &XMat, b: &XMat) -> Option<Mat4> {
    let mut r = Vec::with_capacity(16);
    for i in 0..4 {
        for j in 0..4 {
            let mut acc = Exact::zero();
            for k in 0..4 {
                let (p, q) = (&a.e[i * 4 + k], &b.e[k * 4 + j]);
                if !p.is_zero() && !q.is_zero() {
                    acc = acc.add(&p.mul(q).ok()?).ok()?;
                }
            }
            r.push(acc);
        }
    }
    let mut ops = a.ops.clone();
    ops.extend(b.ops.iter().cloned());
    Some(Mat4::exact(r, ops))
}

/// The exact determinant of the linear part (`geo.py::Mat4.linear_det`).
impl Mat4 {
    /// [`Mat4::xform_dir`] of an exact direction on an exact matrix, or `None`
    /// when the matrix is inexact or a step leaves the scope (`geo.py`'s
    /// `xform_dir`, whose `det or 1.0` makes an exact zero determinant INEXACT
    /// for the covector law).
    pub fn xform_dir_x(&self, v: &[Exact; 3], law: DirLaw) -> Option<[Exact; 3]> {
        let m = self.xe()?;
        let [x, y, z] = v;
        let lin = |a: &Exact, b: &Exact, c: &Exact| -> Option<Exact> {
            a.mul(x).ok()?.add(&b.mul(y).ok()?).ok()?.add(&c.mul(z).ok()?).ok()
        };
        let cof = |a: usize, b: usize, c: usize, d: usize| -> Option<Exact> {
            m[a].mul(&m[b]).ok()?.sub(&m[c].mul(&m[d]).ok()?).ok()
        };
        if law == DirLaw::Covector {
            let det = exact_det(m)?;
            if det.is_zero() {
                return None;
            }
            let (c00, c01, c02) = (cof(5, 10, 6, 9)?, cof(6, 8, 4, 10)?, cof(4, 9, 5, 8)?);
            let (c10, c11, c12) = (cof(2, 9, 1, 10)?, cof(0, 10, 2, 8)?, cof(1, 8, 0, 9)?);
            let (c20, c21, c22) = (cof(1, 6, 2, 5)?, cof(2, 4, 0, 6)?, cof(0, 5, 1, 4)?);
            return Some([
                lin(&c00, &c01, &c02)?.div(&det).ok()?,
                lin(&c10, &c11, &c12)?.div(&det).ok()?,
                lin(&c20, &c21, &c22)?.div(&det).ok()?,
            ]);
        }
        let out = [lin(&m[0], &m[1], &m[2])?, lin(&m[4], &m[5], &m[6])?, lin(&m[8], &m[9], &m[10])?];
        if law == DirLaw::Pseudovector && exact_det(m)?.sign() < 0 {
            return Some([out[0].neg(), out[1].neg(), out[2].neg()]);
        }
        Some(out)
    }
}

fn exact_det(e: &[Exact]) -> Option<Exact> {
    let f = |a: usize, b: usize, c: usize, d: usize| -> Option<Exact> {
        e[a].mul(&e[b]).ok()?.sub(&e[c].mul(&e[d]).ok()?).ok()
    };
    e[0].mul(&f(5, 10, 6, 9)?)
        .ok()?
        .sub(&e[1].mul(&f(4, 10, 6, 8)?).ok()?)
        .ok()?
        .add(&e[2].mul(&f(4, 9, 5, 8)?).ok()?)
        .ok()
}

fn exact_ortho_inverse(m: &[Exact]) -> Option<Mat4> {
    let (r0, r1, r2) = (&m[0], &m[4], &m[8]);
    let (r3, r4, r5) = (&m[1], &m[5], &m[9]);
    let (r6, r7, r8) = (&m[2], &m[6], &m[10]);
    let (tx, ty, tz) = (&m[3], &m[7], &m[11]);
    let dot = |a: &Exact, b: &Exact, c: &Exact| -> Option<Exact> {
        Some(a.mul(tx).ok()?.add(&b.mul(ty).ok()?).ok()?.add(&c.mul(tz).ok()?).ok()?.neg())
    };
    let e = vec![
        r0.clone(), r1.clone(), r2.clone(), dot(r0, r1, r2)?, //
        r3.clone(), r4.clone(), r5.clone(), dot(r3, r4, r5)?, //
        r6.clone(), r7.clone(), r8.clone(), dot(r6, r7, r8)?, //
        Exact::zero(), Exact::zero(), Exact::zero(), Exact::one(),
    ];
    let ops = vec![Factor::Mat(e[..12].to_vec())];
    Some(Mat4::exact(e, ops))
}

fn exact_inverse(m: &[Exact]) -> Option<Mat4> {
    let (a, b, c) = (&m[0], &m[1], &m[2]);
    let (d, e, f) = (&m[4], &m[5], &m[6]);
    let (g, h, i) = (&m[8], &m[9], &m[10]);
    let mm = |x: &Exact, y: &Exact| x.mul(y).ok();
    let df = |p: &Exact, q: &Exact, r: &Exact, s: &Exact| -> Option<Exact> { mm(p, q)?.sub(&mm(r, s)?).ok() };
    let det = mm(a, &df(e, i, f, h)?)?
        .sub(&mm(b, &df(d, i, f, g)?)?)
        .ok()?
        .add(&mm(c, &df(d, h, e, g)?)?)
        .ok()?;
    if det.is_zero() {
        return None;
    }
    let q = |x: Exact| x.div(&det).ok();
    let ia = q(df(e, i, f, h)?)?;
    let ib = q(df(c, h, b, i)?)?;
    let ic = q(df(b, f, c, e)?)?;
    let id_ = q(df(f, g, d, i)?)?;
    let ie = q(df(a, i, c, g)?)?;
    let if_ = q(df(c, d, a, f)?)?;
    let ig = q(df(d, h, e, g)?)?;
    let ih = q(df(b, g, a, h)?)?;
    let ii = q(df(a, e, b, d)?)?;
    let (tx, ty, tz) = (&m[3], &m[7], &m[11]);
    let t = |p: &Exact, r: &Exact, s: &Exact| -> Option<Exact> {
        Some(mm(p, tx)?.add(&mm(r, ty)?).ok()?.add(&mm(s, tz)?).ok()?.neg())
    };
    let row0 = t(&ia, &ib, &ic)?;
    let row1 = t(&id_, &ie, &if_)?;
    let row2 = t(&ig, &ih, &ii)?;
    let out = vec![
        ia, ib, ic, row0, id_, ie, if_, row1, ig, ih, ii, row2, //
        Exact::zero(), Exact::zero(), Exact::zero(), Exact::one(),
    ];
    let ops = vec![Factor::Mat(out[..12].to_vec())];
    Some(Mat4::exact(out, ops))
}
