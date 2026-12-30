//! Exact coplanarity and the exact coincident region — the shared kernel of
//! `W-ZFIGHT`, ported from `aitna/coplanar.py`.
//!
//! Read `aitna/coplanar.py`'s module docstring first: it is the normative
//! description of BOTH kernels, and every function here is named after its
//! counterpart there. The short version:
//!
//! * a face's plane is the CANONICAL exact integer tuple `(A, B, C, D)` with
//!   `gcd = 1` and `(A, B, C)` a positive multiple of the winding normal, so
//!   two faces are coplanar AND co-facing exactly when their keys are equal
//!   (DECISIONS, "W-ZFIGHT coplanarity is an exact predicate; the rounded key
//!   is a filter" — grouping on the exact key is the limit of a filter that
//!   cannot hide a pair, so the rounded key survives only in the message);
//! * the coincident region is never BUILT and needs no polygon boolean: every
//!   question the rule asks is answered by the region's VERTICAL CROSS-SECTION
//!   at one abscissa, and taking each part's union of intervals FIRST is what
//!   erases its triangulation;
//! * the probes are the canonical vertical slab decomposition of that region —
//!   a function of the region alone, so both kernels probe the same points
//!   (DECISIONS, "W-ZFIGHT exposure reads the exact coincident region, not one
//!   probe per face").
//!
//! # Why this crate carries its own big integer
//!
//! The arithmetic must be EXACT over f64 inputs, and the plane of a face is an
//! integer cross product that runs past 128 bits on ordinary scene
//! coordinates. The same
//! reasoning DECISIONS records for SHA-256 ("The core carries its own SHA-256")
//! applies: a dependency would be carried into every wasm build for ~400 lines
//! of schoolbook integer arithmetic that has no other consumer here.
//! [`Int`] is sign + `u32` magnitude, which keeps every intermediate product
//! inside a `u64` and makes the division step a `u64 / u32`.

#![allow(clippy::needless_range_loop)]

use crate::mat4::Vec3;
use std::cmp::Ordering;
use std::collections::BTreeMap;

// ------------------------------------------------------------------ Int --

/// An arbitrary-precision signed integer: `u32` limbs, least significant
/// first, no trailing zero limb. Zero is `neg = false` with an empty magnitude.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Int {
    neg: bool,
    mag: Vec<u32>,
}

fn trim(mut v: Vec<u32>) -> Vec<u32> {
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    Ordering::Equal
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().max(b.len()) + 1);
    let mut carry = 0u64;
    for i in 0..a.len().max(b.len()) {
        let s = carry
            + *a.get(i).unwrap_or(&0) as u64
            + *b.get(i).unwrap_or(&0) as u64;
        out.push(s as u32);
        carry = s >> 32;
    }
    if carry != 0 {
        out.push(carry as u32);
    }
    trim(out)
}

/// `a - b`, where `a >= b`.
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for i in 0..a.len() {
        let mut d = a[i] as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        if d < 0 {
            d += 1i64 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(d as u32);
    }
    trim(out)
}

fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for i in 0..a.len() {
        let mut carry = 0u64;
        let ai = a[i] as u64;
        for j in 0..b.len() {
            let t = ai * b[j] as u64 + out[i + j] as u64 + carry;
            out[i + j] = t as u32;
            carry = t >> 32;
        }
        let mut k = i + b.len();
        while carry != 0 {
            let t = out[k] as u64 + carry;
            out[k] = t as u32;
            carry = t >> 32;
            k += 1;
        }
    }
    trim(out)
}

fn shl_mag(a: &[u32], bits: usize) -> Vec<u32> {
    if a.is_empty() {
        return Vec::new();
    }
    let limbs = bits / 32;
    let off = bits % 32;
    let mut out = vec![0u32; limbs];
    let mut carry = 0u32;
    for &w in a {
        if off == 0 {
            out.push(w);
        } else {
            out.push((w << off) | carry);
            carry = w >> (32 - off);
        }
    }
    if off != 0 && carry != 0 {
        out.push(carry);
    }
    trim(out)
}

fn shr_mag(a: &[u32], bits: usize) -> Vec<u32> {
    let limbs = bits / 32;
    if limbs >= a.len() {
        return Vec::new();
    }
    let off = bits % 32;
    let src = &a[limbs..];
    let mut out = Vec::with_capacity(src.len());
    for i in 0..src.len() {
        let mut w = src[i] >> off;
        if off != 0 && i + 1 < src.len() {
            w |= src[i + 1] << (32 - off);
        }
        out.push(w);
    }
    trim(out)
}

fn bit_len_mag(a: &[u32]) -> usize {
    match a.last() {
        None => 0,
        Some(&w) => (a.len() - 1) * 32 + (32 - w.leading_zeros() as usize),
    }
}

