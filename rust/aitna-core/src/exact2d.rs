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
    let mut out = a.to_vec();
    sub_in_place(&mut out, b);
    out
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
    if bits / 32 >= a.len() {
        return Vec::new();
    }
    let mut out = a.to_vec();
    shr_in_place(&mut out, bits);
    out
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
/// the division is the one cost worth designing out. The steps work in place, and in one
/// `u128` as soon as both numbers fit.
fn gcd_mag(mut a: Vec<u32>, mut b: Vec<u32>) -> Vec<u32> {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    let (ta, tb) = (trailing_zeros_mag(&a), trailing_zeros_mag(&b));
    shr_in_place(&mut a, ta);
    shr_in_place(&mut b, tb);
    // both are odd from here on
    while a.len() > 4 || b.len() > 4 {
        match cmp_mag(&a, &b) {
            Ordering::Equal => return shl_mag(&a, ta.min(tb)),
            Ordering::Greater => std::mem::swap(&mut a, &mut b),
            Ordering::Less => {}
        }
        sub_in_place(&mut b, &a);
        let t = trailing_zeros_mag(&b);
        shr_in_place(&mut b, t);
    }
    let word = |v: &[u32]| v.iter().rev().fold(0u128, |w, &x| (w << 32) | u128::from(x));
    let (mut x, mut y) = (word(&a), word(&b));
    while x != y {
        if x > y {
            std::mem::swap(&mut x, &mut y);
        }
        y -= x;
        y >>= y.trailing_zeros();
    }
    shl_mag(&trim((0..4).map(|k| (x >> (32 * k)) as u32).collect()), ta.min(tb))
}

fn trailing_zeros_mag(v: &[u32]) -> usize {
    match v.iter().position(|&w| w != 0) {
        Some(i) => i * 32 + v[i].trailing_zeros() as usize,
        None => 0,
    }
}

/// `v >>= bits`, for a `v` with more limbs than `bits / 32`.
#[inline(never)]
fn shr_in_place(v: &mut Vec<u32>, bits: usize) {
    v.drain(..bits / 32);
    let off = bits % 32;
    if off != 0 {
        for i in 0..v.len() {
            let above = v.get(i + 1).map_or(0, |w| w << (32 - off));
            v[i] = v[i] >> off | above;
        }
    }
    while v.last() == Some(&0) {
        v.pop();
    }
}

