"""Vendored transcendental core — the ONE normative implementation of the
trigonometric functions the geometry uses, shared by both front ends.

CPython's `math` module delegates `sin`/`cos`/`tan`/`asin`/`acos`/`atan`/`atan2`
to the PLATFORM libm. glibc, musl and Apple libm each return different last bits,
so `math` cannot be the normative side of a Python/Rust byte-exactness contract.
This module is a faithful pure-Python port of the Rust `libm` crate's algorithms,
and the Rust core calls the same crate through `libm::sin` and its siblings. One
algorithm, two front ends. (DECISIONS.md, "Realizer port: five Part-7 rulings
ratified", ruling Q-e.)

Source: the `libm` crate, version **0.2.16** (crates.io, MIT; contributions are
dual MIT OR Apache-2.0). Its files derive from FreeBSD `msun` / musl:

  `sin`, `cos`, `tan`      src/math/{sin,cos,tan}.rs      + k_sin / k_cos / k_tan
  argument reduction       src/math/rem_pio2.rs           + rem_pio2_large.rs
  `asin`, `acos`           src/math/{asin,acos}.rs
  `atan`, `atan2`          src/math/{atan,atan2}.rs

The crate has no `sinpi` or `cospi`. `rust/aitna-core/src/fmath.rs` is the
normative side for those two, and it builds them on the crate's `sin` and `cos`.

Python floats ARE IEEE-754 binary64 and pure-Python arithmetic is bit-exact with
no extended-precision intermediates, so a faithful port reproduces the crate's
bit patterns. `aitna/golden/fmath_golden.json` pins that claim: the Rust side
mints the triples, this module must match every one bit-for-bit
(`aitna/test_fmath.py`, twinned by `rust/aitna-core/tests/fmath_golden.rs`).

Every constant is spelled with `float.fromhex` on its IEEE bit pattern. A decimal
literal re-parses through the platform's string-to-float path; a hex literal
cannot be off by a last bit.

NOT here, on purpose:

  * `sqrt` — a hardware instruction, correctly rounded on every target. Use
    `math.sqrt`.
  * `hypot` / `dist` — Aitna's normative Euclidean norm is CPython's
    correctly-rounded `vector_norm`, NOT libm's `hypot` (which is not correctly
    rounded). The Rust side ports `vector_norm` in `vecnorm.rs`. Use
    `math.hypot` / `math.dist`.
  * `exp`, `log`, `pow` — no parity-relevant call site needs them today. The
    easing curves (`easing.py`) reach the renderer only, never a golden.
"""
from __future__ import annotations

import math
import struct

__all__ = ["sin", "cos", "tan", "asin", "acos", "atan", "atan2",
           "sinpi", "cospi"]


# ---------------------------------------------------------------- bit access

def _bits(x: float) -> int:
    """The IEEE-754 binary64 bit pattern of `x` as an unsigned integer."""
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def _f(b: int) -> float:
    """The binary64 value with bit pattern `b` (`f64::from_bits`)."""
    return struct.unpack("<d", struct.pack("<Q", b & 0xFFFFFFFFFFFFFFFF))[0]


def _hi(x: float) -> int:
    """The high 32 bits of `x` (`(x.to_bits() >> 32) as u32`)."""
    return (_bits(x) >> 32) & 0xFFFFFFFF


def _lo(x: float) -> int:
    """The low 32 bits of `x` (`x.to_bits() as u32`)."""
    return _bits(x) & 0xFFFFFFFF


def _i32(x: float) -> int:
    """Rust `x as i32` on a float: truncate toward zero, saturate at the ends.

    Every call site here holds a value well inside the range; the saturation is
    written out so the port cannot silently differ on a pathological input.
    """
    if x != x:
        return 0
    if x >= 2147483647.0:
        return 2147483647
    if x <= -2147483648.0:
        return -2147483648
    return int(x)


def _floor(x: float) -> float:
    """`libm::floor` as a float. `math.floor` is exact for a finite argument."""
    if not math.isfinite(x):
        return x
    return float(math.floor(x))


_NAN = float("nan")


# ------------------------------------------------------- kernels: k_sin/k_cos

# libm src/math/k_sin.rs — S1..S6, the degree-13 sine polynomial on [0, pi/4].
_S1 = float.fromhex("-0x1.5555555555549p-3")
_S2 = float.fromhex("0x1.111111110f8a6p-7")
_S3 = float.fromhex("-0x1.a01a019c161d5p-13")
_S4 = float.fromhex("0x1.71de357b1fe7dp-19")
_S5 = float.fromhex("-0x1.ae5e68a2b9cebp-26")
_S6 = float.fromhex("0x1.5d93a5acfd57cp-33")


def _k_sin(x: float, y: float, iy: int) -> float:
    z = x * x
    w = z * z
    r = _S2 + z * (_S3 + z * _S4) + z * w * (_S5 + z * _S6)
    v = z * x
    if iy == 0:
        return x + v * (_S1 + z * r)
    return x - ((z * (0.5 * y - v * r) - y) - v * _S1)


# libm src/math/k_cos.rs — C1..C6, the degree-14 cosine polynomial on [0, pi/4].
_C1 = float.fromhex("0x1.555555555554cp-5")
_C2 = float.fromhex("-0x1.6c16c16c15177p-10")
_C3 = float.fromhex("0x1.a01a019cb1590p-16")
_C4 = float.fromhex("-0x1.27e4f809c52adp-22")
_C5 = float.fromhex("0x1.1ee9ebdb4b1c4p-29")
_C6 = float.fromhex("-0x1.8fae9be8838d4p-37")


def _k_cos(x: float, y: float) -> float:
    z = x * x
    w = z * z
    r = z * (_C1 + z * (_C2 + z * _C3)) + w * w * (_C4 + z * (_C5 + z * _C6))
    hz = 0.5 * z
    w = 1.0 - hz
    return w + (((1.0 - w) - hz) + (z * r - x * y))


# --------------------------------------------------------------- kernel k_tan

