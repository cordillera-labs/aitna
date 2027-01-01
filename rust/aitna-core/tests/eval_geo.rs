//! Evaluator conformance (Phase D2, geo core): the Rust evaluator reproduces the
//! symbolic geo trees the reference evaluator builds, byte-for-byte.
//!
//! Geo trees carry no source provenance on the wire, so a post-freeze source
//! parse + eval must produce the exact `geo` payload the golden holds (which was
//! compiled from pre-freeze source — the geometry is invariant under the freeze
//! migration). We parse the post-freeze corpus fixture for `beacon_tower`, find
//! each `part`, evaluate its expression, and compare the resulting `Geo` to the
//! golden part's `geo` by id.


use std::fs;
use std::path::Path;

use aitna_core::ast::{NamedTag, StmtKind};
use aitna_core::eval::Env;
use aitna_core::geo::Geo;
use aitna_core::mat4::Mat4;
use serde_json::Value;

/// The IR as the wire carries it: the in-memory IR with its exact side
/// records written in their fields' place (`wire6::emit`, IR 6.0).
fn wire_json(ir: &aitna_core::ir::AssetIR) -> Value {
    wire_value(ir)
}

/// A value as the 6.0 wire writes it (`wire6::emit` over its serde form).
fn wire_value<T: serde::Serialize>(t: &T) -> Value {
    let mut v = serde_json::to_value(t).unwrap();
    aitna_core::wire6::emit(&mut v);
    v
}

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn beacon_tower_part_geo_matches_golden() {
    // golden: { part id -> geo Value }
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(root().join("aitna/golden/ir_wire/beacon_tower.ir.json")).unwrap(),
    )
    .unwrap();
    let want: std::collections::HashMap<String, Value> = golden["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["id"].as_str().unwrap().to_string(), p["geo"].clone()))
        .collect();

    // post-freeze source (the migration is geometry-invariant)
    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus/eval__programs__beacon_tower.aitna"),
    )
    .unwrap();
    let prog = aitna_core::parse(&src).expect("parse beacon_tower");

    // the single shape's body
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "beacon_tower" => Some(body),
            _ => None,
        })
        .expect("beacon_tower shape");

    let mut env = Env::from_body(body);
    let mut checked = 0usize;
    let mut diffs = Vec::new();
    for st in body {
        if let StmtKind::Named {
            tag: NamedTag::Part,
            name,
            value,
        } = &st.kind
        {
            let g: Geo = match env.eval(value) {
                Ok(v) => match v.geo() {
                    Ok(g) => g,
                    Err(e) => {
                        diffs.push(format!("{name}: not geometry: {e}"));
                        continue;
                    }
                },
                Err(e) => {
                    diffs.push(format!("{name}: eval failed: {e}"));
                    continue;
                }
            };
            let got = wire_value(&g);
            match want.get(name) {
                Some(w) if &got == w => {}
                Some(w) => diffs.push(format!(
                    "{name}: geo differs\n  want: {w}\n  got:  {got}"
                )),
                None => diffs.push(format!("{name}: no golden part")),
            }
            checked += 1;
        }
    }
    assert_eq!(checked, want.len(), "checked {checked} parts, golden has {}", want.len());
    assert!(diffs.is_empty(), "{} part(s) diverged:\n{}", diffs.len(), diffs.join("\n"));
}

/// Regression corpus: across ALL ir_wire goldens, every DIRECT part (an id with
/// no `::` instance boundary) whose expression the evaluator handles must
/// reproduce the golden geo EXACTLY. Parts using not-yet-ported constructs
/// (charts, revolve/sweep, …) are skipped — but a handled part producing WRONG
/// geo fails loudly. This guards the evaluator against silent drift as it grows,
/// and quantifies its reach.
/// The geo `$` tags the static evaluator can produce. A golden part whose geo
/// uses only these is IN SCOPE (must reproduce exactly); one using anything else
/// (MeshData reliefs, Path/Sweep, …) is a not-yet-ported feature and is skipped
/// even if the base expression happens to evaluate.
const SUPPORTED_TAGS: &[&str] =
    &["Prim", "Xf", "Bevel", "Op", "Extrude", "Mat4", "MeshData", "Group"];

fn geo_in_scope(v: &Value) -> bool {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(tag)) = m.get("$") {
                if !SUPPORTED_TAGS.contains(&tag.as_str()) {
                    return false;
                }
            }
            m.values().all(geo_in_scope)
        }
        Value::Array(a) => a.iter().all(geo_in_scope),
        _ => true,
    }
}

#[test]
fn evaluator_never_produces_wrong_geo() {
    use aitna_core::eval::Env;
    use std::collections::HashMap;

    // golden shape name -> post-freeze corpus fixture (compiled-from source)
    let cases = [
        ("beacon_tower", "eval__programs__beacon_tower.aitna"),
        ("hinge_walker", "assets__lib__hinge_walker.aitna"),
        ("rail_carrier", "assets__lib__rail_carrier.aitna"),
        ("corkscrew", "eval__showcase__corkscrew.aitna"),
        ("spectrum_ring", "gallery__spectrum_ring.aitna"),
        ("hazard_bollard", "gallery__hazard_bollard.aitna"),
        ("tread_plate", "gallery__tread_plate.aitna"),
    ];
    let wire = root().join("aitna/golden/ir_wire");

    let (mut handled, mut skipped, mut direct) = (0usize, 0usize, 0usize);
    let mut wrong = Vec::new();
    for (shape, fixture) in cases {
        // golden part id -> geo
        let files: Vec<_> = fs::read_dir(&wire)
            .unwrap()
            .filter_map(|e| {
                let p = e.unwrap().path();
                let g: Value = serde_json::from_str(&fs::read_to_string(&p).ok()?).ok()?;
                (g["shape"] == shape).then_some(g)
            })
            .collect();
        let golden = match files.into_iter().next() {
            Some(g) => g,
            None => continue,
        };
        let want: HashMap<String, Value> = golden["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["id"].as_str().unwrap().to_string(), p["geo"].clone()))
            .collect();

        let src = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus").join(fixture),
        )
        .unwrap();
        let prog = match aitna_core::parse(&src) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let body = prog.iter().find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == shape => Some(body),
            _ => None,
        });
        let Some(body) = body else { continue };
        let mut env = Env::from_body(body);

        // §3.9 relief graft: `emboss`/`engrave` wrap a host part in `Op(union|diff,
        // host, MeshData)` in a SEPARATE assembly pass (not the part expression). To
        // gate the relief part geo from source, apply the same wraps the compiler does.
        let part_names: Vec<String> = body
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        let mut relief_map: HashMap<String, Vec<(String, Value)>> = HashMap::new();
        if body.iter().any(|s| matches!(&s.kind, StmtKind::Relief { .. })) {
            let wraps = env.eval_reliefs(&part_names, &src).expect("relief pass");
            for w in wraps {
                let mesh = wire_value(&w.mesh);
                relief_map.entry(w.owner).or_default().push((w.op, mesh));
            }
        }

        for st in body {
            if let StmtKind::Named { tag: NamedTag::Part, name, value } = &st.kind {
                // only DIRECT parts (instanced `::` ids come from a later layer)
                // whose golden geo is within the ported vocabulary
                let Some(w) = want
                    .get(name)
                    .filter(|w| !name.contains("::") && geo_in_scope(w))
                else {
                    continue;
                };
                direct += 1;
                match env.eval(value).and_then(|v| v.geo()) {
                    Ok(g) => {
                        handled += 1;
                        let mut got = wire_value(&g);
                        // graft the part's reliefs (source order → nested Ops)
                        if let Some(ws) = relief_map.get(name) {
                            for (op, mesh) in ws {
                                got = serde_json::json!({
                                    "$": "Op", "op": op, "a": got, "b": mesh
                                });
                            }
                        }
                        if &got != w {
                            wrong.push(format!("{shape}:{name}"));
                        }
                    }
                    Err(_) => skipped += 1,
                }
            }
        }
    }
    println!(
        "evaluator reach: {handled}/{direct} direct golden parts reproduced ({skipped} use un-ported constructs)"
    );
    assert!(handled > 0, "expected some coverage");
    assert!(
        wrong.is_empty(),
        "{} handled part(s) produced WRONG geo:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Strip provenance for a modulo-source_ref comparison: recursively drop object
/// keys equal to `"source"` or ending in `"source_ref"` (they encode source-text
/// positions the post-freeze parser can't reproduce; no other IR field is named
/// this way).
fn strip_prov(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| k.as_str() != "source" && !k.ends_with("source_ref"))
                .map(|(k, v)| (k.clone(), strip_prov(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(strip_prov).collect()),
        other => other.clone(),
    }
}

/// The full static IR: compile `beacon_tower` from source and match the whole
/// `AssetIR` against the golden MODULO provenance — parts (geo + ownership),
/// the anchor, and the empty joint/instance/edge/channel sections all included.
#[test]
fn beacon_tower_full_ir_matches_golden_modulo_provenance() {
    use aitna_core::ast::StmtKind;
    use aitna_core::compile::compile_static;

    let golden: Value = serde_json::from_str(
        &fs::read_to_string(root().join("aitna/golden/ir_wire/beacon_tower.ir.json")).unwrap(),
    )
    .unwrap();

    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus/eval__programs__beacon_tower.aitna"),
    )
    .unwrap();
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "beacon_tower" => Some(body),
            _ => None,
        })
        .unwrap();

    // Provenance (`source` + all `*_source_ref`) is stripped below, so pass a
    // `None` source here — this is the PRE-FREEZE structural gate.
    let ir = compile_static("beacon_tower", body, &src, None, &std::collections::BTreeMap::new(), &prog).expect("compile");
    let got = wire_json(&ir);

    let want_stripped = strip_prov(&golden);
    let got_stripped = strip_prov(&got);
    assert_eq!(
        got_stripped, want_stripped,
        "static IR diverged from golden (modulo provenance)"
    );
}

/// The PROVENANCE-EXACT gate: the static port's IR — WITH `source` and every
/// `source_ref` — must byte-match the POST-FREEZE golden (minted by
/// `aitna.test_ir_wire_postfreeze` via the reference `compile_ir` on the SAME
/// post-freeze twin bytes this test parses). This is stricter than the
/// `strip_prov` structural gate above: it proves the codepoint byte→line/col
/// mapper and the `source_ref`/`source` emission reproduce the reference exactly.
///
/// NOTE the pre-freeze `golden/ir_wire/` set is gated `strip_prov` (its line/col
/// reflect source the frozen grammar rejects); this gate targets the parallel
/// `golden/ir_wire_postfreeze/` set. The two run side by side until cutover.
#[test]
fn beacon_tower_provenance_matches_postfreeze_golden_byte_exact() {
    use aitna_core::compile::compile_static;

    // Repo-relative path the wire's `source` + every `source_ref.path` carry.
    let rel = "aitna/eval/programs/beacon_tower.aitna";
    let golden = fs::read_to_string(
        root().join("aitna/golden/ir_wire_postfreeze/beacon_tower.ir.json"),
    )
    .expect("post-freeze golden (run `python3 -m aitna.test_ir_wire_postfreeze --update`)");

    // The SAME post-freeze twin bytes the golden was minted from, so codepoint
    // line/col agree by construction.
    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus/eval__programs__beacon_tower.aitna"),
    )
    .unwrap();
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "beacon_tower" => Some(body),
            _ => None,
        })
        .unwrap();

    let ir = compile_static("beacon_tower", body, &src, Some(rel), &std::collections::BTreeMap::new(), &prog).expect("compile");
    let got = ir.to_wire();

    if got != golden {
        let (a, b): (Vec<&str>, Vec<&str>) = (golden.lines().collect(), got.lines().collect());
        let first = (0..a.len().max(b.len()))
            .find(|&i| a.get(i) != b.get(i))
            .unwrap_or(0);
        panic!(
            "provenance byte-exact diverged at line {} (golden {} lines, rust {} lines)\n  golden: {:?}\n  rust:   {:?}",
            first + 1,
            a.len(),
            b.len(),
            a.get(first),
            b.get(first)
        );
    }
}

/// Compile the LAST shape of a post-freeze corpus twin through `compile_static`
/// with the given repo-relative `source` and (empty) param binding.
#[cfg(test)]
fn compile_twin(fixture: &str, shape: &str, source: Option<&str>) -> aitna_core::ir::AssetIR {
    use aitna_core::ast::StmtKind;
    use aitna_core::compile::compile_static;
    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus")
            .join(fixture),
    )
    .unwrap();
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .rev()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == shape => Some(body),
            _ => None,
        })
        .expect("shape");
    compile_static(shape, body, &src, source, &std::collections::BTreeMap::new(), &prog).expect("compile")
}

/// E1/C2 structural gate: `hazard_bollard` (2 params + bevel/prim geo, a
/// literal-vec scale, a param-driven move that stays unclassified) matches the
/// PRE-FREEZE golden modulo provenance — params, param_values, geo, ownership.
///
/// Also the selector-finish gate: the golden carries `finish wall with:hazard`
/// (a `surface wall = cylindrical on body` handle) as a `region` LATERAL target
/// plus the `texture`→material sugar. Un-ignored once selector finish targets
/// (compile.rs::finish_target) + the texture builtin landed.
#[test]
fn hazard_bollard_full_ir_matches_golden_modulo_provenance() {
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(root().join("aitna/golden/ir_wire/hazard_bollard.ir.json")).unwrap(),
    )
    .unwrap();
    let ir = compile_twin("gallery__hazard_bollard.aitna", "hazard_bollard", None);
    let got = wire_json(&ir);
    assert_eq!(
        strip_prov(&got),
        strip_prov(&golden),
        "hazard_bollard static IR diverged from golden (modulo provenance)"
    );
}

/// E1/C2 provenance gate: `hazard_bollard` WITH provenance byte-matches the
/// post-freeze golden — exercises the `params` map (E1), the scale-vec
/// classification + `scale_source_ref` (C2), and the multi-line `source_ref`
/// span of `dome`, plus the `region` cylindrical-lateral selector finish
/// (byte-exact incl. the `texture`→material base_color sugar).
#[test]
fn hazard_bollard_provenance_matches_postfreeze_golden_byte_exact() {
    let rel = "aitna/gallery/hazard_bollard.aitna";
    let golden =
        fs::read_to_string(root().join("aitna/golden/ir_wire_postfreeze/hazard_bollard.ir.json"))
            .expect("post-freeze golden (run the postfreeze --update)");
    let ir = compile_twin("gallery__hazard_bollard.aitna", "hazard_bollard", Some(rel));
    let got = ir.to_wire();
    if got != golden {
        let (a, b): (Vec<&str>, Vec<&str>) = (golden.lines().collect(), got.lines().collect());
        let first = (0..a.len().max(b.len()))
            .find(|&i| a.get(i) != b.get(i))
            .unwrap_or(0);
        panic!(
            "hazard_bollard provenance diverged at line {} (golden {} lines, rust {} lines)\n  golden: {:?}\n  rust:   {:?}",
            first + 1,
            a.len(),
            b.len(),
            a.get(first),
            b.get(first)
        );
    }
}

/// C1 structural gate: `anchor_probe` (a static shape with point / axis(segment)
/// / frame anchors) matches the PRE-FREEZE golden modulo provenance — anchor
/// kinds, origins, and the frame's derived up/right basis.
#[test]
fn anchor_probe_full_ir_matches_golden_modulo_provenance() {
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(root().join("aitna/golden/ir_wire/anchor_probe.ir.json")).unwrap(),
    )
    .unwrap();
    let ir = compile_twin("eval__programs__anchor_probe.aitna", "anchor_probe", None);
    let got = wire_json(&ir);
    assert_eq!(
        strip_prov(&got),
        strip_prov(&golden),
        "anchor_probe static IR diverged from golden (modulo provenance)"
    );
}

/// C1 provenance gate: `anchor_probe` WITH provenance byte-matches the
/// post-freeze golden — locks the axis/frame anchor evaluation, the anchor wire
/// key set, and each anchor's statement `source_ref`.
#[test]
fn anchor_probe_provenance_matches_postfreeze_golden_byte_exact() {
    let rel = "aitna/eval/programs/anchor_probe.aitna";
    let golden =
        fs::read_to_string(root().join("aitna/golden/ir_wire_postfreeze/anchor_probe.ir.json"))
            .expect("post-freeze golden (run the postfreeze --update)");
    let ir = compile_twin("eval__programs__anchor_probe.aitna", "anchor_probe", Some(rel));
    let got = ir.to_wire();
    if got != golden {
        let (a, b): (Vec<&str>, Vec<&str>) = (golden.lines().collect(), got.lines().collect());
        let first = (0..a.len().max(b.len()))
            .find(|&i| a.get(i) != b.get(i))
            .unwrap_or(0);
        panic!(
            "anchor_probe provenance diverged at line {} (golden {} lines, rust {} lines)\n  golden: {:?}\n  rust:   {:?}",
            first + 1,
            a.len(),
            b.len(),
            a.get(first),
            b.get(first)
        );
    }
}

/// Wire 2.2 region ports (seating plan §F.0): `region_port_probe` — a
/// Surface-valued anchor emits `kind:"region"` with the chart window
/// (`region_u0..region_v1` in ROOT chart coords, full face = 0,1,0,1), the
/// host part (`region_host`, resolved through a named `surface` and through
/// the inline `on` clause), and the region's CENTRE frame on
/// `origin/axis/up/right` (subsumption). The `@ center` control anchor stays
/// `kind:"frame"` with every region_* field null.
#[test]
fn region_port_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__region_port_probe.aitna", "region_port_probe");
}
#[test]
fn region_port_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__region_port_probe.aitna",
        "region_port_probe",
        "aitna/eval/programs/region_port_probe.aitna",
    );
}