/// Schoolbook long division (Knuth D) on magnitudes: `(quotient, remainder)`.
fn divmod_mag(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    assert!(!b.is_empty(), "division by zero");
    if cmp_mag(a, b) == Ordering::Less {
        return (Vec::new(), a.to_vec());
    }
    if b.len() == 1 {
        let d = b[0] as u64;
        let mut q = vec![0u32; a.len()];
        let mut rem = 0u64;
        for i in (0..a.len()).rev() {
            let cur = (rem << 32) | a[i] as u64;
            q[i] = (cur / d) as u32;
            rem = cur % d;
        }
        return (trim(q), trim(vec![rem as u32]));
    }
    // Normalize so the divisor's top limb has its high bit set.
    let sh = b.last().unwrap().leading_zeros() as usize;
    let bn = shl_mag(b, sh);
    let mut an = shl_mag(a, sh);
    an.push(0);
    let n = bn.len();
    let m = an.len() - n - 1;
    let mut q = vec![0u32; m + 1];
    let btop = bn[n - 1] as u64;
    let bsec = bn[n - 2] as u64;
    for j in (0..=m).rev() {
        let num = ((an[j + n] as u64) << 32) | an[j + n - 1] as u64;
        let mut qh = num / btop;
        let mut rh = num % btop;
        if qh > u32::MAX as u64 {
            qh = u32::MAX as u64;
            rh = num - qh * btop;
        }
        while rh <= u32::MAX as u64 && qh * bsec > ((rh << 32) | an[j + n - 2] as u64) {
            qh -= 1;
            rh += btop;
        }
        // an[j..j+n+1] -= qh * bn
        let mut borrow = 0i64;
        let mut carry = 0u64;
        for i in 0..n {
            let p = qh * bn[i] as u64 + carry;
            carry = p >> 32;
            let mut d = an[j + i] as i64 - (p as u32) as i64 - borrow;
            if d < 0 {
                d += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            an[j + i] = d as u32;
        }
        let mut d = an[j + n] as i64 - carry as i64 - borrow;
        if d < 0 {
            d += 1i64 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        an[j + n] = d as u32;
        if borrow != 0 {
            // qh was one too large — add the divisor back.
            qh -= 1;
            let mut c = 0u64;
            for i in 0..n {
                let s = an[j + i] as u64 + bn[i] as u64 + c;
                an[j + i] = s as u32;
                c = s >> 32;
            }
            an[j + n] = (an[j + n] as u64).wrapping_add(c) as u32;
        }
        q[j] = qh as u32;
    }
    let rem = shr_mag(&trim(an[..n].to_vec()), sh);
    (trim(q), rem)
}

/// Binary (Stein) GCD — shifts and subtractions only. Euclid would call
/// `divmod_mag` at every step, and the gcd runs on EVERY reduced rational, so
/// the division is the one cost worth designing out.
fn gcd_mag(mut a: Vec<u32>, mut b: Vec<u32>) -> Vec<u32> {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    let tz = |v: &[u32]| -> usize {
        for (i, &w) in v.iter().enumerate() {
            if w != 0 {
                return i * 32 + w.trailing_zeros() as usize;
            }
        }
        0
    };
    let shift = tz(&a).min(tz(&b));
    a = shr_mag(&a, tz(&a));
    loop {
        b = shr_mag(&b, tz(&b));
        if cmp_mag(&a, &b) == Ordering::Greater {
            std::mem::swap(&mut a, &mut b);
        }
        b = sub_mag(&b, &a);
        if b.is_empty() {
            break;
        }
    }
    shl_mag(&a, shift)
}

impl Int {
    pub fn zero() -> Int {
        Int { neg: false, mag: Vec::new() }
    }
    pub fn one() -> Int {
        Int { neg: false, mag: vec![1] }
    }
    pub fn from_i64(v: i64) -> Int {
        let neg = v < 0;
        let u = v.unsigned_abs();
        Int { neg, mag: trim(vec![u as u32, (u >> 32) as u32]) }
    }
    pub fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }
    pub fn is_neg(&self) -> bool {
        self.neg
    }
    fn make(neg: bool, mag: Vec<u32>) -> Int {
        let mag = trim(mag);
        Int { neg: neg && !mag.is_empty(), mag }
    }
    pub fn neg(&self) -> Int {
        Int::make(!self.neg, self.mag.clone())
    }
    pub fn abs(&self) -> Int {
        Int::make(false, self.mag.clone())
    }
    pub fn add(&self, o: &Int) -> Int {
        if self.neg == o.neg {
            Int::make(self.neg, add_mag(&self.mag, &o.mag))
        } else {
            match cmp_mag(&self.mag, &o.mag) {
                Ordering::Equal => Int::zero(),
                Ordering::Greater => Int::make(self.neg, sub_mag(&self.mag, &o.mag)),
                Ordering::Less => Int::make(o.neg, sub_mag(&o.mag, &self.mag)),
            }
        }
    }
    pub fn sub(&self, o: &Int) -> Int {
        self.add(&o.neg())
    }
    pub fn mul(&self, o: &Int) -> Int {
        Int::make(self.neg != o.neg, mul_mag(&self.mag, &o.mag))
    }
    pub fn div_exact(&self, o: &Int) -> Int {
        Int::make(self.neg != o.neg, divmod_mag(&self.mag, &o.mag).0)
    }
    pub fn gcd(&self, o: &Int) -> Int {
        Int::make(false, gcd_mag(self.mag.clone(), o.mag.clone()))
    }
    pub fn shl(&self, bits: usize) -> Int {
        Int::make(self.neg, shl_mag(&self.mag, bits))
    }
    /// Magnitude shift — the sign is kept, so this truncates toward zero, which
    /// is what `-((-A) >> sh)` does in the reference.
    pub fn shr(&self, bits: usize) -> Int {
        Int::make(self.neg, shr_mag(&self.mag, bits))
    }
    pub fn bit_len(&self) -> usize {
        bit_len_mag(&self.mag)
    }
    pub fn trailing_zeros(&self) -> usize {
        for (i, &w) in self.mag.iter().enumerate() {
            if w != 0 {
                return i * 32 + w.trailing_zeros() as usize;
            }
        }
        0
    }
    /// Exact for a magnitude under 53 bits, which is the only place this runs.
    pub fn to_f64(&self) -> f64 {
        let mut v = 0f64;
        for &w in self.mag.iter().rev() {
            v = v * 4294967296.0 + w as f64;
        }
        if self.neg {
            -v
        } else {
            v
        }
    }
    pub fn sign(&self) -> i32 {
        if self.mag.is_empty() {
            0
        } else if self.neg {
            -1
        } else {
            1
        }
    }
}

impl std::fmt::Display for Int {
    /// Decimal, so a key can be compared against the reference's own integers.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.mag.is_empty() {
            return write!(f, "0");
        }
        let mut mag = self.mag.clone();
        let chunk = vec![1_000_000_000u32];
        let mut parts: Vec<u32> = Vec::new();
        while !mag.is_empty() {
            let (q, r) = divmod_mag(&mag, &chunk);
            parts.push(*r.first().unwrap_or(&0));
            mag = q;
        }
        if self.neg {
            write!(f, "-")?;
        }
        write!(f, "{}", parts.pop().unwrap())?;
        for p in parts.iter().rev() {
            write!(f, "{p:09}")?;
        }
        Ok(())
    }
}

impl Ord for Int {
    fn cmp(&self, o: &Int) -> Ordering {
        match (self.sign(), o.sign()) {
            (a, b) if a != b => a.cmp(&b),
            (-1, _) => cmp_mag(&o.mag, &self.mag),
            _ => cmp_mag(&self.mag, &o.mag),
        }
    }
}
impl PartialOrd for Int {
    fn partial_cmp(&self, o: &Int) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

// ------------------------------------------------------------------ Rat --

/// An exact rational, always reduced with a positive denominator.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rat {
    pub n: Int,
    pub d: Int,
}