# libm src/math/k_tan.rs — T[0..12], the degree-27 tangent polynomial.
_T = (
    float.fromhex("0x1.5555555555563p-2"),
    float.fromhex("0x1.111111110fe7ap-3"),
    float.fromhex("0x1.ba1ba1bb341fep-5"),
    float.fromhex("0x1.664f48406d637p-6"),
    float.fromhex("0x1.226e3e96e8493p-7"),
    float.fromhex("0x1.d6d22c9560328p-9"),
    float.fromhex("0x1.7dbc8fee08315p-10"),
    float.fromhex("0x1.344d8f2f26501p-11"),
    float.fromhex("0x1.026f71a8d1068p-12"),
    float.fromhex("0x1.47e88a03792a6p-14"),
    float.fromhex("0x1.2b80f32f0a7e9p-14"),
    float.fromhex("-0x1.375cbdb605373p-16"),
    float.fromhex("0x1.b2a7074bf7ad4p-16"),
)
_PIO4 = float.fromhex("0x1.921fb54442d18p-1")
_PIO4_LO = float.fromhex("0x1.1a62633145c07p-55")


def _zero_low_word(x: float) -> float:
    return _f(_bits(x) & 0xFFFFFFFF00000000)


def _k_tan(x: float, y: float, odd: int) -> float:
    hx = _hi(x)
    big = (hx & 0x7FFFFFFF) >= 0x3FE59428        # |x| >= 0.6744
    if big:
        sign = hx >> 31
        if sign != 0:
            x = -x
            y = -y
        x = (_PIO4 - x) + (_PIO4_LO - y)
        y = 0.0
    z = x * x
    w = z * z
    # x^5*(T1 + x^2*T2 + ...) split into an odd and an even polynomial.
    r = _T[1] + w * (_T[3] + w * (_T[5] + w * (_T[7] + w * (_T[9] + w * _T[11]))))
    v = z * (_T[2] + w * (_T[4] + w * (_T[6] + w * (_T[8] + w * (_T[10] + w * _T[12])))))
    s = z * x
    r = y + z * (s * (r + v) + y) + s * _T[0]
    w = x + r
    if big:
        sign = hx >> 31
        s = 1.0 - 2.0 * float(odd)
        v = s - 2.0 * (x + (r - w * w / (w + s)))
        return -v if sign != 0 else v
    if odd == 0:
        return w
    # -1.0/(x+r) carries up to 2 ULP of error, so compute it accurately.
    w0 = _zero_low_word(w)
    v = r - (w0 - x)                              # w0 + v == r + x
    a = -1.0 / w
    a0 = _zero_low_word(a)
    return a0 + a * (1.0 + a0 * w0 + a0 * v)