/// C3 strip_prov structural gate against the POST-FREEZE golden (the joint
/// fixtures are post-freeze-only — the pre-freeze parser juxtaposes `0..tau
/// rest: 0`). Validates joints/edges/drivers/owner structure sans provenance.
#[cfg(test)]
fn joint_struct_gate(fixture: &str, shape: &str) {
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(
            root().join(format!("aitna/golden/ir_wire_postfreeze/{shape}.ir.json")),
        )
        .unwrap(),
    )
    .unwrap();
    let ir = compile_twin(fixture, shape, None);
    let got = wire_json(&ir);
    assert_eq!(
        strip_prov(&got),
        strip_prov(&golden),
        "{shape} static IR diverged from golden (modulo provenance)"
    );
}

/// C3 byte-exact provenance gate against the post-freeze golden.
#[cfg(test)]
fn joint_prov_gate(fixture: &str, shape: &str, rel: &str) {
    let golden =
        fs::read_to_string(root().join(format!("aitna/golden/ir_wire_postfreeze/{shape}.ir.json")))
            .expect("post-freeze golden");
    let ir = compile_twin(fixture, shape, Some(rel));
    let got = ir.to_wire();
    if got != golden {
        let (a, b): (Vec<&str>, Vec<&str>) = (golden.lines().collect(), got.lines().collect());
        let first = (0..a.len().max(b.len()))
            .find(|&i| a.get(i) != b.get(i))
            .unwrap_or(0);
        panic!(
            "{shape} provenance diverged at line {} (golden {} lines, rust {} lines)\n  golden: {:?}\n  rust:   {:?}",
            first + 1,
            a.len(),
            b.len(),
            a.get(first),
            b.get(first)
        );
    }
}

/// P2S1 flat chart + @-sample placement: `sample_probe` — two `part … |> move(S @
/// (u,v))` mounts whose surface value is a FLAT chart. `cap` on `planar(normal:) on
/// <cube>` (exercises `_planar_on_solid` + `_axis_basis` + `_geo_aabb`/`_prim_aabb`);
/// `chip` on a bare `quad` prim (exercises `_flat_chart`). Each emits
/// `placement_kind:"surface-sample"` + the FIRST non-null `placement_basis_u/v`
/// (a central-difference span). The seated Frame origin rides the GEO tree (the
/// `Xf` translation), so this also locks the `@`-in-`Env::eval` path. Trig/sum-free.
#[test]
fn sample_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__sample_probe.aitna", "sample_probe");
}
/// sample_probe's chart math is finite-difference (only `sqrt` on a dot product) —
/// byte-exact must pass regardless of libm (no trig / summation in the flat tier).
#[test]
fn sample_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__sample_probe.aitna",
        "sample_probe",
        "aitna/eval/programs/sample_probe.aitna",
    );
}

#[test]
fn joint_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__joint_probe.aitna", "joint_probe");
}
#[test]
fn joint_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__joint_probe.aitna",
        "joint_probe",
        "aitna/eval/programs/joint_probe.aitna",
    );
}
#[test]
fn slide_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__slide_probe.aitna", "slide_probe");
}
/// slide_probe is LINEAR (no trig) — byte-exact must pass regardless of libm.
#[test]
fn slide_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__slide_probe.aitna",
        "slide_probe",
        "aitna/eval/programs/slide_probe.aitna",
    );
}

#[test]
fn travel_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__travel_probe.aitna", "travel_probe");
}
/// travel_probe's arc uses f64 cos/sin — gated SEPARATELY from the linear probes
/// so a transcendental last-ULP mismatch can't mask a units bug.
#[test]
fn travel_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__travel_probe.aitna",
        "travel_probe",
        "aitna/eval/programs/travel_probe.aitna",
    );
}

/// PATH RAILS — `rect` as a closed `travel` rail, reached through the GENERIC
/// geo→Path joint-target fallthrough. The rail is a PIPE (`rect(…) |> rotx(…)`),
/// so a resolver that head-matches the `to:` call cannot see it; the second rail
/// is a bare `rect(0.5)` (the `h?` optional defaulting to `w`) on a `slide`,
/// which takes the non-travel midpoint/chord branch. Trig only in the author's
/// `2 * pi * 0.06` extent — the rect corners themselves are exact.
#[test]
fn rect_rail_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__rect_rail_probe.aitna", "rect_rail_probe");
}
#[test]
fn rect_rail_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__rect_rail_probe.aitna",
        "rect_rail_probe",
        "aitna/eval/programs/rect_rail_probe.aitna",
    );
}

/// PATH RAILS — `circle r` as a closed 49-point `travel` rail, positionally and
/// by name (`circle(radius: …)`), flat and piped upright. The ring is the SAME
/// `2πi/48` sample set a `disc` rim takes (`chart::prim_rim`), so this also pins
/// that a `circle` rail and a `disc` rim never drift apart.
#[test]
fn circle_rail_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__circle_rail_probe.aitna", "circle_rail_probe");
}
#[test]
fn circle_rail_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__circle_rail_probe.aitna",
        "circle_rail_probe",
        "aitna/eval/programs/circle_rail_probe.aitna",
    );
}

/// S8 channels: `channel_probe` (one `animate <param> loop period:1`) structural
/// gate against the post-freeze golden — a non-empty `channels` array.
#[test]
fn channel_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__channel_probe.aitna", "channel_probe");
}
/// S8 channels byte-exact provenance gate.
#[test]
fn channel_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__channel_probe.aitna",
        "channel_probe",
        "aitna/eval/programs/channel_probe.aitna",
    );
}

/// C5 unseated instancing: `instance_probe` structural gate against the
/// post-freeze golden — harvested `::` parts/joints/anchors, instance node,
/// driver remap, and the four instance edge kinds.
#[test]
fn instance_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__instance_probe.aitna", "instance_probe");
}
/// C5 instancing byte-exact provenance gate: harvested members inherit the
/// sub-shape's `source_ref`s (spec invariant 6).
#[test]
fn instance_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__instance_probe.aitna",
        "instance_probe",
        "aitna/eval/programs/instance_probe.aitna",
    );
}

/// RC3 instance joint-membership — the assembly-graph EDGES for a joint whose
/// SUBJECT is an instance seated on ANOTHER instance. Locks the three things the
/// Rust port previously dropped: the leading top-level `attach` mate seat, the
/// per-instance `instance-parent` mate edge, and the joint-owner PROPAGATION onto
/// every harvested sub-part (`rod_assy::collar/rod → extend`, `drawer::* → pull`).
/// Whole-IR still diverges on the deferred C4 seat-baking geometry (the seated
/// sub-parts' `Xf`), so this gates the EDGE SET specifically — byte-exact against
/// the Python reference's edge order.
#[cfg(test)]
fn edge_tuples(ir: &aitna_core::ir::AssetIR) -> Vec<(String, String, String, String, String)> {
    let s = |o: &Option<String>| o.clone().unwrap_or_default();
    ir.edges
        .iter()
        .map(|e| (e.kind.clone(), e.child.clone(), s(&e.parent), s(&e.part), s(&e.host_part)))
        .collect()
}

#[cfg(test)]
fn assert_edges(ir: &aitna_core::ir::AssetIR, want: &[(&str, &str, &str, &str, &str)]) {
    let want: Vec<_> = want
        .iter()
        .map(|(k, c, p, pt, h)| {
            (
                k.to_string(),
                c.to_string(),
                p.to_string(),
                pt.to_string(),
                h.to_string(),
            )
        })
        .collect();
    assert_eq!(edge_tuples(ir), want, "instance joint-membership edges diverged");
}

/// `part`-declared-instance flavour: `hydraulic_ram` — `slide rod_assy to:body.bore
/// by:spine`, both subject and target instances.
#[test]
fn hydraulic_ram_instance_mate_edges() {
    let ir = compile_twin("eval__programs__hydraulic_ram.aitna", "hydraulic_ram", None);
    assert_edges(
        &ir,
        &[
            ("attach", "rod_assy", "body", "", ""),
            ("joint-parent", "extend", "", "rod_assy", ""),
            ("part-owner", "rod_assy", "extend", "rod_assy", ""),
            ("instance-part", "body::body", "body", "body::body", "body"),
            ("instance-parent", "rod_assy", "body", "", "rod_assy"),
            ("instance-part", "rod_assy::collar", "rod_assy", "rod_assy::collar", "rod_assy"),
            ("instance-part", "rod_assy::rod", "rod_assy", "rod_assy::rod", "rod_assy"),
            ("part-owner", "rod_assy::collar", "extend", "rod_assy::collar", "rod_assy"),
            ("part-owner", "rod_assy::rod", "extend", "rod_assy::rod", "rod_assy"),
        ],
    );
}

/// INLINE-instance flavour: `parts_drawer` — `slide drawer(…) to:chest.track
/// by:runner`, the subject is an instance declared inline in the joint (no
/// `part drawer = …`), harvested like a declared instance.
#[test]
fn parts_drawer_inline_instance_mate_edges() {
    let ir = compile_twin("eval__programs__parts_drawer_v2.aitna", "parts_drawer", None);
    assert_edges(
        &ir,
        &[
            ("attach", "drawer", "chest", "", ""),
            ("joint-parent", "pull", "", "drawer", ""),
            ("part-owner", "drawer", "pull", "drawer", ""),
            ("instance-part", "chest::carcass", "chest", "chest::carcass", "chest"),
            ("instance-parent", "drawer", "chest", "", "drawer"),
            ("instance-part", "drawer::body", "drawer", "drawer::body", "drawer"),
            ("instance-part", "drawer::face", "drawer", "drawer::face", "drawer"),
            ("instance-part", "drawer::handle", "drawer", "drawer::handle", "drawer"),
            ("part-owner", "drawer::body", "pull", "drawer::body", "drawer"),
            ("part-owner", "drawer::face", "pull", "drawer::face", "drawer"),
            ("part-owner", "drawer::handle", "pull", "drawer::handle", "drawer"),
        ],
    );
}

/// `finish_probe` (direct-part finishes: `finish plate with:steel`,
/// `finish knob with:[steel, brass]`) → 2 finishes byte-exact. NOTE this FLIPPED
/// from `finishes: []` at v2 (DECISIONS 8c88f54): direct/composition-site finishes
/// now reach the wire (materials unified into the IR), so the top shape's own
/// finishes populate — a uniform `part` finish + a per-item `cycle`.
#[test]
fn finish_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__finish_probe.aitna", "finish_probe");
}
#[test]
fn finish_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__finish_probe.aitna",
        "finish_probe",
        "aitna/eval/programs/finish_probe.aitna",
    );
}
/// C6 instance finishes: `inst_finish_probe` — a finished widget instanced once
/// → `rotor::hub`/`rotor::vane` finishes (material eval + propagate + `_ns_finish`).
#[test]
fn inst_finish_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__inst_finish_probe.aitna", "inst_finish_probe");
}
#[test]
fn inst_finish_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__inst_finish_probe.aitna",
        "inst_finish_probe",
        "aitna/eval/programs/inst_finish_probe.aitna",
    );
}

/// GRANDCHILD finish propagation: `nested_finish_probe → bracket → bolt`, a
/// `finish` at every level. A sub-shape rides its OWN propagated finishes FIRST
/// and then the set IT harvested (`_eval_subshape_value:2588-2598`), so
/// `bolt`'s look survives TWO levels of instancing. The three traps this pins,
/// each of which yields a plausible-looking wire on its own:
///   * ORDER — own-propagated before grandchild, the OPPOSITE of the
///     harvested-first / own-last order inside `AssetIR.finishes` itself.
///   * NAMESPACING — the grandchild target is the id of the part that it paints,
///     `arm::stud__dome` (AF-431).
///   * SPLIT — `bracket`'s `finish all` is ONE statement that expands to three
///     entries, so the harvested/own boundary in `sub.finishes` must be measured
///     against the raw statement count, not the expanded one.
///
/// `wings` drives the same harvest through a `mirror` copy (`<idx>__` prefix).
#[test]
fn nested_finish_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__nested_finish_probe.aitna",
        "nested_finish_probe",
    );
}
#[test]
fn nested_finish_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__nested_finish_probe.aitna",
        "nested_finish_probe",
        "aitna/eval/programs/nested_finish_probe.aitna",
    );
}

/// The grandchild finish TARGETS, spelled out — the assertion that actually
/// fails LOUDLY on the namespacing trap (a golden diff reports only "line N").
/// Own-propagated first (`all` → plate/rib/stud, then the `rib` override), then
/// the two grandchild entries. Each target is the id of a part, or of an instance (AF-431).
#[test]
fn nested_finish_probe_targets_have_the_spelling_of_the_part_ids() {
    let ir = compile_twin(
        "eval__programs__nested_finish_probe.aitna",
        "nested_finish_probe",
        None,
    );
    let targets: Vec<String> = ir
        .finishes
        .iter()
        .map(|f| serde_json::to_string(&f["target"]).unwrap())
        .collect();
    assert_eq!(
        targets,
        vec![
            r#"["part","arm::plate"]"#,
            r#"["part","arm::rib"]"#,
            r#"["part","arm::stud"]"#,
            r#"["part","arm::rib"]"#,
            r#"["part","arm::stud__dome"]"#,
            r#"["part","arm::stud__shaft"]"#,
            r#"["part","wings::0__plate"]"#,
            r#"["part","wings::0__rib"]"#,
            r#"["part","wings::0__stud"]"#,
            r#"["part","wings::0__rib"]"#,
            r#"["part","wings::0__stud__dome"]"#,
            r#"["part","wings::0__stud__shaft"]"#,
            r#"["part","wings::1__plate"]"#,
            r#"["part","wings::1__rib"]"#,
            r#"["part","wings::1__stud"]"#,
            r#"["part","wings::1__rib"]"#,
            r#"["part","wings::1__stud__dome"]"#,
            r#"["part","wings::1__stud__shaft"]"#,
            r#"["part","deck"]"#,
        ],
    );
    // `arm::stud` is an instance: it stands for the parts whose id starts with it
    for f in &ir.finishes {
        let owner = f["target"][1].as_str().unwrap();
        let named = |id: &str| id.strip_prefix(owner).is_some_and(|r| r.is_empty() || r.starts_with("__"));
        assert!(ir.parts.iter().any(|p| named(&p.id)), "{owner}");
    }
}

/// C5 combinator gate: `hinge_walker` — the full chart-free integration. A
/// mirror-instanced leg with `<idx>__` copies (mirror det-flip on the hinge
/// axes), nested `on` joints, driver fan-out, 6 namespaced finishes, channels.
#[test]
fn hinge_walker_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("assets__lib__hinge_walker.aitna", "hinge_walker");
}
#[test]
fn hinge_walker_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "assets__lib__hinge_walker.aitna",
        "hinge_walker",
        "aitna/assets/lib/hinge_walker.aitna",
    );
}

/// C5 combinator (radial): `spectrum_ring` — a `place (radial …) of {…}` ring of
/// 18 posed copies + 18 finishes + 1 channel (chart-free, joint-free).
#[test]
fn spectrum_ring_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("gallery__spectrum_ring.aitna", "spectrum_ring");
}
#[test]
fn spectrum_ring_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "gallery__spectrum_ring.aitna",
        "spectrum_ring",
        "aitna/gallery/spectrum_ring.aitna",
    );
}

/// P2S2 on-mount grid on a flat chart: `keypad_grid_probe` — `grid rows:2 cols:2
/// spread:(a..b,c..d) on keypad_zone of { key }` bakes 4 `keys::N__pad` child
/// parts (+ their slide DOF `keys::N__depress`) over a SubSurf of a `planar on
/// <bevelled cube>` face. Exercises `chart_stamps` → `_chart_layout` (grid) +
/// `_axis_positions` (range fill) + `_chart_frames` (θ=0, identity in-face
/// basis). These full-IR gates COVER the baked `::` children (the
/// `evaluator_never_produces_wrong_geo` direct-part sweep skips instance parts).
#[test]
fn keypad_grid_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__keypad_grid_probe.aitna", "keypad_grid_probe");
}
/// The chart layout is trig-free / sum-free (arithmetic axis posts + a `sqrt`
/// tangent basis, θ=0) — byte-exact must pass regardless of libm.
#[test]
fn keypad_grid_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__keypad_grid_probe.aitna",
        "keypad_grid_probe",
        "aitna/eval/programs/keypad_grid_probe.aitna",
    );
}

/// P2S3 on-mount ring/radial on a flat chart (FIRST placement trig): `ring
/// count:6 radius:0.6 on deck of { tile }` bakes 6 `ring_studs::N__stud` children
/// whose in-face basis ROLLS by its polar angle φ (`chart_stamps` cos/sin roll),
/// and `radial count:4 …` bakes 4 `radial_studs::N__stud` that go polar in
/// POSITION but keep an axis-aligned (θ=0) basis. Exercises
/// `chart_layout_ring_radial` (polar cos/sin) + `_flat_chart` (bare `quad`). These
/// full-IR gates COVER the baked `::` children (the direct-part sweep skips them).
#[test]
fn ring_on_face_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__ring_on_face_probe.aitna", "ring_on_face_probe");
}
/// The trig go/no-go: cos/sin are the ONLY transcendentals (no hypot/atan2/sum),
/// proven bit-exact vs CPython on this platform — so byte-exact provenance must
/// hold. A byte mismatch here is a determinism obligation (match Python's exact
/// expression order), never a licence to relax the gate to ε.
#[test]
fn ring_on_face_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__ring_on_face_probe.aitna",
        "ring_on_face_probe",
        "aitna/eval/programs/ring_on_face_probe.aitna",
    );
}

/// P2S4 curved-HOST chart — a CYLINDER wall: `grid`/`ring` on `cylindrical on cyl`.
/// The bare `grid`'s 6 columns FILL the full PERIODIC u-span → the seam closes at
/// the `1/n` step (6 posts at 0,1/6,…,5/6, NO doubled copy at u=1≡0); the `ring`
/// lays 8 polar copies on the wall (E_u=τr, E_v=h analytic). Exercises
/// `cylindrical_on_solid` (cos/sin, metric-rectangular, periodic-u) + `Shell`-free
/// peel. Covers the baked `band::N__stud` / `ring_band::N__stud` children.
#[test]
fn cyl_band_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__cyl_band_probe.aitna", "cyl_band_probe");
}
/// The go/no-go: the cylinder wall is cos/sin + `norm`(sqrt) only, its E analytic
/// (τr / h, never a summation) — so byte-exact provenance holds regardless of libm.
#[test]
fn cyl_band_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__cyl_band_probe.aitna",
        "cyl_band_probe",
        "aitna/eval/programs/cyl_band_probe.aitna",
    );
}

