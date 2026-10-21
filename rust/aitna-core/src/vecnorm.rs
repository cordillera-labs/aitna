//! CPython 3.12 `vector_norm` (Modules/mathmodule.c) — the correctly-rounded
//! Euclidean norm backing `math.hypot` / `math.dist`. The chart arc-length tier
//! (Phase 2 Slice 5, `chart.py`'s `seglen`/`per`/`_closed_loop`) computes segment
//! lengths with `math.dist`, so a byte-exact port needs THIS algorithm — NOT
//! `f64::hypot` (fails ~0.6% of inputs) nor naive `sqrt(Σx²)` (fails ~19% of
//! 3-arg dists). See RESEARCH.md ("CPython vector_norm IS portable bit-exact").
//!
//! Load-bearing details a naive attempt gets wrong (all verified by the
//! `dist_matches_cpython_bit_exact` micro-test below, 51 mixed + pathological
//! inputs against hardcoded CPython bit patterns): the scale is a POWER OF TWO
//! from `frexp(max)` (lossless), not `max`; `dl_mul` is an fma error-free product;
//! there are TWO separate lossy `frac` accumulators; the result is `h / scale`;
//! and there is a final differential-correction Newton step.
//!
//! Naive `_len`/`_norm` (`sqrt` of a manual dot) is a DIFFERENT function and stays
//! in `chart.rs` — only the `seglen`/`per`/`_closed_loop` sites use this one.

#[derive(Clone, Copy)]
struct Dl {
    hi: f64,
    lo: f64,
}

#[inline]
fn dl_fast_sum(a: f64, b: f64) -> Dl {
    // Algorithm 1.1 — requires |a| >= |b| (csum starts 1.0, pr.hi <= 1.0).
    let x = a + b;
    let y = (a - x) + b;
    Dl { hi: x, lo: y }
}

#[inline]
fn dl_mul(x: f64, y: f64) -> Dl {
    // Algorithm 3.5 — error-free product via fma.
    let z = x * y;
    let zz = x.mul_add(y, -z);
    Dl { hi: z, lo: zz }
}

/// `frexp`: x = m · 2^e, m ∈ [0.5, 1).
fn frexp(x: f64) -> (f64, i32) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let b = x.to_bits();
    let biased = ((b >> 52) & 0x7ff) as i32;
    if biased == 0 {
        // subnormal: normalize by 2^53 then adjust.
        let (m, e) = frexp(x * 9007199254740992.0); // 2^53
        return (m, e - 53);
    }
    let e = biased - 1022;
    let m = f64::from_bits((b & !(0x7ffu64 << 52)) | (1022u64 << 52));
    (m, e)
}

/// `ldexp(1.0, k) = 2^k`, exact across the normal + subnormal range.
fn ldexp_one(k: i32) -> f64 {
    if k > 1023 {
        return f64::INFINITY;
    }
    if k < -1074 {
        return 0.0;
    }
    if k >= -1022 {
        f64::from_bits(((k + 1023) as u64) << 52)
    } else {
        f64::from_bits(1u64 << ((k + 1074) as u64))
    }
}

/// Correctly-rounded Euclidean norm of `vec` (a faithful port of CPython 3.12's
/// `vector_norm`; `vec` is mutated only on the subnormal-rescale path).
pub fn vector_norm(vec: &mut [f64]) -> f64 {
    let n = vec.len();
    let mut max = 0.0f64;
    let mut found_nan = false;
    for &v in vec.iter() {
        let a = v.abs();
        if a.is_nan() {
            found_nan = true;
        }
        if a > max {
            max = a;
        }
    }
    if max.is_infinite() {
        return max;
    }
    if found_nan {
        return f64::NAN;
    }
    if max == 0.0 || n <= 1 {
        return max;
    }

    let (_m, max_e) = frexp(max);
    if max_e < -1023 {
        // ldexp(1.0, -max_e) would overflow — convert subnormals to normals.
        for v in vec.iter_mut() {
            *v /= f64::MIN_POSITIVE;
        }
        return f64::MIN_POSITIVE * vector_norm(vec);
    }
    let scale = ldexp_one(-max_e);
    let (mut csum, mut frac1, mut frac2) = (1.0f64, 0.0f64, 0.0f64);
    for &v in vec.iter() {
        let x = v * scale; // lossless scaling
        let pr = dl_mul(x, x); // lossless squaring
        let sm = dl_fast_sum(csum, pr.hi);
        csum = sm.hi;
        frac1 += pr.lo;
        frac2 += sm.lo;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let pr = dl_mul(-h, h);
    let sm = dl_fast_sum(csum, pr.hi);
    csum = sm.hi;
    frac1 += pr.lo;
    frac2 += sm.lo;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h); // differential correction
    h / scale
}