# The 24-bit chunks of 2/pi (libm src/math/rem_pio2_large.rs, IPIO2, the
# 64-bit-pointer table): 396 hex digits of 2/pi after the binary point.
# IPIO2[i] contributes IPIO2[i] * 2^(-24*(i+1)).
_IPIO2 = (
    0xA2F983, 0x6E4E44, 0x1529FC, 0x2757D1, 0xF534DD, 0xC0DB62, 0x95993C, 0x439041, 0xFE5163,
    0xABDEBB, 0xC561B7, 0x246E3A, 0x424DD2, 0xE00649, 0x2EEA09, 0xD1921C, 0xFE1DEB, 0x1CB129,
    0xA73EE8, 0x8235F5, 0x2EBB44, 0x84E99C, 0x7026B4, 0x5F7E41, 0x3991D6, 0x398353, 0x39F49C,
    0x845F8B, 0xBDF928, 0x3B1FF8, 0x97FFDE, 0x05980F, 0xEF2F11, 0x8B5A0A, 0x6D1F6D, 0x367ECF,
    0x27CB09, 0xB74F46, 0x3F669E, 0x5FEA2D, 0x7527BA, 0xC7EBE5, 0xF17B3D, 0x0739F7, 0x8A5292,
    0xEA6BFB, 0x5FB11F, 0x8D5D08, 0x560330, 0x46FC7B, 0x6BABF0, 0xCFBC20, 0x9AF436, 0x1DA9E3,
    0x91615E, 0xE61B08, 0x659985, 0x5F14A0, 0x68408D, 0xFFD880, 0x4D7327, 0x310606, 0x1556CA,
    0x73A8C9, 0x60E27B, 0xC08C6B, 0x47C419, 0xC367CD, 0xDCE809, 0x2A8359, 0xC4768B, 0x961CA6,
    0xDDAF44, 0xD15719, 0x053EA5, 0xFF0705, 0x3F7E33, 0xE832C2, 0xDE4F98, 0x327DBB, 0xC33D26,
    0xEF6B1E, 0x5EF89F, 0x3A1F35, 0xCAF27F, 0x1D87F1, 0x21907C, 0x7C246A, 0xFA6ED5, 0x772D30,
    0x433B15, 0xC614B5, 0x9D19C3, 0xC2C4AD, 0x414D2C, 0x5D000C, 0x467D86, 0x2D71E3, 0x9AC69B,
    0x006233, 0x7CD2B4, 0x97A7B4, 0xD55537, 0xF63ED7, 0x1810A3, 0xFC764D, 0x2A9D64, 0xABD770,
    0xF87C63, 0x57B07A, 0xE71517, 0x5649C0, 0xD9D63B, 0x3884A7, 0xCB2324, 0x778AD6, 0x23545A,
    0xB91F00, 0x1B0AF1, 0xDFCE19, 0xFF319F, 0x6A1E66, 0x615799, 0x47FBAC, 0xD87F7E, 0xB76522,
    0x89E832, 0x60BFE6, 0xCDC4EF, 0x09366C, 0xD43F5D, 0xD7DE16, 0xDE3B58, 0x929BDE, 0x2822D2,
    0xE88628, 0x4D58E2, 0x32CAC6, 0x16E308, 0xCB7DE0, 0x50C017, 0xA71DF3, 0x5BE018, 0x34132E,
    0x621283, 0x014883, 0x5B8EF5, 0x7FB0AD, 0xF2E91E, 0x434A48, 0xD36710, 0xD8DDAA, 0x425FAE,
    0xCE616A, 0xA4280A, 0xB499D3, 0xF2A606, 0x7F775C, 0x83C2A3, 0x883C61, 0x78738A, 0x5A8CAF,
    0xBDD76F, 0x63A62D, 0xCBBFF4, 0xEF818D, 0x67C126, 0x45CA55, 0x36D9CA, 0xD2A828, 0x8D61C2,
    0x77C912, 0x142604, 0x9B4612, 0xC459C4, 0x44C5C8, 0x91B24D, 0xF31700, 0xAD43D4, 0xE54929,
    0x10D5FD, 0xFCBE00, 0xCC941E, 0xEECE70, 0xF53E13, 0x80F1EC, 0xC3E7B3, 0x28F8C7, 0x940593,
    0x3E71C1, 0xB3092E, 0xF3450B, 0x9C1288, 0x7B20AB, 0x9FB52E, 0xC29247, 0x2F327B, 0x6D550C,
    0x90A772, 0x1FE76B, 0x96CB31, 0x4A1679, 0xE27941, 0x89DFF4, 0x9794E8, 0x84E6E2, 0x973199,
    0x6BED88, 0x365F5F, 0x0EFDBB, 0xB49A48, 0x6CA467, 0x427271, 0x325D8D, 0xB8159F, 0x09E5BC,
    0x25318D, 0x3974F7, 0x1C0530, 0x010C0D, 0x68084B, 0x58EE2C, 0x90AA47, 0x02E774, 0x24D6BD,
    0xA67DF7, 0x72486E, 0xEF169F, 0xA6948E, 0xF691B4, 0x5153D1, 0xF20ACF, 0x339820, 0x7E4BF5,
    0x6863B2, 0x5F3EDD, 0x035D40, 0x7F8985, 0x295255, 0xC06437, 0x10D86D, 0x324832, 0x754C5B,
    0xD4714E, 0x6E5445, 0xC1090B, 0x69F52A, 0xD56614, 0x9D0727, 0x50045D, 0xDB3BB4, 0xC576EA,
    0x17F987, 0x7D6B49, 0xBA271D, 0x296996, 0xACCCC6, 0x5414AD, 0x6AE290, 0x89D988, 0x50722C,
    0xBEA404, 0x940777, 0x7030F3, 0x27FC00, 0xA871EA, 0x49C266, 0x3DE064, 0x83DD97, 0x973FA3,
    0xFD9443, 0x8C860D, 0xDE4131, 0x9D3992, 0x8C70DD, 0xE7B717, 0x3BDF08, 0x2B3715, 0xA0805C,
    0x93805A, 0x921110, 0xD8E80F, 0xAF806C, 0x4BFFDB, 0x0F9038, 0x761859, 0x15A562, 0xBBCB61,
    0xB989C7, 0xBD4010, 0x04F2D2, 0x277549, 0xF6B6EB, 0xBB22DB, 0xAA140A, 0x2F2689, 0x768364,
    0x333B09, 0x1A940E, 0xAA3A51, 0xC2A31D, 0xAEEDAF, 0x12265C, 0x4DC26D, 0x9C7A2D, 0x9756C0,
    0x833F03, 0xF6F009, 0x8C402B, 0x99316D, 0x07B439, 0x15200C, 0x5BC3D8, 0xC492F5, 0x4BADC6,
    0xA5CA4E, 0xCD37A7, 0x36A9E6, 0x9492AB, 0x6842DD, 0xDE6319, 0xEF8C76, 0x528B68, 0x37DBFC,
    0xABA1AE, 0x3115DF, 0xA1AE00, 0xDAFB0C, 0x664D64, 0xB705ED, 0x306529, 0xBF5657, 0x3AFF47,
    0xB9F96A, 0xF3BE75, 0xDF9328, 0x3080AB, 0xF68C66, 0x15CB04, 0x0622FA, 0x1DE4D9, 0xA4B33D,
    0x8F1B57, 0x09CD36, 0xE9424E, 0xA4BE13, 0xB52333, 0x1AAAF0, 0xA8654F, 0xA5C1D2, 0x0F3F0B,
    0xCD785B, 0x76F923, 0x048B7B, 0x721789, 0x53A6C6, 0xE26E6F, 0x00EBEF, 0x584A9B, 0xB7DAC4,
    0xBA66AA, 0xCFCF76, 0x1D02D1, 0x2DF1B1, 0xC1998C, 0x77ADC3, 0xDA4886, 0xA05DF7, 0xF480C6,
    0x2FF0AC, 0x9AECDD, 0xBC5C3F, 0x6DDED0, 0x1FC790, 0xB6DB2A, 0x3A25A3, 0x9AAF00, 0x9353AD,
    0x0457B6, 0xB42D29, 0x7E804B, 0xA707DA, 0x0EAA76, 0xA1597B, 0x2A1216, 0x2DB7DC, 0xFDE5FA,
    0xFEDB89, 0xFDBE89, 0x6C76E4, 0xFCA906, 0x70803E, 0x156E85, 0xFF87FD, 0x073E28, 0x336761,
    0x86182A, 0xEABD4D, 0xAFE7B3, 0x6E6D8F, 0x396795, 0x5BBF31, 0x48D784, 0x16DF30, 0x432DC7,
    0x356125, 0xCE70C9, 0xB8CB30, 0xFD6CBF, 0xA200A4, 0xE46C05, 0xA0DD5A, 0x476F21, 0xD21262,
    0x845CB9, 0x496170, 0xE0566B, 0x015299, 0x375550, 0xB7D51E, 0xC4F133, 0x5F6E13, 0xE4305D,
    0xA92E85, 0xC3B21D, 0x3632A1, 0xA4B708, 0xD4B1EA, 0x21F716, 0xE4698F, 0x77FF27, 0x80030C,
    0x2D408D, 0xA0CD4F, 0x99A520, 0xD3A2B3, 0x0A5D2F, 0x42F9B4, 0xCBDA11, 0xD0BE7D, 0xC1DB9B,
    0xBD17AB, 0x81A2CA, 0x5C6A08, 0x17552E, 0x550027, 0xF0147F, 0x8607E1, 0x640B14, 0x8D4196,
    0xDEBE87, 0x2AFDDA, 0xB6256B, 0x34897B, 0xFEF305, 0x9EBFB9, 0x4F6A68, 0xA82A4A, 0x5AC44F,
    0xBCF82D, 0x985AD7, 0x95C7F4, 0x8D4D0D, 0xA63A20, 0x5F57A4, 0xB13F14, 0x953880, 0x0120CC,
    0x86DD71, 0xB6DEC9, 0xF560BF, 0x11654D, 0x6B0701, 0xACB08C, 0xD0C0B2, 0x485551, 0x0EFB1E,
    0xC37295, 0x3B06A3, 0x3540C0, 0x7BDC06, 0xCC45E0, 0xFA294E, 0xC8CAD6, 0x41F3E8, 0xDE647C,
    0xD8649B, 0x31BED9, 0xC397A4, 0xD45877, 0xC5E369, 0x13DAF0, 0x3C3ABA, 0x461846, 0x5F7555,
    0xF5BDD2, 0xC6926E, 0x5D2EAC, 0xED440E, 0x423E1C, 0x87C461, 0xE9FD29, 0xF3D6E7, 0xCA7C22,
    0x35916F, 0xC5E008, 0x8DD7FF, 0xE26A6E, 0xC6FDB0, 0xC10893, 0x745D7C, 0xB2AD6B, 0x9D6ECD,
    0x7B723E, 0x6A11C6, 0xA9CFF7, 0xDF7329, 0xBAC9B5, 0x5100B7, 0x0DB2E2, 0x24BA74, 0x607DE5,
    0x8AD874, 0x2C150D, 0x0C1881, 0x94667E, 0x162901, 0x767A9F, 0xBEFDFD, 0xEF4556, 0x367ED9,
    0x13D9EC, 0xB9BA8B, 0xFC97C4, 0x27A831, 0xC36EF1, 0x36C594, 0x56A8D8, 0xB5A8B4, 0x0ECCCF,
    0x2D8912, 0x34576F, 0x89562C, 0xE3CE99, 0xB920D6, 0xAA5E6B, 0x9C2A3E, 0xCC5F11, 0x4A0BFD,
    0xFBF4E1, 0x6D3B8E, 0x2C86E2, 0x84D4E9, 0xA9B4FC, 0xD1EEEF, 0xC9352E, 0x61392F, 0x442138,
    0xC8D91B, 0x0AFC81, 0x6A4AFB, 0xD81C2F, 0x84B453, 0x8C994E, 0xCC2254, 0xDC552A, 0xD6C6C0,
    0x96190B, 0xB8701A, 0x649569, 0x605A26, 0xEE523F, 0x0F117F, 0x11B5F4, 0xF5CBFC, 0x2DBC34,
    0xEEBC34, 0xCC5DE8, 0x605EDD, 0x9B8E67, 0xEF3392, 0xB817C9, 0x9B5861, 0xBC57E1, 0xC68351,
    0x103ED8, 0x4871DD, 0xDD1C2D, 0xA118AF, 0x462C21, 0xD7F359, 0x987AD9, 0xC0549E, 0xFA864F,
    0xFC0656, 0xAE79E5, 0x362289, 0x22AD38, 0xDC9367, 0xAAE855, 0x382682, 0x9BE7CA, 0xA40D51,
    0xB13399, 0x0ED7A9, 0x480569, 0xF0B265, 0xA7887F, 0x974C88, 0x36D1F9, 0xB39221, 0x4A827B,
    0x21CF98, 0xDC9F40, 0x5547DC, 0x3A74E1, 0x42EB67, 0xDF9DFE, 0x5FD45E, 0xA4677B, 0x7AACBA,
    0xA2F655, 0x23882B, 0x55BA41, 0x086E59, 0x862A21, 0x834739, 0xE6E389, 0xD49EE5, 0x40FB49,
    0xE956FF, 0xCA0F1C, 0x8A59C5, 0x2BFA94, 0xC5C1D3, 0xCFC50F, 0xAE5ADB, 0x86C547, 0x624385,
    0x3B8621, 0x94792C, 0x876110, 0x7B4C2A, 0x1A2C80, 0x12BF43, 0x902688, 0x893C78, 0xE4C4A8,
    0x7BDBE5, 0xC23AC4, 0xEAF426, 0x8A67F7, 0xBF920D, 0x2BA365, 0xB1933D, 0x0B7CBD, 0xDC51A4,
    0x63DD27, 0xDDE169, 0x19949A, 0x9529A8, 0x28CE68, 0xB4ED09, 0x209F44, 0xCA984E, 0x638270,
    0x237C7E, 0x32B90F, 0x8EF5A7, 0xE75614, 0x08F121, 0x2A9DB5, 0x4D7E6F, 0x5119A5, 0xABF9B5,
    0xD6DF82, 0x61DD96, 0x023616, 0x9F3AC4, 0xA1A283, 0x6DED72, 0x7A8D39, 0xA9B882, 0x5C326B,
    0x5B2746, 0xED3400, 0x7700D2, 0x55F4FC, 0x4D5901, 0x8071E0,
)