/// P2S4 curved-HOST chart — a SPHERE face: `grid`/`ring` on `spherical on sphere`.
/// The `grid` runs u PERIODIC (0,1/4,1/2,3/4) and v over POLES (0,0.5,1 — the two
/// poles collapse to a point, the middle row is the equator ring); the `ring` lays
/// 6 polar copies (E_u=τr, E_v=πr analytic). Exercises `spherical_on_solid` (sin/cos,
/// metric=false, periodic-u / POLES-v). Covers the baked `grid_studs`/`ring_studs`.
#[test]
fn sphere_grid_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__sphere_grid_probe.aitna", "sphere_grid_probe");
}
/// The go/no-go: sphere positions are sin/cos + `norm`(sqrt) only, E analytic — no
/// hypot/dist/sum reaches a frame, so byte-exact provenance holds.
#[test]
fn sphere_grid_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__sphere_grid_probe.aitna",
        "sphere_grid_probe",
        "aitna/eval/programs/sphere_grid_probe.aitna",
    );
}

/// P2S4 curved-HOST chart — a CONE flank: a `grid`-ONLY mount on `conical on cone`.
/// The cone stores `E_v = hypot(h, dr)` but `metric=false` BLOCKS the sole metric-
/// `gap` path that reads `E_v`, and the fixture carries NO `ring`/`radial` (which
/// WOULD divide a position by `E_v`) — so hypot never reaches a baked frame byte.
/// `smp` is cos/sin + `norm`(sqrt) only. Covers the baked `studs::N__stud` children.
#[test]
fn cone_grid_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__cone_grid_probe.aitna", "cone_grid_probe");
}
/// The go/no-go: because the fixture is hypot-free (grid/@-only, no metric gap), the
/// cone's positions are cos/sin + sqrt only — byte-exact provenance holds. (Routing a
/// position through `E_v=hypot` is Slice 5 arc-length territory, deliberately absent.)
#[test]
fn cone_grid_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__cone_grid_probe.aitna",
        "cone_grid_probe",
        "aitna/eval/programs/cone_grid_probe.aitna",
    );
}

/// P2S5a sweep RIBBON: `sweep_ribbon_probe` — an OPEN `polyline` profile swept
/// along a straight rail → `_sweep_ribbon`'s flat ruled ribbon (`_section_frames` +
/// arc-length `at_u`). A `grid` fills the ribbon and `mid` mounts `@ (0.5,0.5)`
/// (arc-length u=0.5 → the rail midpoint). Exercises the `Geo::Sweep` chart arm,
/// `math.dist`(vector_norm)/Neumaier on `seglen`, and naive `_len` on the frames.
#[test]
fn sweep_ribbon_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__sweep_ribbon_probe.aitna", "sweep_ribbon_probe");
}
/// Byte-exact: the ribbon's rail arc-length rides `vector_norm` (`math.dist`) +
/// `neumaier_sum`; a naive `sqrt(Σsq)` / `f64::hypot` here diverges by 1 ULP.
#[test]
fn sweep_ribbon_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__sweep_ribbon_probe.aitna",
        "sweep_ribbon_probe",
        "aitna/eval/programs/sweep_ribbon_probe.aitna",
    );
}

/// P2S5a sweep TUBE: `sweep_tube_probe` — a CLOSED `disc` section swept along a
/// quarter-circle ARC → `_sweep_tube_chart` (24 turning `_section_frames` =
/// atan2 + Rodrigues; arc-length `rail_at`/`sec_at`; Neumaier centroid), reached
/// BOTH directly (`sweep(...)` Surface → `_sweep_ribbon` → tube) AND via the
/// `tubular on` selector. `@ (0,0)` inner wall, `@ (0,0.5)` outer wall (opposite),
/// `@ (0.5,0.25)` the arc-midpoint tube top. Full arc-length + tube dispatch cover.
#[test]
fn sweep_tube_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__sweep_tube_probe.aitna", "sweep_tube_probe");
}
/// Byte-exact: gated SEPARATELY (the ARC rail's 24 `math.dist` segments + the
/// section's 48 `math.dist(2-D)` perimeter segments both go through `vector_norm`;
/// atan2/cos/sin are 0-ULP). A single ULP off in any distance/sum fails here.
#[test]
fn sweep_tube_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__sweep_tube_probe.aitna",
        "sweep_tube_probe",
        "aitna/eval/programs/sweep_tube_probe.aitna",
    );
}

/// P2S5b REVOLVE shell: `revolve_probe` — an OPEN meridian `polyline` lathed about
/// Z → `_revolve_shell` (`_meridian_pts` `math.hypot`=`vector_norm`; a 2-D
/// `math.dist` meridian arc-length table summed Neumaier; `mer_at` interp; θ=ang·u
/// cos/sin + `_norm`/`_cross` naive frame). Exercised at a FULL revolution
/// (`full`: PERIODIC-u, `@ (0,0)` → the meridian base (0.5,0,-0.5)=(rmax,0,z0)) AND
/// a τ/2 SECTOR (`sector`: BOUNDED-u, `@ (1,0)` → that base rotated by π to
/// (-0.5,0,-0.5)). Covers the baked `band`/`sect` children + both `@` mounts.
#[test]
fn revolve_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__revolve_probe.aitna", "revolve_probe");
}
/// Byte-exact: the meridian radius rides `math.hypot`=`vector_norm` and the
/// arc-length table `math.dist`(2-D)=`vector_norm` + `neumaier_sum`; a naive
/// `sqrt(Σsq)`/`f64::hypot` diverges by 1 ULP.
#[test]
fn revolve_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__revolve_probe.aitna",
        "revolve_probe",
        "aitna/eval/programs/revolve_probe.aitna",
    );
}

/// `length(path)`: the reference gives the same bits, and each number is the known answer. The
/// answers with no closed form are from `mpmath` with 40 digits, split where the speed is least.
#[test]
fn length_probe_matches_the_golden_and_the_known_answers() {
    use std::f64::consts::PI;
    joint_struct_gate("eval__programs__length_probe.aitna", "length_probe");
    let wiggle = 12.917_130_950_711_183;
    let want = [
        5.0,
        PI,
        PI / 2.0,
        2.0,
        5.945_954_545_384_57,
        wiggle,
        3.543_398_161_283_432_5,
        1.886_967_572_042_069, // two lines of 0.7, and a quarter that is a quadratic
        2.250_013_173_954_927, // two sharp turns, with a speed near 0
        wiggle,                  // turned and moved
        2.0 * wiggle,
        40.639_741_801_008_96, // the ellipse 10 by 1: 40 E(1 − 1/100)
        wiggle,                 // mirrored
        2.0,
        6.0,
        PI / 2.0,
        6.0,
        12.0,
        5.2 + 0.2 * PI, // 0.8 + 1.8 on two sides each, and four quarters of 0.1
        2.0,
        1.0,
    ];
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(root().join("aitna/golden/ir_wire_postfreeze/length_probe.ir.json")).unwrap()).unwrap();
    let parts = v["parts"].as_array().unwrap();
    assert_eq!(parts.len(), want.len());
    for (p, want) in parts.iter().zip(want) {
        let got = 2.0 * p["geo"]["child"]["params"]["max"][0].as_f64().unwrap();
        assert!((got - want).abs() <= 1e-12 * want, "{}: {got} and not {want}", p["id"]);
    }
}

/// P2S5b LOFT ribbon: `loft_probe` — a skinned band between two OPEN profiles →
/// `_loft_ribbon` (`loft.rs::Walk`: `math.dist`=`vector_norm`
/// seglens + `neumaier_sum` total; lerp `pa→pb`; central finite-diff `t_u`; naive
/// `_norm`/`_cross`). `ribbon @ (0.5,0)` → v=0 lands on profile a midpoint
/// (0,0,0); `ribbon @ (0.5,1)` → v=1 on profile b midpoint (0.2,0,0.8). Covers the
/// baked `band` children + both `@` mounts.
#[test]
fn loft_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__loft_probe.aitna", "loft_probe");
}
/// Byte-exact: each profile's arc-length sample rides `vector_norm` (`math.dist`) +
/// `neumaier_sum` total — the loft's lerp origin + finite-diff basis both depend on
/// it, so a 1-ULP miss in the summation fails here.
#[test]
fn loft_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__loft_probe.aitna",
        "loft_probe",
        "aitna/eval/programs/loft_probe.aitna",
    );
}
/// The loft of two OPEN paths and its section correspondence (`loft.rs` ==
/// `loft.py`, op-sem §3.4): the split points of unmatched sections and the chart
/// walk ride the `m_*` poses, byte-exact.
#[test]
fn loft_sheet_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__loft_sheet_probe.aitna", "loft_sheet_probe");
}
#[test]
fn loft_sheet_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__loft_sheet_probe.aitna",
        "loft_sheet_probe",
        "aitna/eval/programs/loft_sheet_probe.aitna",
    );
}

/// `loft([a, b, c, …])` (op-sem §3.4): the matched curves of open, closed, unmatched
/// and scaled sections, and the chart of a sheet, a solid and a cap, byte-exact.
#[test]
fn loft_through_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__loft_through_probe.aitna", "loft_through_probe");
}
#[test]
fn loft_through_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__loft_through_probe.aitna",
        "loft_through_probe",
        "aitna/eval/programs/loft_through_probe.aitna",
    );
}

/// The sections of a loft (op-sem §3.4): rounded and concave outlines, other vertex
/// counts, other starts and directions, byte-exact.
#[test]
fn loft_sections_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__loft_sections_probe.aitna", "loft_sections_probe");
}
#[test]
fn loft_sections_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__loft_sections_probe.aitna",
        "loft_sections_probe",
        "aitna/eval/programs/loft_sections_probe.aitna",
    );
}

/// `hull` (op-sem §3.6): its operands in the order of the text, with the loose points as
/// one `Path` at the end, byte-exact.
#[test]
fn hull_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__hull_probe.aitna", "hull_probe");
}
#[test]
fn hull_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__hull_probe.aitna",
        "hull_probe",
        "aitna/eval/programs/hull_probe.aitna",
    );
}

/// A `segment` as a section, a profile and a rail, moved and not (AF-193, AF-282).
#[test]
fn segment_fields_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__segment_fields_probe.aitna", "segment_fields_probe");
}
#[test]
fn segment_fields_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__segment_fields_probe.aitna",
        "segment_fields_probe",
        "aitna/eval/programs/segment_fields_probe.aitna",
    );
}

/// `round(r)` of a flat region: the seats on its chart, its cap and its center, byte-exact.
#[test]
fn region_round_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__region_round_probe.aitna", "region_round_probe");
}
#[test]
fn region_round_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__region_round_probe.aitna",
        "region_round_probe",
        "aitna/eval/programs/region_round_probe.aitna",
    );
}

/// The keys `Bevel.faces` and `Edges.span`, byte-exact.
#[test]
fn bevel_cuts_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__bevel_cuts_probe.aitna",
        "bevel_cuts_probe",
        "aitna/eval/programs/bevel_cuts_probe.aitna",
    );
}

/// `faces(s, made: bevel)`: the key `made` of a provenance target, byte-exact.
#[test]
fn made_faces_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__made_faces_probe.aitna", "made_faces_probe");
}
#[test]
fn made_faces_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__made_faces_probe.aitna",
        "made_faces_probe",
        "aitna/eval/programs/made_faces_probe.aitna",
    );
}

/// P2S5c CAP charts: `cap_probe` — the END cap of each profile-along-an-axis solid
/// (cyl/extrude/sweep/loft/revolve-sector) via `_cap_on_solid`->`_cap_chart`
/// dispatch->`_cap_chart_from`, `_profile_extent` (recursive flat chart / `_geo_aabb`
/// spans). `@ (0.5,0.5)` on each + a `grid` on the cyl cap. Hand-checked: `cap(at:end)
/// on post` (cyl h=0.6) -> centre (0,0,0.3); `cap(at:start) on sector` -> (0.4,0,0).
#[test]
fn cap_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__cap_probe.aitna", "cap_probe");
}
/// Byte-exact: the cap centres are arithmetic + a `sqrt` axis basis; the sector cap
/// alone rides θ=angle cos/sin (0-ULP) — a transcendental miss would fail here.
#[test]
fn cap_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__cap_probe.aitna",
        "cap_probe",
        "aitna/eval/programs/cap_probe.aitna",
    );
}

/// P2S5c PLANAR-CUT (faces) chart: `planar_cut_probe` — `faces from <halfspace>`
/// (`box ∖ cutter`) -> `_faces_cut_plane` (`_find_cut_host` scans the body for the
/// `∖` the halfspace feeds; outward normal +N for `∖`) -> `_planar_cut_chart` (plane
/// clipped to the AABB's 12 edges, `neumaier_sum` centroid, `_axis_basis` extent).
/// Hand-checked: `cut_face @ (0.5,0.5)` -> (0.1,0,0.3) on the cut plane x=0.1;
/// `@ (0,0)` -> the (0.1,−0.4,0) corner. Exercises the `Geo::Faces` chart arm.
#[test]
fn planar_cut_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__planar_cut_probe.aitna", "planar_cut_probe");
}
/// Byte-exact: the cut-face centroid rides `neumaier_sum`; the per-edge crossing
/// `t = da/(da−db)` + tangent-frame dots are exact — no trig/hypot on the wire path.
#[test]
fn planar_cut_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__planar_cut_probe.aitna",
        "planar_cut_probe",
        "aitna/eval/programs/planar_cut_probe.aitna",
    );
}

/// P2S5c REGION-FINISH closure: `region_finish_probe` — a `planar`/`tubular` FINISH
/// subject resolves through the chart kernel to a `{kind:planarplane, point, normal}`
/// (`selector_region` normal arm -> `planar_plane`: chart + sample the face centre)
/// / `{kind:tubular, caps, facing, rail}` (`tube_caps`/`tube_rail`) region — closing
/// the Slice-1 `selector_region` planar/tubular deferrals. Hand-checked: planarplane
/// point (0,0,0.2) (slab +Z face); tubular caps [((0,0,0),(0,0,−1)),…], rail 3 pts.
#[test]
fn region_finish_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__region_finish_probe.aitna", "region_finish_probe");
}
/// Byte-exact: the planarplane centre is arithmetic (cardinal bbox face); the tubular
/// cap normals ride the NAIVE `_unit` (sqrt of a dot) — a `vector_norm` here diverges.
#[test]
fn region_finish_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__region_finish_probe.aitna",
        "region_finish_probe",
        "aitna/eval/programs/region_finish_probe.aitna",
    );
}

/// P3a RELIEF MeshData (emboss/engrave, §3.9): `tread_plate` — 4 disjoint `quad`
/// grip pips EMBOSSED + a `quad` drain slot ENGRAVED into a flat `planar on plate`
/// chart. Each mark grafts a symbolic `MeshData` (8 verts / 6 faces via
/// `_relief_mesh`→`_quad_grid`, conform-lifted through the chart) onto the plate
/// with an `Op(union|diff, host, mesh)`; the `with:` material becomes a
/// `region`/`provenance` finish. Reproduces the plate part's
/// `Op(diff, union(union(union(union(bevel,pip),pip2),pip3),pip4), drain)` tree +
/// 5 relief `MeshData` + 6 finishes byte-exact. The booleans are NOT executed here
/// (that is Phase 3b / manifold). Disjoint slice only.
#[test]
fn tread_plate_full_ir_matches_golden_modulo_provenance() {
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(root().join("aitna/golden/ir_wire/tread_plate.ir.json")).unwrap(),
    )
    .unwrap();
    let ir = compile_twin("gallery__tread_plate.aitna", "tread_plate", None);
    let got = wire_json(&ir);
    assert_eq!(
        strip_prov(&got),
        strip_prov(&golden),
        "tread_plate static IR diverged from golden (modulo provenance)"
    );
}
/// P3a byte-exact provenance gate: `tread_plate` WITH provenance byte-matches the
/// post-freeze golden — the relief `MeshData` verts (chart `sample` + naive
/// arithmetic, no summation/`vector_norm` on the disjoint path) print with the
/// reference's exact float repr, and the region-provenance finish targets carry the
/// empty `MeshData` (the `_prov` span is not serialized).
#[test]
fn tread_plate_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "gallery__tread_plate.aitna",
        "tread_plate",
        "aitna/gallery/tread_plate.aitna",
    );
}

/// P3a INTERACTING RELIEF (emboss/engrave, §3.9 region ARRANGEMENT):
/// `overlap_relief_probe` — TWO equal `quad` emboss marks on ONE shared `surface`
/// handle whose footprints CROSS, so `_fp_relation` reports non-disjoint and the
/// pass routes to `_apply_relief_group` → `arrange.region_meshes` (the exact 2-D
/// sweep-line arrangement: canonical rotation → snap-weld → trapezoidation →
/// per-cell H=Σdz labels → conform T-junction resolution) instead of the disjoint
/// conform-grid path. The three cells (A-only, B-only, A∩B at double height) join
/// through step walls into ONE RAISED union solid (`Op(union, plate, MeshData)`;
/// both marks emboss, so no cut). Locks banker's-round weld/conform keys, the
/// geometry-keyed footprint sort, and neumaier centroid/H sums against the golden.
#[test]
fn overlap_relief_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__overlap_relief_probe.aitna",
        "overlap_relief_probe",
    );
}
/// The byte-exact half: the region arrangement's `MeshData` verts/faces + per-face
/// SPANS (the emboss statements' `[l,c,el,ec]` source positions) byte-match the
/// post-freeze golden — the frontier for the 2-D arrangement's determinism.
#[test]
fn overlap_relief_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__overlap_relief_probe.aitna",
        "overlap_relief_probe",
        "aitna/eval/programs/overlap_relief_probe.aitna",
    );
}

