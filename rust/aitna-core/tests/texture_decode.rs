//! The image leaf's `decode:` and `filter:` keys and the R15 decode
//! elaboration (texture-sort plan §2.6), end to end through the evaluator and
//! the wire. The Python twins are `test_texture_decode` in
//! `aitna/bpy/test_eval.py` and `_test_image_leaf_wire` in `aitna/test_ir_wire.py`.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;
use aitna_core::ir4;
use serde_json::Value;

fn compile(src: &str) -> AssetIR {
    let prog = aitna_core::parse(src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "w" => Some(body),
            _ => None,
        })
        .expect("shape w");
    compile_static("w", body, src, None, &BTreeMap::new(), &prog).expect("compile")
}

fn one_finish(finish_body: &str, lets: &str) -> AssetIR {
    compile(&format!(
        "w = shape {{\n{lets}  part p = cube(1)\n  finish p with:{finish_body}\n}}\n"
    ))
}

/// The `TextureDef` record on `chan` of the first finish.
fn tex(ir: &AssetIR, chan: &str) -> Value {
    ir.finishes[0]["material"][chan].clone()
}

#[test]
fn an_image_only_at_roughness_infers_linear() {
    let ir = one_finish("material(roughness: texture(image: \"r.png\"))", "");
    let t = tex(&ir, "roughness");
    assert_eq!(t["decode"], "linear");
    assert_eq!(t["filter"], "linear");
}

#[test]
fn an_image_only_at_base_color_infers_srgb() {
    let ir = one_finish("material(base_color: texture(image: \"a.png\"))", "");
    assert_eq!(tex(&ir, "base_color")["decode"], "srgb");
    let ir = one_finish("texture(image: \"a.png\")", "");
    assert_eq!(tex(&ir, "base_color")["decode"], "srgb");
}

#[test]
fn a_named_image_follows_its_binding() {
    let ir = one_finish(
        "material(roughness: t)",
        "  let t = texture(image: \"r.png\")\n",
    );
    assert_eq!(tex(&ir, "roughness")["decode"], "linear");
}

#[test]
fn a_stated_decode_wins_and_the_filter_rides_the_leaf() {
    let ir = one_finish(
        "material(roughness: texture(image: \"r.png\", decode: srgb, filter: nearest))",
        "",
    );
    let t = tex(&ir, "roughness");
    assert_eq!(t["decode"], "srgb");
    assert_eq!(t["filter"], "nearest");
}

#[test]
fn a_pattern_leaf_keeps_a_null_decode() {
    let ir = one_finish("material(roughness: texture(pattern: noise, scale: 4))", "");
    assert!(tex(&ir, "roughness")["decode"].is_null());
}

#[test]
fn a_3x_wire_omits_decode_and_filter_when_the_slot_implies_them() {
    let ir = one_finish(
        "material(base_color: texture(image: \"a.png\"), roughness: texture(image: \"r.png\"))",
        "",
    );
    let wire = ir.try_to_wire().expect("representable");
    assert!(!wire.contains("\"decode\""), "{wire}");
    assert!(!wire.contains("\"filter\""), "{wire}");
}

#[test]
fn a_3x_wire_refuses_what_it_cannot_carry() {
    for (label, body, chan) in [
        (
            "filter: nearest",
            "material(base_color: texture(image: \"a.png\", filter: nearest))",
            "base_color",
        ),
        (
            "decode off the slot",
            "material(roughness: texture(image: \"r.png\", decode: srgb))",
            "roughness",
        ),
        (
            "decode off a colour slot",
            "material(emission: texture(image: \"e.png\", decode: linear))",
            "emission",
        ),
    ] {
        let ir = one_finish(body, "");
        let err = ir.try_to_wire().expect_err(label);
        assert!(
            err.contains(chan) && err.contains("AITNA_IR4"),
            "{label}: {err}"
        );
    }
}

#[test]
fn a_4_0_wire_carries_decode_and_filter() {
    let ir = one_finish(
        "material(roughness: texture(image: \"r.png\", filter: nearest))",
        "",
    );
    ir4::forced(true, || {
        let wire = ir.try_to_wire().expect("4.0 carries it");
        assert!(wire.contains("\"decode\": \"linear\""), "{wire}");
        assert!(wire.contains("\"filter\": \"nearest\""), "{wire}");
    });
}