# ------------------------------------------------ argument reduction: pi/2

# libm src/math/rem_pio2.rs
_EPS = float.fromhex("0x1p-52")
_TO_INT = 1.5 / _EPS
_INV_PIO2 = float.fromhex("0x1.45f306dc9c883p-1")    # 53 bits of 2/pi
_PIO2_1 = float.fromhex("0x1.921fb544p+0")           # first 33 bits of pi/2
_PIO2_1T = float.fromhex("0x1.0b4611a626331p-34")    # pi/2 - PIO2_1
_PIO2_2 = float.fromhex("0x1.0b4611a6p-34")          # second 33 bits of pi/2
_PIO2_2T = float.fromhex("0x1.3198a2e037073p-69")    # pi/2 - (PIO2_1+PIO2_2)
_PIO2_3 = float.fromhex("0x1.3198a2ep-69")           # third 33 bits of pi/2
_PIO2_3T = float.fromhex("0x1.b839a252049c1p-104")   # the remaining tail


def _medium(x: float, ix: int):
    """The `medium` closure of `rem_pio2` — |x| < 2^20 * (pi/2)."""
    f_n = (x * _INV_PIO2 + _TO_INT) - _TO_INT     # rint(x/(pi/2))
    n = _i32(f_n)
    r = x - f_n * _PIO2_1
    w = f_n * _PIO2_1T                            # 1st round, good to 85 bits
    y0 = r - w
    ey = (_bits(y0) >> 52) & 0x7FF
    ex = ix >> 20
    if ex - ey > 16:                              # 2nd round, good to 118 bits
        t = r
        w = f_n * _PIO2_2
        r = t - w
        w = f_n * _PIO2_2T - ((t - r) - w)
        y0 = r - w
        ey = (_bits(y0) >> 52) & 0x7FF
        if ex - ey > 49:                          # 3rd round, covers all cases
            t = r
            w = f_n * _PIO2_3
            r = t - w
            w = f_n * _PIO2_3T - ((t - r) - w)
            y0 = r - w
    return n, y0, (r - y0) - w