/// `math.dist(a, b)` for 3-D points — `vector_norm(&mut [a₀−b₀, a₁−b₁, a₂−b₂])`.
#[inline]
pub fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    vector_norm(&mut [a[0] - b[0], a[1] - b[1], a[2] - b[2]])
}

/// `math.dist(a, b)` for 2-D points (the section-perimeter `per` sites).
#[inline]
pub fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    vector_norm(&mut [a[0] - b[0], a[1] - b[1]])
}

/// `math.hypot(x, y)` — `vector_norm(&mut [x, y])` (the `_meridian_pts` radius:
/// distance of a profile point from the Z axis).
#[inline]
pub fn hypot2(x: f64, y: f64) -> f64 {
    vector_norm(&mut [x, y])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GATE (run BEFORE building the sweep charts on it): `vector_norm` reproduces
    /// CPython 3.12 `math.dist`/`math.hypot` to 0 ULP over 51 mixed geometry-range +
    /// pathological inputs (subnormals, 1e±160, signed zeros, exact arc chords).
    /// Each row is `(diff-vector, CPython-result-bits)`; a single-ULP miss FAILS.
    #[test]
    fn dist_matches_cpython_bit_exact() {
        // (input components as bits, expected result bits) — CPython `struct.pack`.
        let cases: &[(&[f64], u64)] = &[
            (
                &[
                    f64::from_bits(0xc003e416ff0ded9d),
                    f64::from_bits(0x4021c0ba3b7df02a),
                    f64::from_bits(0x3fe9065e482c5c0c),
                ],
                0x4022809b92669cb7,
            ),
            (
                &[
                    f64::from_bits(0x3ffc5de9f6b93c45),
                    f64::from_bits(0xbff047f81c1e7697),
                    f64::from_bits(0xc002bc0c60f1cc94),
                ],
                0x4008de3b98a1694c,
            ),
            (
                &[
                    f64::from_bits(0x40008cb32192f168),
                    f64::from_bits(0xc002a931acc011ad),
                    f64::from_bits(0xbff34e4d19863eb1),
                ],
                0x400abebc652ecaaf,
            ),
            (
                &[
                    f64::from_bits(0x40206402fa635002),
                    f64::from_bits(0x40092ceb2f6b99dd),
                    f64::from_bits(0x405839004f3463e4),
                ],
                0x40585266e610785a,
            ),
            (
                &[
                    f64::from_bits(0x3fd75609e91d5c5e),
                    f64::from_bits(0x4002356164c87689),
                    f64::from_bits(0xbfe8bcc16132b6f9),
                ],
                0x400373376f387a41,
            ),
            (
                &[
                    f64::from_bits(0xbfebbf4348fc6391),
                    f64::from_bits(0xbff41fd1953b1f66),
                    f64::from_bits(0x3ff95c6d3887141d),
                ],
                0x40019c8483f55e4c,
            ),
            (
                &[
                    f64::from_bits(0xbffb97bf7651652c),
                    f64::from_bits(0x3fe006cc722516f4),
                    f64::from_bits(0xc004e62aafe6666a),
                ],
                0x40095c5704c51844,
            ),
            (
                &[
                    f64::from_bits(0xbff2349e27e17203),
                    f64::from_bits(0xbfd3809dd7520e64),
                    f64::from_bits(0x3fd7ff5905443c00),
                ],
                0x3ff3c766f834da7f,
            ),
            (
                &[
                    f64::from_bits(0xbff693c3af69358c),
                    f64::from_bits(0xbff15c4142e60a14),
                    f64::from_bits(0x3fe365fcfcd3ca99),
                ],
                0x3ffe16197ec58426,
            ),
            (
                &[
                    f64::from_bits(0xbfd02eb38b9d63a6),
                    f64::from_bits(0xc00b6eb7cc76c3ae),
                    f64::from_bits(0xbffd4ae9dac5318a),
                ],
                0x400f29ca7f6a8727,
            ),
            (
                &[
                    f64::from_bits(0x3febd48e1e50ef7d),
                    f64::from_bits(0x400cd37762a10c86),
                    f64::from_bits(0xbfe740df3cf556c6),
                ],
                0x400e37e02977e483,
            ),
            (
                &[
                    f64::from_bits(0x40072f2caa39d0e6),
                    f64::from_bits(0x3fdd85f97b976024),
                    f64::from_bits(0x3febc0a3e424eea3),
                ],
                0x40087add3d34479f,
            ),
            (
                &[
                    f64::from_bits(0x3fb3a34dd3d700f9),
                    f64::from_bits(0xbff500efdeef57c0),
                    f64::from_bits(0x4058e15fb3b731af),
                ],
                0x4058e1ee0735ef36,
            ),
            (
                &[
                    f64::from_bits(0x40074cd08226bd50),
                    f64::from_bits(0x40049b7be4b220aa),
                    f64::from_bits(0x4058d867425b85d7),
                ],
                0x4058dd44f6de56a0,
            ),
            (
                &[
                    f64::from_bits(0x3feb24017babdee4),
                    f64::from_bits(0x4056bb4be3a1198a),
                    f64::from_bits(0x3ffdffd9bf7466e7),
                ],
                0x4056bcc96083b4ef,
            ),
            (
                &[
                    f64::from_bits(0xbfffc6081bbec39c),
                    f64::from_bits(0x400f4c3b7d8f0440),
                    f64::from_bits(0xc003cf74401b483b),
                ],
                0x401426e109991ae5,
            ),
            (
                &[
                    f64::from_bits(0x3faceeb3c7967ed0),
                    f64::from_bits(0x40227fb2e5a75e5a),
                    f64::from_bits(0xbfd0e27a5036b4b0),
                ],
                0x402281b693b06e55,
            ),
            (
                &[
                    f64::from_bits(0x3fe6af6018407f54),
                    f64::from_bits(0xc05911ba12cc1d75),
                    f64::from_bits(0xc058d7c3a0303065),
                ],
                0x4061a5a0f300325f,
            ),
            (
                &[
                    f64::from_bits(0xbffa6a190f73f408),
                    f64::from_bits(0x3fed8c43fc087c74),
                    f64::from_bits(0xc02066dca83c3771),
                ],
                0x4020d51bd63b2fc7,
            ),
            (
                &[
                    f64::from_bits(0x3ff80a2ee1e1dc60),
                    f64::from_bits(0xc0593ca704a27c05),
                    f64::from_bits(0x3ff801d3e0d084e3),
                ],
                0x40593e14df0ac917,
            ),
            (
                &[
                    f64::from_bits(0xbfe5d04d4fe870ca),
                    f64::from_bits(0x40247c101bd5e8c9),
                ],
                0x402487aa21a4687a,
            ),
            (
                &[
                    f64::from_bits(0x3fe06423dd4a8a46),
                    f64::from_bits(0xbffe5512395dec66),
                ],
                0x3fff6b8559bcd72d,
            ),
            (
                &[
                    f64::from_bits(0xbfcd188e82a05314),
                    f64::from_bits(0xc05899fdc488ac12),
                ],
                0x40589a0211b26a22,
            ),
            (
                &[
                    f64::from_bits(0xc00d2a431f14a216),
                    f64::from_bits(0x3ff95560f11e10f5),
                ],
                0x400fcc07f20ef1de,
            ),
            (
                &[
                    f64::from_bits(0xc058ba895ddf10b5),
                    f64::from_bits(0x3ffad2bf0c76b6b8),
                ],
                0x4058bb721c95da4b,
            ),
            (
                &[
                    f64::from_bits(0x40027af7c25e7cda),
                    f64::from_bits(0xbfe51016d65c66e6),
                ],
                0x40033745341929c4,
            ),
            (
                &[
                    f64::from_bits(0x4023a6af4793948c),
                    f64::from_bits(0xbfa2eaaaa91d2b98),
                ],
                0x4023a6b86267f3b5,
            ),
            (
                &[
                    f64::from_bits(0x400b2afc826d07ec),
                    f64::from_bits(0xbfe598950f118b1e),
                ],
                0x400bb2fdd8b847d6,
            ),
            (
                &[
                    f64::from_bits(0x4058e3b315039198),
                    f64::from_bits(0x401b282f373f24bc),
                ],
                0x4058f27f75a9470a,
            ),
            (
                &[
                    f64::from_bits(0xbff47eee4810bc78),
                    f64::from_bits(0xbff432cd630ee6e8),
                ],
                0x3ffcc6a579d1243a,
            ),
            (
                &[
                    f64::from_bits(0x3fe65003a7bb6d72),
                    f64::from_bits(0xbfd3e1b0c6f66ab2),
                ],
                0x3fe86d44472230a9,
            ),
            (
                &[
                    f64::from_bits(0x3ff35a53a9a0dd4d),
                    f64::from_bits(0xbfecb4a1e29773bf),
                ],
                0x3ff81823e4168c20,
            ),
            (
                &[
                    f64::from_bits(0x3fbd4fa72955b61c),
                    f64::from_bits(0xbfe89d2612201d5d),
                ],
                0x3fe8e2937076cd57,
            ),
            (
                &[
                    f64::from_bits(0xbffa2835d5e012f7),
                    f64::from_bits(0xbfde35e30614cc0a),
                ],
                0x3ffb39c2638a3df3,
            ),
            (
                &[
                    f64::from_bits(0xbff1d636e968e716),
                    f64::from_bits(0xc02141de8903895f),
                ],
                0x402166968da1d67c,
            ),
            (
                &[
                    f64::from_bits(0x1eb67e9c127b6e74),
                    f64::from_bits(0x1eb67e9c127b6e74),
                    f64::from_bits(0x1eb67e9c127b6e74),
                ],
                0x1ec37b1a2d484744,
            ),
            (
                &[
                    f64::from_bits(0x6126c2d4256ffcc3),
                    f64::from_bits(0x6126c2d4256ffcc3),
                    f64::from_bits(0x6126c2d4256ffcc3),
                ],
                0x6133b62e8237894c,
            ),
            (
                &[
                    f64::from_bits(0x0000000000000000),
                    f64::from_bits(0x0000000000000000),
                    f64::from_bits(0x0000000000000000),
                ],
                0x0000000000000000,
            ),
            (
                &[
                    f64::from_bits(0x3ff0000000000000),
                    f64::from_bits(0x0000000000000000),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3ff0000000000000,
            ),
            (
                &[
                    f64::from_bits(0x8000000000000000),
                    f64::from_bits(0x0000000000000000),
                    f64::from_bits(0x0000000000000000),
                ],
                0x0000000000000000,
            ),
            (
                &[
                    f64::from_bits(0x00159283684dba77),
                    f64::from_bits(0x001cc359e067a349),
                    f64::from_bits(0x0000000000000000),
                ],
                0x0021fa182c40c60e,
            ),
            (
                &[
                    f64::from_bits(0x7feab36d48e1acf0),
                    f64::from_bits(0x0000000000000000),
                    f64::from_bits(0x0000000000000000),
                ],
                0x7feab36d48e1acf0,
            ),
            (
                &[
                    f64::from_bits(0x3fe3333333333333),
                    f64::from_bits(0x3fe999999999999a),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3ff0000000000000,
            ),
            (
                &[
                    f64::from_bits(0x4000000000000000),
                    f64::from_bits(0x4008000000000000),
                    f64::from_bits(0x4018000000000000),
                ],
                0x401c000000000000,
            ),
            (
                &[
                    f64::from_bits(0x01a56e1fc2f8f359),
                    f64::from_bits(0x7e37e43c8800759c),
                    f64::from_bits(0x3ff0000000000000),
                ],
                0x7e37e43c8800759c,
            ),
            (
                &[
                    f64::from_bits(0x3f618a29d563ba00),
                    f64::from_bits(0xbfb0be426d197a8b),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3fb0c08e3d596aed,
            ),
            (
                &[
                    f64::from_bits(0x3f7a45a19f19d580),
                    f64::from_bits(0xbfb0abe7b1c1cb15),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3fb0c08e3d596aed,
            ),
            (
                &[
                    f64::from_bits(0x3f85d4b0bd42fac0),
                    f64::from_bits(0xbfb0874659f80674),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3fb0c08e3d596aee,
            ),
            (
                &[
                    f64::from_bits(0x3f8e6ea22ba766c0),
                    f64::from_bits(0xbfb050868d78ce2c),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3fb0c08e3d596aed,
            ),
            (
                &[
                    f64::from_bits(0x3f93739ba1faad40),
                    f64::from_bits(0xbfb007e450d2d2e0),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3fb0c08e3d596af0,
            ),
            (
                &[
                    f64::from_bits(0x3f979a9360cb8ca0),
                    f64::from_bits(0xbfaf5b5e873770d8),
                    f64::from_bits(0x0000000000000000),
                ],
                0x3fb0c08e3d596aef,
            ),
        ];
        let mut misses = 0;
        for (i, (inp, want)) in cases.iter().enumerate() {
            let mut buf = inp.to_vec();
            let got = vector_norm(&mut buf).to_bits();
            if got != *want {
                misses += 1;
                eprintln!("case {i}: got {got:#018x} want {want:#018x}");
            }
        }
        assert_eq!(
            misses,
            0,
            "{misses}/{} vector_norm cases diverged from CPython",
            cases.len()
        );
    }
}
