//! The image leaf's `decode:` and `filter:` keys and the R15 decode
//! elaboration (texture-sort plan §2.6), end to end through the evaluator and
//! the wire. The Python twins are `test_texture_decode` in
//! `aitna/bpy/test_eval.py` and `_test_image_leaf_wire` in `aitna/test_ir_wire.py`.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;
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
fn an_image_only_at_base_colour_infers_srgb() {
    let ir = one_finish("material(base_colour: texture(image: \"a.png\"))", "");
    assert_eq!(tex(&ir, "base_colour")["decode"], "srgb");
    let ir = one_finish("texture(image: \"a.png\")", "");
    assert_eq!(tex(&ir, "base_colour")["decode"], "srgb");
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
fn the_wire_carries_decode_and_filter() {
    let ir = one_finish(
        "material(base_colour: texture(image: \"a.png\"), \
         roughness: texture(image: \"r.png\", filter: nearest))",
        "",
    );
    let wire = ir.try_to_wire().expect("serializes");
    let v: Value = serde_json::from_str(&wire).unwrap();
    let m = &v["finishes"][0]["material"];
    assert_eq!(m["base_colour"]["decode"], "srgb");
    assert_eq!(m["base_colour"]["filter"], "linear");
    assert_eq!(m["roughness"]["decode"], "linear");
    assert_eq!(m["roughness"]["filter"], "nearest");
    // a stated decode off the slot's reading rides the wire; nothing refuses it
    let ir = one_finish(
        "material(roughness: texture(image: \"r.png\", decode: srgb))",
        "",
    );
    assert!(ir
        .try_to_wire()
        .expect("serializes")
        .contains("\"decode\": \"srgb\""));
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
    let t = &ir.finishes[0]["material"]["base_colour"];
    assert_eq!(t["args"][2]["decode"], "linear");
    let ir = one_finish(
        "material(base_colour: mix(texture(image: \"c.png\"), (0, 0, 1), mask: 0.5))",
        "",
    );
    assert_eq!(
        ir.finishes[0]["material"]["base_colour"]["args"][0]["decode"],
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
    // the bare-texture finish sugar paints base_colour
    let ir = one_finish("mix(0.1, 0.9, mask: pattern(wave, scale: 8))", "");
    assert_eq!(ir.finishes[0]["material"]["base_colour"]["$"], "TexOp");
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
fn a_texop_rides_the_wire_and_round_trips() {
    let ir = one_finish(
        "material(roughness: mix(0.2, 0.9, mask: pattern(wave, scale: 8)))",
        "",
    );
    let wire = ir.try_to_wire().expect("serializes");
    assert!(wire.contains("\"$\": \"TexOp\""), "{wire}");
    let v: Value = serde_json::from_str(&wire).unwrap();
    let tex = v["finishes"][0]["material"]["roughness"].clone();
    let geo: aitna_core::geo::Geo = serde_json::from_value(tex.clone()).expect("reads back");
    assert!(matches!(geo, aitna_core::geo::Geo::TexOp { .. }));
    assert_eq!(serde_json::to_value(&geo).unwrap(), tex);
    assert!(AssetIR::from_wire(&wire).is_ok());
}

// ---- step 2: the ring operations and the point functions ----
// The Python twins are `test_ring_ops` in `aitna/bpy/test_eval.py` and
// `_test_texop_wire` in `aitna/test_ir_wire.py`.

#[test]
fn the_ring_operations_evaluate_to_texops_and_nothing_folds() {
    let n = "pattern(noise, scale: 4)";
    let ir = one_finish(
        &format!(
            "material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: smoothstep({n}, 0.45, 0.55)), \
             roughness: 0.2 + 0.5 * (0.4 * {n}) - (0.1, 0.1, 0.1), \
             metallic: {n} |> clamp(0, 1) |> remap(0.5, 0.4))"
        ),
        "",
    );
    let m = &ir.finishes[0]["material"];
    let ss = &m["base_colour"]["args"][2];
    assert_eq!(ss["op"], "smoothstep");
    assert_eq!(ss["args"][0]["pattern"], "noise");
    assert_eq!(ss["args"][1], serde_json::json!(0.45));
    assert_eq!(ss["args"][2], serde_json::json!(0.55));
    let r = &m["roughness"];
    assert_eq!(r["op"], "sub");
    assert_eq!(r["args"][1], serde_json::json!([0.1, 0.1, 0.1]));
    assert_eq!(r["args"][0]["op"], "add");
    assert_eq!(r["args"][0]["args"][0], serde_json::json!(0.2));
    let prod = &r["args"][0]["args"][1];
    assert_eq!(prod["op"], "mul");
    assert_eq!(prod["args"][0], serde_json::json!(0.5));
    assert_eq!(
        prod["args"][1]["op"], "mul",
        "two constant factors stay two nodes"
    );
    assert_eq!(prod["args"][1]["args"][0], serde_json::json!(0.4));
    let mt = &m["metallic"];
    assert_eq!(mt["op"], "remap");
    assert_eq!(mt["args"][0]["op"], "clamp");
    assert_eq!(mt["args"][1], serde_json::json!(0.5));
    let wire = ir.try_to_wire().expect("serializes");
    assert!(AssetIR::from_wire(&wire).is_ok());
}

#[test]
fn a_zero_width_smoothstep_at_evaluation_skips_the_part() {
    let src = "w = shape {\n  param k: ratio in 0..1 = 0.5\n  part p = cube(1)\n  \
               finish p with:material(roughness: smoothstep(pattern(noise, scale: 4), k, 0.5))\n}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .expect("shape");
    let text = match compile_static("w", body, src, None, &BTreeMap::new(), &prog) {
        Ok(ir) => format!("{:?}", ir.skips),
        Err(e) => e,
    };
    assert!(text.contains("smoothstep needs lo ≠ hi"), "{text}");
}

/// A reader refuses a `TexOp` whose `op` it does not know, loudly and by name,
/// never a fallback render (texture-sort plan §13). The Python twin is
/// `_test_texop_wire` in `aitna/test_ir_wire.py`.
#[test]
fn a_reader_refuses_an_unknown_texop_op_by_name() {
    let ir = one_finish(
        "material(roughness: mix(0.2, 0.9, mask: pattern(wave, scale: 8)))",
        "",
    );
    let mut v: Value = serde_json::from_str(&ir.try_to_wire().unwrap()).unwrap();
    v["finishes"][0]["material"]["roughness"]["op"] = Value::from("screen");
    let err = AssetIR::from_wire(&v.to_string()).expect_err("an unknown op");
    assert!(err.contains("\"screen\""), "{err}");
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