def _rem_pio2(x: float):
    """`x` reduced to `n` quarter-turns plus a tail `y0 + y1`, |y| < pi/4.

    The caller handles |x| <~ pi/4 itself; this routine never sees it.
    """
    x1p24 = float.fromhex("0x1p24")
    b = _bits(x)
    sign = b >> 63
    ix = (b >> 32) & 0x7FFFFFFF

    if ix <= 0x400F6A7A:                          # |x| <~ 5pi/4
        if (ix & 0xFFFFF) == 0x921FB:             # |x| ~= pi/2 or 2pi/2
            return _medium(x, ix)                 # cancellation — use `medium`
        if ix <= 0x4002D97C:                      # |x| <~ 3pi/4
            if sign == 0:
                z = x - _PIO2_1
                y0 = z - _PIO2_1T
                return 1, y0, (z - y0) - _PIO2_1T
            z = x + _PIO2_1
            y0 = z + _PIO2_1T
            return -1, y0, (z - y0) + _PIO2_1T
        if sign == 0:
            z = x - 2.0 * _PIO2_1
            y0 = z - 2.0 * _PIO2_1T
            return 2, y0, (z - y0) - 2.0 * _PIO2_1T
        z = x + 2.0 * _PIO2_1
        y0 = z + 2.0 * _PIO2_1T
        return -2, y0, (z - y0) + 2.0 * _PIO2_1T

    if ix <= 0x401C463B:                          # |x| <~ 9pi/4
        if ix <= 0x4015FDBC:                      # |x| <~ 7pi/4
            if ix == 0x4012D97C:                  # |x| ~= 3pi/2
                return _medium(x, ix)
            if sign == 0:
                z = x - 3.0 * _PIO2_1
                y0 = z - 3.0 * _PIO2_1T
                return 3, y0, (z - y0) - 3.0 * _PIO2_1T
            z = x + 3.0 * _PIO2_1
            y0 = z + 3.0 * _PIO2_1T
            return -3, y0, (z - y0) + 3.0 * _PIO2_1T
        if ix == 0x401921FB:                      # |x| ~= 4pi/2
            return _medium(x, ix)
        if sign == 0:
            z = x - 4.0 * _PIO2_1
            y0 = z - 4.0 * _PIO2_1T
            return 4, y0, (z - y0) - 4.0 * _PIO2_1T
        z = x + 4.0 * _PIO2_1
        y0 = z + 4.0 * _PIO2_1T
        return -4, y0, (z - y0) + 4.0 * _PIO2_1T

    if ix < 0x413921FB:                           # |x| < 2^20*(pi/2), medium
        return _medium(x, ix)

    if ix >= 0x7FF00000:                          # inf or NaN
        y0 = x - x
        return 0, y0, y0

    # z = scalbn(|x|, -ilogb(x) + 23), then split into three 24-bit pieces.
    ui = (b & 0x000FFFFFFFFFFFFF) | ((0x3FF + 23) << 52)
    z = _f(ui)
    tx = [0.0, 0.0, 0.0]
    for i in range(2):
        tx[i] = float(_i32(z))
        z = (z - tx[i]) * x1p24
    tx[2] = z
    i = 2
    while i != 0 and tx[i] == 0.0:                # skip zero terms
        i -= 1
    ty = [0.0, 0.0, 0.0]
    n = _rem_pio2_large(tx[:i + 1], ty, (ix >> 20) - (0x3FF + 23), 1)
    if sign != 0:
        return -n, -ty[0], -ty[1]
    return n, ty[0], ty[1]


# libm src/math/rem_pio2_large.rs — pi/2 in 24-bit chunks.
_PIO2_CHUNKS = (
    float.fromhex("0x1.921fb4p+0"),
    float.fromhex("0x1.4442dp-24"),
    float.fromhex("0x1.846988p-48"),
    float.fromhex("0x1.8cc516p-72"),
    float.fromhex("0x1.01b838p-96"),
    float.fromhex("0x1.a25204p-120"),
    float.fromhex("0x1.382228p-145"),
    float.fromhex("0x1.9f31dp-169"),
)
_INIT_JK = (3, 4, 4, 6)


