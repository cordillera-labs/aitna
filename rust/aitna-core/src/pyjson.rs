//! CPython-`repr` float presentation for the IR wire.
//!
//! The canonical `aitna_ir` wire is minted by the Python reference with
//! `json.dumps(sort_keys=True, indent=2, ensure_ascii=False)`, so every float in
//! it is rendered by CPython's `float.__repr__` (`float_repr_style` "short":
//! David Gay shortest-round-trip digits, then `format_float_short` in `'r'`
//! mode). `serde_json`'s default formatter also emits shortest-round-trip
//! digits, but PRESENTS them differently in two bands, so the two disagree
//! byte-for-byte even though the value is identical:
//!
//! | value    | CPython `json.dumps` | serde_json default |
//! |----------|----------------------|--------------------|
//! | `1e-4`   | `0.0001`             | `0.0001`           |
//! | `1e-5`   | `1e-05`              | `0.00001`          |
//! | `1e-6`   | `1e-06`              | `1e-6`             |
//! | `1e-16`  | `1e-16`              | `1e-16`            |
//! | `1e16`   | `1e+16`              | `1e+16`            |
//!
//! CPython's rule (verified against CPython 3 across the decade boundaries,
//! and locked by the boundary table in `tests/pyjson_float.rs`) is, for a
//! finite float whose shortest round-trip form is `d.ddd × 10^exp10`:
//!
//! * **positional** when `-4 <= exp10 < 16` — i.e. when the decimal point sits
//!   at position `decpt = exp10 + 1` with `-3 <= decpt <= 16`; CPython's
//!   `format_float_short` goes exponential iff `decpt <= -4 || decpt > 16`.
//!   The positional form ALWAYS carries a fractional part (`Py_DTSF_ADD_DOT_0`),
//!   so an integral float is `1.0`, never `1`.
//! * **exponential** otherwise, with an EXPLICIT exponent sign and a MINIMUM of
//!   two exponent digits (`1e-05`, `1e+16`), zero-padded on the left.
//!
//! This module changes ONLY that presentation — it does not generate digits.
//! The digits come from `serde_json`'s own `Formatter::write_f64`, which is
//! already digit-exact with CPython (every committed golden round-trips through
//! it). That sourcing is load-bearing, not incidental: shortest-round-trip is
//! ambiguous when a `f64` sits exactly halfway between two shortest decimal
//! strings (e.g. `0x1.30d74fb55d062p+49`, whose exact value ends `…876.25`).
//! CPython's David Gay `dtoa` breaks that tie to EVEN (`670352580196876.2`);
//! Rust `std`'s own float formatter (`{}` / `{:e}`) breaks it AWAY FROM ZERO
//! (`670352580196876.3`). Using `{:e}` here would trade the formatting bug for
//! a digit bug on ~0.1% of random f64s — see the tie table in
//! `tests/pyjson_float.rs`.
//!
//! Non-finite floats never reach here on the wire path: `serde_json` maps NaN
//! and ±Infinity to `null` before calling the formatter (CPython instead writes
//! the non-standard `NaN` / `Infinity` tokens — a separate, pre-existing
//! divergence that no IR value can currently reach).

use std::io;

use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter};