impl Rat {
    pub fn zero() -> Rat {
        Rat { n: Int::zero(), d: Int::one() }
    }
    fn raw(n: Int, d: Int) -> Rat {
        let (n, d) = if d.is_neg() { (n.neg(), d.neg()) } else { (n, d) };
        if n.is_zero() {
            return Rat::zero();
        }
        let g = n.gcd(&d);
        if g == Int::one() {
            Rat { n, d }
        } else {
            Rat { n: n.div_exact(&g), d: d.div_exact(&g) }
        }
    }
    /// The EXACT value of an f64 — a float is a dyadic rational, so nothing is
    /// lost. Non-finite input is refused by the caller.
    pub fn from_f64(x: f64) -> Rat {
        let (n, k) = dyadic(x);
        if k == 0 {
            Rat { n, d: Int::one() }
        } else {
            Rat::raw(n, Int::one().shl(k as usize))
        }
    }
    pub fn add(&self, o: &Rat) -> Rat {
        Rat::raw(self.n.mul(&o.d).add(&o.n.mul(&self.d)), self.d.mul(&o.d))
    }
    pub fn sub(&self, o: &Rat) -> Rat {
        Rat::raw(self.n.mul(&o.d).sub(&o.n.mul(&self.d)), self.d.mul(&o.d))
    }
    pub fn mul(&self, o: &Rat) -> Rat {
        Rat::raw(self.n.mul(&o.n), self.d.mul(&o.d))
    }
    pub fn div(&self, o: &Rat) -> Rat {
        Rat::raw(self.n.mul(&o.d), self.d.mul(&o.n))
    }
    pub fn neg(&self) -> Rat {
        Rat { n: self.n.neg(), d: self.d.clone() }
    }
    pub fn sign(&self) -> i32 {
        self.n.sign()
    }
    pub fn is_zero(&self) -> bool {
        self.n.is_zero()
    }
    /// The nearest f64. The quotient is taken as an INTEGER of about 60 bits
    /// first, so no significant bit is thrown away before the division: scaling
    /// the two sides down independently (the obvious route) loses the low bits
    /// of the numerator and misses `0.1` by 14 ulp.
    pub fn to_f64(&self) -> f64 {
        if self.n.is_zero() {
            return 0.0;
        }
        let e = self.n.bit_len() as i64 - self.d.bit_len() as i64;
        let shift = 60 - e;
        let (num, den) = if shift >= 0 {
            (self.n.abs().shl(shift as usize), self.d.clone())
        } else {
            (self.n.abs(), self.d.shl((-shift) as usize))
        };
        let (qm, rm) = divmod_mag(&num.mag, &den.mag);
        let mut q = Int::make(false, qm);
        // A STICKY BIT. `q` carries ~60 bits and the f64 conversion rounds it to
        // 53, so a non-zero remainder that was thrown away can turn a value just
        // above a rounding tie into the tie itself and round it the wrong way.
        // Forcing the lowest bit — seven places below the rounding position —
        // records "there is more" without moving the value across any boundary.
        // The reference has no such trap: CPython's `int / int` is correctly
        // rounded.
        if !rm.is_empty() && q.mag.first().is_some_and(|w| w & 1 == 0) {
            q = q.add(&Int::one());
        }
        let v = libm::ldexp(q.to_f64(), -shift as i32);
        if self.n.is_neg() {
            -v
        } else {
            v
        }
    }
    pub fn half(&self) -> Rat {
        Rat::raw(self.n.clone(), self.d.shl(1))
    }
}