def _rem_pio2_large(x, y, e0: int, prec: int) -> int:
    """The last three digits of N with `y = x - N*pi/2`, so that |y| < pi/2.

    `x` holds the argument split into 24-bit pieces; `e0` is the exponent of
    `x[0]`. The routine multiplies by 2/pi from the IPIO2 table and drops the
    part of the product known to be a multiple of 8.
    """
    x1p24 = float.fromhex("0x1p24")
    x1p_24 = float.fromhex("0x1p-24")
    nx = len(x)
    f = [0.0] * 20
    fq = [0.0] * 20
    q = [0.0] * 20
    iq = [0] * 20

    jk = _INIT_JK[prec]
    jp = jk
    jx = nx - 1
    jv = (e0 - 3) // 24 if e0 - 3 >= 0 else -((3 - e0) // 24)   # Rust `/` truncates
    if jv < 0:
        jv = 0
    q0 = e0 - 24 * (jv + 1)

    # f[0..jx+jk] = IPIO2[jv-jx .. jv+jk], zero-padded on the left.
    j = jv - jx
    for i in range(jx + jk + 1):
        f[i] = 0.0 if j < 0 else float(_IPIO2[j])
        j += 1

    for i in range(jk + 1):                       # q[0..jk] = x * f
        fw = 0.0
        for jj in range(jx + 1):
            fw += x[jj] * f[jx + i - jj]
        q[i] = fw

    jz = jk
    while True:
        # distill q[] into iq[] in reverse
        i = 0
        z = q[jz]
        for jj in range(jz, 0, -1):
            fw = float(_i32(x1p_24 * z))
            iq[i] = _i32(z - x1p24 * fw)
            z = q[jj - 1] + fw
            i += 1

        z = math.ldexp(z, q0)                     # actual value of z
        z -= 8.0 * _floor(z * 0.125)              # trim off the integer >= 8
        n = _i32(z)
        z -= float(n)
        ih = 0
        if q0 > 0:                                # iq[jz-1] decides n
            i = iq[jz - 1] >> (24 - q0)
            n += i
            iq[jz - 1] -= i << (24 - q0)
            ih = iq[jz - 1] >> (23 - q0)
        elif q0 == 0:
            ih = iq[jz - 1] >> 23
        elif z >= 0.5:
            ih = 2

        if ih > 0:                                # q > 0.5
            n += 1
            carry = 0
            for i in range(jz):                   # compute 1 - q
                jj = iq[i]
                if carry == 0:
                    if jj != 0:
                        carry = 1
                        iq[i] = 0x1000000 - jj
                else:
                    iq[i] = 0xFFFFFF - jj
            if q0 > 0:                            # rare: 1 chance in 12
                if q0 == 1:
                    iq[jz - 1] &= 0x7FFFFF
                elif q0 == 2:
                    iq[jz - 1] &= 0x3FFFFF
            if ih == 2:
                z = 1.0 - z
                if carry != 0:
                    z -= math.ldexp(1.0, q0)

        if z == 0.0:                              # is a recomputation needed?
            jj = 0
            for i in range(jz - 1, jk - 1, -1):
                jj |= iq[i]
            if jj == 0:
                k = 1
                while iq[jk - k] == 0:
                    k += 1                        # k = number of terms needed
                for i in range(jz + 1, jz + k + 1):
                    f[jx + i] = float(_IPIO2[jv + i])
                    fw = 0.0
                    for jj2 in range(jx + 1):
                        fw += x[jj2] * f[jx + i - jj2]
                    q[i] = fw
                jz += k
                continue
        break

    if z == 0.0:                                  # chop off the zero terms
        jz -= 1
        q0 -= 24
        while iq[jz] == 0:
            jz -= 1
            q0 -= 24
    else:                                         # break z into 24-bit pieces
        z = math.ldexp(z, -q0)
        if z >= x1p24:
            fw = float(_i32(x1p_24 * z))
            iq[jz] = _i32(z - x1p24 * fw)
            jz += 1
            q0 += 24
            iq[jz] = _i32(fw)
        else:
            iq[jz] = _i32(z)

    fw = math.ldexp(1.0, q0)                      # integer chunks back to float
    for i in range(jz, -1, -1):
        q[i] = fw * float(iq[i])
        fw *= x1p_24

    for i in range(jz, -1, -1):                   # PIO2[0..jp] * q[jz..0]
        fw = 0.0
        k = 0
        while k <= jp and k <= jz - i:
            fw += _PIO2_CHUNKS[k] * q[i + k]
            k += 1
        fq[jz - i] = fw

    # compress fq[] into y[]. Only prec == 1 (53-bit) has a caller here.
    fw = 0.0
    for i in range(jz, -1, -1):
        fw += fq[i]
    y[0] = fw if ih == 0 else -fw
    fw = fq[0] - fw
    for i in range(1, jz + 1):
        fw += fq[i]
    y[1] = fw if ih == 0 else -fw
    return n & 7


# ------------------------------------------------------------- the front ends

def sin(x: float) -> float:
    """`libm::sin` — the sine of `x` radians."""
    x = float(x)
    x1p120 = float.fromhex("0x1p120")
    ix = _hi(x) & 0x7FFFFFFF
    if ix <= 0x3FE921FB:                          # |x| <~ pi/4
        if ix < 0x3E500000:                       # |x| < 2^-26
            _ = x / x1p120 if ix < 0x00100000 else x + x1p120   # raise inexact
            return x
        return _k_sin(x, 0.0, 0)
    if ix >= 0x7FF00000:                          # sin(inf or NaN) is NaN
        return x - x
    n, y0, y1 = _rem_pio2(x)
    n &= 3
    if n == 0:
        return _k_sin(y0, y1, 1)
    if n == 1:
        return _k_cos(y0, y1)
    if n == 2:
        return -_k_sin(y0, y1, 1)
    return -_k_cos(y0, y1)


def cos(x: float) -> float:
    """`libm::cos` — the cosine of `x` radians."""
    x = float(x)
    ix = _hi(x) & 0x7FFFFFFF
    if ix <= 0x3FE921FB:                          # |x| <~ pi/4
        if ix < 0x3E46A09E:                       # |x| < 2^-27 * sqrt(2)
            if _i32(x) == 0:
                return 1.0
        return _k_cos(x, 0.0)
    if ix >= 0x7FF00000:                          # cos(inf or NaN) is NaN
        return x - x
    n, y0, y1 = _rem_pio2(x)
    n &= 3
    if n == 0:
        return _k_cos(y0, y1)
    if n == 1:
        return -_k_sin(y0, y1, 1)
    if n == 2:
        return -_k_cos(y0, y1)
    return _k_sin(y0, y1, 1)


def tan(x: float) -> float:
    """`libm::tan` — the tangent of `x` radians."""
    x = float(x)
    x1p120 = float.fromhex("0x1p120")
    ix = _hi(x) & 0x7FFFFFFF
    if ix <= 0x3FE921FB:                          # |x| <~ pi/4
        if ix < 0x3E400000:                       # |x| < 2^-27
            _ = x / x1p120 if ix < 0x00100000 else x + x1p120   # raise inexact
            return x
        return _k_tan(x, 0.0, 0)
    if ix >= 0x7FF00000:                          # tan(inf or NaN) is NaN
        return x - x
    n, y0, y1 = _rem_pio2(x)
    return _k_tan(y0, y1, n & 1)


