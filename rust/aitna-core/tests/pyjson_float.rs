//! The IR wire's float presentation must be CPython's, byte-for-byte.
//!
//! The canonical wire is minted by the Python reference with
//! `json.dumps(sort_keys=True, indent=2, ensure_ascii=False)`, so every float on
//! it is rendered by `float.__repr__`. `serde_json`'s DEFAULT formatter emits
//! the same shortest-round-trip digits but presents them differently in two
//! bands, which silently breaks byte-exactness:
//!
//! * CPython goes exponential at `exp10 < -4`; serde_json holds positional one
//!   decade longer (`1e-05` vs `0.00001`);
//! * CPython pads the exponent to at least two digits (`1e-06`); serde_json
//!   writes `1e-6`.
//!
//! Every expectation below was MINTED from CPython `json.dumps` (never typed by
//! hand) — see the module doc of `aitna_core::pyjson` for the rule.

#![cfg(feature = "serde")]
// Several literals below (`9.999999999999999e15`, …) carry MORE digits than the
// nearest `f64`'s shortest form — deliberately: they are the values that round
// UP across a decade boundary before formatting, which is precisely the case a
// naive threshold gets wrong. Shortening them would delete the test.
#![allow(clippy::excessive_precision)]

use aitna_core::pyjson::{dumps_pretty, py_repr_f64};

fn check(table: &[(f64, &str)]) {
    let mut bad = Vec::new();
    for &(v, want) in table {
        let got = py_repr_f64(v);
        if got != want {
            bad.push(format!("  {v:e}: want {want:?}, got {got:?}"));
        }
        // Whatever we print must still parse back to the same bits — the
        // presentation change must not cost a round trip.
        let back: f64 = got.parse().expect("py_repr_f64 emits a parseable float");
        assert_eq!(
            back.to_bits(),
            v.to_bits(),
            "py_repr_f64({v:e}) = {got:?} does not round-trip"
        );
    }
    assert!(
        bad.is_empty(),
        "float presentation diverged from CPython:\n{}",
        bad.join("\n")
    );
}

/// The boundary table: both thresholds (`exp10 < -4` → exponential,
/// `exp10 >= 16` → exponential), exponent zero-padding, signed zero, integral
/// floats (`json.dumps(1.0)` is `1.0`, not `1`), the subnormal floor, the
/// finite ceiling, and three irrational-looking values lifted straight out of
/// the committed goldens.
#[test]
fn py_repr_matches_cpython_json_dumps_at_the_boundaries() {
    check(&[
        (1e-4f64, "0.0001"),
        (1e-5f64, "1e-05"),
        (9.9e-5f64, "9.9e-05"),
        (9.999999999999999e-5f64, "9.999999999999999e-05"),
        (1e-6f64, "1e-06"),
        (1e-7f64, "1e-07"),
        (1e-15f64, "1e-15"),
        (1e-16f64, "1e-16"),
        (1e-17f64, "1e-17"),
        (0.0f64, "0.0"),
        (-0.0f64, "-0.0"),
        (1.0f64, "1.0"),
        (-1.0f64, "-1.0"),
        (0.5f64, "0.5"),
        (0.1f64, "0.1"),
        (0.0001f64, "0.0001"),
        (0.001f64, "0.001"),
        (1e15f64, "1000000000000000.0"),
        (1e16f64, "1e+16"),
        (1.5e16f64, "1.5e+16"),
        (1e21f64, "1e+21"),
        (1e22f64, "1e+22"),
        (1e300f64, "1e+300"),
        (1e-300f64, "1e-300"),
        (1234567890123456.0f64, "1234567890123456.0"),
        (9999999999999998.0f64, "9999999999999998.0"),
        (123456789012345.0f64, "123456789012345.0"),
        // From `aitna/golden/ir_wire_postfreeze/` (cos/sin of right angles).
        (4.898587196589413e-17f64, "4.898587196589413e-17"),
        (1.1542024162330738e-17f64, "1.1542024162330738e-17"),
        (6.123233995736766e-17f64, "6.123233995736766e-17"),
        (-1e-5f64, "-1e-05"),
        (-1e-6f64, "-1e-06"),
        (-1.5e16f64, "-1.5e+16"),
        (5e-324f64, "5e-324"),
        (1.7976931348623157e308f64, "1.7976931348623157e+308"),
        (std::f64::consts::PI, "3.141592653589793"),
        (2.220446049250313e-16f64, "2.220446049250313e-16"),
    ]);
}

