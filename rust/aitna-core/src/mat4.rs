//! `Mat4` — a 4×4 row-major affine matrix, a faithful port of
//! `aitna/bpy/geo.py`'s `Mat4`. Row-major flat `[f64; 16]` (`m[i*4 + j]`),
//! identical operation order to the reference so poses match to floating
//! precision — including the compensated `sum()` the reference uses inside
//! `__matmul__`, reached here through `pathmath::neumaier_sum`. The rig/pose
//! math and (later) the IR placement transforms build on it.

use crate::pathmath::neumaier_sum;

/// A 3-vector.
pub type Vec3 = [f64; 3];

/// A 4×4 row-major affine matrix (`m[i*4 + j]` is row `i`, column `j`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mat4 {
    pub m: [f64; 16],
}

impl Default for Mat4 {
    fn default() -> Self {
        Mat4::IDENT
    }
}

impl Mat4 {
    /// The identity matrix.
    pub const IDENT: Mat4 = Mat4 {
        m: [
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            0.0, 0.0, 0.0, 1.0,
        ],
    };

    /// A translation matrix.
    pub fn translate(v: Vec3) -> Mat4 {
        let [x, y, z] = v;
        Mat4 {
            m: [
                1.0, 0.0, 0.0, x, //
                0.0, 1.0, 0.0, y, //
                0.0, 0.0, 1.0, z, //
                0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// A (possibly non-uniform) scale matrix.
    pub fn scale(v: Vec3) -> Mat4 {
        let [x, y, z] = v;
        Mat4 {
            m: [
                x, 0.0, 0.0, 0.0, //
                0.0, y, 0.0, 0.0, //
                0.0, 0.0, z, 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// A uniform scale.
    pub fn scale_uniform(s: f64) -> Mat4 {
        Mat4::scale([s, s, s])
    }

    /// Rotation about a principal axis (`'x'`, `'y'`, or `'z'`).
    pub fn rot(axis: char, a: f64) -> Mat4 {
        let (c, s) = (a.cos(), a.sin());
        match axis {
            'x' => Mat4 {
                m: [
                    1.0, 0.0, 0.0, 0.0, //
                    0.0, c, -s, 0.0, //
                    0.0, s, c, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ],
            },
            'y' => Mat4 {
                m: [
                    c, 0.0, s, 0.0, //
                    0.0, 1.0, 0.0, 0.0, //
                    -s, 0.0, c, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ],
            },
            _ => Mat4 {
                m: [
                    c, -s, 0.0, 0.0, //
                    s, c, 0.0, 0.0, //
                    0.0, 0.0, 1.0, 0.0, //
                    0.0, 0.0, 0.0, 1.0,
                ],
            },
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
        let (c, s) = (a.cos(), a.sin());
        let t = 1.0 - c;
        Mat4 {
            m: [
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
            ],
        }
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
        let (a, b) = (&self.m, &o.m);
        let mut r = [0.0f64; 16];
        for i in 0..4 {
            for j in 0..4 {
                r[i * 4 + j] = neumaier_sum((0..4).map(|k| a[i * 4 + k] * b[k * 4 + j]));
            }
        }
        Mat4 { m: r }
    }

    /// Determinant of the 3×3 linear part (sign flags a reflection).
    pub fn linear_det(&self) -> f64 {
        let m = &self.m;
        m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
            + m[2] * (m[4] * m[9] - m[5] * m[8])
    }

    /// Inverse of an orthogonal-linear rigid/reflection transform (`R⁻¹ = Rᵀ`).
    /// Not valid under non-uniform scale.
    pub fn ortho_inverse(&self) -> Mat4 {
        let m = &self.m;
        let (r0, r1, r2) = (m[0], m[4], m[8]);
        let (r3, r4, r5) = (m[1], m[5], m[9]);
        let (r6, r7, r8) = (m[2], m[6], m[10]);
        let (tx, ty, tz) = (m[3], m[7], m[11]);
        Mat4 {
            m: [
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
            ],
        }
    }

    /// True affine inverse (adjugate of the 3×3 linear part + translation).
    /// Panics on a singular linear part (mirrors the reference `ValueError`).
    pub fn inverse(&self) -> Mat4 {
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
        Mat4 {
            m: [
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
            ],
        }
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
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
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
            let det = {
                let d = self.linear_det();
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