// =====================================================================// C7 STAMP_HEADS combinator gate battery — one probe per combinator that lacked
// a byte-exact ir_wire gate (linear/map/chain/scatter/mirror). Triage: GREEN
// gates are ACTIVE; RED gates are #[ignore]d with the precise port TODO so the
// branch stays fully green and the follow-up port just un-ignores them.
//
// The wire form splits by the combinator BODY: a SHAPE body harvests as instance
// `::`-PartNodes (Rust `combinator_of`, compile.rs — supports `grid|linear|ring|
// radial ON S` charts + chart-free `mirror` / `place(radial|ring)` ONLY); a
// RAW-GEO body bakes a `G.Group` geo VALUE, and `geo.rs` has NO `Group` variant.
// =====================================================================
/// GREEN — `mirror(axis:x) of { leaf }`: a chart-free reflection replicator baking
/// `wings::0__blade` (identity) + `wings::1__blade` (x-reflection, det -1) instance
/// parts via the ported `mirror_stamps` path (the same hinge_walker exercises). Both
/// part geos are `Xf` (instance path), fully in scope.
#[test]
fn mirror_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__mirror_probe.aitna", "mirror_probe");
}
#[test]
fn mirror_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__mirror_probe.aitna",
        "mirror_probe",
        "aitna/eval/programs/mirror_probe.aitna",
    );
}

/// GREEN — `mirror(axis:x) of { <raw geo> }`: a raw-geo mirror body evaluates to a
/// `G.Group` (two posed geos, no rig), so the single `fin` part's geo is a `Group`
/// node — `[subj, Xf(scale(-1,1,1), subj)]`. Ported via `Geo::Group` + the raw-geo
/// tier of `eval_mirror_geo` (`_call_mirror` uniform path). Byte-exact.
#[test]
fn mirror_geo_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__mirror_geo_probe.aitna",
        "mirror_geo_probe",
        "aitna/eval/programs/mirror_geo_probe.aitna",
    );
}

/// The raw-geo mirror pair for a given `mirror(…)` head spelling: parse, eval the
/// single part through `eval_mirror_geo`, return the MIRRORED side (`items[1]`,
/// an `Xf(reflect, subj)` — the outer mat is the reflect stamp on its own).
fn mirror_pair(head: &str) -> Result<Geo, String> {
    let src = format!(
        "t = shape {{\n  part pair = {head} of {{ cube((0.1, 0.1, 0.1)) |> move((0.5, 0, 0.3)) }}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "t" => Some(body),
            _ => None,
        })
        .expect("shape");
    let mut env = Env::from_body(body);
    let part = body
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Named { tag: NamedTag::Part, value, .. } => Some(value),
            _ => None,
        })
        .expect("part");
    let geo = env.eval(part)?.geo()?;
    match geo {
        Geo::Group { mut items, .. } if items.len() == 2 => Ok(items.remove(1)),
        other => Err(format!("expected a 2-item Group, got {other:?}")),
    }
}

/// `mirror(…) of [a, b]` — the instance ordinal spelled positionally. Copy 0 is
/// the original and takes `a`; copy 1 is the reflection and takes `b`. This is the
/// tier that varies the PART per side: `finish X with:[m0, m1]` varies only the
/// material, and the `i` binder varies only the arguments. The reference cycles
/// `elems[i % len]` (`_call_mirror`, `evaluator.py:3857`), so a ONE-entry list
/// gives both sides the same body.
#[test]
fn mirror_of_a_list_cycles_the_part_per_side() {
    fn sides(list: &str) -> Vec<Geo> {
        let src = format!("t = shape {{\n  part pair = mirror(axis: x) of {list}\n}}\n");
        let prog = aitna_core::parse(&src).expect("parse");
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "t" => Some(body),
                _ => None,
            })
            .expect("shape");
        let mut env = Env::from_body(body);
        let part = body
            .iter()
            .find_map(|st| match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, value, .. } => Some(value),
                _ => None,
            })
            .expect("part");
        match env.eval(part).expect("eval").geo().expect("geo") {
            Geo::Group { items, .. } => items,
            other => panic!("expected a Group, got {other:?}"),
        }
    }

    // two entries: side 0 is the cube (a `box` prim), side 1 the reflected sphere.
    let two = sides("[cube((0.2, 0.2, 0.2)), sphere(0.3)]");
    assert_eq!(two.len(), 2, "a mirror always makes exactly two instances");
    assert!(
        matches!(&two[0], Geo::Prim { kind, .. } if kind == "box"),
        "side 0 must be the FIRST list entry, unreflected: {:?}",
        two[0]
    );
    // side 1 is the reflected SECOND entry — an `Xf(reflect, sphere)`.
    let Geo::Xf { child: Some(child), .. } = &two[1] else {
        panic!("side 1 must be an Xf(reflect, …): {:?}", two[1])
    };
    assert!(
        matches!(&**child, Geo::Prim { kind, .. } if kind == "sphere"),
        "side 1 must be the SECOND list entry: {child:?}"
    );

    // one entry: `elems[i % len]` gives both sides the same body.
    let one = sides("[cube((0.2, 0.2, 0.2))]");
    assert_eq!(one.len(), 2);
    let Geo::Xf { child: Some(child), .. } = &one[1] else { panic!("side 1 must be an Xf") };
    assert!(matches!(&**child, Geo::Prim { kind, .. } if kind == "box"));

    // an EMPTY list picks no body — refuse, never emit a silent one-sided mirror.
    let src = "t = shape {\n  part pair = mirror(axis: x) of []\n}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .expect("shape");
    let mut env = Env::from_body(body);
    let part = body
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Named { tag: NamedTag::Part, value, .. } => Some(value),
            _ => None,
        })
        .expect("part");
    assert!(env.eval(part).is_err(), "an empty `of []` must refuse");
}

/// The outer reflect stamp of a mirrored side as a `Mat4`.
fn reflect_mat(side: Geo) -> aitna_core::mat4::Mat4 {
    let Geo::Xf { mat, .. } = side else {
        panic!("mirrored side is not an Xf: {side:?}")
    };
    let Geo::Mat4 { m, .. } = *mat else { panic!("Xf mat is not a Mat4") };
    aitna_core::mat4::Mat4::of(m.try_into().expect("16 entries"))
}

/// `mirror normal:(v)` accepts ANY plane orientation (Householder, 2026-07-28,
/// reference `_mirror_mat` parity — TODO.md "mirror normal:" resolved). The
/// cardinal fast path keeps the EXACT diagonal matrix (wire-byte contract: a
/// naive Householder on a cardinal n̂ writes −0.0 off-diagonals); an oblique
/// (1,1,1) is now a real plane reflection, NOT the old diag(−1,−1,−1) point
/// inversion; and a ZERO normal still refuses loudly (it picks no plane).
#[test]
fn mirror_zero_normal_refused_cardinal_bytes_kept_oblique_reflects() {
    // zero normal: the only refusal left
    let err = mirror_pair("mirror(normal: (0, 0, 0))").expect_err("zero normal must refuse");
    assert!(err.contains("degenerate"), "wrong error for zero normal: {err}");

    // cardinal: exact diagonal bytes, still improper
    let m = reflect_mat(mirror_pair("mirror(normal: (0, 0, -1))").expect("cardinal normal evals"));
    assert_eq!(m.xform_point([0.5, 0.0, 0.3]), [0.5, 0.0, -0.3]);
    assert!(m.linear_det() < 0.0, "cardinal reflection must be improper");
    assert_eq!(
        m.m,
        Mat4::scale([1.0, 1.0, -1.0]).m,
        "cardinal normal must keep the exact diagonal matrix (wire bytes)"
    );

    // oblique (1,1,1): a plane reflection, not a point inversion — the image of
    // p keeps its in-plane component: p − 2(p·n̂)n̂ = (0.5,0,0.3) − (8/15)(1,1,1)
    let m = reflect_mat(mirror_pair("mirror(normal: (1, 1, 1))").expect("oblique normal evals"));
    let c = m.xform_point([0.5, 0.0, 0.3]);
    let want = [0.5 - 8.0 / 15.0, -8.0 / 15.0, 0.3 - 8.0 / 15.0];
    for (a, b) in c.iter().zip(want) {
        assert!((a - b).abs() < 1e-9, "(1,1,1) reflection image wrong: {c:?}");
    }
    assert!(
        (m.linear_det() + 1.0).abs() < 1e-9,
        "an oblique mirror must have det −1, got {}",
        m.linear_det()
    );
}

/// The oblique-mirror fix (TODO.md "mirror normal:", landed 2026-07-28): an
/// oblique `normal:` produces the Householder reflection I − 2n̂n̂ᵀ — for
/// n̂ = (1,1,0)/√2 the reflect stamp maps (0.5, 0, 0.3) → (0, −0.5, 0.3) with
/// det −1 (handedness flips, so the §3.2.1 pseudovector hinge law fires).
#[test]
fn mirror_oblique_normal_is_a_true_reflection() {
    let m = reflect_mat(mirror_pair("mirror(normal: (1, 1, 0))").expect("oblique normal must evaluate"));
    let c = m.xform_point([0.5, 0.0, 0.3]);
    assert!(
        (c[0]).abs() < 1e-9 && (c[1] + 0.5).abs() < 1e-9 && (c[2] - 0.3).abs() < 1e-9,
        "Householder image of the cube center is wrong: {c:?}"
    );
    assert!(m.linear_det() < 0.0, "an oblique mirror must be improper (det<0)");
    // normal length must not matter (n is normalized first)
    let m2 = reflect_mat(mirror_pair("mirror(normal: (3, 3, 0))").expect("scaled normal evals"));
    let c2 = m2.xform_point([0.5, 0.0, 0.3]);
    for (a, b) in c.iter().zip(c2) {
        assert!((a - b).abs() < 1e-12, "normal length changed the reflection: {c2:?}");
    }
}

/// `mirror at:(p)` — p is a POINT on the mirror plane: reflect = T(p)·H·T(−p)
/// (reference `_mirror_mat`). Works with `axis:` and `normal:`; absent = a
/// plane through the origin (the exact diagonal, unchanged bytes).
#[test]
fn mirror_at_reflects_about_an_offset_plane() {
    // axis:x at:(0.4,0,0): x → 0.8 − x, so the cube center 0.5 lands at 0.3
    let m = reflect_mat(
        mirror_pair("mirror(axis: x, at: (0.4, 0, 0))").expect("axis + at evals"),
    );
    let c = m.xform_point([0.5, 0.0, 0.3]);
    assert!(
        (c[0] - 0.3).abs() < 1e-9 && c[1].abs() < 1e-9 && (c[2] - 0.3).abs() < 1e-9,
        "offset-plane image wrong: {c:?}"
    );
    assert!(m.linear_det() < 0.0, "offset reflection must stay improper");
    // a point ON the plane is fixed
    let f = m.xform_point([0.4, 0.7, -0.2]);
    for (a, b) in f.iter().zip([0.4, 0.7, -0.2]) {
        assert!((a - b).abs() < 1e-9, "plane point moved: {f:?}");
    }
    // oblique normal + at: — plane x+y = 0.4 through (0.4, 0, 0):
    // image of p is p − 2((p−q)·n̂)n̂, q = (0.4,0,0), n̂ = (1,1,0)/√2
    let m = reflect_mat(
        mirror_pair("mirror(normal: (1, 1, 0), at: (0.4, 0, 0))").expect("normal + at evals"),
    );
    let c = m.xform_point([0.5, 0.0, 0.3]);
    assert!(
        (c[0] - 0.4).abs() < 1e-9 && (c[1] + 0.1).abs() < 1e-9 && (c[2] - 0.3).abs() < 1e-9,
        "offset oblique image wrong: {c:?}"
    );
    // no at: — the origin plane, exact diagonal bytes as ever
    let m = reflect_mat(mirror_pair("mirror(axis: x)").expect("bare axis evals"));
    assert_eq!(
        m.m,
        Mat4::scale([-1.0, 1.0, 1.0]).m,
        "no-at: axis mirror must keep the exact diagonal matrix (wire bytes)"
    );
}

/// RED — `linear(count:3, offset:(0,0,0.3)) of { seg }`: a CHART-FREE linear
/// replicator baking `row::N__bar` instance parts. Rust `combinator_of` harvests
/// only `linear ON S` flat charts plus chart-free `mirror`/`place(radial|ring)`;
/// chart-free `linear` is not a recognized instance-expansion, so the part is left
/// as an un-evaluated combinator call.
#[test]
fn linear_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__linear_probe.aitna",
        "linear_probe",
        "aitna/eval/programs/linear_probe.aitna",
    );
}

/// RED — `map(count:2) of { i: index -> seg }`: the indexed replicator (identity
/// frames) baking `stack::N__bar` instance parts. `combinator_of` returns None for
/// `map` (no chart mount, not mirror/place), so the instance harvest never fires.
#[test]
fn map_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__map_probe.aitna",
        "map_probe",
        "aitna/eval/programs/map_probe.aitna",
    );
}

/// GREEN — `grid(rows:2, cols:2, gap:(0.2,0.2)) of { seg }`: a chart-free BARE grid
/// replicator (no `on S`, no `place(...)`) baking a CENTERED 2x2 of `g::N__bar`
/// instance parts via the ported `grid_stamps` path (`x=(c-(cols-1)/2)*gx`,
/// `y=(r-(rows-1)/2)*gy`, z=0, identity roll). Both struct + byte-exact prov gates.
#[test]
fn grid_bare_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__grid_bare_probe.aitna", "grid_bare_probe");
}
#[test]
fn grid_bare_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__grid_bare_probe.aitna",
        "grid_bare_probe",
        "aitna/eval/programs/grid_bare_probe.aitna",
    );
}

/// GREEN — `radial(count:4, radius:0.5) of { seg }`: a chart-free BARE radial
/// replicator (no `on S`, no `place(...)`) baking 4 `r::N__bar` instance parts on a
/// 0.5 circle (`_frames_ring`, rot_z(th) roll, face_out). Both struct + prov gates.
#[test]
fn radial_bare_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__radial_bare_probe.aitna", "radial_bare_probe");
}
#[test]
fn radial_bare_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__radial_bare_probe.aitna",
        "radial_bare_probe",
        "aitna/eval/programs/radial_bare_probe.aitna",
    );
}

/// GREEN — `ring(count:4, radius:0.5) of { seg }`: a chart-free BARE ring replicator
/// (no `on S`, no `place(...)`) baking 4 `r::N__bar` instance parts on a 0.5 circle
/// (`_frames_ring`, rot_z(th) roll, face_out). Its geometry wire is byte-for-byte
/// identical to `radial_bare_probe` (both bare forms dispatch to `_frames_ring`);
/// only provenance (source path, cols) differs. Both struct + prov gates.
#[test]
fn ring_bare_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__ring_bare_probe.aitna", "ring_bare_probe");
}
#[test]
fn ring_bare_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__ring_bare_probe.aitna",
        "ring_bare_probe",
        "aitna/eval/programs/ring_bare_probe.aitna",
    );
}

/// GREEN — `chain(count:3) of { i: index -> link_seg(bend: i*0.2) }`: the sequential
/// tip-to-tail fold baking `spine::N__bar` parts + `spine::N__flex` joints, each
/// copy's hinge riding the prior copy's leaf via cross-copy `instance-joint-parent`
/// edges. Ported via `harvest_chain` (`_call_chain`): per-copy `_geo_aabb` measure +
/// `translate(0,0,acc_z−zmin)` stack (`acc_z += (zmax−zmin)+gap`) + `leaf_joint`
/// (deepest-joint) cross-copy re-parenting. Both struct + byte-exact prov gates.
#[test]
fn chain_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__chain_probe.aitna", "chain_probe");
}
#[test]
fn chain_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__chain_probe.aitna",
        "chain_probe",
        "aitna/eval/programs/chain_probe.aitna",
    );
}

/// RC5 — a joint axis read from a `let`-bound Frame MEMBER.
/// `chain_tentacle::tentacle_segment`: `joint flex = hinge link to:pf.normal`
/// where `let pf: Frame = pivot (0,0,0) about:(1,0,0)`. `pf.normal` must resolve
/// to the frame axis `(1,0,0)`, not the default `(0,0,1)`. Gated at the
/// `tentacle_segment` sub-shape (the file's last shape, `tentacle`, uses unported
/// `fn`/`chain`). Linear (no trig) → byte-exact prov gate. (The sub-shape was
/// named `segment` until 2026-08-17, where it shadowed the `segment(a, b)`
/// primitive — AUTHORING_ISSUES AF-30.)
#[test]
fn segment_frame_member_axis_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__chain_tentacle.aitna", "tentacle_segment");
}
#[test]
fn segment_frame_member_axis_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__chain_tentacle.aitna",
        "tentacle_segment",
        "aitna/eval/programs/chain_tentacle.aitna",
    );
}

/// RC6 — a joint mounted on a DERIVED axis `part @ axis`. `semaphore_signal`:
/// `joint pivot = hinge arm to:(pin @ axis)` attributes the source part `pin` as
/// the joint `mount` (kind `derived-axis`) and seats the pivot at the pin's
/// measured cylinder-axis origin `(0,0,2.0)` via `geo_axis`. Byte-exact prov gate.
#[test]
fn semaphore_at_axis_mount_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__semaphore_signal.aitna", "semaphore_signal");
}
#[test]
fn semaphore_at_axis_mount_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__semaphore_signal.aitna",
        "semaphore_signal",
        "aitna/eval/programs/semaphore_signal.aitna",
    );
}

/// RC7 — the §3.9 relief OVERLAP arrangement, whole-IR. `traction_plate`: two
/// `emboss` pads + one `engrave` channel whose charted footprints overlap at a
/// shared corner, driving the raised/cut region meshes (330 raised + 40 cut
/// faces). Guards the `relief.rs` arrangement (a real-asset overlap-corner golden
/// beyond the single-overlap probe). Struct gate; the byte-exact prov gate carries
/// the canonical-rotation trig, so it is kept SEPARATE (a libm last-ULP mismatch
/// there can't mask an arrangement bug the struct gate catches).
#[test]
fn traction_plate_relief_overlap_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__traction_plate.aitna", "traction_plate");
}
#[test]
fn traction_plate_relief_overlap_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__traction_plate.aitna",
        "traction_plate",
        "aitna/eval/programs/traction_plate.aitna",
    );
}