/// A decade sweep either side of BOTH thresholds, four mantissas each — so a
/// rule that is right at `1e-5` but wrong at `9.9e-5` cannot hide. Note
/// `9.999999999999999e15` and `9.999999999999999e18` round UP into the next
/// decade before formatting; CPython's expectations below already reflect that.
#[test]
fn py_repr_matches_cpython_json_dumps_across_the_threshold_decades() {
    check(&[
        (1e-9f64, "1e-09"),
        (1.5e-9f64, "1.5e-09"),
        (9.9e-9f64, "9.9e-09"),
        (9.999999999999999e-9f64, "9.999999999999999e-09"),
        (1e-8f64, "1e-08"),
        (1.5e-8f64, "1.5e-08"),
        (9.9e-8f64, "9.9e-08"),
        (9.999999999999999e-8f64, "1e-07"),
        (1e-7f64, "1e-07"),
        (1.5e-7f64, "1.5e-07"),
        (9.9e-7f64, "9.9e-07"),
        (9.999999999999999e-7f64, "1e-06"),
        (1e-6f64, "1e-06"),
        (1.5e-6f64, "1.5e-06"),
        (9.9e-6f64, "9.9e-06"),
        (9.999999999999999e-6f64, "9.999999999999999e-06"),
        (1e-5f64, "1e-05"),
        (1.5e-5f64, "1.5e-05"),
        (9.9e-5f64, "9.9e-05"),
        (9.999999999999999e-5f64, "9.999999999999999e-05"),
        (1e-4f64, "0.0001"),
        (1.5e-4f64, "0.00015"),
        (9.9e-4f64, "0.00099"),
        (9.999999999999999e-4f64, "0.0009999999999999998"),
        (1e-3f64, "0.001"),
        (1.5e-3f64, "0.0015"),
        (9.9e-3f64, "0.0099"),
        (9.999999999999999e-3f64, "0.009999999999999998"),
        (1e12f64, "1000000000000.0"),
        (1.5e12f64, "1500000000000.0"),
        (9.9e12f64, "9900000000000.0"),
        (9.999999999999999e12f64, "9999999999999.998"),
        (1e13f64, "10000000000000.0"),
        (1.5e13f64, "15000000000000.0"),
        (9.9e13f64, "99000000000000.0"),
        (9.999999999999999e13f64, "99999999999999.98"),
        (1e14f64, "100000000000000.0"),
        (1.5e14f64, "150000000000000.0"),
        (9.9e14f64, "990000000000000.0"),
        (9.999999999999999e14f64, "999999999999999.9"),
        (1e15f64, "1000000000000000.0"),
        (1.5e15f64, "1500000000000000.0"),
        (9.9e15f64, "9900000000000000.0"),
        (9.999999999999999e15f64, "1e+16"),
        (1e16f64, "1e+16"),
        (1.5e16f64, "1.5e+16"),
        (9.9e16f64, "9.9e+16"),
        (9.999999999999999e16f64, "9.999999999999998e+16"),
        (1e17f64, "1e+17"),
        (1.5e17f64, "1.5e+17"),
        (9.9e17f64, "9.9e+17"),
        (9.999999999999999e17f64, "9.999999999999999e+17"),
        (1e18f64, "1e+18"),
        (1.5e18f64, "1.5e+18"),
        (9.9e18f64, "9.9e+18"),
        (9.999999999999999e18f64, "1e+19"),
    ]);
}

/// SHORTEST-FORM TIES — the digit-generation gate, and the reason `py_repr_f64`
/// sources its digits from `serde_json` rather than from Rust `std`.
///
/// Each value below sits EXACTLY halfway between two equally-short decimal
/// strings (its exact binary value ends `…25`, `…125`, `…8125`, …), so
/// "shortest round-trip" alone does not pick one. CPython's David Gay `dtoa`
/// breaks the tie to EVEN; Rust `std`'s own float formatter (`{}` / `{:e}`)
/// breaks it AWAY FROM ZERO and would print the `.3` / `.13` / `.813` variant.
/// A 1,004,403-value randomized cross-check against CPython `json.dumps`
/// (uniform random bit patterns + decade sweeps) found 74 such ties with
/// `std`'s digits and ZERO with `serde_json`'s.
#[test]
fn py_repr_breaks_shortest_form_ties_the_way_cpython_does() {
    check(&[
        (670352580196876.2f64, "670352580196876.2"),
        (161834668665500.12f64, "161834668665500.12"),
        (-29489152302236.812f64, "-29489152302236.812"),
        (-254209913874244.62f64, "-254209913874244.62"),
        (1789658238703589.2f64, "1789658238703589.2"),
    ]);
}

/// The formatter is only a float change: the LAYOUT (2-space indent, key sort,
/// raw non-ASCII, spacing) still matches `json.dumps(sort_keys=True, indent=2,
/// ensure_ascii=False)`. Expectation minted from CPython.
#[test]
fn dumps_pretty_layout_matches_cpython_json_dumps() {
    let v: serde_json::Value = serde_json::json!({
        "z": [1e-5, 1.0, 0.0001, -0.0, 1e16],
        "a": {"nested": [], "obj": {}},
        "n": 7,
        "s": "über \"quoted\"\n",
        "t": true,
        "u": serde_json::Value::Null,
    });
    // python3 -c 'import json;print(json.dumps({...}, sort_keys=True, indent=2,
    //   ensure_ascii=False))'
    let want = "{\n  \"a\": {\n    \"nested\": [],\n    \"obj\": {}\n  },\n  \"n\": 7,\n  \"s\": \"über \\\"quoted\\\"\\n\",\n  \"t\": true,\n  \"u\": null,\n  \"z\": [\n    1e-05,\n    1.0,\n    0.0001,\n    -0.0,\n    1e+16\n  ]\n}";
    assert_eq!(dumps_pretty(&v), want);
}
