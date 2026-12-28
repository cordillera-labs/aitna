//! `sinpi` and `cospi`: the sine and the cosine of an angle in HALF TURNS, so
//! `cospi(2t)` is the cosine of `t` turns. The `libm` crate has neither, so this
//! module and `aitna/fmath.py` hold ONE algorithm on top of the crate's `sin` and
//! `cos`. `aitna/golden/fmath_golden.json` pins every bit
//! (`tests/fmath_golden.rs`).
//!
//! Every other transcendental function is the crate's own: call `libm::sin` and
//! its siblings directly.
//!
//! The reduction to `|y| <= 1/4` is exact, so a quarter turn gives exactly `0` or
//! `±1` and an angle does not lose bits as the count of turns grows.

/// Pi in two parts: `PI_HI` holds the leading 25 bits, so `yh * PI_HI` is exact.
const PI_HI: f64 = f64::from_bits(0x400921fb50000000);
const PI_LO: f64 = f64::from_bits(0x3e6110b4611a6263);

/// `(quadrant, sin(pi y), cos(pi y), y)` for a finite `x`, where
/// `|x| = quadrant / 2 + y` modulo 2.
fn reduce(x: f64) -> (u32, f64, f64, f64) {
    let r = x.abs() % 2.0; // exact
    let k = (2.0 * r + 0.5).floor();
    let y = r - k * 0.5; // exact: |y| <= 1/4
    // pi y as h + l
    let yh = f64::from_bits(y.to_bits() & 0xffff_ffff_0000_0000);
    let yl = y - yh;
    let h0 = yh * PI_HI;
    let l0 = yh * PI_LO + yl * std::f64::consts::PI;
    let h = h0 + l0;
    let l = l0 - (h - h0);
    let (sh, ch) = (libm::sin(h), libm::cos(h));
    (k as u32 & 3, sh + l * ch, ch - l * sh, y)
}

/// `sin(pi x)`. `sinpi(±n) = ±0` for an integer `n`; NaN for an infinity.
pub fn sinpi(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let (q, s, c, y) = reduce(x);
    let v = match q {
        0 => s,
        1 => c,
        2 if y == 0.0 => 0.0,
        2 => -s,
        _ => -c,
    };
    if x.is_sign_negative() {
        -v
    } else {
        v
    }
}

/// `cos(pi x)`. `cospi(n + 1/2) = +0` for an integer `n`; NaN for an infinity.
pub fn cospi(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let (q, s, c, y) = reduce(x);
    match q {
        0 => c,
        1 | 3 if y == 0.0 => 0.0,
        1 => -s,
        2 => -c,
        _ => s,
    }
}