/// GREEN — `scatter(count:4, seed:1, dist:jittered) on top of { <raw geo> }`: the
/// `specks` part geo is a rig-less `Group` of 4 `Xf(box, Mat4)` posed copies. Ported
/// via `Geo::Group` + `eval_scatter` (`_call_scatter`): `_hash01` (FNV-1a u32-wrap +
/// banker's-round quantization), `_jittered_coords`, the chart sample + `quarter`-yaw
/// tangent basis, `translate(o) @ rot`. Both struct + byte-exact prov gates. (poisson/
/// voronoi dists stay unported — they error loudly; no golden exercises them.)
#[test]
fn scatter_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__scatter_probe.aitna", "scatter_probe");
}
#[test]
fn scatter_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__scatter_probe.aitna",
        "scatter_probe",
        "aitna/eval/programs/scatter_probe.aitna",
    );
}

// =====================================================================// TEXTURE feature-surface gate battery — a recent feature the corpus barely
// drove. One probe per axis of the texture surface: all 7 TEXTURE_PATTERNS, all
// 4 UV_MODES, a texture on every texturable MaterialDef channel, scale-vs-pitch
// metric grain, colors/range, image-backed, and flow/flow_width. Direct-part
// finishes now reach the wire (the RATIFIED materials-in-IR change), so each
// bare `finish <part> with:<tex|mat>` emits a Finish record whose `material`
// (MaterialDef) / TextureDef must byte-match the reference. The TextureDef +
// MaterialDef wire is already ported (hazard_bollard is byte-exact), so these
// are expected GREEN; any RED is a genuine texture gap (a param/pattern/uv/
// channel Rust mis-handles) and gets #[ignore]d with a precise reason.
// =====================================================================
/// GREEN — all 7 TEXTURE_PATTERNS (checker/grid/noise/gradient/dots/voronoi/
/// wave), one bare `texture` finish each, so each `pattern:` enum word round-
/// trips into a base_color TextureDef. Both struct + byte-exact prov gates.
#[test]
fn tex_patterns_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_patterns_probe.aitna", "tex_patterns_probe");
}
#[test]
fn tex_patterns_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_patterns_probe.aitna",
        "tex_patterns_probe",
        "aitna/eval/programs/tex_patterns_probe.aitna",
    );
}

/// GREEN — wood: `rings`, `frame:`, `stretch:` and the operation `phase`.
#[test]
fn tex_wood_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_wood_probe.aitna", "tex_wood_probe");
}
#[test]
fn tex_wood_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_wood_probe.aitna",
        "tex_wood_probe",
        "aitna/eval/programs/tex_wood_probe.aitna",
    );
}

/// GREEN — ONE material with a `texture(...)` on EVERY texturable channel
/// (base_color/emission color chans, metallic/roughness scalar-tex chans, normal
/// texture-only), so the single MaterialDef wire holds 5 TextureDef sub-values
/// (each a distinct pattern + params). Both struct + byte-exact prov gates.
#[test]
fn tex_channels_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_channels_probe.aitna", "tex_channels_probe");
}
#[test]
fn tex_channels_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_channels_probe.aitna",
        "tex_channels_probe",
        "aitna/eval/programs/tex_channels_probe.aitna",
    );
}

/// GREEN — the 4 UV_MODES: box/triplanar/generated on direct parts (world-space
/// projections), chart on a `surface` region (its own parameterization → a
/// `region` target). Each round-trips into the Finish `uv` field. Both gates.
#[test]
fn tex_uv_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_uv_probe.aitna", "tex_uv_probe");
}
#[test]
fn tex_uv_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_uv_probe.aitna",
        "tex_uv_probe",
        "aitna/eval/programs/tex_uv_probe.aitna",
    );
}

/// GREEN — `scale` (repeat count) vs `pitch` (metric world grain, mutually
/// exclusive) on separate textures, plus `colours:` palette + `range:` output
/// remap, so every non-image TextureDef param lands on the wire. Both gates.
#[test]
fn tex_grain_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_grain_probe.aitna", "tex_grain_probe");
}
#[test]
fn tex_grain_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_grain_probe.aitna",
        "tex_grain_probe",
        "aitna/eval/programs/tex_grain_probe.aitna",
    );
}

/// GREEN — an `image:"path.png"` image-backed texture (image XOR pattern; the
/// path is DATA on the TextureDef `image` field, need not exist) + an image with
/// a `scale:` repeat, so the image+scale pairing round-trips. Both gates.
#[test]
fn tex_image_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_image_probe.aitna", "tex_image_probe");
}
#[test]
fn tex_image_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_image_probe.aitna",
        "tex_image_probe",
        "aitna/eval/programs/tex_image_probe.aitna",
    );
}

/// GREEN — texture-sort step 2: the lifted `*`, `+`, `-` and `smoothstep`,
/// `clamp`, `remap` (`TexOp` mul/add/sub and the point functions), a hard
/// smoothstep mask on three channels, and the pipe form. Both gates.
#[test]
fn tex_ring_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_ring_probe.aitna", "tex_ring_probe");
}
#[test]
fn tex_ring_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_ring_probe.aitna",
        "tex_ring_probe",
        "aitna/eval/programs/tex_ring_probe.aitna",
    );
}

/// A BOUND `colours:` list reads the same as a literal one (the texture-sort
/// plan, step 0). The `texture` arm once matched only a literal `[…]`, so
/// `colours: tones` reached the wire as `[]` and the pattern lost both tones,
/// while the reference evaluator kept them. The list hops through a
/// file-level `let` and a shape-level `let` here.
#[test]
fn texture_reads_a_bound_colors_list() {
    use aitna_core::compile::compile_static;
    let src = "let tones = [(0.9, 0.2, 0.1), (0.1, 0.1, 0.12)]\n\
               c1 = shape {\n  \
               let local_tones = tones\n  \
               part body = box((0, 0, 0), (1, 1, 1))\n  \
               part lid = box((0, 0, 2), (1, 1, 3))\n  \
               finish body with:texture(pattern: checker, scale: 4, colours: local_tones)\n  \
               finish lid with:texture(pattern: checker, scale: 4, \
               colours: [(0.9, 0.2, 0.1), (0.1, 0.1, 0.12)])\n}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { body, .. } => Some(body),
            _ => None,
        })
        .expect("shape");
    let ir = compile_static("c1", body, src, None, &std::collections::BTreeMap::new(), &prog)
        .expect("compile");
    let wire = wire_json(&ir);
    let colors: Vec<&Value> = wire["finishes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["material"]["base_colour"]["colours"])
        .collect();
    assert_eq!(colors.len(), 2);
    assert_eq!(colors[0], colors[1], "bound vs literal colours: {colors:?}");
    assert_eq!(colors[0].as_array().map(Vec::len), Some(2), "{colors:?}");
}

/// GREEN — `flow` + `flow_width`, the travelling-emissive trace: SCALAR
/// MaterialDef channels (a unit ratio + an absolute width), NOT texture
/// channels, carried as plain numbers on the MaterialDef wire. Both gates.
#[test]
fn tex_flow_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__tex_flow_probe.aitna", "tex_flow_probe");
}
#[test]
fn tex_flow_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__tex_flow_probe.aitna",
        "tex_flow_probe",
        "aitna/eval/programs/tex_flow_probe.aitna",
    );
}

/// RC1 regression gate — `@`-DERIVED FACE ANCHORS. `anchor_center_probe` declares
/// BOTH dropped forms: `(cap on drum at:end) @ center` and `(planar on slab
/// normal:…) @ center`. Each face-selector frame reaches the wire ONLY because
/// `eval_anchor` now ports the `@ center`-on-surface case (previously it hit the `_`
/// fallback, `compile_anchor` returned `Err`, and `compile_static` silently swallowed
/// it → every `@`-anchor dropped). The chart sample is finite-difference (`sqrt` on a
/// dot product) — byte-exact regardless of libm.
#[test]
fn anchor_center_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__anchor_center_probe.aitna", "anchor_center_probe");
}
#[test]
fn anchor_center_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__anchor_center_probe.aitna",
        "anchor_center_probe",
        "aitna/eval/programs/anchor_center_probe.aitna",
    );
}

/// RC2 regression gate — PART-OWNER EDGE ORDER. `loader_arm`'s three part-owner
/// edges must follow PART-DECLARATION order (shoulder_boom → forearm →
/// finger_left…), NOT the old alphabetical `owned.sort()` permutation. Pure
/// reordering, no geometry — byte-exact locks the emission order.
#[test]
fn loader_arm_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__loader_arm.aitna", "loader_arm");
}
#[test]
fn loader_arm_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__loader_arm.aitna",
        "loader_arm",
        "aitna/eval/programs/loader_arm.aitna",
    );
}

/// RAW-GEO STAMP BRIDGE gate — `raw_stamp_probe`, whole-IR byte-exact.
///
/// Every stamping combinator whose `of` body is RAW GEOMETRY: chart-free bare
/// `grid`/`linear`/`ring`/`radial`/`place (ring …)`; `place <let-bound FrameSet
/// name>` (form D — the operand is EVALUATED, as `_frames_for` does); the index
/// binder `of { i -> … }` and an unread `Frame` binder `of { f: Frame -> … }`
/// (`frame_placed` false ⇒ still posed by the frame); the `of [a, b]` cycle
/// (`elems[idx % len]`, no binder); and on-chart seats over a flat planar-selector
/// host plus a CURVED cylindrical host.
///
/// The wire contract: a PLAIN part whose geo is `Group{items:[Xf(mat, child)…],
/// rig: null, stamps: []}` — no `InstanceNode`, no assembly edges.
#[test]
fn raw_stamp_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__raw_stamp_probe.aitna", "raw_stamp_probe");
}
#[test]
fn raw_stamp_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__raw_stamp_probe.aitna",
        "raw_stamp_probe",
        "aitna/eval/programs/raw_stamp_probe.aitna",
    );
}

/// `where` INERTNESS gate — a validity predicate is CHECKED (`sem.rs` E-CONSTR /
/// W-WHERE-REST), never solved, and contributes NOTHING to the wire: `A.WhereStmt`
/// appears nowhere in `evaluator.py`/`ir.py` and `AssetIR` has no predicate field.
/// `where_probe` rides two predicates (one constant-true, one over a `let`) on a
/// real 2-part + anchor + joint body; the golden — minted from the REFERENCE — is
/// byte-identical (modulo provenance) with the predicates deleted.
#[test]
fn where_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__where_probe.aitna", "where_probe");
}
#[test]
fn where_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__where_probe.aitna",
        "where_probe",
        "aitna/eval/programs/where_probe.aitna",
    );
}

/// Scalar math builtin gate — every name in `vocab.MATH1` / `vocab.MATH2`
/// (`sin cos tan asin acos atan sqrt abs deg` / `atan2 min max mod`), each result
/// riding a `move` translation so it lands verbatim in a Mat4 column. Pins the
/// float hazards the table hides: `deg` is `math.radians` with the constant folded
/// FIRST (`f64::to_radians`, NOT `x * PI / 180.0`); `min`/`max` are Python's
/// ordered-comparison builtins so the FIRST argument survives a tie
/// (`min(0.0,-0.0) == +0.0`, `min(-0.0,0.0) == -0.0` — `f64::min` leaves this
/// unspecified); `mod` is Python float `%`, sign of the DIVISOR with
/// `copysign(0.0, b)` on an exactly-zero remainder. The golden carries signed
/// zeroes verbatim, so the tie/sign arms are genuinely observable.
#[test]
fn mathfn_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__mathfn_probe.aitna", "mathfn_probe");
}
#[test]
fn mathfn_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__mathfn_probe.aitna",
        "mathfn_probe",
        "aitna/eval/programs/mathfn_probe.aitna",
    );
}

/// Unary `√` gate — the prefix-glyph spelling of `sqrt` (`_ev_Unary`,
/// evaluator.py:304-305). `sqrt_glyph_probe` routes it through a `let`, a bare
/// literal, a `move` component and a `scale` component. IEEE-exact, so the gate
/// is about the glyph REACHING the arithmetic, not about ULPs.
#[test]
fn sqrt_glyph_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__sqrt_glyph_probe.aitna", "sqrt_glyph_probe");
}
#[test]
fn sqrt_glyph_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__sqrt_glyph_probe.aitna",
        "sqrt_glyph_probe",
        "aitna/eval/programs/sqrt_glyph_probe.aitna",
    );
}

/// `scatter dist:` gate — the two non-default distributions
/// (`_poisson_coords` / `_voronoi_coords`, evaluator.py:2746 / :2762). Poisson is
/// dart-throwing whose rejection scan runs in INSERTION order and short-circuits on
/// `>= r²`; voronoi is 3 Lloyd iterations on a fixed 24×24 grid with a STRICT-`<`
/// nearest-seed tie-break (first minimum wins) and a NAIVE centroid accumulation
/// (`neumaier_sum` would be WRONG — the reference uses `+=`, not `sum()`). Both
/// compare squared distances written `**2`, i.e. a real libm `pow(x, 2.0)` that
/// differs from `x * x` by 1 ULP on ~0.08% of inputs — a drift there can flip a
/// comparison and change the whole point set, so byte-exactness here is a real gate.
/// No corpus asset uses `dist:voronoi`; this probe is its only coverage.
#[test]
fn scatter_dist_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__scatter_dist_probe.aitna", "scatter_dist_probe");
}
#[test]
fn scatter_dist_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__scatter_dist_probe.aitna",
        "scatter_dist_probe",
        "aitna/eval/programs/scatter_dist_probe.aitna",
    );
}

/// `align <frame>` gate — the GEOMETRIC half of `attach` (`_xf_align`,
/// evaluator.py:2003-2015): `frame_mat(tgt) @ frame_inv(_make_frame((0,0,0),
/// (0,0,1),(0,1,0)))`, baked as a pose Mat4 with NO relation edge. `_frame_inv` is
/// a transpose-plus-negated-dot of an ORTHONORMAL basis, not a general inverse, and
/// the multiply ORDER matters. `align_probe` covers a tilted anchor frame, the
/// default frame, a chained `|> move`, a `surf @ (u,v)` sample and a
/// `part @ center`; `stud_neg` pins the product itself — `frame_inv` of a zero
/// origin carries a `-0.0` translation column, so a `-0.0` frame origin emerges as
/// `+0.0`, which only happens if the matmul is really performed.
#[test]
fn align_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__align_probe.aitna", "align_probe");
}
#[test]
fn align_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__align_probe.aitna",
        "align_probe",
        "aitna/eval/programs/align_probe.aitna",
    );
}

/// `fn` gate — user-defined functions. A fn is a CLOSURE (`FnVal`,
/// evaluator.py:92): `call_fn` (evaluator.py:598-615) evaluates the ARGUMENTS in
/// the caller's scope but the BODY in the fn's DEFINING scope, so an imported /
/// file-level fn resolves its own module's siblings, never the caller's. The
/// file-level `stack_lift` in this probe reads a `bay_gap` the shape ALSO binds,
/// and the `stacked` part's Z column is the witness: 1 * 0.25 * 2 = 0.5 from the
/// FILE binding, versus 1 * 4.0 * 2 = 8.0 from the caller's — a silent wrong
/// answer with no other symptom. Also covered: a block body (`let` locals bound
/// sequentially then a `result` union), a fn calling a fn, a fn used in a pipe
/// (the subject splices in as positional arg 0, evaluator.py:1645), both args
/// passed NAMED in reverse declaration order, a zero-arg fn, and an
/// expression-body fn driving a coupled joint DOF (`rest` 0.55).
#[test]
fn fn_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__fn_probe.aitna", "fn_probe");
}
#[test]
fn fn_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__fn_probe.aitna",
        "fn_probe",
        "aitna/eval/programs/fn_probe.aitna",
    );
}

/// `catmull [...]` + `elbow` gate — the two remaining Path constructors
/// (`_call_catmull` / `_call_elbow`, evaluator.py:1517 / :1540).
///
/// catmull is a UNIFORM Catmull-Rom with ENDPOINT DOUBLING (`pathmath.catmull_rom`),
/// `(len(P) - 1) * 10 + 1` points. Its basis is a left-to-right `+` chain whose
/// ORDER is load-bearing (float `+` is not associative): a Horner factoring, or
/// commuting `4*p2` ahead of `-5*p1` inside the t² coefficient, each shifts the
/// last ULP — `pathmath::tests::catmull_rom_matches_cpython_bit_exact` pins the
/// kernel, and this pins it THROUGH the wire, since a travel joint carries its
/// whole sampled curve as `path`.
///
/// `circulate` rides a CLOSED loop (first control point repeated) at t = 1, so
/// `sample_polyline` must WRAP (`t % 1.0` → 0) and hand back the FIRST segment's
/// tangent; a clamping (open) reading would give the LAST segment's. That is the
/// cyclic-travel discriminator, and the arc-length walk behind it is exactly where
/// the `math.dist` / Neumaier determinism bug lived.
///
/// `corner`/`rounded` cover both `elbow` arms: bare (3 points verbatim) and
/// `fillet:` (legs trimmed to `min(fillet, L/2)` — one leg hits each branch of the
/// `min` — plus a 9-point quadratic Bézier, 11 points total). `_trim`'s
/// `L = math.sqrt(sum(x * x for x in d))` is the BUILTIN `sum()`, so it is
/// Neumaier-compensated — NOT a naive fold and NOT `math.dist`. No corpus asset
/// takes the `fillet:` arm; this probe is its only coverage.
#[test]
fn catmull_elbow_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__catmull_elbow_probe.aitna",
        "catmull_elbow_probe",
    );
}
#[test]
fn catmull_elbow_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__catmull_elbow_probe.aitna",
        "catmull_elbow_probe",
        "aitna/eval/programs/catmull_elbow_probe.aitna",
    );
}

