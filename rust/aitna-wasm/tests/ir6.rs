//! Host-target tests for the wasm entry points under the IR 6.0 DEVELOPMENT
//! SWITCH (`aitna_core::ir6`, `B-ZFIGHT` Part 2). The wasm build reads no
//! environment, so the host sets the switch with `ir6_set`; a parameter value
//! crosses `params_json` as a JSON number (INEXACT) or a rational string
//! (exact with the switch ON, ruling Q9). The release commit deletes the
//! switch and these tests with it.

use serde_json::Value;

const SRC: &str = "plate = shape {\n  param w: distance in 0.1..2 = 0.3\n  part p = box((0, 0, 0), (w, 0.1, 0.1))\n}\n";

fn ir(params: &str) -> Value {
    serde_json::from_str(&aitna_wasm::ir_wire(SRC, "plate.aitna", params, "").unwrap()).unwrap()
}

/// Each test runs on its own thread, and the switch is per thread, so this
/// setter does not leak into another test. It resets the switch on exit.
fn with_switch<R>(on: bool, f: impl FnOnce() -> R) -> R {
    aitna_wasm::ir6_set(on);
    let out = f();
    aitna_wasm::ir6_set(false);
    out
}

#[test]
fn ir6_set_turns_the_switch_on_for_the_module() {
    let env = with_switch(true, || {
        assert!(aitna_wasm::ir6_enabled());
        ir(r#"{"w": "1/2"}"#)
    });
    let asset = &env["asset"];
    assert_eq!(asset["aitna_ir"], 6, "{env}");
    assert_eq!(asset["aitna_ir_minor"], 0);
    // the rational string crosses exact and the wire writes it back
    assert_eq!(asset["param_values"]["w"], "1/2");
    assert!(!aitna_wasm::ir6_enabled(), "the switch is OFF again");
}

#[test]
fn a_rational_string_param_lowers_with_the_switch_off() {
    let env = with_switch(false, || ir(r#"{"w": "1/2"}"#));
    let asset = &env["asset"];
    assert_ne!(asset["aitna_ir"], 6, "{env}");
    assert_eq!(asset["param_values"]["w"], 0.5);
    // a JSON number stays the f64 it was
    let env = with_switch(false, || ir(r#"{"w": 0.25}"#));
    assert_eq!(env["asset"]["param_values"]["w"], 0.25);
}

#[test]
fn a_param_value_that_is_neither_a_number_nor_a_rational_is_refused() {
    let out = with_switch(false, || aitna_wasm::realize_glb(SRC, "plate.aitna", r#"{"w": true}"#, None, None));
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    assert!(review["error"].as_str().unwrap_or("").starts_with("params:"), "{review}");
}