# libm src/math/{asin,acos}.rs — the shared rational R(z).
_PIO2_HI = float.fromhex("0x1.921fb54442d18p+0")
_PIO2_LO = float.fromhex("0x1.1a62633145c07p-54")
_PS0 = float.fromhex("0x1.5555555555555p-3")
_PS1 = float.fromhex("-0x1.4d61203eb6f7dp-2")
_PS2 = float.fromhex("0x1.9c1550e884455p-3")
_PS3 = float.fromhex("-0x1.48228b5688f3bp-5")
_PS4 = float.fromhex("0x1.9efe07501b288p-11")
_PS5 = float.fromhex("0x1.23de10dfdf709p-15")
_QS1 = float.fromhex("-0x1.33a271c8a2d4bp+1")
_QS2 = float.fromhex("0x1.02ae59c598ac8p+1")
_QS3 = float.fromhex("-0x1.6066c1b8d0159p-1")
_QS4 = float.fromhex("0x1.3b8c5b12e9282p-4")
_X1P_120 = float.fromhex("0x1p-120")


def _comp_r(z: float) -> float:
    p = z * (_PS0 + z * (_PS1 + z * (_PS2 + z * (_PS3 + z * (_PS4 + z * _PS5)))))
    q = 1.0 + z * (_QS1 + z * (_QS2 + z * (_QS3 + z * _QS4)))
    return p / q


def _with_set_low_word(x: float, lo: int) -> float:
    return _f((_bits(x) & 0xFFFFFFFF00000000) | (lo & 0xFFFFFFFF))


def asin(x: float) -> float:
    """`libm::asin` — the arcsine of `x`, in radians. NaN outside [-1, 1]."""
    x = float(x)
    hx = _hi(x)
    ix = hx & 0x7FFFFFFF
    if ix >= 0x3FF00000:                          # |x| >= 1, or NaN
        if ((ix - 0x3FF00000) | _lo(x)) == 0:     # asin(+-1) = +-pi/2
            return x * _PIO2_HI + _X1P_120
        return _NAN                               # Rust `0.0 / (x - x)`
    if ix < 0x3FE00000:                           # |x| < 0.5
        if 0x00100000 <= ix < 0x3E500000:
            return x
        return x + x * _comp_r(x * x)
    z = (1.0 - abs(x)) * 0.5                      # 1 > |x| >= 0.5
    s = math.sqrt(z)
    r = _comp_r(z)
    if ix >= 0x3FEF3333:                          # |x| > 0.975
        x = _PIO2_HI - (2.0 * (s + s * r) - _PIO2_LO)
    else:
        fl = _with_set_low_word(s, 0)             # fl + c = sqrt(z)
        c = (z - fl * fl) / (s + fl)
        x = 0.5 * _PIO2_HI - (2.0 * s * r - (_PIO2_LO - 2.0 * c)
                              - (0.5 * _PIO2_HI - 2.0 * fl))
    return -x if hx >> 31 != 0 else x


def acos(x: float) -> float:
    """`libm::acos` — the arccosine of `x`, in radians. NaN outside [-1, 1]."""
    x = float(x)
    hx = _hi(x)
    ix = hx & 0x7FFFFFFF
    if ix >= 0x3FF00000:                          # |x| >= 1, or NaN
        if ((ix - 0x3FF00000) | _lo(x)) == 0:     # acos(1) = 0, acos(-1) = pi
            if (hx >> 31) != 0:
                return 2.0 * _PIO2_HI + _X1P_120
            return 0.0
        return _NAN                               # Rust `0.0 / (x - x)`
    if ix < 0x3FE00000:                           # |x| < 0.5
        if ix <= 0x3C600000:                      # |x| < 2^-57
            return _PIO2_HI + _X1P_120
        return _PIO2_HI - (x - (_PIO2_LO - x * _comp_r(x * x)))
    if (hx >> 31) != 0:                           # x < -0.5
        z = (1.0 + x) * 0.5
        s = math.sqrt(z)
        w = _comp_r(z) * s - _PIO2_LO
        return 2.0 * (_PIO2_HI - (s + w))
    z = (1.0 - x) * 0.5                           # x > 0.5
    s = math.sqrt(z)
    df = _f(_bits(s) & 0xFFFFFFFF00000000)
    c = (z - df * df) / (s + df)
    w = _comp_r(z) * s + c
    return 2.0 * (df + w)


# libm src/math/atan.rs
_ATANHI = (
    float.fromhex("0x1.dac670561bb4fp-2"),        # atan(0.5) high
    float.fromhex("0x1.921fb54442d18p-1"),        # atan(1.0) high
    float.fromhex("0x1.f730bd281f69bp-1"),        # atan(1.5) high
    float.fromhex("0x1.921fb54442d18p+0"),        # atan(inf) high
)
_ATANLO = (
    float.fromhex("0x1.a2b7f222f65e2p-56"),       # atan(0.5) low
    float.fromhex("0x1.1a62633145c07p-55"),       # atan(1.0) low
    float.fromhex("0x1.007887af0cbbdp-56"),       # atan(1.5) low
    float.fromhex("0x1.1a62633145c07p-54"),       # atan(inf) low
)
_AT = (
    float.fromhex("0x1.555555555550dp-2"),
    float.fromhex("-0x1.999999998ebc4p-3"),
    float.fromhex("0x1.24924920083ffp-3"),
    float.fromhex("-0x1.c71c6fe231671p-4"),
    float.fromhex("0x1.745cdc54c206ep-4"),
    float.fromhex("-0x1.3b0f2af749a6dp-4"),
    float.fromhex("0x1.10d66a0d03d51p-4"),
    float.fromhex("-0x1.dde2d52defd9ap-5"),
    float.fromhex("0x1.97b4b24760debp-5"),
    float.fromhex("-0x1.2b4442c6a6c2fp-5"),
    float.fromhex("0x1.0ad3ae322da11p-6"),
)
# `f64::from_bits(0x0380_0000)` — a subnormal ~5e-316 added only to raise the
# inexact flag; it cannot change the result of the addition it appears in.
_ATAN_INEXACT = _f(0x03800000)