/// 2-D profile prim gate (`annulus`/`sector`/`ngon`/`polygon`) — the flat prims the
/// chart/vocab tier modelled long before the builtins that produce them existed.
/// `geo_prim2d_probe` pins the four hazards: the `?`-optional `sector` defaults
/// (`a0` = 0.0, `a1` = TAU, and `a1` still defaults when only `a0` is given),
/// Python's BANKER'S `round` on `ngon` sides (6.5 -> 6, 7.5 -> 8), `polygon`
/// forcing z to 0 (a 3-component point loses its z), and that all four accept
/// colon-NAMED args — they route through `_pargs`, not a raw positional read.
#[test]
fn geo_prim2d_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__geo_prim2d_probe.aitna", "geo_prim2d_probe");
}
#[test]
fn geo_prim2d_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__geo_prim2d_probe.aitna",
        "geo_prim2d_probe",
        "aitna/eval/programs/geo_prim2d_probe.aitna",
    );
}

/// Symbolic geo-op gate — the build ops whose CALL forms were never dispatched
/// (`extrude`/`thicken`/`shell`/`bridge`, all POSITIONAL-only in the reference:
/// `_call_extrude` reads `n.pos[0]`/`n.pos[1]` with no named fallback), the missing
/// `|> shell`, `group`, and `double_sided` — an IDENTITY that must emit NO node on
/// either path, which the three identical `slab_*` trees pin. `thicken`/`shell`
/// default their thickness to 0.04. The `badge` mark pins the chart tier's `Group`
/// arm: a group of surfaces has many charts, so the mount is E-CAP with the
/// map-over-faces steer (the message rides the wire in `skips`).
#[test]
fn geo_ops_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__geo_ops_probe.aitna", "geo_ops_probe");
}
#[test]
fn geo_ops_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__geo_ops_probe.aitna",
        "geo_ops_probe",
        "aitna/eval/programs/geo_ops_probe.aitna",
    );
}

/// `surface_chart(Group)` — the chart tier's `Group` arm (`chart.py:999`). A group
/// of surfaces has MANY charts, so mounting on one is E-CAP, and the reason names
/// the steer (map the mount over the faces). Without the arm a `Group` fell through
/// to the generic "not a charted surface", losing the steer.
///
/// This is gated here rather than from a probe because the reference records a
/// failed relief in `skips` and keeps compiling, while the Rust port propagates it
/// as a hard compile error — so a probe carrying the `emboss` would not build.
#[test]
fn group_surface_chart_is_ecap_with_the_map_over_faces_steer() {
    let g = Geo::Group {
        items: vec![Geo::Prim {
            kind: "quad".into(),
            params: serde_json::json!({"w": 0.2, "h": 0.2}), x: None,
        }],
        rig: None,
        stamps: vec![],
    };
    let ch = aitna_core::chart::surface_chart(&g);
    assert!(!ch.charted, "a Group of surfaces has no single chart");
    assert_eq!(
        ch.reason,
        "a group of surfaces has many charts — map the mount over the faces instead"
    );
}

/// `|> fracture` gate — the 3-D sibling of `panel`, PIPE-only (`_xf_fracture`,
/// evaluator.py:1938; there is no `_call_fracture`). `dist:voronoi|poisson` names a
/// distribution but drags in NO cell machinery — the transform only RECORDS its
/// parameters and the realizer does the work — so the whole contract is how the
/// params are read: `dist` via `_enum_word` (a literal AST `Name`, never resolved
/// through the environment), count/nx/ny/nz through Python's BANKER'S round then a
/// `max(1, …)` floor, and `gap`/`seed` as floats (`seed:3` rides as `3.0`).
#[test]
fn fracture_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__fracture_probe.aitna", "fracture_probe");
}
#[test]
fn fracture_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__fracture_probe.aitna",
        "fracture_probe",
        "aitna/eval/programs/fracture_probe.aitna",
    );
}

/// `edges` gate — a solid's edges as PATH geometry (`_call_edges`,
/// evaluator.py:2301). Symbolic here: connectivity assembly (edges -> maximal
/// polylines/loops, "M1") lives in the realizer, so the node records only child +
/// filter. `edges_probe` pins the wire shape (ALL FIVE fields emitted, three of
/// them null across this whole family), both spellings (`edges x` and the `from`
/// clause), that `direction:` WINS over `normal:` (an if/elif in the reference),
/// and the corpus shape — an `Edges` sweep RAIL rides through UNCHANGED, since
/// taking its rim points would collapse a twelve-edge wireframe to one polyline.
#[test]
fn edges_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__edges_probe.aitna", "edges_probe");
}
#[test]
fn edges_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__edges_probe.aitna",
        "edges_probe",
        "aitna/eval/programs/edges_probe.aitna",
    );
}

/// `∂` (boundary) gate — a FACE selector's rim as real edge geometry
/// (`_ev_Unary`, evaluator.py:306). `∂` of anything else is a PASSTHROUGH (the
/// checker, not the evaluator, forbids `∂` of a closed shell), and `(∂A) ∩ (∂B)`
/// is an EDGE value (`by:"shared"`, `other` = the second rim), not a solid boolean
/// — only `∩` of two edge values takes that path. The rim doubles as a bevel
/// SELECTOR, the only spelling that fills `Bevel.sel`; its width then comes from
/// `radius:` (alias `fillet:`), never from a positional.
#[test]
fn boundary_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__boundary_probe.aitna", "boundary_probe");
}
#[test]
fn boundary_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__boundary_probe.aitna",
        "boundary_probe",
        "aitna/eval/programs/boundary_probe.aitna",
    );
}

/// `weld` / `fuse` gate — the ∪-fold of a bundle of solids into ONE body
/// (`_call_weld`, evaluator.py:3335; `_call_fuse` is the SAME function, and
/// `union` is NOT an alias — that is the infix ∪ boolean). The contract is
/// `_flatten` (`evaluator.py:3321`) and the ORDER it produces, because that order
/// IS `Weld.items` on the wire: a `Group` is recursed into (so a combinator's
/// copies fold in place, its rig/stamps dropped), a `FrameSet` is dropped, and
/// everything else — INCLUDING another `Weld` — is a leaf appended in argument
/// order. `weld_probe` also pins the pipe form (`_call_weld_value`: the subject IS
/// the bundle and the call's own positionals are ignored) and `fillet:`'s
/// `float(named(…) or 0.0)` read, which collapses a missing key and a literal 0.
/// Symbolic here: the fold + the fillet belong to the realizer.
#[test]
fn weld_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__weld_probe.aitna", "weld_probe");
}
#[test]
fn weld_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__weld_probe.aitna",
        "weld_probe",
        "aitna/eval/programs/weld_probe.aitna",
    );
}

/// `segment a b` gate — the simplest Path, a straight two-point spine
/// (`_call_segment`, evaluator.py:961). Both endpoints go through `_v3` read
/// POSITIONALLY (no `_parg`, so no named fallback). A segment is a VALUE and never
/// a part, so what `segment_probe` pins is what its CONSUMERS make of it: a sweep
/// RAIL becomes `Path{pts:[a, b]}` (`_call_sweep` converts any non-`G.Path` rail
/// through `_geo_path_pts`, whose segment branch is exactly the two endpoints),
/// and an `anchor` + slide joint read the same pair.
///
/// The Rust value is `Geo::Path{pts:[a, b]}` where the reference keeps the bare
/// tuple `("segment", a, b)`. Behaviourally identical at every ported consumer
/// (see the note on the `"segment"` arm in `eval.rs`); the tuple's ARRAY wire
/// spelling can only surface through `Sweep.profile`, which no corpus asset puts
/// on the wire.
#[test]
fn segment_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__segment_probe.aitna", "segment_probe");
}
#[test]
fn segment_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__segment_probe.aitna",
        "segment_probe",
        "aitna/eval/programs/segment_probe.aitna",
    );
}

/// `offset` gate — grow (d>0) / shrink (d<0) a solid by a uniform distance
/// (a B-rep Minkowski / SDF offset, `geo.py:323`). Both spellings emit the same
/// node: the call form `offset(x, d?)` (`_call_offset`, evaluator.py:2189) and the
/// pipe form `x |> offset d?` (`_xf_offset`, evaluator.py:2050 — a REAL `_xf_`,
/// so it resolves ahead of both the piped-BUILD path and a same-named user `fn`).
/// `d` is POSITIONAL in both and defaults to 0.0, and an offset of nothing is
/// still a recorded node, not a passthrough. Symbolic here: the grow/shrink is
/// the realizer's.
#[test]
fn offset_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__offset_probe.aitna", "offset_probe");
}
#[test]
fn offset_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__offset_probe.aitna",
        "offset_probe",
        "aitna/eval/programs/offset_probe.aitna",
    );
}

/// `smoothmin` gate — the binary smooth-minimum of two fields (`geo.py:286`), an
/// ORGANIC blend rather than a boolean, in the call form (`_call_smoothmin`,
/// evaluator.py:3348) and the pipe form (`_build_piped`, evaluator.py:2079, where
/// the subject is operand `a`). Both operands are POSITIONAL.
///
/// The reason this probe exists is `k`: the reference reads it as
/// `float(self.named(n, "k", 0.05) or 0.05)`, and Python's `or` is FALSY-based, so
/// an explicit `k:0` also lands on the 0.05 default. A naive named-with-default
/// read writes 0.0 and diverges silently — `zero_k` pins it.
#[test]
fn smoothmin_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__smoothmin_probe.aitna", "smoothmin_probe");
}
#[test]
fn smoothmin_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__smoothmin_probe.aitna",
        "smoothmin_probe",
        "aitna/eval/programs/smoothmin_probe.aitna",
    );
}

/// `emit` gate — naming the parts an asset exports is CHECK-ONLY and contributes
/// NOTHING to the wire, exactly like `where`. `A.EmitStmt` occurs in `ast.py`,
/// both parsers and `checker.py::check_emit` (which only verifies each name
/// resolves to a `part`); it appears NOWHERE in `evaluator.py` or `ir.py`, and
/// every reference compile pass is a type-filtered loop that never visits it.
/// `emit_probe` gates both spellings (the list form and the expression form) and
/// — via `hidden`, a part left OUT of the `emit` list that still reaches the wire
/// — that the list does not select a subset.
#[test]
fn emit_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__emit_probe.aitna", "emit_probe");
}
#[test]
fn emit_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__emit_probe.aitna",
        "emit_probe",
        "aitna/eval/programs/emit_probe.aitna",
    );
}

/// DISTRIBUTED charted marks gate — `<grid|linear|ring|radial> … on S of { disc |
/// quad }` (`_maybe_distributed_mark`, evaluator.py:3029). The layout collapses to
/// ONE `Mark` carrying `anchors`/`variants`/`thetas`; every consumer iterates
/// `Mark::instances()`. `dist_mark_probe` pins the three wire axes independently:
///   * `plate` — a uniform `grid`: 6 identical rivets. Every profile compares
///     EQUAL (Python float dict equality, so a signed-zero variance would still
///     read uniform), so `variants` is dropped and every instance reuses index 0's
///     params; every θ is an exact 0, so `thetas` is dropped too.
///   * `bar` — a `linear` whose closure reads its index binder: four DISTINCT disc
///     radii (0.015 / 0.021 / 0.027 / 0.033), so `variants` must survive — a
///     dropped `variants` would emit four copies of the first radius.
///   * `dial` — a `ring`, whose layout rolls each mark by its polar angle φ. Only
///     k = 0 has θ = 0, so `any(abs(t) > 1e-12)` fires and `thetas` rides; a
///     dropped `thetas` leaves six axis-aligned ticks.
///   * `plug` — a `ring` whose `start` puts EVERY anchor at a negative angle, so
///     the ABS in that test is load-bearing: a bare `t > 1e-12` drops `thetas`
///     and unrolls both quads.
///
/// Two more parts pin the CONSUMERS, which now see N marks where they saw one:
///   * `slab` — discs wider than the layout pitch, so consecutive anchors OVERLAP
///     and the §3.9 region law must arrange them into ONE solid, not four.
///   * `swatch` — an UN-raised distributed mark carrying a material: a flush
///     DECAL record with one analytic footprint PER ANCHOR (6, not 1). Its host
///     is a CYLINDER WALL, so the footprints ride the conformed/arc-length path
///     and the decal record carries the wall `axis`.
#[test]
fn dist_mark_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__dist_mark_probe.aitna", "dist_mark_probe");
}
#[test]
fn dist_mark_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__dist_mark_probe.aitna",
        "dist_mark_probe",
        "aitna/eval/programs/dist_mark_probe.aitna",
    );
}

/// A mark of any flat shape (op-sem §3.9): a region with holes and curves as a relief and as a
/// decal, alone and in a layout, on a flat face and on a wall.
#[test]
fn mark_shapes_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__mark_shapes.aitna", "mark_shapes");
}
#[test]
fn mark_shapes_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__mark_shapes.aitna",
        "mark_shapes",
        "aitna/eval/programs/mark_shapes.aitna",
    );
}

/// A mark on a cone and on a sphere lies like a sticker (op-sem §3.9), as a relief and as a decal,
/// alone and in a layout.
#[test]
fn sticker_marks_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__sticker_marks.aitna", "sticker_marks");
}
#[test]
fn sticker_marks_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__sticker_marks.aitna",
        "sticker_marks",
        "aitna/eval/programs/sticker_marks.aitna",
    );
}

/// A mark stands upright (§3.9): the four warning signs of `hazard_rail` are on the +Y wall, where
/// the chart runs down.
#[test]
fn hazard_rail_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__hazard_rail.aitna", "hazard_rail");
    let golden = fs::read_to_string(
        root().join("aitna/golden/ir_wire_postfreeze/hazard_rail.ir.json"),
    );
    let text: String = golden.unwrap().replace("-0.0", "0.0").split_whitespace().collect();
    assert_eq!(text.matches("\"tv\":[0.0,0.0,1.0]").count(), 4, "each sign has its top up");
}
#[test]
fn hazard_rail_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__hazard_rail.aitna",
        "hazard_rail",
        "aitna/eval/programs/hazard_rail.aitna",
    );
}

/// Combinator-level `facing:` gate — a DIRECT surface mount carries the side on the
/// COMBINATOR, not on a selector, and `_chart_frames` threads it into the chart
/// (`surface_chart(self, surf, self._enum_word(n, "facing", "outward"))`,
/// evaluator.py:2695). Charting the `"outward"` default there instead negates the u
/// and normal basis COLUMNS of every stamp — the copies still land on the surface,
/// so the matrix signs are the only symptom (`dish_sensor_bowl_v2` diverged at
/// `.parts[1].geo.items[0].mat.m[0]` and nowhere structural). `inner_studs` /
/// `outer_studs` / `default_studs` are the same mount three ways, so the words are
/// pinned against each other; `bore_pins` pins `chart.py:963` — a SELECTOR's own
/// `facing:` WINS over the combinator's.
#[test]
fn facing_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__facing_probe.aitna", "facing_probe");
}
#[test]
fn facing_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__facing_probe.aitna",
        "facing_probe",
        "aitna/eval/programs/facing_probe.aitna",
    );
}

/// `finish faces <part> normal:N` gate — the WORLD-NORMAL FAMILY region.
/// `_finish_target` tests `h == "faces" and "normal" in named and "from" not in
/// clause_expr` BEFORE consulting `vocab.SURFACE_SELECTORS` (`evaluator.py:5018`),
/// and `faces` is not in that table — so without the branch the selector fell all
/// the way through to the whole-part fallback and repainted the entire solid.
///
/// It also pins `_first_name` (`evaluator.py:4772`): the reference walks the AST's
/// dataclass FIELDS, and `A.Call.head` is a plain `str`, so the head word is never
/// a candidate for the region owner. `faces block normal:(1,0,0)` is owned by
/// `block`; reading the frozen AST's head `Expr` instead made `vented_hatch_frame`
/// finish a region owned by the literal `'faces'`. The `planar on … normal:` finish
/// alongside keeps the single-face sibling (a charted `planarplane`) distinct and
/// pins the `on`-clause owner path next to the positional one.
#[test]
fn faces_normal_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__faces_normal_probe.aitna",
        "faces_normal_probe",
    );
}
#[test]
fn faces_normal_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__faces_normal_probe.aitna",
        "faces_normal_probe",
        "aitna/eval/programs/faces_normal_probe.aitna",
    );
}

/// `placement_anchor_kind` gate — a `move(<anchor>)` placement reports the kind of
/// the compiled ANCHOR NODE, not of the anchor's syntax. `_classify_part_placement`
/// reads `anchor_kind_map`, which is `{a.id: a.kind for a in direct_anchors}`
/// (`ir.py:606`) — the kind of the value the anchor expression EVALUATES to.
///
/// `deck_seat` is the trap that caught `water_tower_kit::trestle`: its constructor
/// head is `@`, so a structural read of the syntax calls it a point, but a cap
/// sample carries a basis and the node it builds is a FRAME. `rail`/`spot` pin the
/// two kinds whose head DOES say what they are, so the fix cannot be a hard-coded
/// `"frame"`.
#[test]
fn anchor_kind_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__anchor_kind_probe.aitna",
        "anchor_kind_probe",
    );
}
#[test]
fn anchor_kind_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__anchor_kind_probe.aitna",
        "anchor_kind_probe",
        "aitna/eval/programs/anchor_kind_probe.aitna",
    );
}