impl Ord for Rat {
    fn cmp(&self, o: &Rat) -> Ordering {
        self.n.mul(&o.d).cmp(&o.n.mul(&self.d))
    }
}
impl PartialOrd for Rat {
    fn partial_cmp(&self, o: &Rat) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

// ------------------------------------------------------------ the plane --

/// The canonical exact plane of a face: `(A, B, C, D)` with `gcd = 1` and
/// `(A, B, C)` a positive multiple of the winding normal.
pub type PlaneKey = [Int; 4];

/// [`aitna/coplanar.py::face_plane`] for a TRIANGLE. A triangle is planar by
/// construction, so the reference's `planar` flag is always true here; a
/// degenerate (zero-area or non-finite) triangle has no plane and returns
/// `None`, which is the drop this port already made.
pub fn face_plane(tri: &[Vec3; 3]) -> Option<PlaneKey> {
    for v in tri {
        for c in v {
            if !c.is_finite() {
                return None;
            }
        }
    }
    // SCALE TO INTEGERS FIRST. A float is a dyadic rational, so one common
    // denominator `K = 2^k` turns every coordinate of the face into an exact
    // integer and the whole predicate runs in integer arithmetic. A `Rat` per
    // coordinate is the obvious route and is ~7x slower — it reduces a gcd at
    // every step for nothing.
    let parts: Vec<Vec<(Int, u32)>> = tri
        .iter()
        .map(|v| v.iter().map(|&c| dyadic(c)).collect())
        .collect();
    let k = parts
        .iter()
        .flat_map(|r| r.iter().map(|(_, b)| *b))
        .max()
        .unwrap_or(0);
    let p: Vec<Vec<Int>> = parts
        .iter()
        .map(|r| r.iter().map(|(n, b)| n.shl((k - b) as usize)).collect())
        .collect();
    let e1: Vec<Int> = (0..3).map(|i| p[1][i].sub(&p[0][i])).collect();
    let e2: Vec<Int> = (0..3).map(|i| p[2][i].sub(&p[0][i])).collect();
    let a = e1[1].mul(&e2[2]).sub(&e1[2].mul(&e2[1]));
    let b = e1[2].mul(&e2[0]).sub(&e1[0].mul(&e2[2]));
    let c = e1[0].mul(&e2[1]).sub(&e1[1].mul(&e2[0]));
    if a.is_zero() && b.is_zero() && c.is_zero() {
        return None;
    }
    let d = a.mul(&p[0][0]).add(&b.mul(&p[0][1])).add(&c.mul(&p[0][2]));
    // UNDO THE SCALE: `(A·K, B·K, C·K, D)`, then divide out the common factor.
    // `K` is a positive power of two, so the facing sign survives.
    let mut ints = [
        a.shl(k as usize),
        b.shl(k as usize),
        c.shl(k as usize),
        d,
    ];
    // The shift by `k` puts ~50 trailing zero bits on three of the four, and
    // Euclid would grind them all back off. Strip the common power of two
    // first: the canonical form is unique, so the order does not change it.
    let t = ints
        .iter()
        .filter(|i| !i.is_zero())
        .map(|i| i.trailing_zeros())
        .min()
        .unwrap_or(0);
    if t > 0 {
        ints = [
            ints[0].shr(t),
            ints[1].shr(t),
            ints[2].shr(t),
            ints[3].shr(t),
        ];
    }
    let mut g = Int::zero();
    for i in &ints {
        g = g.gcd(i);
    }
    if !g.is_zero() && g != Int::one() {
        ints = [
            ints[0].div_exact(&g),
            ints[1].div_exact(&g),
            ints[2].div_exact(&g),
            ints[3].div_exact(&g),
        ];
    }
    Some(ints)
}

/// The EXACT value of a finite f64 as `(numerator, k)` meaning `numerator / 2ᵏ`.
fn dyadic(x: f64) -> (Int, u32) {
    if x == 0.0 {
        return (Int::zero(), 0);
    }
    let bits = x.to_bits();
    let neg = bits >> 63 == 1;
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let frac = bits & 0x000f_ffff_ffff_ffff;
    let (mant, e2) = if exp == 0 {
        (frac, -1074i64)
    } else {
        (frac | 0x0010_0000_0000_0000, exp - 1075)
    };
    let m = Int::make(neg, trim(vec![mant as u32, (mant >> 32) as u32]));
    if e2 >= 0 {
        (m.shl(e2 as usize), 0)
    } else {
        (m, (-e2) as u32)
    }
}

/// [`aitna/coplanar.py::plane_normal`] — the unit normal, shifted down to 53
/// bits BEFORE the float conversion so every kernel gets identical bits.
pub fn plane_normal(key: &PlaneKey) -> Vec3 {
    let m = key[0].bit_len().max(key[1].bit_len()).max(key[2].bit_len());
    let sh = m.saturating_sub(53);
    let x = key[0].shr(sh).to_f64();
    let y = key[1].shr(sh).to_f64();
    let z = key[2].shr(sh).to_f64();
    let ln = (x * x + y * y + z * z).sqrt();
    [x / ln, y / ln, z / ln]
}

/// `(axis, i, j, swap)` — see [`aitna/coplanar.py::plane_frame`].
pub fn plane_frame(key: &PlaneKey) -> (usize, usize, usize, bool) {
    let a = [key[0].abs(), key[1].abs(), key[2].abs()];
    let axis = if a[0] >= a[1] && a[0] >= a[2] {
        0
    } else if a[1] >= a[2] {
        1
    } else {
        2
    };
    let (i, j) = [(1, 2), (2, 0), (0, 1)][axis];
    (axis, i, j, key[axis].is_neg())
}

type P2 = (Rat, Rat);

fn project(frame: (usize, usize, usize, bool), p: Vec3) -> P2 {
    let (_axis, i, j, swap) = frame;
    let (u, v) = (Rat::from_f64(p[i]), Rat::from_f64(p[j]));
    if swap {
        (v, u)
    } else {
        (u, v)
    }
}

fn unproject(key: &PlaneKey, frame: (usize, usize, usize, bool), x: &Rat, y: &Rat) -> Vec3 {
    let (axis, i, j, swap) = frame;
    let (u, v) = if swap { (y, x) } else { (x, y) };
    let mut out = [Rat::zero(), Rat::zero(), Rat::zero()];
    out[i] = u.clone();
    out[j] = v.clone();
    let co = Rat { n: key[axis].clone(), d: Int::one() };
    let mut acc = Rat { n: key[3].clone(), d: Int::one() };
    for k in 0..3 {
        if k != axis {
            acc = acc.sub(&Rat { n: key[k].clone(), d: Int::one() }.mul(&out[k]));
        }
    }
    out[axis] = acc.div(&co);
    [out[0].to_f64(), out[1].to_f64(), out[2].to_f64()]
}

// -------------------------------------------------------- 2-D primitives --

fn cross3(o: &P2, a: &P2, b: &P2) -> Rat {
    a.0.sub(&o.0).mul(&b.1.sub(&o.1)).sub(&a.1.sub(&o.1).mul(&b.0.sub(&o.0)))
}

/// The abscissa of the PROPER crossing of segments `pq` and `rs`, or `None`.
/// A touching or collinear overlap contributes no new abscissa: its witness
/// point is already a triangle vertex.
fn seg_cross_x(p: &P2, q: &P2, r: &P2, s: &P2) -> Option<Rat> {
    let d1 = cross3(p, q, r).sign();
    let d2 = cross3(p, q, s).sign();
    if d1 == 0 || d2 == 0 || (d1 > 0) == (d2 > 0) {
        return None;
    }
    let a = cross3(r, s, p);
    let b = cross3(r, s, q);
    if a.is_zero() || b.is_zero() || (a.sign() > 0) == (b.sign() > 0) {
        return None;
    }
    let t = a.div(&a.sub(&b));
    Some(p.0.add(&q.0.sub(&p.0).mul(&t)))
}

/// A 2-D bounding box, exact for the reject and f64 for the broad phase.
#[derive(Clone)]
struct Box2 {
    x0: Rat,
    x1: Rat,
    y0: Rat,
    y1: Rat,
    f: [f64; 4],
}

fn bbox(pts: &[P2]) -> Box2 {
    let mut x0 = pts[0].0.clone();
    let mut x1 = x0.clone();
    let mut y0 = pts[0].1.clone();
    let mut y1 = y0.clone();
    for p in pts.iter().skip(1) {
        if p.0 < x0 {
            x0 = p.0.clone();
        }
        if p.0 > x1 {
            x1 = p.0.clone();
        }
        if p.1 < y0 {
            y0 = p.1.clone();
        }
        if p.1 > y1 {
            y1 = p.1.clone();
        }
    }
    let f = [x0.to_f64(), x1.to_f64(), y0.to_f64(), y1.to_f64()];
    Box2 { x0, x1, y0, y1, f }
}

fn box_hit(a: &Box2, b: &Box2) -> bool {
    !(a.x0 > b.x1 || b.x0 > a.x1 || a.y0 > b.y1 || b.y0 > a.y1)
}

/// A uniform broad phase over f64 boxes. A pure FILTER — it changes which pairs
/// are tested, never which pass, so the reference's own grid need not match it.
struct Grid {
    n: usize,
    x0: f64,
    y0: f64,
    sx: f64,
    sy: f64,
    cells: Vec<Vec<usize>>,
}

impl Grid {
    fn build(boxes: &[[f64; 4]]) -> Grid {
        let n = ((boxes.len() as f64).sqrt() as usize + 1).clamp(1, 64);
        let mut x0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y0 = f64::INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for b in boxes {
            x0 = x0.min(b[0]);
            x1 = x1.max(b[1]);
            y0 = y0.min(b[2]);
            y1 = y1.max(b[3]);
        }
        if !x0.is_finite() {
            x0 = 0.0;
            x1 = 0.0;
            y0 = 0.0;
            y1 = 0.0;
        }
        let sx = if x1 > x0 { (x1 - x0) / n as f64 } else { 1.0 };
        let sy = if y1 > y0 { (y1 - y0) / n as f64 } else { 1.0 };
        let mut g = Grid { n, x0, y0, sx, sy, cells: vec![Vec::new(); n * n] };
        for (i, b) in boxes.iter().enumerate() {
            for c in g.cells_of(*b, 0) {
                g.cells[c].push(i);
            }
        }
        g
    }
    fn cells_of(&self, f: [f64; 4], pad: usize) -> Vec<usize> {
        let idx = |v: f64, o: f64, s: f64, n: usize| -> usize {
            let k = ((v - o) / s).floor();
            if !k.is_finite() || k < 0.0 {
                0
            } else if k as usize >= n {
                n - 1
            } else {
                k as usize
            }
        };
        let cx0 = idx(f[0], self.x0, self.sx, self.n).saturating_sub(pad);
        let cx1 = (idx(f[1], self.x0, self.sx, self.n) + pad).min(self.n - 1);
        let cy0 = idx(f[2], self.y0, self.sy, self.n).saturating_sub(pad);
        let cy1 = (idx(f[3], self.y0, self.sy, self.n) + pad).min(self.n - 1);
        let mut out = Vec::new();
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                out.push(cx * self.n + cy);
            }
        }
        out
    }
    /// The candidates near `f`. The cell range is PADDED by one: the cell index
    /// runs through `f64`, and a query whose exact coordinate sits on a cell
    /// boundary could otherwise round to the wrong side and miss a candidate.
    /// Widening a filter can never change a verdict.
    fn near(&self, f: [f64; 4]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for c in self.cells_of(f, 1) {
            out.extend_from_slice(&self.cells[c]);
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

// ---------------------------------------------------- vertical sections --

type Span = (Rat, Rat);
/// One 2-D segment, held by its two endpoints.
type Edge = (P2, P2);

/// [`aitna/coplanar.py::_tri_span`] — the interval a triangle cuts on the
/// vertical line at abscissa `x`, or `None` when the line misses it. A line
/// through ONE vertex gives a DEGENERATE interval, which is kept: the
/// breakpoint test counts intervals, and a component that begins at `x` must be
/// visible there.
///
/// `tf` is the triangle's own coordinates as floats, which are EXACT (the
/// projection copies a float coordinate), and `xf` is a two-ulp bracket around
/// `x`. A vertex outside the bracket therefore has its side of the line decided
/// in floating point, with a proof; only a vertex inside the bracket costs a
/// rational comparison.
fn tri_span(tri: &[P2; 3], tf: &[[f64; 2]; 3], x: &Rat, xf: (f64, f64)) -> Option<Span> {
    let mut sg = [0i32; 3];
    for i in 0..3 {
        sg[i] = if tf[i][0] < xf.0 {
            -1
        } else if tf[i][0] > xf.1 {
            1
        } else {
            match tri[i].0.cmp(x) {
                Ordering::Less => -1,
                Ordering::Greater => 1,
                Ordering::Equal => 0,
            }
        };
    }
    if sg.iter().all(|&s| s > 0) || sg.iter().all(|&s| s < 0) {
        return None;
    }
    let mut ys: Vec<Rat> = Vec::new();
    for i in 0..3 {
        let k = (i + 1) % 3;
        if sg[i] == 0 {
            ys.push(tri[i].1.clone());
        } else if sg[k] != 0 && (sg[i] > 0) != (sg[k] > 0) {
            let p = &tri[i];
            let q = &tri[k];
            let dp = p.0.sub(x);
            let t = dp.div(&dp.sub(&q.0.sub(x)));
            ys.push(p.1.add(&q.1.sub(&p.1).mul(&t)));
        }
    }
    if ys.is_empty() {
        return None;
    }
    let lo = ys.iter().min().unwrap().clone();
    let hi = ys.iter().max().unwrap().clone();
    Some((lo, hi))
}

/// Maximal intervals of a list of closed intervals. Two that TOUCH merge: the
/// region is a closed set, so `[0,1] ∪ [1,2]` is `[0,2]`.
fn union_spans(mut spans: Vec<Span>) -> Vec<Span> {
    if spans.is_empty() {
        return spans;
    }
    spans.sort();
    let mut out: Vec<Span> = vec![spans[0].clone()];
    for (lo, hi) in spans.into_iter().skip(1) {
        let last = out.last_mut().unwrap();
        if lo <= last.1 {
            if hi > last.1 {
                last.1 = hi;
            }
        } else {
            out.push((lo, hi));
        }
    }
    out
}

/// The intersection of two maximal-interval lists, both sorted.
fn meet_spans(a: &[Span], b: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    let (mut i, mut k) = (0usize, 0usize);
    while i < a.len() && k < b.len() {
        let lo = if a[i].0 > b[k].0 { a[i].0.clone() } else { b[k].0.clone() };
        let hi = if a[i].1 < b[k].1 { a[i].1.clone() } else { b[k].1.clone() };
        if lo <= hi {
            out.push((lo, hi));
        }
        if a[i].1 < b[k].1 {
            i += 1;
        } else {
            k += 1;
        }
    }
    out
}

/// [`aitna/coplanar.py::_section`] — the vertical cross-section of the
/// coincident REGION at abscissa `x`. Taking the UNION per part first is what
/// makes it triangulation-invariant: an interior edge of either mesh vanishes
/// into its own part's union.
///
/// `xf` is a two-ulp bracket around `x`. A triangle's own x-range is an EXACT
/// float (the projection copies a float coordinate), so a triangle whose range
/// clears the bracket is rejected without any rational arithmetic. The bracket
/// makes that a proof, not an approximation.
#[allow(clippy::too_many_arguments)]
fn section(
    ta: &[[P2; 3]],
    tb: &[[P2; 3]],
    fa: &[[[f64; 2]; 3]],
    fb: &[[[f64; 2]; 3]],
    ba: &[Box2],
    bb: &[Box2],
    x: &Rat,
    xf: (f64, f64),
) -> Vec<Span> {
    let gather = |ts: &[[P2; 3]], fs: &[[[f64; 2]; 3]], bs: &[Box2]| -> Vec<Span> {
        let mut out = Vec::new();
        for ((t, tf), b) in ts.iter().zip(fs).zip(bs) {
            if b.f[1] < xf.0 || b.f[0] > xf.1 {
                continue; // proven off the line
            }
            if let Some(s) = tri_span(t, tf, x, xf) {
                out.push(s);
            }
        }
        out
    };
    let sa = gather(ta, fa, ba);
    if sa.is_empty() {
        return Vec::new();
    }
    let sb = gather(tb, fb, bb);
    if sb.is_empty() {
        return Vec::new();
    }
    meet_spans(&union_spans(sa), &union_spans(sb))
}

/// A two-ulp float bracket `(lo, hi)` with `lo <= x <= hi`.
fn bracket(x: &Rat) -> (f64, f64) {
    let f = x.to_f64();
    let down = |v: f64| libm::nextafter(libm::nextafter(v, f64::NEG_INFINITY), f64::NEG_INFINITY);
    let up = |v: f64| libm::nextafter(libm::nextafter(v, f64::INFINITY), f64::INFINITY);
    (down(f), up(f))
}

/// [`aitna/coplanar.py::_boundary_edges`] — the triangle edges that may lie on
/// the PART's boundary in this plane.
///
/// An edge shared by exactly two triangles that sit on OPPOSITE sides of it is
/// interior to their union, so no corner of the region can be on it. Every
/// other edge is kept, which covers a doubled face (four incident triangles)
/// and any self-overlap. Dropping a proven-interior edge only shrinks the
/// CANDIDATE set, never the region's own vertices — and it is what keeps the
/// candidate pass near-linear instead of quadratic in the triangle count.
fn boundary_edges(tris: &[[P2; 3]]) -> Vec<Edge> {
    // (edge, the triangle's opposite vertex) per incidence.
    let mut inc: BTreeMap<Edge, Vec<(Edge, P2)>> = BTreeMap::new();
    for t in tris {
        for i in 0..3 {
            let p = t[i].clone();
            let q = t[(i + 1) % 3].clone();
            let r = t[(i + 2) % 3].clone();
            let key = if p < q { (p.clone(), q.clone()) } else { (q.clone(), p.clone()) };
            inc.entry(key).or_default().push(((p, q), r));
        }
    }
    let mut out = Vec::new();
    for (key, rows) in inc {
        if rows.len() == 2 {
            let s0 = cross3(&rows[0].0 .0, &rows[0].0 .1, &rows[0].1).sign();
            let s1 = cross3(&rows[0].0 .0, &rows[0].0 .1, &rows[1].1).sign();
            if s0 != 0 && s1 != 0 && (s0 > 0) != (s1 > 0) {
                continue; // interior to the part's union
            }
        }
        out.push(key);
    }
    out
}

/// [`aitna/coplanar.py::_is_breakpoint`] — does the region have a VERTEX at
/// abscissa `x`? Over a gap with no region vertex in it the region is a stack
/// of trapezoids, so every interval end is a LINEAR function of the abscissa;
/// `x` is a vertex exactly when the count changes or an end leaves that line.
/// A candidate abscissa that came from an interior edge of either kernel's
/// triangulation passes the linear test and is dropped, which is the whole
/// canonicality argument.
///
/// With both neighbours empty, `x` is a breakpoint exactly when `sx` is NOT
/// empty: the closed meet has a lower-dimensional piece at `x` (a vertical
/// shared edge, or a touching point). The piece has no area, but a slab whose
/// mid-abscissa is `x` would read its interval as a trapezoid. Marking `x`
/// splits only an EMPTY slab, so no probe and no area of a real region moves.
fn is_breakpoint(
    sx: &[Span],
    left: &[Span],
    right: &[Span],
    x: &Rat,
    lm: Option<&Rat>,
    rm: Option<&Rat>,
) -> bool {
    if left.is_empty() && right.is_empty() {
        return !sx.is_empty(); // a zero-area piece of the meet at x
    }
    if left.len() != right.len() || sx.len() != left.len() {
        return true;
    }
    let (Some(lm), Some(rm)) = (lm, rm) else { return true };
    let w = x.sub(lm).div(&rm.sub(lm));
    for k in 0..left.len() {
        for e in 0..2 {
            let (l, r, s) = if e == 0 {
                (&left[k].0, &right[k].0, &sx[k].0)
            } else {
                (&left[k].1, &right[k].1, &sx[k].1)
            };
            if s != &l.add(&r.sub(l).mul(&w)) {
                return true;
            }
        }
    }
    false
}

// ------------------------------------------------------------ the region --

/// The side of the line `ab` that `c` is on: 1, -1, or 0 on the line. Exact: the f64
/// answer counts only where it clears its own rounding bound.
fn side(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> i32 {
    let (l, r) = ((b[0] - a[0]) * (c[1] - a[1]), (b[1] - a[1]) * (c[0] - a[0]));
    let d = l - r;
    if d.abs() > 4e-16 * (l.abs() + r.abs()) {
        return if d > 0.0 { 1 } else { -1 };
    }
    let e = |p: [f64; 2]| (Rat::from_f64(p[0]), Rat::from_f64(p[1]));
    cross3(&e(a), &e(b), &e(c)).sign()
}

/// How two triangles meet, by their edge lines: 0 apart, 1 they touch but share no area,
/// 2 they share area. A zero-area triangle is apart from all.
fn meet(s: &[[f64; 2]; 3], t: &[[f64; 2]; 3]) -> i32 {
    let mut out = 2;
    for (p, q) in [(s, t), (t, s)] {
        let turn = side(p[0], p[1], p[2]);
        if turn == 0 {
            return 0;
        }
        for i in 0..3 {
            // the vertex of `q` that is farthest to the inside of this edge
            let most = q.iter().map(|&v| turn * side(p[i], p[(i + 1) % 3], v)).max();
            out = out.min(most.unwrap_or(0) + 1);
        }
        if out == 0 {
            return 0;
        }
    }
    out
}

/// [`aitna/coplanar.py::_touching`] — which triangles of each part touch the other part,
/// or `None` when no two triangles share area, so there is no region.
///
/// THIS CHANGES NO RESULT. A triangle that touches nothing of the other part adds nothing
/// to the closed meet, and the probes and the area are functions of that meet alone. It
/// is a matter of time: two veneers that only meet along an edge are the usual case, and
/// the exact sections below read each whole face at each vertex of both.
fn touching(a: &[[[f64; 2]; 3]], b: &[[[f64; 2]; 3]]) -> Option<(Vec<bool>, Vec<bool>)> {
    let span = |t: &[[f64; 2]; 3]| -> [f64; 4] {
        let of = |k: usize, f: fn(f64, f64) -> f64| f(f(t[0][k], t[1][k]), t[2][k]);
        [of(0, f64::min), of(0, f64::max), of(1, f64::min), of(1, f64::max)]
    };
    let boxes: Vec<[f64; 4]> = b.iter().map(span).collect();
    let grid = Grid::build(&boxes);
    let (mut ka, mut kb) = (vec![false; a.len()], vec![false; b.len()]);
    let mut area = false;
    for (i, t) in a.iter().enumerate() {
        let f = span(t);
        for k in grid.near(f) {
            let g = boxes[k];
            if f[0] > g[1] || g[0] > f[1] || f[2] > g[3] || g[2] > f[3] {
                continue;
            }
            let m = meet(t, &b[k]);
            if m > 0 {
                (ka[i], kb[k]) = (true, true);
                area |= m == 2;
            }
        }
    }
    area.then_some((ka, kb))
}

/// The exposure probe cap — see [`aitna/coplanar.py::PROBE_CAP`]. Normative,
/// and applied to the SAME canonical sequence on both sides.
pub const PROBE_CAP: usize = 4096;

/// [`aitna/coplanar.py::coincident_region`] — the exact coincident region of
/// two parts in one plane. `None` when the two regions do not overlap in area, or
/// when no piece of the overlap is wider than ONE f32 STEP at the largest coordinate
/// of the two parts in this plane. A mesh file holds f32 positions, so such an overlap
/// is the rounding of two edges that meet, and no render shows it.
/// Otherwise the canonical probe points (world space, canonical order,
/// truncated to [`PROBE_CAP`]) and the region's world area.
pub fn coincident_region(
    key: &PlaneKey,
    tris_a: &[[Vec3; 3]],
    tris_b: &[[Vec3; 3]],
) -> Option<(Vec<Vec3>, f64)> {
    let frame = plane_frame(key);
    let flat = |ts: &[[Vec3; 3]]| -> Vec<[[f64; 2]; 3]> {
        ts.iter().map(|t| t.map(|v| [v[frame.1], v[frame.2]])).collect()
    };
    let (ka, kb) = touching(&flat(tris_a), &flat(tris_b))?;
    let proj = |ts: &[[Vec3; 3]], keep: &[bool]| -> Vec<[P2; 3]> {
        ts.iter()
            .zip(keep)
            .filter_map(|(t, k)| k.then_some(t))
            .map(|t| [project(frame, t[0]), project(frame, t[1]), project(frame, t[2])])
            .filter(|t: &[P2; 3]| !cross3(&t[0], &t[1], &t[2]).is_zero())
            .collect()
    };
    let pa = proj(tris_a, &ka);
    let pb = proj(tris_b, &kb);
    if pa.is_empty() || pb.is_empty() {
        return None;
    }
    let ba: Vec<Box2> = pa.iter().map(|t| bbox(t)).collect();
    let bb: Vec<Box2> = pb.iter().map(|t| bbox(t)).collect();
    let fl = |ts: &[[P2; 3]]| -> Vec<[[f64; 2]; 3]> {
        ts.iter()
            .map(|t| {
                [
                    [t[0].0.to_f64(), t[0].1.to_f64()],
                    [t[1].0.to_f64(), t[1].1.to_f64()],
                    [t[2].0.to_f64(), t[2].1.to_f64()],
                ]
            })
            .collect()
    };
    let fa = fl(&pa);
    let fb = fl(&pb);
    let hull = |bs: &[Box2]| -> Box2 {
        let mut h = bs[0].clone();
        for b in bs.iter().skip(1) {
            if b.x0 < h.x0 {
                h.x0 = b.x0.clone();
            }
            if b.x1 > h.x1 {
                h.x1 = b.x1.clone();
            }
            if b.y0 < h.y0 {
                h.y0 = b.y0.clone();
            }
            if b.y1 > h.y1 {
                h.y1 = b.y1.clone();
            }
        }
        // `f` is a cache of the exact bounds; keep it in step so a later reader
        // cannot pick up a stale float box.
        h.f = [h.x0.to_f64(), h.x1.to_f64(), h.y0.to_f64(), h.y1.to_f64()];
        h
    };
    if !box_hit(&hull(&ba), &hull(&bb)) {
        return None;
    }

    // CANDIDATE ABSCISSAE. Every corner of the region is a corner of part A's
    // boundary, a corner of part B's, or a crossing of the two — so every
    // region-vertex abscissa is the `x` of a triangle vertex or of a proper
    // crossing between a boundary edge of A and one of B. That is a SUPERSET;
    // `is_breakpoint` cuts it down to the region's own vertices.
    let mut xs: Vec<Rat> = Vec::new();
    for t in pa.iter().chain(pb.iter()) {
        for p in t {
            xs.push(p.0.clone());
        }
    }
    let ea = boundary_edges(&pa);
    let eb = boundary_edges(&pb);
    let ebox: Vec<Box2> = eb
        .iter()
        .map(|(a, b)| bbox(&[a.clone(), b.clone()]))
        .collect();
    let grid = Grid::build(&ebox.iter().map(|b| b.f).collect::<Vec<_>>());
    for (p, q) in &ea {
        let box_a = bbox(&[p.clone(), q.clone()]);
        for k in grid.near(box_a.f) {
            if !box_hit(&box_a, &ebox[k]) {
                continue;
            }
            if let Some(cx) = seg_cross_x(p, q, &eb[k].0, &eb[k].1) {
                xs.push(cx);
            }
        }
    }
    xs.sort();
    xs.dedup();
    if xs.len() < 2 {
        return None;
    }

    let mids: Vec<Rat> = (0..xs.len() - 1).map(|i| xs[i].add(&xs[i + 1]).half()).collect();
    let secs: Vec<Vec<Span>> = mids
        .iter()
        .map(|m| section(&pa, &pb, &fa, &fb, &ba, &bb, m, bracket(m)))
        .collect();
    let empty: Vec<Span> = Vec::new();
    let mut breaks: Vec<Rat> = Vec::new();
    for (i, x) in xs.iter().enumerate() {
        let left = if i > 0 { &secs[i - 1] } else { &empty };
        let right = if i < secs.len() { &secs[i] } else { &empty };
        let lm = if i > 0 { Some(&mids[i - 1]) } else { None };
        let rm = if i < mids.len() { Some(&mids[i]) } else { None };
        let sx = section(&pa, &pb, &fa, &fb, &ba, &bb, x, bracket(x));
        if is_breakpoint(&sx, left, right, x, lm, rm) {
            breaks.push(x.clone());
        }
    }
    if breaks.len() < 2 {
        return None;
    }

    let mut area = Rat::zero();
    let mut probes: Vec<Vec3> = Vec::new();
    let mut width = 0.0f64;
    for i in 0..breaks.len() - 1 {
        let x0 = &breaks[i];
        let x1 = &breaks[i + 1];
        let xm = x0.add(x1).half();
        let dx = x1.sub(x0);
        for (lo, hi) in section(&pa, &pb, &fa, &fb, &ba, &bb, &xm, bracket(&xm)) {
            if hi <= lo {
                continue;
            }
            area = area.add(&dx.mul(&hi.sub(&lo)));
            width = width.max(dx.to_f64().min(hi.sub(&lo).to_f64()));
            if probes.len() < PROBE_CAP {
                probes.push(unproject(key, frame, &xm, &lo.add(&hi).half()));
            }
        }
    }
    let far = tris_a.iter().chain(tris_b).flatten().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    if width <= far * f64::from(f32::EPSILON) {
        return None;
    }
    // The projection drops the dominant axis, so the projected area is the true
    // area scaled by |n̂[axis]| — undo that to name the area in world units.
    let nz = plane_normal(key)[frame.0].abs();
    Some((probes, area.to_f64() / if nz == 0.0 { 1.0 } else { nz }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[Vec3; 3]> {
        let a = [x0, y0, 0.0];
        let b = [x1, y0, 0.0];
        let c = [x1, y1, 0.0];
        let d = [x0, y1, 0.0];
        vec![[a, b, c], [a, c, d]]
    }

    #[test]
    fn int_arithmetic_round_trips() {
        let a = Int::from_i64(1234567890123);
        let b = Int::from_i64(-987654321);
        assert_eq!(a.mul(&b).div_exact(&b), a);
        assert_eq!(a.add(&b).sub(&b), a);
        assert_eq!(Int::from_i64(48).gcd(&Int::from_i64(18)), Int::from_i64(6));
        let big = a.mul(&a).mul(&a);
        assert_eq!(big.div_exact(&a).div_exact(&a), a);
    }

    /// `divmod_mag` is hand-written Knuth D, and it is the one routine here
    /// whose failure mode is a WRONG ANSWER rather than a panic — every
    /// reduced rational goes through it. A deterministic pseudo-random sweep
    /// checks the division identity `a = q·b + r` with `0 ≤ r < b`, over limb
    /// counts that exercise the normalisation shift and the add-back branch.
    #[test]
    fn long_division_holds_its_identity() {
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let make = |limbs: usize, n: &mut dyn FnMut() -> u64| {
            let mut v: Vec<u32> = (0..limbs).map(|_| n() as u32).collect();
            if v.last() == Some(&0) {
                *v.last_mut().unwrap() = 1;
            }
            Int::make(false, v)
        };
        for na in 1..9usize {
            for nb in 1..=na {
                for _ in 0..12 {
                    let a = make(na, &mut next);
                    let b = make(nb, &mut next);
                    if b.is_zero() {
                        continue;
                    }
                    let (qm, rm) = divmod_mag(&a.mag, &b.mag);
                    let q = Int::make(false, qm);
                    let r = Int::make(false, rm);
                    assert_eq!(q.mul(&b).add(&r), a, "a = q·b + r");
                    assert!(r < b, "remainder under the divisor");
                }
            }
        }
    }

    #[test]
    fn a_float_is_a_rational_exactly() {
        let r = Rat::from_f64(0.1);
        assert_eq!(r.to_f64(), 0.1);
        assert_eq!(r.add(&r).to_f64(), 0.2);
        assert!(Rat::from_f64(-0.1).add(&r).is_zero());
    }

    #[test]
    fn the_plane_key_is_coplanarity() {
        let a = face_plane(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]]).unwrap();
        let b = face_plane(&[[0., 0., 0.], [1., 1., 0.], [0., 1., 0.]]).unwrap();
        assert_eq!(a, b);
        // The REVERSE winding is the same plane facing the other way — a
        // stacked interface, which must NOT match.
        let r = face_plane(&[[0., 0., 0.], [1., 1., 0.], [1., 0., 0.]]).unwrap();
        assert_ne!(a, r);
        // A tie at the third decimal is decided exactly, not by a bucket edge.
        let lo = face_plane(&[[0., 0., 2.5605], [1., 0., 2.5605], [1., 1., 2.5605]]).unwrap();
        let hi = face_plane(&[[3., 3., 2.5605], [4., 3., 2.5605], [4., 4., 2.5605]]).unwrap();
        assert_eq!(lo, hi);
        assert_eq!(plane_normal(&a), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_degenerate_triangle_has_no_plane() {
        assert!(face_plane(&[[0., 0., 0.], [1., 0., 0.], [2., 0., 0.]]).is_none());
    }

    #[test]
    fn the_region_is_triangulation_invariant() {
        let key = face_plane(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]]).unwrap();
        let coarse = coincident_region(&key, &sq(0., 0., 1., 1.), &sq(0.25, 0.25, 0.9, 0.9));
        // The SAME two regions, cut into more triangles.
        let mut fine_a = Vec::new();
        for i in 0..4 {
            for j in 0..4 {
                let (a, b) = (i as f64 / 4., j as f64 / 4.);
                let (c, d) = ((i + 1) as f64 / 4., (j + 1) as f64 / 4.);
                fine_a.extend(sq(a, b, c, d));
            }
        }
        let fine = coincident_region(&key, &fine_a, &sq(0.25, 0.25, 0.9, 0.9));
        let (pc, ac) = coarse.unwrap();
        let (pf, af) = fine.unwrap();
        assert_eq!(pc, pf);
        assert_eq!(ac, af);
        assert!((ac - 0.65 * 0.65).abs() < 1e-12);
    }

    #[test]
    fn a_disjoint_or_edge_touching_pair_has_no_region() {
        let key = face_plane(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]]).unwrap();
        assert!(coincident_region(&key, &sq(0., 0., 1., 1.), &sq(2., 2., 3., 3.)).is_none());
        assert!(coincident_region(&key, &sq(0., 0., 1., 1.), &sq(1., 0., 2., 1.)).is_none());
    }

    /// The overlap of two rails that meet is one rounding step wide, and no file holds
    /// it. A strip of a tenth of a millimetre on one metre is a real overlap, in each
    /// direction and at each angle.
    #[test]
    fn a_region_that_is_only_rounding_is_no_region() {
        let key = face_plane(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]]).unwrap();
        let strip = |w: f64| coincident_region(&key, &sq(0., 0., 1., 1.), &sq(1. - w, 0., 2., 1.));
        let flat = |w: f64| coincident_region(&key, &sq(0., 0., 1., 1.), &sq(0., 1. - w, 1., 2.));
        for w in [1.2e-16, 1e-9] {
            assert!(strip(w).is_none(), "{w}");
            assert!(flat(w).is_none(), "{w}");
        }
        for w in [1e-6, 1e-4] {
            assert!((strip(w).unwrap().1 - w).abs() < 1e-12, "{w}");
            assert!((flat(w).unwrap().1 - w).abs() < 1e-12, "{w}");
        }
        let slant = |w: f64| vec![[[0., 0., 0.], [1. + w, 1., 0.], [1., 1. + w, 0.]]];
        assert!(coincident_region(&key, &sq(0., 0., 2., 2.), &slant(1e-4)).is_some());
        assert!(coincident_region(&key, &sq(0., 0., 2., 2.), &slant(1e-10)).is_none());
    }

    #[test]
    fn an_l_shaped_region_probes_each_slab() {
        let key = face_plane(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]]).unwrap();
        let mut b = sq(0., 0., 1., 0.25);
        b.extend(sq(0., 0., 0.25, 1.));
        let (probes, area) = coincident_region(&key, &sq(0., 0., 1., 1.), &b).unwrap();
        assert!((area - 0.4375).abs() < 1e-12);
        assert_eq!(probes.len(), 2);
    }
}