def atan(x: float) -> float:
    """`libm::atan` — the arctangent of `x`, in radians, in [-pi/2, pi/2]."""
    x = float(x)
    ix = _hi(x)
    sign = ix >> 31
    ix &= 0x7FFFFFFF
    if ix >= 0x44100000:                          # |x| >= 2^66
        if x != x:
            return x
        z = _ATANHI[3] + _ATAN_INEXACT
        return -z if sign != 0 else z

    if ix < 0x3FDC0000:                           # |x| < 0.4375
        if ix < 0x3E400000:                       # |x| < 2^-27
            return x
        idx = -1
    else:
        x = abs(x)
        if ix < 0x3FF30000:                       # |x| < 1.1875
            if ix < 0x3FE60000:                   # 7/16 <= |x| < 11/16
                x = (2.0 * x - 1.0) / (2.0 + x)
                idx = 0
            else:                                 # 11/16 <= |x| < 19/16
                x = (x - 1.0) / (x + 1.0)
                idx = 1
        elif ix < 0x40038000:                     # |x| < 2.4375
            x = (x - 1.5) / (1.0 + 1.5 * x)
            idx = 2
        else:                                     # 2.4375 <= |x| < 2^66
            x = -1.0 / x
            idx = 3

    z = x * x
    w = z * z
    # the sum over AT[i]*z^(i+1) split into an odd and an even polynomial
    s1 = z * (_AT[0] + w * (_AT[2] + w * (_AT[4] + w * (_AT[6] + w * (_AT[8] + w * _AT[10])))))
    s2 = w * (_AT[1] + w * (_AT[3] + w * (_AT[5] + w * (_AT[7] + w * _AT[9]))))
    if idx < 0:
        return x - x * (s1 + s2)
    z = _ATANHI[idx] - (x * (s1 + s2) - _ATANLO[idx] - x)
    return -z if sign != 0 else z


# libm src/math/atan2.rs
_PI = float.fromhex("0x1.921fb54442d18p+1")
_PI_LO = float.fromhex("0x1.1a62633145c07p-53")


def atan2(y: float, x: float) -> float:
    """`libm::atan2` — the arctangent of `y/x`, in radians, in [-pi, pi]."""
    y = float(y)
    x = float(x)
    if x != x or y != y:
        return x + y
    ix = _hi(x)
    lx = _lo(x)
    iy = _hi(y)
    ly = _lo(y)
    if (((ix - 0x3FF00000) & 0xFFFFFFFF) | lx) == 0:        # x == 1.0
        return atan(y)
    m = ((iy >> 31) & 1) | ((ix >> 30) & 2)                 # 2*sign(x) + sign(y)
    ix &= 0x7FFFFFFF
    iy &= 0x7FFFFFFF

    if (iy | ly) == 0:                            # y == 0
        if m in (0, 1):
            return y                              # atan(+-0, +anything) = +-0
        return _PI if m == 2 else -_PI
    if (ix | lx) == 0:                            # x == 0
        return -_PI / 2.0 if m & 1 else _PI / 2.0
    if ix == 0x7FF00000:                          # x is infinite
        if iy == 0x7FF00000:
            if m == 0:
                return _PI / 4.0
            if m == 1:
                return -_PI / 4.0
            if m == 2:
                return 3.0 * _PI / 4.0
            return -3.0 * _PI / 4.0
        if m == 0:
            return 0.0
        if m == 1:
            return -0.0
        return _PI if m == 2 else -_PI
    if ((ix + (64 << 20)) & 0xFFFFFFFF) < iy or iy == 0x7FF00000:   # |y/x| > 2^64
        return -_PI / 2.0 if m & 1 else _PI / 2.0

    # z = atan(|y/x|), without a spurious underflow
    if (m & 2) and ((iy + (64 << 20)) & 0xFFFFFFFF) < ix:
        z = 0.0                                   # |y/x| < 2^-64 and x < 0
    else:
        z = atan(abs(y / x))
    if m == 0:
        return z
    if m == 1:
        return -z
    if m == 2:
        return _PI - (z - _PI_LO)
    return (z - _PI_LO) - _PI


# ---------------------------------------------------------------- sinpi, cospi

_PI_SPLIT_HI = float.fromhex("0x1.921fb5p+1")            # the leading 25 bits of pi
_PI_SPLIT_LO = float.fromhex("0x1.110b4611a6263p-25")    # pi - _PI_SPLIT_HI


def _reduce_pi(x: float):
    """`(quadrant, sin(pi y), cos(pi y), y)` for a finite `x`, where
    `|x| = quadrant / 2 + y` modulo 2 and `|y| <= 1/4`. The reduction is exact."""
    r = math.fmod(abs(x), 2.0)
    k = math.floor(2.0 * r + 0.5)
    y = r - k * 0.5
    # pi y as h + l
    yh = _zero_low_word(y)
    yl = y - yh
    h0 = yh * _PI_SPLIT_HI
    l0 = yh * _PI_SPLIT_LO + yl * _PI
    h = h0 + l0
    l = l0 - (h - h0)
    sh, ch = sin(h), cos(h)
    return k & 3, sh + l * ch, ch - l * sh, y


def sinpi(x: float) -> float:
    """`sin(pi x)`: the sine of an angle in half turns. `sinpi(+-n) = +-0` for an
    integer `n`; NaN for an infinity."""
    if not math.isfinite(x):
        return _NAN
    q, s, c, y = _reduce_pi(x)
    if q == 2 and y == 0.0:
        v = 0.0
    else:
        v = (s, c, -s, -c)[q]
    return -v if math.copysign(1.0, x) < 0 else v


def cospi(x: float) -> float:
    """`cos(pi x)`: the cosine of an angle in half turns. `cospi(n + 1/2) = +0` for
    an integer `n`; NaN for an infinity."""
    if not math.isfinite(x):
        return _NAN
    q, s, c, y = _reduce_pi(x)
    if q & 1 and y == 0.0:
        return 0.0
    return (c, -s, -c, s)[q]