/// Nested-instance namespacing gate — `maintenance_gantry` stacks THREE levels
/// (`service_cage` in `arm_module` in `upper_assembly` in the gantry) and pins all
/// three consequences of the reference's projection law:
///
///  1. A sub-shape instanced as a VALUE goes through `_project_assembly_graph`
///     (`evaluator.py:4485`), which flattens every `::` to `__`. Only the shape
///     being COMPILED keeps `::`, for its own direct members. So the deep member is
///     `upper::arm__service__floor` — ONE `::`, however deep the nesting.
///  2. `_inst_joint_meta` / `_inst_part_meta` (`ir.py:826–848`) re-split a harvested
///     id on `::` and look the tail up in the sub asset — which still keys its own
///     members with `::`. Below the first level the lookup MISSES, and the reference
///     falls through to the direct branch: a doubly nested joint loses ALL its mount
///     metadata, and a doubly nested part reports the INSTANCING statement's
///     placement (`|> move (…)`) instead of its own.
///  3. `local_owner` (`evaluator.py:4426`) is the sub rig's `part_owner` DICT — in
///     dict order, not part order, and keyed by more than parts: a nested instance's
///     BOUNDARY node owns a joint too, and that edge must be emitted.
#[test]
fn maintenance_gantry_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__maintenance_gantry.aitna",
        "maintenance_gantry",
    );
}
#[test]
fn maintenance_gantry_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__maintenance_gantry.aitna",
        "maintenance_gantry",
        "aitna/eval/programs/maintenance_gantry.aitna",
    );
}

/// RC4a CHARTED-MARK DECAL FINISH gate — `bullseye_target` finishes two
/// un-raised `disc … on <planar face> @ center` marks, each resolving to the
/// host face's `planarplane` region carrying a `decal` record.
///
/// This is also the WIRE-FLOAT gate. A decal on a FLAT host computes
/// `ztol = dev + 1e-5` with `dev == 0`, so this golden is the one place in the
/// corpus that carries an exactly-`1e-05` float (lines 92 and 165). The Rust
/// wire used to render it `0.00001` — `serde_json`'s default formatter stays
/// positional one decade longer than CPython — and `bullseye_target` had no
/// byte-exact gate, so nothing caught it. See `aitna_core::pyjson`.
#[test]
fn bullseye_target_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__bullseye_target.aitna", "bullseye_target");
}
#[test]
fn bullseye_target_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__bullseye_target.aitna",
        "bullseye_target",
        "aitna/eval/programs/bullseye_target.aitna",
    );
}

/// **The §3.9 seat gate**: a chart sample taken AFTER the relief pass lands on the
/// RELIEVED surface (`Env._relieved`, `evaluator.py:437`), and the SAME expression
/// evaluated BEFORE it does not.
///
/// `control_pedestal` is the corpus asset that exercises it. Its top cap carries a
/// nested pair of marks — `engrave pressed_ring depth:0.015` and `emboss
/// raised_boss depth:0.05` — and then seats a part on the face centre:
///
/// ```text
/// attach housing to:(column_top @ center)
/// ```
///
/// The height field is ADDITIVE, so that seat rises by −0.015 + 0.05 = 0.035 and
/// the reference's `local_attach_mats["housing"]` translation is
/// `(0, 0, 0.29500000000000004)`, not `(0, 0, 0.26)`. This test asserts the frame
/// the mate solver will consume, so the seat cannot be silently wrong once the
/// attach statement is wired (the solver itself is a separate slice).
///
/// It also pins the PHASE ORDER, which is the part that can regress invisibly:
/// footprints are published by `eval_reliefs`, so a part expression evaluated in
/// the parts phase still charts the ORIGINAL analytic host (0.26), exactly as the
/// reference's `env.cache` keeps the pre-relief part value.
#[test]
fn control_pedestal_center_seat_lands_on_the_relieved_surface() {
    use aitna_core::eval::Val;

    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus/eval__programs__control_pedestal.aitna"),
    )
    .unwrap();
    let prog = aitna_core::parse(&src).expect("parse control_pedestal");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "control_pedestal" => Some(body),
            _ => None,
        })
        .expect("control_pedestal shape");

    let seat_expr = aitna_core::parse_expr("column_top @ center").expect("parse seat expr");
    let origin_of = |v: Val| match v {
        Val::Frame { origin, .. } => origin,
        other => panic!("expected a Frame seat, got {other:?}"),
    };

    let part_names: Vec<String> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();

    let mut env = Env::from_body(body);
    // parts phase: every part expression is evaluated BEFORE the relief pass, so
    // the top-cap chart is still the original analytic host.
    for st in body {
        if let StmtKind::Named { tag: NamedTag::Part, value, .. } = &st.kind {
            let _ = env.eval(value);
        }
    }
    let before = origin_of(env.eval(&seat_expr).expect("pre-relief seat"));
    assert_eq!(
        before.map(f64::to_bits),
        [0.0_f64, 0.0, 0.26].map(f64::to_bits),
        "pre-relief seat should chart the ORIGINAL host, got {before:?}"
    );

    // the §3.9 pass publishes the footprints…
    env.eval_reliefs(&part_names, &src).expect("relief pass");

    // …and the SAME expression now lands 0.035 proud: −0.015 (pressed_ring) then
    // +0.05 (raised_boss), summed in the reference's footprint append order.
    let after = origin_of(env.eval(&seat_expr).expect("post-relief seat"));
    assert_eq!(
        after.map(f64::to_bits),
        [0.0_f64, 0.0, 0.29500000000000004].map(f64::to_bits),
        "post-relief seat should ride the additive height field, got {after:?}"
    );
}

// =====================================================================
// C4a MATE SOLVER gate battery (slice S3 — NORMATIVE-FIRST).
//
// The goldens below were minted from the PYTHON REFERENCE and hand-verified
// BEFORE any Rust `attach` support was written, so the implementation cannot
// ratify its own bugs. Do NOT re-run
// `python3 -m aitna.test_ir_wire_postfreeze --update` — the goldens are the
// contract each slice is measured against, and regenerating them from a green
// Rust run is exactly the failure mode this ordering exists to prevent.
//
// SLICE S4 (the pipeline) turned the four `attach_probe` / `attach_chain_probe`
// gates ON — both halves of each, byte-exact. SLICE S5 (the joint-`by:` mount
// desugar, `evaluator.py:4199–4232`) turned the two `seat_joint_probe` gates on:
// every switch in this battery is now live and the goldens were never regenerated.
// =====================================================================

/// the SMOKE gate. `attach_probe`: two direct parts, one seat,
/// `to:<anchor-name>` (the `pipe_gate_valve` shape, reduced). No `by:`, so
/// `_attach_source_frame(None)` is the identity basis at the origin and
/// `_frame_inv` of it is a literal identity Mat4 — the whole seat is
/// `_frame_mat(target)`.
///
/// The seat is `[0,1,0,0, -1,0,0,0, 0,0,1,0.12, 0,0,0,1]` and every entry is
/// load-bearing:
///   * the rotation exists at all only because of `_make_frame`'s transverse
///     reference pick — `(0,0,1)` when `abs(n[2]) < 0.9`, else `(1,0,0)`. A +Z
///     anchor normal fails the test and takes `(1,0,0)`, giving
///     right=(0,-1,0), up=(1,0,-0.0). A port that treats a +Z-normal seat as a
///     pure translation emits an identity rotation here. (The BRANCH is pinned,
///     not the `<`-vs-`<=` boundary; that wants a `seat.rs` unit test.)
///   * `m[9]` is `+0.0`, NOT the `-0.0` that `up[2]` carries (and that the
///     `anchors` block on the same wire still shows): `0.0 + (-0.0) == +0.0`,
///     so it only comes out this way if the product is really formed instead of
///     short-cut to `_frame_mat(target)`. Numerically `-0.0 == 0.0`, so this one
///     is caught ONLY by the byte-exact provenance gate, never the struct gate.
///   * `base` carries NO seat, so it must reach the wire un-wrapped — the bake
///     loop only touches names in `local_attach_mats`, and `edges` stays empty
///     (an anchor target references no part, so there is no `attach_parent`).
#[test]
fn attach_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__attach_probe.aitna", "attach_probe");
}
/// trig-free and sum-free (one `sqrt` on a unit vector), so the
/// byte-exact half must pass regardless of libm.
#[test]
fn attach_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__attach_probe.aitna",
        "attach_probe",
        "aitna/eval/programs/attach_probe.aitna",
    );
}

/// the DAG FOLD gate. `attach_chain_probe`: `pip` seats onto
/// `crown`, `crown` onto `riser`, `riser` onto `deck`, so `world_attach_mat`
/// composes `world(parent) @ local` (evaluator.py:4234-4256) RECURSIVELY instead
/// of baking one local mate. Three seats and not two on purpose: with a single
/// composition step a port that folds only one level up still passes.
///
/// The witnesses are single numbers. Every target here is charted while
/// `env.cache` still holds the UNSEATED host (the geo bake runs after the WHOLE
/// attach loop), so each local seat is expressed in its parent's own frame:
/// local(crown).z is 0.25 and the wire carries **0.30**; local(pip).z is 0.08
/// and the wire carries **0.38** = 0.05 + 0.25 + 0.08, which only comes out
/// right if `world_attach_mat` recurses. A port that baked each seat as it
/// solved it emits 0.25 / 0.08 and passes every other assertion in the file.
///
/// Target forms — three DISTINCT evaluator paths, which the plan doc collapses
/// into two bullets:
///   * `to:(<selector>) at:(u,v)` — the SURFACE arm of `_attach_target_frame`,
///     the only arm that reads `at:` and the only one that can raise
///     "attach to:Surface needs `at:(u,v)`". Sampled OFF centre at (0.35, 0.6),
///     so a u/v swap or a 0.5-hardcode diverges (x=-0.12, y=0.06).
///   * `to:(<selector> @ center)` — `_ev_At`'s `@ center` arm.
///   * `to:(<selector> @ (u,v))` — `_ev_At` -> `_surface_at`, which returns a
///     FRAME, so `_attach_target_frame` takes its Frame branch and `at:` is
///     never consulted. 13 corpus statements — the LARGEST bucket, and the one
///     the plan's taxonomy hides behind the `at:` spelling.
///
/// Deliberately minted coverage the corpus does NOT have (DEFERRED.md, the C4a
/// entry — `roll:`/`flip` appear in ZERO corpus statements, ported anyway):
///   * `roll:(tau/8)` — a REAL `Mat4.axis_angle` round trip through
///     `_roll_frame`, not the `abs(angle) < 1e-12` early-out. Note that
///     riser's `m[0]` (0.7071067811865476) and `m[4]` (0.7071067811865475) are
///     DIFFERENT doubles: they come out of the rotation matrix and the
///     `tip - zero` differencing, so a hand-built `Rz(theta)` shortcut with one
///     shared `cos` value diverges in the last ULP.
///   * `flip` — `roll += math.pi` on the TARGET frame. crown's world rotation is
///     the two rolls composed (tau/8 + tau/2 = 5*tau/8, i.e. m[0] ~ -0.7071);
///     a port that implements `flip` as a normal negation gets det -1 and a
///     mirrored part.
#[test]
fn attach_chain_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__attach_chain_probe.aitna",
        "attach_chain_probe",
    );
}
/// carries `Mat4::axis_angle` trig (cos/sin of tau/8 and pi), so
/// this half is kept SEPARATE from the struct gate: a last-ULP libm mismatch
/// here must not be able to mask a fold bug the struct gate would catch.
#[test]
fn attach_chain_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__attach_chain_probe.aitna",
        "attach_chain_probe",
        "aitna/eval/programs/attach_chain_probe.aitna",
    );
}

/// the DOWNSTREAM gate: what a seat does to the statements that
/// run after it. `seat_joint_probe` seats `boss` with `attach … to:(<path> @ t)`
/// and seats `arm` with a joint-as-mount (`joint … by:<inline Frame>`,
/// evaluator.py:4199-4232). The mount spelling is forced, not stylistic: the
/// relation-override rule (`relation_resolution.analyze_shape_relations`, last
/// relation on a part wins) KILLS an `attach` on a part a joint later actuates,
/// so `attach P` + `joint … P` cannot coexist and a `by:` mount is the only way
/// a part is both seated and jointed. That also means this gate needs the
/// joint-`by:` desugar (plan step 4), not just the seat solver (step 3).
///
/// Four things are pinned, each with a number that only comes out right one way:
///
/// 1. `env.cache` WRITE-BACK + PHASE ORDER (evaluator.py:4263-4265). `swing`'s
///    `to:` is ONE expression evaluated TWICE:
///      * inside `_attach_mat` during the mount loop, BEFORE the bake — `boss`
///        still reads UNSEATED, chart centre z=0.05, so
///        `local_attach_mats["arm"]` is a pure `(0,0,0.11)` TRANSLATION,
///        expressed in boss's own frame, which is exactly what the fold expects;
///      * again in `_eval_direct_joints`, AFTER the bake wrote the seated boss
///        back — same text, chart centre z=**0.55**, and that is the pivot on
///        the wire.
///
///    A Rust `Env` that resolves lazily and memoizes returns ONE value for both
///    reads: force `boss` early and local(arm) becomes (0,0,0.61) with pivot
///    0.55; skip the write-back and the pivot becomes 0.05. Both keep the file
///    compiling. 0.11-vs-0.55 IS the contract.
///
/// 2. `_pose_anchor` (evaluator.py:4597-4606), both sides of the seat-transport
///    partition:
///      * `swing` — SUPPRESSED (`st.by is not None`; `target_on_sibling` agrees,
///        it reads `boss`), so the target is used verbatim.
///      * `tilt` — RE-POSED. `pin` references no part and `arm` HAS a seat, so
///        `part_mat` multiplies: pivot (0.2,0,0) -> (0,-0.2,0.61) and axis
///        (0,1,0) -> (1,0,0). This is the ONLY branch that multiplies, and it
///        cannot exist without a seated-AND-jointed part.
///
/// 3. `_seat_plane` (evaluator.py:4881-4892, :5168-5179). The finish pass builds
///    its OWN `Env`, so `planar on <part>` charts UN-seated there and reaches the
///    realized faces only by composing `world_attach_mats`: boss's plane point
///    goes 0.05 -> 0.55, arm's 0.06 -> 0.6699999999999999 (the float artifact of
///    0.61 + 0.06 — a recomputed 0.67 diverges). The gate is
///    `any(isinstance(s, A.AttachStmt) …)`, so the `attach boss` statement is
///    load-bearing for ARM's plane too.
///
/// 4. `_mate_frame` (evaluator.py:1119-1131), gated on the RAW `by:` tag. arm's
///    `(0,0,-1)` underside mated to boss's `(0,0,1)` top is a pair of exactly
///    opposed cardinal faces, so the seat comes out a PURE TRANSLATION —
///    `diag(1,-1,-1)` negating up AND normal (det +1) is what cancels the
///    half turn. Skip it and local(arm) picks one up; negate only the normal and
///    the determinant flips.
#[test]
fn seat_joint_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__seat_joint_probe.aitna", "seat_joint_probe");
}
/// trig-free (every basis here is cardinal), so the byte-exact
/// half must pass regardless of libm; the only float subtleties are the
/// `0.6699999999999999` finish-plane composition and the `-0.0` washout.
#[test]
fn seat_joint_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__seat_joint_probe.aitna",
        "seat_joint_probe",
        "aitna/eval/programs/seat_joint_probe.aitna",
    );
}

/// S8 FACE-DETAIL SUGAR gate — `panel_probe` pins `|> panel on <face> …`
/// (`_xf_panel`, `evaluator.py:1896`) in both distributions.
///
/// The grid tier is pure arithmetic on the analytic AABB, but three details are
/// load-bearing and silently wrong if transcribed casually:
///  * the face axis is `max(range(3), key=|n[i]|)` — Python's `max` keeps the
///    FIRST extremum, so a tie picks the LOWER index;
///  * `rows`/`cols` go through Python's BANKER'S `round`;
///  * `_face_box` orders the normal-axis span with `min`/`max`, so a negative
///    face (`sign = -1`) has its base ABOVE its top and must be swapped.
///
/// The Voronoi/Poisson tier reuses the scatter seed sets and then does repeated
/// half-plane clipping: every clip's `t = da / (da - db)` and the inset's
/// `math.hypot` feed vertex coordinates straight onto the wire, so this is also
/// a `vecnorm::hypot2` gate.
#[test]
fn panel_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__panel_probe.aitna", "panel_probe");
}
#[test]
fn panel_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__panel_probe.aitna",
        "panel_probe",
        "aitna/eval/programs/panel_probe.aitna",
    );
}

/// S8 TRUSS gate — `truss_probe` pins `connect a b with strut …`
/// (`_call_connect`, `evaluator.py:1610`).
///
/// Two traps: the member spec is read STRUCTURALLY (an `A.Call` first positional
/// or nothing — so `strut box 0.10` sets NEITHER shape nor thickness and the
/// `box`/0.08 defaults reach the wire), and both lengths go through CPython's
/// Neumaier-compensated builtin `sum()`, not a naive fold. The three `_align_z`
/// branches (slanted `axis_angle`, `+Z` identity, `-Z` `rot(x, pi)`) are all
/// covered, so this is also an `acos` gate.
#[test]
fn truss_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__truss_probe.aitna", "truss_probe");
}
#[test]
fn truss_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__truss_probe.aitna",
        "truss_probe",
        "aitna/eval/programs/truss_probe.aitna",
    );
}

/// S8 STAMP-BLOCK gate — `stamp_locals_probe` pins a stamping combinator whose
/// `of { … }` body is a BLOCK with local statements. `_stamp` evaluates
/// `closure.body`, which is an `A.Block`, so `_ev_Block` pushes its own scope
/// over the binder scope and binds every `let`/`fn` local before the result. The
/// `of [a, b, …]` cycle part is the control: no binder, no block.
#[test]
fn stamp_locals_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__stamp_locals_probe.aitna",
        "stamp_locals_probe",
    );
}
#[test]
fn stamp_locals_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__stamp_locals_probe.aitna",
        "stamp_locals_probe",
        "aitna/eval/programs/stamp_locals_probe.aitna",
    );
}

