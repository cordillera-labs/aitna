//! Byte-exact transcendental gate — the NORMATIVE side of ruling Q-e.
//!
//! `aitna/golden/fmath_golden.json` pins one triple per case: the function, its
//! argument bit patterns, and the result bit pattern the `libm` crate returns.
//! The crate has no `sinpi` or `cospi`; for those two the normative side is
//! `aitna_core::fmath`, which builds them on the crate's `sin` and `cos`.
//! This suite MINTS that file (the Rust side is the algorithm source) and then
//! verifies it. `aitna/test_fmath.py` verifies the SAME file against
//! `aitna/fmath.py`, the pure-Python port. A case that disagrees on one bit
//! fails both suites.
//!
//! The comparison is on the 64-bit patterns, never on floats with a tolerance:
//! the contract is bit-exactness, and a tolerance would hide exactly the drift
//! this gate exists to catch.
//!
//! To regold deliberately (a `libm` version bump, or a new case row):
//!
//! ```text
//! REGOLD=1 cargo test -p aitna-core --test fmath_golden
//! ```
//!
//! Then run `python3 -m aitna.test_fmath` — Python must match the new bits with
//! no further edit. If it does not, the Python port is wrong; fix the port.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

fn golden_path() -> PathBuf {
    // CARGO_MANIFEST_DIR = <root>/rust/aitna-core
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/golden/fmath_golden.json")
}

fn bits(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(s, 16).expect("hex bit pattern"))
}

/// Apply one named function to its argument bit patterns.
fn apply(name: &str, args: &[String]) -> f64 {
    match name {
        "sin" => libm::sin(bits(&args[0])),
        "cos" => libm::cos(bits(&args[0])),
        "tan" => libm::tan(bits(&args[0])),
        "asin" => libm::asin(bits(&args[0])),
        "acos" => libm::acos(bits(&args[0])),
        "atan" => libm::atan(bits(&args[0])),
        "atan2" => libm::atan2(bits(&args[0]), bits(&args[1])),
        "sinpi" => aitna_core::fmath::sinpi(bits(&args[0])),
        "cospi" => aitna_core::fmath::cospi(bits(&args[0])),
        other => panic!("golden names an unknown function `{other}`"),
    }
}

/// A NaN result carries a payload no port must reproduce; only its NaN-ness is
/// the contract. Every other result compares on the exact bit pattern.
fn same(a: f64, want: &str) -> bool {
    let w = bits(want);
    if a.is_nan() && w.is_nan() {
        return true;
    }
    format!("{:016x}", a.to_bits()) == want.to_ascii_lowercase()
}

#[test]
fn fmath_matches_libm_bit_exact() {
    let path = golden_path();
    let txt = fs::read_to_string(&path).expect("aitna/golden/fmath_golden.json");
    let mut doc: Value = serde_json::from_str(&txt).expect("golden json");

    let regold = std::env::var("REGOLD").is_ok();
    let n = doc["cases"].as_array().expect("cases array").len();
    assert!(n >= 400, "expected the full case sweep, got {n}");

    let mut bad: Vec<String> = Vec::new();
    for i in 0..n {
        let name = doc["cases"][i]["fn"].as_str().expect("fn").to_string();
        let args: Vec<String> = doc["cases"][i]["args"]
            .as_array()
            .expect("args")
            .iter()
            .map(|v| v.as_str().expect("arg hex").to_string())
            .collect();
        let got = apply(&name, &args);
        let got_hex = format!("{:016x}", got.to_bits());
        if regold {
            doc["cases"][i]["want"] = Value::String(got_hex);
            continue;
        }
        let want = doc["cases"][i]["want"].as_str().expect("want");
        if !same(got, want) {
            bad.push(format!("  {name}({}) = {got_hex}, golden {want}", args.join(", ")));
        }
    }

    if regold {
        doc["libm_version"] = Value::String("0.2.16".to_string());
        let mut out = serde_json::to_string_pretty(&doc).expect("serialize");
        out.push('\n');
        fs::write(&path, out).expect("write golden");
        eprintln!("REGOLD: rewrote {n} cases in {}", path.display());
        return;
    }

    assert!(
        bad.is_empty(),
        "{} of {n} fmath goldens drifted from libm 0.2.16:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