/// Render `v` exactly as CPython's `repr(float)` / `json.dumps` would.
///
/// `serde_json`'s shortest-round-trip digits, re-presented with CPython's
/// positional-vs-exponential threshold and two-digit exponent padding.
pub fn py_repr_f64(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }

    // serde_json's digits. Its LAYOUT is deliberately not assumed — this parses
    // the general JSON number grammar (`[-]int[.frac][e[+-]exp]`) so a future
    // serde_json that switches between positional and exponential, or pads its
    // exponent differently, changes nothing here.
    let mut raw = Vec::with_capacity(32);
    CompactFormatter
        .write_f64(&mut raw, v)
        .expect("writing to a Vec cannot fail");
    let raw = String::from_utf8(raw).expect("serde_json emits ASCII digits");

    let neg = raw.starts_with('-');
    let sign = if neg { "-" } else { "" };
    let body = &raw[usize::from(neg)..];
    let (body, exp): (&str, i32) = match body.find(['e', 'E']) {
        Some(i) => (
            &body[..i],
            body[i + 1..]
                .trim_start_matches('+')
                .parse()
                .expect("JSON number exponent"),
        ),
        None => (body, 0),
    };
    let (int_part, frac_part) = body.split_once('.').unwrap_or((body, ""));

    // `value = 0.<int_part><frac_part> × 10^decpt`, then normalize to
    // `d.ddd × 10^exp10` by dropping leading zeros (`exp10 = decpt - 1`).
    let all: String = format!("{int_part}{frac_part}");
    let decpt = int_part.len() as i32 + exp;
    let lead = all.len() - all.trim_start_matches('0').len();
    let digits = all.trim_start_matches('0').trim_end_matches('0');
    let (digits, exp10) = if digits.is_empty() {
        ("0", 0) // ±0.0 — CPython prints `0.0` / `-0.0`
    } else {
        (digits, decpt - lead as i32 - 1)
    };
    let ndig = digits.len() as i32;

    let mut out = String::with_capacity(digits.len() + 8);
    out.push_str(sign);
    if (-4..16).contains(&exp10) {
        // Positional, always with a fractional part.
        if exp10 < 0 {
            out.push_str("0.");
            for _ in 0..(-exp10 - 1) {
                out.push('0');
            }
            out.push_str(digits);
        } else {
            let intlen = exp10 + 1;
            if ndig <= intlen {
                out.push_str(digits);
                for _ in 0..(intlen - ndig) {
                    out.push('0');
                }
                out.push_str(".0");
            } else {
                out.push_str(&digits[..intlen as usize]);
                out.push('.');
                out.push_str(&digits[intlen as usize..]);
            }
        }
    } else {
        // Exponential: `d[.ddd]e{+,-}NN`, exponent zero-padded to >= 2 digits.
        out.push_str(&digits[..1]);
        if ndig > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exp10 < 0 { '-' } else { '+' });
        let abs = exp10.unsigned_abs();
        if abs < 10 {
            out.push('0');
        }
        out.push_str(&abs.to_string());
    }
    out
}

/// `serde_json::ser::PrettyFormatter` (2-space indent) with CPython float
/// presentation — the byte-exact match for
/// `json.dumps(sort_keys=True, indent=2, ensure_ascii=False)`.
///
/// Every structural method delegates to the wrapped `PrettyFormatter`; only
/// `write_f64` is overridden. (`write_f32` is deliberately left at the default:
/// the IR wire is `f64`-only, and an `f32`'s shortest form is not CPython's.)
pub struct PyPrettyFormatter<'a> {
    inner: PrettyFormatter<'a>,
}

impl Default for PyPrettyFormatter<'_> {
    fn default() -> Self {
        PyPrettyFormatter {
            inner: PrettyFormatter::with_indent(b"  "),
        }
    }
}

impl Formatter for PyPrettyFormatter<'_> {
    fn write_f64<W>(&mut self, writer: &mut W, value: f64) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        writer.write_all(py_repr_f64(value).as_bytes())
    }

    // ---- structural delegation to PrettyFormatter -------------------------
    fn begin_array<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.begin_array(w)
    }
    fn end_array<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.end_array(w)
    }
    fn begin_array_value<W>(&mut self, w: &mut W, first: bool) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.begin_array_value(w, first)
    }
    fn end_array_value<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.end_array_value(w)
    }
    fn begin_object<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.begin_object(w)
    }
    fn end_object<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.end_object(w)
    }
    fn begin_object_key<W>(&mut self, w: &mut W, first: bool) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.begin_object_key(w, first)
    }
    fn begin_object_value<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.begin_object_value(w)
    }
    fn end_object_value<W>(&mut self, w: &mut W) -> io::Result<()>
    where
        W: ?Sized + io::Write,
    {
        self.inner.end_object_value(w)
    }
}

/// `json.dumps(value, sort_keys=True, indent=2, ensure_ascii=False)` for an
/// already-built `serde_json::Value` (map keys are `BTreeMap`-sorted by
/// `Value`'s own representation, so `sort_keys` holds by construction).
pub fn dumps_pretty(value: &serde_json::Value) -> String {
    use serde::Serialize;
    let mut buf = Vec::with_capacity(1024);
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, PyPrettyFormatter::default());
    value
        .serialize(&mut ser)
        .expect("Value serializes to a Vec");
    String::from_utf8(buf).expect("serde_json emits UTF-8")
}