/// S7 NESTED COMBINATOR gate — `mirror axis:y of { mirror axis:x of { vane(…) } }`.
/// The reference has no nested case: `_stamp` evaluates the closure body per copy
/// (`evaluator.py:2396`), and a body that is itself a stamping combinator returns
/// its own `Group{rig}`, which the OUTER level namespaces with its own copy index
/// and poses (`_namespace_rig` + `_stamp_frames`). Pins all three consequences:
///
///  1. the id law `fins::<outer>__<inner>__<member>` — OUTER index first, and one
///     `::` however deep the nesting;
///  2. the pose ORDER — the inner stamp is the INNER `Xf`, the outer stamp wraps it
///     (per-level `_apply_mat`, not one composed matrix);
///  3. the pseudovector hinge law applied ONCE PER LEVEL — the x-mirror leaves the
///     +X axis alone (det -1 cancels M's flip), the y-mirror negates it, so the four
///     hinges read +X, +X, -X, -X.
#[test]
fn nested_mirror_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__nested_mirror_probe.aitna",
        "nested_mirror_probe",
    );
}
#[test]
fn nested_mirror_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__nested_mirror_probe.aitna",
        "nested_mirror_probe",
        "aitna/eval/programs/nested_mirror_probe.aitna",
    );
}

/// The Householder mirror slice (2026-07-28) — `oblique_mirror_probe` pins BOTH
/// new spellings byte-exact against the reference-minted golden:
///
///  1. `mirror(normal:(1,1,0))` — the OBLIQUE reflect stamp H = I − 2n̂n̂ᵀ
///     (det −1): copy-1 pivot at H·(0.3,0,0) = (0,−0.3,0) and the +X hinge
///     axis transported by the §3.2.1 pseudovector law to +Y (det<0 flips
///     H·(1,0,0) = (0,−1,0) back) — the pre-fix diagonal was a det +1 rotation
///     and the law never fired;
///  2. `mirror(axis:x, at:(0.4,0,0))` — the plane-offset stamp T(p)·H·T(−p)
///     (x → 0.8 − x): copy-1 pivot at 0.5, hinge axis kept +X.
///
/// The CARDINAL stamps stay the exact diagonals — pinned by mirror_probe /
/// hinge_walker above, which must not move.
#[test]
fn oblique_mirror_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__oblique_mirror_probe.aitna",
        "oblique_mirror_probe",
        "aitna/eval/programs/oblique_mirror_probe.aitna",
    );
}

/// S7 PIPED FRAME SET gate — `place (ring count:3 radius:0.4 |> rotz (tau/8)) of
/// { seg }`. `place` EVALUATES its operand and only demands a `FrameSet`
/// (`_frames_for`, evaluator.py:2659); it never pattern-matches the AST, so the
/// frame set is an ordinary value that may be transformed first. `_apply_mat`'s
/// FrameSet branch (evaluator.py:1657) re-seats each frame as
/// `Frame(mat.xform_point(pos), mat @ rot)` — flattened to `translate(pos') @ rot'`
/// only later by `Frame.mat()`, which is NOT `mat @ frame.mat()` once `mat`
/// translates. Here the whole ring rolls an eighth turn (45°/165°/285°).
#[test]
fn place_pipe_probe_full_ir_matches_golden_modulo_provenance() {
    joint_struct_gate(
        "eval__programs__place_pipe_probe.aitna",
        "place_pipe_probe",
    );
}
#[test]
fn place_pipe_probe_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__place_pipe_probe.aitna",
        "place_pipe_probe",
        "aitna/eval/programs/place_pipe_probe.aitna",
    );
}

/// S7 NON-STRICT PART SKIP gate — `parts_drawer::chest_body`. Its `carcass`
/// expression ends in `height-wall`, which the reference parser juxtaposes into
/// `height(-wall)`; `height` is a param, so builtin dispatch raises `unsupported
/// head 'height'` (`evaluator.py:584`) and `_eval_assembly_graph`
/// (`evaluator.py:4079`) DROPS the part rather than failing the compile, recording
/// `"{shape}:{part}: {ExcType}: {msg}"` on `AssetIR.skips`. The wire witness is an
/// EMPTY `parts` array plus that row verbatim — the message is wire DATA, so the
/// Rust text must match byte for byte.
#[test]
fn chest_body_part_skip_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__parts_drawer.aitna", "chest_body");
}
#[test]
fn chest_body_part_skip_provenance_matches_postfreeze_golden_byte_exact() {
    joint_prov_gate(
        "eval__programs__parts_drawer.aitna",
        "chest_body",
        "aitna/eval/programs/parts_drawer.aitna",
    );
}

/// S7 SKIP-THROUGH-AN-INSTANCE gate — `parts_drawer` instances `chest_body` ONCE
/// yet carries its skip row THREE times, because `_eval_subshape_value` evaluates
/// the instanced body three times (`eval_shape` + `eval_rig` +
/// `_assembly_graph_with_instances`, evaluator.py:2565/2567/2596) and every pass
/// appends to the same `EVAL_SKIPS` sink that `compile_ir` slices into the wire.
///
/// GREEN since C4a slice S5 (the joint-`by:` mount desugar): the shape's `joint
/// pull = slide drawer(…) to:chest.track by:runner` seats an ANONYMOUS instance
/// subject by its own `runner` port onto `chest.track`, so this also gates the
/// instance PORT RECORD and the per-member seat bake — `joints[0].axis` was
/// `[0,0,0]` before it and is `[0, 0.15999999999999998, 0]` now. The golden is
/// minted from the REFERENCE and was never regenerated.
#[test]
fn parts_drawer_instance_skip_matches_golden_modulo_provenance() {
    joint_struct_gate("eval__programs__parts_drawer.aitna", "parts_drawer");
}

/// The NARROW half of the gate above: pin the ×3 skip replication on its own, so a
/// `SUBSHAPE_EVAL_PASSES` regression is named rather than buried in a whole-IR
/// diff. Nothing else in the corpus carries a skip through an instance boundary.
#[test]
fn parts_drawer_replicates_the_subshape_skip_once_per_eval_pass() {
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(
            root().join("aitna/golden/ir_wire_postfreeze/parts_drawer.ir.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let ir = compile_twin("eval__programs__parts_drawer.aitna", "parts_drawer", None);
    assert_eq!(
        serde_json::to_value(&ir.skips).unwrap(),
        golden["skips"],
        "parts_drawer skip rows diverged from the reference"
    );
}

/// Q1 flat vector args (§3.7): `point(x, y, z)` — three positional scalars — coerces
/// to the same anchor origin as the explicit `point((x, y, z))` tuple, NOT the old
/// broadcast of the first component. Regression for the silent trap where the checker
/// accepted `point(1, 2, 3)` but eval dropped y/z to give (1, 1, 1). Both Rust point
/// paths (`compile::eval_anchor` exercised here; the `eval` `"point"` head for value
/// context) mirror the reference `_call_point`. `anchor_probe` uses the flat form, so
/// the full differential (ir_equiv / ir_wire / eval_geo byte-exact) also covers it;
/// this pins the coercion in isolation with an explicit value.
#[test]
fn flat_point_args_coerce_like_the_tuple_form() {
    use aitna_core::compile::compile_static;
    let src = "pt = shape {\n  part b = cube((1, 1, 0.2))\n  anchor flat = point(1, 2, 3)\n  anchor tup = point((1, 2, 3))\n}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let body = prog
        .iter()
        .rev()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "pt" => Some(body),
            _ => None,
        })
        .expect("shape");
    let ir = compile_static(
        "pt",
        body,
        src,
        None,
        &std::collections::BTreeMap::new(),
        &prog,
    )
    .expect("compile");
    let origin = |id: &str| {
        ir.anchors
            .iter()
            .find(|a| a.id == id)
            .unwrap_or_else(|| panic!("no anchor {id}"))
            .origin
            .clone()
    };
    assert_eq!(origin("flat"), vec![1.0, 2.0, 3.0], "flat point(1, 2, 3) must coerce to (1, 2, 3), not broadcast (1, 1, 1)");
    assert_eq!(origin("tup"), vec![1.0, 2.0, 3.0], "tuple point((1, 2, 3)) must stay (1, 2, 3)");
    assert_eq!(origin("flat"), origin("tup"), "flat and tuple point forms must agree");
}

/// FORWARD-COMPAT contract (TODO "bare grid SILENTLY DROPS the z of gap:";
/// agent-plans/2026-07-26-path-layout-and-frieze.md C.3): a bare `grid` (no `on` host) is a 2-D
/// rows×cols lattice — gap's z has no axis to price. `sem.rs` refuses a
/// LITERAL 3+-tuple `gap:` at check time; this pins `compile.rs::grid_gap`'s
/// runtime backstop for a non-literal (param-derived) gap that reaches
/// compile un-sized — it must raise rather than silently read only lanes 0/1.
#[test]
fn bare_grid_nonliteral_3tuple_gap_raises_at_compile() {
    use aitna_core::compile::compile_static;
    fn compile_src(src: &str) -> Result<aitna_core::ir::AssetIR, String> {
        let prog = aitna_core::parse(src).expect("parse");
        let body = prog
            .iter()
            .rev()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "t" => Some(body),
                _ => None,
            })
            .expect("shape");
        compile_static("t", body, src, None, &std::collections::BTreeMap::new(), &prog)
    }
    // a non-literal (let-bound) 3-tuple gap: sem is silent (can't size a Name),
    // compile raises the ARITY backstop.
    let err = compile_src(
        "t = shape {\n  let g: Vec3 = (0.3, 0.3, 0.9)\n  part b = grid(rows:2, cols:2, gap:g) of { cube(0.05) }\n}",
    )
    .expect_err("a 3-tuple gap must raise, not silently truncate");
    assert!(err.contains("third axis"), "unexpected message: {err}");
    // the 2-tuple path is unaffected by the fix.
    compile_src(
        "t = shape {\n  let g: Vec2 = (0.3, 0.3)\n  part b = grid(rows:2, cols:2, gap:g) of { cube(0.05) }\n}",
    )
    .expect("a 2-tuple gap must still compile");
    // a scalar gap is honoured (broadcast), not refused.
    compile_src("t = shape {\n  part b = grid(rows:2, cols:2, gap:0.3) of { cube(0.05) }\n}")
        .expect("a scalar gap must still compile");
}

/// THE PHASE BOUNDARY, Rust half of `test_seat_memo_invalidation`
/// (`aitna/bpy/test_eval.py`) — `Env::invalidate_moved_memos`, called at the end
/// of `attach_seat_pass`.
///
/// The seat pass reads names BEFORE the bake, by design: a seat is computed in
/// the HOST's local frame and the world fold applies the parents afterwards. So
/// every `let` / `anchor` / `surface` it touches is memoized against UN-SEATED
/// geometry. `eval_direct_joints` then derives a pivot from the same names and
/// wants WORLD truth. Without the invalidation the two disagree, and the
/// discriminator is a NAME: an inline target re-evaluates and reads the seated
/// host, a `surface` handle hands back the memo.
///
/// The measure is a SPELLING EQUIVALENCE, not a magic number: the same joint
/// written inline and written through handles must give ONE pivot. Measured
/// before the fix: inline 0.55, named 0.05.
///
/// `seat_joint_probe`'s own 0.11-vs-0.55 phase witness is UNAFFECTED and stays
/// byte-identical — it spells both selectors inline on purpose, so no memo sits
/// between its target and the seated part.
#[test]
fn seat_memo_invalidation_named_handle_agrees_with_inline() {
    use aitna_core::compile::compile_static;
    fn joints(src: &str) -> Vec<(String, Vec<f64>)> {
        let prog = aitna_core::parse(src).expect("parse");
        let body = prog
            .iter()
            .rev()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "t" => Some(body),
                _ => None,
            })
            .expect("shape");
        let ir = compile_static("t", body, src, None, &std::collections::BTreeMap::new(), &prog)
            .expect("compile");
        ir.joints.iter().map(|j| (j.id.clone(), j.pivot.clone())).collect()
    }

    // (1) the named twin of the inline witness: one `by:` mate, two spellings.
    let base = |defs: &str, to: &str, by: &str| {
        format!(
            "t = shape {{\n\
             \x20 part rail = sweep(disc(0.05)) along segment((0,0,0),(0,0,1))\n\
             \x20 part boss = cube((0.24,0.24,0.1))\n\
             \x20 part arm  = cube((0.5,0.16,0.12))\n\
             \x20 attach boss to:(rail @ 0.5)\n\
             {defs}\
             \x20 joint swing = hinge arm to:{to} by:{by} -> yaw: angle in -1..1 rest: 0\n\
             }}"
        )
    };
    let inline = joints(&base(
        "",
        "((planar(normal: (0,0,1)) on boss) @ center)",
        "((planar(normal: (0,0,-1)) on arm) @ center)",
    ));
    let named = joints(&base(
        "  surface boss_top = planar(normal: (0,0,1)) on boss\n\
         \x20 surface arm_foot = planar(normal: (0,0,-1)) on arm\n",
        "(boss_top @ center)",
        "(arm_foot @ center)",
    ));
    assert_eq!(inline[0].1, vec![0.0, 0.0, 0.55], "inline pivot");
    assert_eq!(named, inline, "a `surface` handle is a NAME, not a phase");

    // (2) CHAINED: a host seated on another seated host. post 0.5 + deck 0.1 +
    // shelf 0.2 = 0.8, through two memoized handles.
    let chained = joints(
        "t = shape {\n\
         \x20 part post  = cyl(0.05, 1.0)\n\
         \x20 part deck  = box((-0.5,-0.5,0), (0.5,0.5,0.1))\n\
         \x20 part shelf = box((-0.3,-0.3,0), (0.3,0.3,0.2))\n\
         \x20 part unit  = cyl(0.1, 0.3)\n\
         \x20 attach deck to:(planar(normal: (0,0,1)) on post @ center)\n\
         \x20 surface deck_top = planar(normal: (0,0,1)) on deck\n\
         \x20 attach shelf to:(deck_top @ center)\n\
         \x20 surface shelf_top = planar(normal: (0,0,1)) on shelf\n\
         \x20 joint spin_it = spin unit to:(shelf_top @ center) -> a: angle in 0..tau rest: 0\n\
         }",
    );
    assert_eq!(chained[0].1, vec![0.0, 0.0, 0.8], "the pivot walks the whole chain");
}

/// `pattern(<kind>, scale|pitch)` is the colourless texture leaf with the explicit
/// range `(0, 1)`: it evaluates to the same value as the long spelling
/// `texture(pattern: <kind>, …, range: (0, 1))`, and to a leaf with no colours.
#[test]
fn pattern_head_evaluates_to_the_raw_texture_leaf() {
    let eval_part = |expr: &str| -> Value {
        let src = format!("t = shape {{\n  part p = {expr}\n}}\n");
        let prog = aitna_core::parse(&src).expect("parse");
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("shape");
        let mut env = Env::from_body(body);
        let value = body
            .iter()
            .find_map(|st| match &st.kind {
                StmtKind::Named { tag: NamedTag::Part, value, .. } => Some(value),
                _ => None,
            })
            .expect("part");
        let geo = env.eval(value).expect("eval").geo().expect("geo");
        serde_json::to_value(&geo).unwrap()
    };
    let short = eval_part("pattern(wave, scale: 8)");
    let long = eval_part("texture(pattern: wave, scale: 8, range: (0, 1))");
    assert_eq!(short, long);
    assert_eq!(short["pattern"], "wave");
    assert_eq!(short["scale"], 8.0);
    assert_eq!(short["range"], serde_json::json!([0.0, 1.0]));
    assert_eq!(short["colours"], serde_json::json!([]));
    // `pitch:` rides the same leaf; no `scale:` gives scale 1, as `texture` does.
    let metric = eval_part("pattern(noise, pitch: 0.01)");
    assert_eq!(metric, eval_part("texture(pattern: noise, pitch: 0.01, range: (0, 1))"));
    assert_eq!(metric["pitch"], 0.01);
    assert_eq!(eval_part("pattern(grid)")["scale"], 1.0);
}

/// R8 (texture-sort plan §6): an omitted material channel holds `null` (`∅`) in
/// the compiled IR and on the wire; `geo::complete` makes `material()` equal
/// `material(metallic: 0)`. Python twin: `test_ir.py::test_material_absent_channels`.
#[test]
fn material_absent_channels_are_null_on_the_wire() {
    use aitna_core::compile::compile_static;
    use aitna_core::geo::{complete, Geo};
    fn compile_src(src: &str) -> aitna_core::ir::AssetIR {
        let prog = aitna_core::parse(src).expect("parse");
        let body = prog
            .iter()
            .rev()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "t" => Some(body),
                _ => None,
            })
            .expect("shape");
        compile_static("t", body, src, None, &std::collections::BTreeMap::new(), &prog)
            .expect("compile")
    }
    let src = |m: &str| format!("t = shape {{\n  part a = cube(1)\n  finish a with:material({m})\n}}");
    let bare = compile_src(&src(""));
    let stated = compile_src(&src("metallic: 0"));
    let mat = |ir: &aitna_core::ir::AssetIR| ir.finishes[0]["material"].clone();
    // in memory: two different values
    assert!(mat(&bare)["metallic"].is_null());
    assert_eq!(mat(&stated)["metallic"], serde_json::json!(0.0));
    // `complete` makes them equal (the identity token differs by call site)
    let geo = |ir: &aitna_core::ir::AssetIR| -> Geo {
        let mut v = mat(ir);
        v["mid"] = serde_json::json!("x");
        serde_json::from_value(v).expect("MaterialDef")
    };
    assert_ne!(geo(&bare), geo(&stated));
    assert_eq!(complete(&geo(&bare)), complete(&geo(&stated)));
    // the wire: the unstated channel is `null`, the stated one is kept, and the
    // colour key is spelled `base_colour` (R10)
    let partial = compile_src(&src("roughness: 0.3"));
    let w4: serde_json::Value = serde_json::from_str(&partial.to_wire()).unwrap();
    let m4 = &w4["finishes"][0]["material"];
    assert!(m4["metallic"].is_null());
    assert_eq!(m4["roughness"], serde_json::json!(0.3));
    assert!(m4.get("base_colour").is_some() && m4.get("base_color").is_none());
    // a round trip through the reader keeps the nulls
    let back = aitna_core::ir::AssetIR::from_wire(&partial.to_wire()).expect("4.0 wire");
    assert!(back.finishes[0]["material"]["metallic"].is_null());
    assert_eq!(back.to_wire(), partial.to_wire());
}
