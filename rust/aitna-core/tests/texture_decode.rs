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
    let ir = one_finish("material(base_colour: texture(image: \"a.png\"))", "");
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
        "material(base_colour: texture(image: \"a.png\"), roughness: texture(image: \"r.png\"))",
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
            "material(base_colour: texture(image: \"a.png\", filter: nearest))",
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

// ---- `mix(a, b, mask: m)`: the `TexOp` value (texture-sort plan step 1) ----
// The Python twins are `test_mix_head` in `aitna/bpy/test_eval.py` and
// `_test_texop_wire` in `aitna/test_ir_wire.py`.

#[test]
fn a_mix_mask_infers_linear_and_an_operand_inherits_the_use() {
    let ir = one_finish(
        "material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: texture(image: \"m.png\")))",
        "",
    );
    let t = &ir.finishes[0]["material"]["base_color"];
    assert_eq!(t["args"][2]["decode"], "linear");
    let ir = one_finish(
        "material(base_colour: mix(texture(image: \"c.png\"), (0, 0, 1), mask: 0.5))",
        "",
    );
    assert_eq!(
        ir.finishes[0]["material"]["base_color"]["args"][0]["decode"],
        "srgb"
    );
}

#[test]
fn a_mix_evaluates_to_a_texop_with_its_args_in_order() {
    let ir = one_finish(
        "material(roughness: mix(texture(pattern: noise, scale: 3), 0.5, mask: (1, 0, 0)))",
        "",
    );
    let t = &ir.finishes[0]["material"]["roughness"];
    assert_eq!(t["$"], "TexOp");
    assert_eq!(t["op"], "mix");
    assert_eq!(t["args"][0]["pattern"], "noise");
    assert_eq!(t["args"][1], serde_json::json!(0.5));
    assert_eq!(t["args"][2], serde_json::json!([1.0, 0.0, 0.0]));
    // the bare-texture finish sugar paints base_color
    let ir = one_finish("mix(0.1, 0.9, mask: pattern(wave, scale: 8))", "");
    assert_eq!(ir.finishes[0]["material"]["base_color"]["$"], "TexOp");
}

#[test]
fn the_texture_tree_size_bound_refuses_a_deep_or_large_tree() {
    // The debug evaluator holds large stack frames, and the test refuses a tree
    // that nests 17 `mix` calls, so run on a thread with a generous stack.
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(size_bound_body)
        .unwrap()
        .join()
        .unwrap();
}

fn size_bound_body() {
    let chain = |k: usize| {
        let mut e = "pattern(wave, scale: 8)".to_string();
        for _ in 0..k {
            e = format!("mix({e}, 0.5, mask: 0.5)");
        }
        e
    };
    let try_compile = |expr: String| {
        let src = format!(
            "w = shape {{\n  part p = cube(1)\n  finish p with:material(roughness: {expr})\n}}\n"
        );
        let prog = aitna_core::parse(&src).expect("parse");
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("shape");
        compile_static("w", body, &src, None, &BTreeMap::new(), &prog)
    };
    assert!(try_compile(chain(15)).is_ok());
    let refused = |r: Result<AssetIR, String>| match r {
        Ok(ir) => format!("{:?}", ir.skips),
        Err(e) => e,
    };
    let text = refused(try_compile(chain(17)));
    assert!(
        text.contains("depth 17") && text.contains("limit 16"),
        "{text}"
    );
    let mut e = "0.5".to_string();
    for _ in 0..9 {
        e = format!("mix({e}, {e}, mask: 0.5)");
    }
    let text = refused(try_compile(e));
    assert!(text.contains("nodes"), "{text}");
}

#[test]
fn a_texop_exists_only_on_a_4_0_wire_and_round_trips_there() {
    let ir = one_finish(
        "material(roughness: mix(0.2, 0.9, mask: pattern(wave, scale: 8)))",
        "",
    );
    let err = ir.try_to_wire().expect_err("a 3.x wire refuses a TexOp");
    assert!(err.contains("IR 4.0") && err.contains("AITNA_IR4"), "{err}");
    ir4::forced(true, || {
        let wire = ir.try_to_wire().expect("4.0 carries it");
        assert!(wire.contains("\"$\": \"TexOp\""), "{wire}");
        let v: Value = serde_json::from_str(&wire).unwrap();
        let tex = v["finishes"][0]["material"]["roughness"].clone();
        let geo: aitna_core::geo::Geo = serde_json::from_value(tex.clone()).expect("reads back");
        assert!(matches!(geo, aitna_core::geo::Geo::TexOp { .. }));
        assert_eq!(serde_json::to_value(&geo).unwrap(), tex);
    });
}

/// The E-DECODE message of the ROOT file names a line, as the reference does,
/// when the caller gives the source text; without it the message names a byte
/// offset.
#[test]
fn the_root_file_decode_message_names_a_line() {
    let src = "w = shape {\n  let t = texture(image: \"a.png\")\n  part p = cube(1)\n  \
               finish p with:material(base_colour: t, roughness: t)\n}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let dir = std::path::Path::new(".");
    let msg = |text: Option<&str>| {
        aitna_core::sem::check_in_with_styles_src(&prog, dir, Default::default(), &[], text)
            .into_iter()
            .find(|d| d.code == "E-DECODE")
            .expect("E-DECODE")
            .msg
    };
    let with = msg(Some(src));
    assert!(
        with.contains("colour at line 4") && with.contains("scalar at line 4"),
        "{with}"
    );
    assert!(msg(None).contains("byte offset"));
}