/// `a -= b`, where `a >= b`.
#[inline(never)]
fn sub_in_place(a: &mut Vec<u32>, b: &[u32]) {
    let mut borrow = false;
    for i in 0..a.len() {
        let (d, x) = a[i].overflowing_sub(*b.get(i).unwrap_or(&0));
        let (d, y) = d.overflowing_sub(u32::from(borrow));
        (a[i], borrow) = (d, x || y);
    }
    while a.last() == Some(&0) {
        a.pop();
    }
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
        trailing_zeros_mag(&self.mag)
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
        // A coordinate is a float, so most denominators are a power of two.
        let twos = d.trailing_zeros();
        if twos + 1 == d.bit_len() {
            let k = twos.min(n.trailing_zeros());
            return if k == 0 { Rat { n, d } } else { Rat { n: n.shr(k), d: d.shr(k) } };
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

/// A projected corner. The projection COPIES two float coordinates, so an equality or
/// an order of two corner coordinates is exact in `f64`.
type P2 = [f64; 2];

fn project(frame: (usize, usize, usize, bool), p: Vec3) -> P2 {
    let (_axis, i, j, swap) = frame;
    // `+ 0.0` makes one zero of the two
    let (u, v) = (p[i] + 0.0, p[j] + 0.0);
    if swap {
        [v, u]
    } else {
        [u, v]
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

// ------------------------------------------------------- filtered numbers --
//
// EACH DECISION BELOW IS EXACT. A float value comes with a bound of its error, and it
// decides only a question that the bound cannot turn. Each other question goes to
// [`Rat`]. The rational arithmetic is about a thousand times slower, and almost no
// question of a real scene needs it.

// THE BOUND. Let `u = 2^-53`, the largest relative error of one `+ - * /`.
//
// * `turn`: `l` and `r` are products of two differences, so each has a relative error of
//   at most `3u + O(u²)`, and their difference adds `u`. The error is below
//   `4.1 u (|l| + |r|)`.
// * `End::cut`: `t = (x - p.x) / w`. The float of `x` is off by `u |x|`, the difference
//   and `w` add `u` each, and the division one more, so `t` is off by at most
//   `u (|x| + 4 |x - p.x|) / w`, and `|x - p.x| <= w`, because the segment reaches `x`.
//   With `h t` and the last sum, `y` is off by at most
//   `u (|p.y| + 7 |h| + |h| |x| / w)`.
// * the line in `is_breakpoint` is the same formula, with the errors of its two ends.
//
// `ERR = 16 u` is more than twice the constant of the first and of the second. The value
// of `y` in a bound is itself a float, and the factor covers that too.
const ERR: f64 = 8.0 * f64::EPSILON;
/// Below this a product can underflow, and a relative bound does not hold.
const TINY: f64 = 1e-280;

fn cross3(o: P2, a: P2, b: P2) -> Rat {
    let r = |p: P2, k: usize| Rat::from_f64(p[k]).sub(&Rat::from_f64(o[k]));
    r(a, 0).mul(&r(b, 1)).sub(&r(a, 1).mul(&r(b, 0)))
}

/// The side of the line `oa` on which `b` lies: 1, 0 or -1.
fn turn(o: P2, a: P2, b: P2) -> i32 {
    let l = (a[0] - o[0]) * (b[1] - o[1]);
    let r = (a[1] - o[1]) * (b[0] - o[0]);
    if (l - r).abs() > ERR * (l.abs() + r.abs()) + TINY {
        return if l > r { 1 } else { -1 };
    }
    #[cfg(test)]
    EXACT.with(|n| n.set(n.get() + 1));
    cross3(o, a, b).sign()
}

#[cfg(test)]
thread_local! {
    /// The questions that went to the rationals, for the tests of the filter.
    static EXACT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An abscissa.
#[derive(Clone)]
struct Abscissa {
    /// The nearest float, and whether it is the value itself.
    f: f64,
    whole: bool,
    /// The exact value, absent when `f` is it or when `ends` gives it.
    r: Option<Rat>,
    /// The two floats of which this is the middle.
    ends: Option<[f64; 2]>,
}

impl Abscissa {
    fn of(f: f64) -> Abscissa {
        Abscissa { f, whole: true, r: None, ends: None }
    }
    fn rat(r: Rat) -> Abscissa {
        Abscissa { f: r.to_f64(), whole: false, r: Some(r), ends: None }
    }
    fn exact(&self) -> Rat {
        match (&self.r, self.ends) {
            (Some(r), _) => r.clone(),
            (_, Some([a, b])) => Rat::from_f64(a).add(&Rat::from_f64(b)).half(),
            _ => Rat::from_f64(self.f),
        }
    }
    fn cmp(&self, o: &Abscissa) -> Ordering {
        // two values with different nearest floats are in the order of the floats
        self.f.total_cmp(&o.f).then_with(|| {
            if self.whole && o.whole {
                Ordering::Equal
            } else {
                self.exact().cmp(&o.exact())
            }
        })
    }
    /// The order of this abscissa and the float `v`.
    fn cmp_f(&self, v: f64) -> Ordering {
        self.cmp(&Abscissa::of(v))
    }
    /// The exact middle of two abscissae. Another value between them is not as good: a part
    /// with faces that cross each other has a corner that is no candidate abscissa, and a
    /// section there depends on its place. The reference reads the middle.
    fn middle(&self, o: &Abscissa) -> Abscissa {
        if self.whole && o.whole {
            // one rounding, then an exact halving: the nearest float of the middle
            let f = (self.f + o.f) / 2.0;
            return Abscissa { f, whole: false, r: None, ends: Some([self.f, o.f]) };
        }
        Abscissa::rat(self.exact().add(&o.exact()).half())
    }
}

/// The abscissa of the PROPER crossing of segments `pq` and `rs`, or `None`.
/// A touching or collinear overlap contributes no new abscissa: its witness
/// point is already a triangle vertex.
fn seg_cross_x(p: P2, q: P2, r: P2, s: P2) -> Option<Abscissa> {
    if turn(p, q, r) * turn(p, q, s) >= 0 || turn(r, s, p) * turn(r, s, q) >= 0 {
        return None;
    }
    let (a, b) = (cross3(r, s, p), cross3(r, s, q));
    let t = a.div(&a.sub(&b));
    let (px, qx) = (Rat::from_f64(p[0]), Rat::from_f64(q[0]));
    Some(Abscissa::rat(px.add(&qx.sub(&px).mul(&t))))
}

/// A 2-D bounding box, `[x0, x1, y0, y1]`, exact.
type Box2 = [f64; 4];

fn bbox(pts: &[P2]) -> Box2 {
    pts.iter().fold([f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY], |b, p| {
        [b[0].min(p[0]), b[1].max(p[0]), b[2].min(p[1]), b[3].max(p[1])]
    })
}

fn box_hit(a: &Box2, b: &Box2) -> bool {
    !(a[0] > b[1] || b[0] > a[1] || a[2] > b[3] || b[2] > a[3])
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
    fn build(boxes: &[Box2]) -> Grid {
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

/// How two triangles meet, by their edge lines: 0 apart, 1 they touch but share no area,
/// 2 they share area. A zero-area triangle is apart from all.
fn meet(s: &[P2; 3], t: &[P2; 3]) -> i32 {
    let mut out = 2;
    for (p, q) in [(s, t), (t, s)] {
        let own = turn(p[0], p[1], p[2]);
        if own == 0 {
            return 0;
        }
        for i in 0..3 {
            // the vertex of `q` that is farthest to the inside of this edge
            let most = q.iter().map(|&v| own * turn(p[i], p[(i + 1) % 3], v)).max();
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
fn touching(a: &[[P2; 3]], b: &[[P2; 3]]) -> Option<(Vec<bool>, Vec<bool>)> {
    let boxes: Vec<Box2> = b.iter().map(|t| bbox(t)).collect();
    let grid = Grid::build(&boxes);
    let (mut ka, mut kb) = (vec![false; a.len()], vec![false; b.len()]);
    let mut area = false;
    for (i, t) in a.iter().enumerate() {
        let f = bbox(t);
        for k in grid.near(f) {
            if !box_hit(&f, &boxes[k]) {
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

// ---------------------------------------------------- vertical sections --

/// One 2-D segment, held by its two endpoints in ascending order.
type Edge = [P2; 2];

/// The end of an interval at an abscissa: the point there of the segment `on`, or the
/// corner itself when both points of `on` are one. `y` is within `err` of its ordinate.
#[derive(Clone, Copy)]
struct End {
    on: Edge,
    y: f64,
    err: f64,
}

impl End {
    fn corner(p: P2) -> End {
        End { on: [p, p], y: p[1], err: 0.0 }
    }

    /// The point of the segment `pq` at `x`. The segment is not vertical.
    fn cut(p: P2, q: P2, x: &Abscissa) -> End {
        let [p, q] = if (p[0], p[1]) <= (q[0], q[1]) { [p, q] } else { [q, p] };
        let (w, h) = (q[0] - p[0], q[1] - p[1]);
        let y = p[1] + h * ((x.f - p[0]) / w);
        let err = ERR * (p[1].abs() + q[1].abs() + h.abs() * (1.0 + (x.f.abs() + p[0].abs()) / w));
        End { on: [p, q], y, err: err + TINY }
    }

    fn exact(&self, x: &Abscissa) -> Rat {
        let [p, q] = self.on.map(|p| p.map(Rat::from_f64));
        if self.on[0] == self.on[1] {
            return p[1].clone();
        }
        let t = x.exact().sub(&p[0]).div(&q[0].sub(&p[0]));
        p[1].add(&q[1].sub(&p[1]).mul(&t))
    }

    fn cmp(&self, o: &End, x: &Abscissa) -> Ordering {
        if (self.y - o.y).abs() > (self.err + o.err) * 1.5 {
            return self.y.total_cmp(&o.y);
        }
        if self.on == o.on {
            return Ordering::Equal;
        }
        #[cfg(test)]
        EXACT.with(|n| n.set(n.get() + 1));
        self.exact(x).cmp(&o.exact(x))
    }
}

type Span = (End, End);

/// [`aitna/coplanar.py::_tri_span`] — the interval a triangle cuts on the
/// vertical line at abscissa `x`, or `None` when the line misses it. A line
/// through ONE vertex gives a DEGENERATE interval, which is kept: the
/// breakpoint test counts intervals, and a component that begins at `x` must be
/// visible there.
fn tri_span(tri: &[P2; 3], x: &Abscissa) -> Option<Span> {
    let side = tri.map(|p| x.cmp_f(p[0]));
    let mut span: Option<Span> = None;
    for i in 0..3 {
        let k = (i + 1) % 3;
        let e = if side[i] == Ordering::Equal {
            End::corner(tri[i])
        } else if side[k] == side[i].reverse() {
            End::cut(tri[i], tri[k], x)
        } else {
            continue;
        };
        span = Some(match span {
            None => (e, e),
            Some((lo, hi)) if e.cmp(&lo, x) == Ordering::Less => (e, hi),
            Some((lo, hi)) if e.cmp(&hi, x) == Ordering::Greater => (lo, e),
            Some(s) => s,
        });
    }
    span
}

/// Maximal intervals of closed intervals in the order of their low ends. Two that TOUCH merge: the
/// region is a closed set, so `[0,1] ∪ [1,2]` is `[0,2]`.
fn union_spans(spans: impl Iterator<Item = Span>, x: &Abscissa) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for (lo, hi) in spans {
        match out.last_mut() {
            Some(last) if lo.cmp(&last.1, x) != Ordering::Greater => {
                if hi.cmp(&last.1, x) == Ordering::Greater {
                    last.1 = hi;
                }
            }
            _ => out.push((lo, hi)),
        }
    }
    out
}

/// The intersection of two maximal-interval lists, both sorted.
fn meet_spans(a: &[Span], b: &[Span], x: &Abscissa) -> Vec<Span> {
    let mut out = Vec::new();
    let (mut i, mut k) = (0usize, 0usize);
    while i < a.len() && k < b.len() {
        let lo = if a[i].0.cmp(&b[k].0, x) == Ordering::Greater { a[i].0 } else { b[k].0 };
        let first = a[i].1.cmp(&b[k].1, x) == Ordering::Less;
        let hi = if first { a[i].1 } else { b[k].1 };
        if lo.cmp(&hi, x) != Ordering::Greater {
            out.push((lo, hi));
        }
        if first {
            i += 1;
        } else {
            k += 1;
        }
    }
    out
}

/// The triangles of one part that can hold a point of the region, with their boxes.
struct Tris {
    t: Vec<[P2; 3]>,
    b: Vec<Box2>,
}

impl Tris {
    fn new(t: Vec<[P2; 3]>) -> Tris {
        let b = t.iter().map(|t| bbox(t)).collect();
        Tris { t, b }
    }
}

/// [`aitna/coplanar.py::_section`] — the vertical cross-sections of the coincident
/// REGION, here for abscissae in ASCENDING order. Taking the UNION per part first is
/// what makes a section triangulation-invariant: an interior edge of either mesh
/// vanishes into its own part's union.
///
/// `live` holds the triangles that reach the present abscissa, so a section reads
/// them alone and not each triangle of the part.
struct Sweep<'a> {
    parts: [&'a Tris; 2],
    /// Each part's triangles by the left side of the box, and how many are read.
    order: [Vec<usize>; 2],
    next: [usize; 2],
    live: [Vec<usize>; 2],
    /// The triangles that the sections read, for the test of the cost.
    read: usize,
}

impl<'a> Sweep<'a> {
    fn new(a: &'a Tris, b: &'a Tris) -> Sweep<'a> {
        let order = [a, b].map(|p| {
            let mut o: Vec<usize> = (0..p.t.len()).collect();
            o.sort_by(|&i, &j| p.b[i][0].total_cmp(&p.b[j][0]));
            o
        });
        Sweep { parts: [a, b], order, next: [0; 2], live: [Vec::new(), Vec::new()], read: 0 }
    }

    fn at(&mut self, x: &Abscissa) -> Vec<Span> {
        for k in 0..2 {
            let (p, order, live) = (self.parts[k], &self.order[k], &mut self.live[k]);
            // `x.f` is the nearest float, so a box is off the line when its float side is.
            // `tri_span` decides a side that is equal to `x.f`.
            while self.next[k] < order.len() && p.b[order[self.next[k]]][0] <= x.f {
                live.push(order[self.next[k]]);
                self.next[k] += 1;
            }
            live.retain(|&i| p.b[i][1] >= x.f);
            self.read += live.len();
        }
        if self.live.iter().any(Vec::is_empty) {
            return Vec::new();
        }
        let [a, b] = [0, 1].map(|k| {
            let t = &self.parts[k].t;
            let cut = self.live[k].iter().map(|&i| (tri_span(&t[i], x), i));
            let mut spans: Vec<(Option<Span>, usize)> = cut.collect();
            spans.sort_by(|(a, _), (b, _)| match (a, b) {
                (Some(a), Some(b)) => a.0.cmp(&b.0, x),
                _ => a.is_some().cmp(&b.is_some()),
            });
            // the order changes little from one section to the next, and the sort is
            // fast on a list that is almost in order
            self.live[k].iter_mut().zip(&spans).for_each(|(l, s)| *l = s.1);
            union_spans(spans.into_iter().filter_map(|s| s.0), x)
        });
        meet_spans(&a, &b, x)
    }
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
    // (edge, the triangle's opposite vertex) per incidence; equal edges are neighbours
    // after the sort, because a coordinate is one float
    let mut inc: Vec<(Edge, P2)> = Vec::with_capacity(3 * tris.len());
    for t in tris {
        for i in 0..3 {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            inc.push((if (p[0], p[1]) < (q[0], q[1]) { [p, q] } else { [q, p] }, t[(i + 2) % 3]));
        }
    }
    let flat = |e: &Edge| [e[0][0], e[0][1], e[1][0], e[1][1]];
    inc.sort_by(|a, b| {
        let (a, b) = (flat(&a.0), flat(&b.0));
        (0..4).map(|k| a[k].total_cmp(&b[k])).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
    });
    inc.chunk_by(|a, b| a.0 == b.0)
        .filter(|rows| {
            let e = rows[0].0;
            // two triangles on opposite sides: interior to the part's union
            !(rows.len() == 2 && turn(e[0], e[1], rows[0].1) * turn(e[0], e[1], rows[1].1) < 0)
        })
        .map(|rows| rows[0].0)
        .collect()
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
///
/// `left` and `right` are the sections at `lm` and `rm`.
fn is_breakpoint(
    sx: &[Span],
    left: &[Span],
    right: &[Span],
    x: &Abscissa,
    lm: Option<&Abscissa>,
    rm: Option<&Abscissa>,
) -> bool {
    if left.is_empty() && right.is_empty() {
        return !sx.is_empty(); // a zero-area piece of the meet at x
    }
    if left.len() != right.len() || sx.len() != left.len() {
        return true;
    }
    let (Some(lm), Some(rm)) = (lm, rm) else { return true };
    let off_line = |l: &End, r: &End, s: &End| -> bool {
        if l.on == r.on && l.on[0] != l.on[1] {
            // the line from `l` to `r` is the segment that both lie on
            return End::cut(l.on[0], l.on[1], x).cmp(s, x).is_ne();
        }
        let (gap, h) = (rm.f - lm.f, r.y - l.y);
        let y = l.y + h * ((x.f - lm.f) / gap);
        let near = ERR * (l.y.abs() + r.y.abs() + h.abs() * (1.0 + (x.f.abs() + lm.f.abs()) / gap));
        if gap > 0.0 && (y - s.y).abs() > (near + l.err + r.err + s.err + TINY) * 2.0 {
            return true;
        }
        let (l, r, lx) = (l.exact(lm), r.exact(rm), lm.exact());
        let w = x.exact().sub(&lx).div(&rm.exact().sub(&lx));
        s.exact(x) != l.add(&r.sub(&l).mul(&w))
    };
    (0..left.len()).any(|k| {
        off_line(&left[k].0, &right[k].0, &sx[k].0) || off_line(&left[k].1, &right[k].1, &sx[k].1)
    })
}

/// The nearest float of the sum of positive rationals. A sum of many fractions with
/// different denominators has a denominator as long as all of them together, so the
/// sum is made in units of 2^-256 with a bound, and exactly only when the bound does
/// not decide the float.
fn sum_to_f64(terms: &[Rat]) -> f64 {
    let one = Int::one().shl(256);
    let low = terms.iter().fold(Int::zero(), |s, t| {
        s.add(&Int::make(false, divmod_mag(&t.n.shl(256).mag, &t.d.mag).0))
    });
    let float = |n: Int| Rat::raw(n, one.clone()).to_f64();
    let high = low.add(&Int::from_i64(terms.len() as i64));
    let (lo, hi) = (float(low), float(high));
    if lo == hi {
        return lo;
    }
    terms.iter().fold(Rat::zero(), |s, t| s.add(t)).to_f64()
}

// ------------------------------------------------------------ the region --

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
    region(key, tris_a, tris_b, &mut 0)
}

/// [`coincident_region`]; `read` counts the triangles that its sections read.
fn region(
    key: &PlaneKey,
    tris_a: &[[Vec3; 3]],
    tris_b: &[[Vec3; 3]],
    read: &mut usize,
) -> Option<(Vec<Vec3>, f64)> {
    let frame = plane_frame(key);
    let proj = |ts: &[[Vec3; 3]]| -> Vec<[P2; 3]> {
        ts.iter().map(|t| t.map(|p| project(frame, p))).collect()
    };
    let (pa, pb) = (proj(tris_a), proj(tris_b));
    let (ka, kb) = touching(&pa, &pb)?;
    let kept = |ts: &[[P2; 3]], keep: &[bool]| -> Tris {
        Tris::new(ts.iter().zip(keep).filter(|(_, k)| **k).map(|(t, _)| *t).collect())
    };
    let (ta, tb) = (kept(&pa, &ka), kept(&pb, &kb));

    // CANDIDATE ABSCISSAE. Every corner of the region is a corner of part A's
    // boundary, a corner of part B's, or a crossing of the two — so every
    // region-vertex abscissa is the `x` of a triangle vertex or of a proper
    // crossing between a boundary edge of A and one of B. That is a SUPERSET;
    // `is_breakpoint` cuts it down to the region's own vertices.
    let corners = ta.t.iter().chain(&tb.t).flatten();
    let mut xs: Vec<Abscissa> = corners.map(|p| Abscissa::of(p[0])).collect();
    let (ea, eb) = (boundary_edges(&ta.t), boundary_edges(&tb.t));
    let ebox: Vec<Box2> = eb.iter().map(|e| bbox(e)).collect();
    let grid = Grid::build(&ebox);
    for e in &ea {
        let b = bbox(e);
        let hits = grid.near(b).into_iter().filter(|&k| box_hit(&b, &ebox[k]));
        xs.extend(hits.filter_map(|k| seg_cross_x(e[0], e[1], eb[k][0], eb[k][1])));
    }
    xs.sort_by(Abscissa::cmp);
    xs.dedup_by(|a, b| a.cmp(b).is_eq());
    if xs.len() < 2 {
        return None;
    }

    // One pass from left to right: `xs[0]`, `mids[0]`, `xs[1]`, …
    let mids: Vec<Abscissa> = xs.windows(2).map(|w| w[0].middle(&w[1])).collect();
    let mut sweep = Sweep::new(&ta, &tb);
    let (mut breaks, mut left) = (Vec::new(), Vec::new());
    for (i, x) in xs.iter().enumerate() {
        let sx = sweep.at(x);
        let right = mids.get(i).map_or_else(Vec::new, |m| sweep.at(m));
        if is_breakpoint(&sx, &left, &right, x, i.checked_sub(1).map(|k| &mids[k]), mids.get(i)) {
            breaks.push(x.exact());
        }
        left = right;
    }
    *read += sweep.read;

    let mut areas: Vec<Rat> = Vec::new();
    let mut probes: Vec<Vec3> = Vec::new();
    let mut width = 0.0f64;
    let mut sweep = Sweep::new(&ta, &tb);
    for w in breaks.windows(2) {
        let (mid, dx) = (Abscissa::rat(w[0].add(&w[1]).half()), w[1].sub(&w[0]));
        for (lo, hi) in sweep.at(&mid) {
            if hi.cmp(&lo, &mid) != Ordering::Greater {
                continue;
            }
            let (lo, hi) = (lo.exact(&mid), hi.exact(&mid));
            let h = hi.sub(&lo);
            areas.push(dx.mul(&h));
            width = width.max(dx.to_f64().min(h.to_f64()));
            if probes.len() < PROBE_CAP {
                probes.push(unproject(key, frame, &mid.exact(), &lo.add(&hi).half()));
            }
        }
    }
    *read += sweep.read;
    let far = tris_a.iter().chain(tris_b).flatten().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    if width <= far * f64::from(f32::EPSILON) {
        return None;
    }
    // The projection drops the dominant axis, so the projected area is the true
    // area scaled by |n̂[axis]| — undo that to name the area in world units.
    let nz = plane_normal(key)[frame.0].abs();
    Some((probes, sum_to_f64(&areas) / if nz == 0.0 { 1.0 } else { nz }))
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

    /// Numbers in `0..1`, the same in each run.
    fn random() -> impl FnMut() -> f64 {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// The float answer and the rational answer agree where the float decides, and the
    /// near ties go to the rational: a point moved off a line by nothing, by one float
    /// step, by the step of a 2-D boolean (5e-7), and by much more.
    #[test]
    fn a_float_decides_only_what_it_can() {
        let mut rnd = random();
        for (off, tie) in [(0.0, true), (f64::EPSILON, true), (5e-7, false), (1e-3, false)] {
            let mut exact = 0;
            for _ in 0..400 {
                let mut p = || [rnd() * 2.0 - 1.0, rnd() * 2.0 - 1.0];
                let (a, b, far) = (p(), p(), p());
                let t = far[0].abs();
                let on = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t + off];
                EXACT.with(|n| n.set(0));
                assert_eq!(turn(a, b, on), cross3(a, b, on).sign());
                // the ends of two segments through nearly one point
                let x = Abscissa::of(on[0]);
                if a[0] != b[0] {
                    let (e, f) = (End::cut(a, b, &x), End::corner(on));
                    assert_eq!(e.cmp(&f, &x), e.exact(&x).cmp(&f.exact(&x)));
                    assert!(e.exact(&x).sub(&Rat::from_f64(e.y)).to_f64().abs() <= e.err);
                }
                exact += EXACT.with(|n| n.get());
            }
            assert_eq!(exact > 200, tie, "{exact} exact answers for a step of {off}");
        }
    }

    /// The nearest float of a sum, also when the bound cannot decide it: three terms of
    /// 1/3 are 1, and no number of digits below 1 shows that.
    #[test]
    fn a_long_sum_has_its_nearest_float() {
        let part = |n: i64, d: i64| Rat::raw(Int::from_i64(n), Int::from_i64(d));
        assert_eq!(sum_to_f64(&[part(1, 3), part(1, 3), part(1, 3)]), 1.0);
        let terms: Vec<Rat> = (1..80).map(|k| part(k, k * k + 7)).collect();
        let whole = terms.iter().fold(Rat::zero(), |s, t| s.add(t));
        assert_eq!(sum_to_f64(&terms), whole.to_f64());
        assert_eq!(sum_to_f64(&[]), 0.0);
    }

    /// A section reads the triangles that reach it. It once read each triangle at each
    /// vertex of both parts, so a table top with an inlaid border had no end. The test
    /// counts triangles, because a time is not stable on a slow runner.
    #[test]
    fn twice_the_row_is_about_twice_the_work() {
        let key = face_plane(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]]).unwrap();
        let work = |n: usize| {
            let row = |d: f64| -> Vec<[Vec3; 3]> {
                (0..n).flat_map(|i| sq(i as f64 + d, d, i as f64 + d + 0.7, d + 0.7)).collect()
            };
            let mut read = 0;
            let (probes, _) = region(&key, &row(0.0), &row(0.1), &mut read).unwrap();
            assert_eq!(probes.len(), n);
            read
        };
        let (one, two) = (work(40), work(80));
        assert!(one > 0 && two as f64 <= 2.4 * one as f64, "{one} for 40, {two} for 80");
    }
}
