//! The build session equals the one-call entries, bit for bit (live-edit
//! plan, step 2, and §7: a change in WHEN a stage runs, not in what it
//! computes).
//!
//! Each case drives ONE [`aitna_wasm::BuildSession`] in the order the IDE
//! drives it (`ir_wire`, `channel_tracks`, `realize_mesh`, `realize_preview`,
//! `realize_full`) and compares each output with the old path:
//!
//! - the wire IR envelope with [`aitna_wasm::ir_wire`],
//! - the tracks envelope with [`aitna_wasm::channel_tracks`],
//! - the GLB bytes and the review text with
//!   [`aitna_wasm::realize_glb_with_overlays`].
//!
//! The `timings` field of an envelope is a measurement, so the comparison
//! takes it out. Every other byte must be equal.
//!
//! The default cases cover each kind of state the session shares between its
//! stages: a texture bake, a flow trace, a decal, coupled channels, a
//! material clip on a pointer profile, a slider binding, imports and the
//! refusals. `every_corpus_program_matches_the_one_call_path` runs the whole
//! corpus and is `#[ignore]`d because it takes minutes; run it in release:
//!
//! ```text
//! cargo test -p aitna-wasm --release --test build_session -- --ignored
//! ```

use std::path::PathBuf;

use serde_json::Value;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../aitna-core/tests/corpus")
}

fn corpus(name: &str) -> String {
    let p = corpus_dir().join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// An envelope with its `timings` field taken out, serialized again.
fn untimed(json: &str) -> String {
    let mut v: Value = serde_json::from_str(json).expect("an envelope is JSON");
    if let Some(obj) = v.as_object_mut() {
        obj.remove("timings");
    }
    v.to_string()
}

/// One case: the session against the one-call entries, on one input.
fn same(label: &str, src: &str, path: &str, params: &str, overlays: &str, profile: &str) {
    let prof = Some(profile.to_string());
    let old_ir = aitna_wasm::ir_wire(src, path, params, overlays)
        .unwrap_or_else(|_| panic!("{label}: ir_wire threw"));
    let old_tracks = aitna_wasm::channel_tracks(src, path, params, overlays, 24)
        .unwrap_or_else(|_| panic!("{label}: channel_tracks threw"));
    let old =
        aitna_wasm::realize_glb_with_overlays(src, path, params, overlays, None, prof.clone(), Some(r#"{"preview": true}"#.into()), None, None, None, None);

    let mut s = aitna_wasm::BuildSession::new(src, path, params, overlays);
    let ir = s
        .ir_wire()
        .unwrap_or_else(|_| panic!("{label}: session ir_wire threw"));
    assert_eq!(
        untimed(&ir),
        untimed(&old_ir),
        "{label}: the wire IR envelope differs"
    );
    let tracks = s
        .channel_tracks(24)
        .unwrap_or_else(|_| panic!("{label}: session channel_tracks threw"));
    assert_eq!(
        untimed(&tracks),
        untimed(&old_tracks),
        "{label}: the tracks envelope differs"
    );

    let mesh = s.realize_mesh(prof.clone());
    if mesh.is_final() {
        assert_eq!(
            mesh.glb(),
            old.glb(),
            "{label}: a final mesh stage differs from the clean GLB"
        );
        assert_eq!(
            mesh.review(),
            old.review(),
            "{label}: a final mesh stage review differs"
        );
    } else {
        assert!(!mesh.glb().is_empty(), "{label}: the mesh preview is empty");
        let preview = s.realize_preview(prof.clone(), 256);
        assert!(
            !preview.is_final(),
            "{label}: a preview bake says it is final"
        );
        assert!(
            !preview.glb().is_empty(),
            "{label}: the preview bake is empty"
        );
    }
    let full = s.realize_full(prof.clone());
    assert!(full.is_final(), "{label}: the full stage is not final");
    assert_eq!(
        full.glb(),
        old.glb(),
        "{label}: the full GLB differs from the clean GLB"
    );
    assert_eq!(
        full.review(),
        old.review(),
        "{label}: the full review differs"
    );

    // The STAGED full bake, with the stages in REVERSE order, equals the same
    // bytes: the order of the stages does not matter.
    let steps = s.bake_begin(prof.clone());
    for i in (0..steps).rev() {
        assert!(
            !s.bake_step(i).is_empty(),
            "{label}: bake step {i} of {steps} gave no record"
        );
    }
    assert!(
        s.bake_step(steps).is_empty(),
        "{label}: a step past the last one gave a record"
    );
    let staged = s.bake_finish(prof);
    assert!(staged.is_final(), "{label}: the staged bake is not final");
    assert_eq!(
        staged.glb(),
        old.glb(),
        "{label}: the staged GLB differs from the clean GLB"
    );
    assert_eq!(
        staged.review(),
        old.review(),
        "{label}: the staged review differs"
    );
}

/// The order of the IDE: the first frame, the motion one compile at a time, the
/// tracks, and the full GLB. Each output equals the one-call output, and nothing
/// compiles after the steps, because the tracks and the clip share the rests.
fn same_after_steps(label: &str, src: &str, path: &str, overlays: &str) {
    let evaluations = |json: &str| {
        let v: Value = serde_json::from_str(json).expect("a record is JSON");
        let stages = v["stages"].as_array().or_else(|| v["timings"]["stages"].as_array());
        let of = |s: &&Value| s["stage"] == "evaluate";
        stages.expect("stages").iter().find(of).expect("evaluate")["calls"].as_u64().unwrap()
    };
    let old = aitna_wasm::realize_glb_with_overlays(src, path, "", overlays, None, None, Some(r#"{"preview": true}"#.into()), None, None, None, None);
    let old_tracks = aitna_wasm::channel_tracks(src, path, "", overlays, 24).unwrap();
    let mut s = aitna_wasm::BuildSession::new(src, path, "", overlays);
    s.ir_wire().unwrap();
    let rest = s.realize_rest(None);
    assert_eq!(evaluations(&rest.timings()), 0, "{label}: the first frame compiles");
    assert_eq!(rest.glb().is_empty(), old.glb().is_empty(), "{label}: the first frame");
    let omits = serde_json::from_str::<Value>(&rest.review()).unwrap()["omits"].clone();
    if omits == serde_json::json!([]) {
        assert_eq!(rest.glb(), old.glb(), "{label}: the rest GLB omits nothing");
    }
    assert!(rest.glb().is_empty() || !rest.is_final(), "{label}: a first frame is no export");
    let mut steps = 0;
    while !s.motion_step().is_empty() {
        steps += 1;
        assert!(steps < 5000, "{label}: the steps do not end");
    }
    let tracks = s.channel_tracks(24).unwrap();
    let full = s.realize_full(None);
    if !tracks.contains("\"error\"") {
        assert_eq!(evaluations(&tracks), 0, "{label}: the tracks compile after the steps");
        assert_eq!(evaluations(&full.timings()), 0, "{label}: the clip compiles after the steps");
    }
    assert_eq!(untimed(&tracks), untimed(&old_tracks), "{label}: the tracks after the steps");
    assert_eq!(full.glb(), old.glb(), "{label}: the full GLB after the steps");
    assert_eq!(full.review(), old.review(), "{label}: the full review after the steps");
}

#[test]
fn the_motion_steps_change_no_byte() {
    for name in [
        "eval__programs__harbor_crane.aitna",
        "eval__programs__mechanism_probe.aitna",
        "eval__programs__orbital_dock.aitna",
        // a texture, no joint
        "eval__programs__tex_flow_probe.aitna",
        // neither
        "eval__programs__chalice.aitna",
    ] {
        same_after_steps(name, &corpus(name), name, "{}");
    }
    // refusals: a parse error, and a compile error
    same_after_steps("parse", "shape {", "x.aitna", "{}");
    same_after_steps("compile", "x = shape {\n  param p = 1\n  part a = cube((q, 1, 1))\n  animate p loop\n}\n", "x.aitna", "{}");
}

/// The live view draws a line between two samples of a track, so a jump of a joint needs
/// two samples of its own (AF-112). The search for them runs after the clip.
#[test]
fn the_tracks_get_two_samples_at_a_jump() {
    let design = |dof: &str, mesh: &str| {
        format!(
            "d = shape {{\n  param a: angle in 0..tau = 0\n  part belt = cube({mesh})\n  \
             let rail: Path = segment((0, 0, 0), (0, 1, 0))\n  \
             joint s = slide belt to:rail -> x = {dof}\n  animate a loop period: 4\n}}\n"
        )
    };
    let table = |s: &mut aitna_wasm::BuildSession| {
        let t: Value = serde_json::from_str(&s.channel_tracks(24).unwrap()).unwrap();
        let of = |v: &Value| -> Vec<f64> {
            v.as_array().expect("a row").iter().map(|x| x.as_f64().unwrap()).collect()
        };
        let a = &t["channels"]["a"];
        (of(&a["values"]), of(&a["joints"]["s"]))
    };
    // The second mesh reads the clock too, so each value needs a compile of its own.
    for (mesh, most) in [("0.1", 6), ("0.1 + a / 100", 80)] {
        let mut s = aitna_wasm::BuildSession::new(&design("mod(a / tau + 0.3, 1)", mesh), "d.aitna", "", "{}");
        s.ir_wire().unwrap();
        while !s.motion_step().is_empty() {}
        let (before, _) = table(&mut s);
        assert_eq!(before.len(), 24);
        let mut steps = 0;
        while !s.jump_step().is_empty() {
            steps += 1;
        }
        assert!((1..=most).contains(&steps), "{mesh}: {steps} steps");
        let (values, dofs) = table(&mut s);
        assert_eq!(values.len(), 26, "{mesh}");
        assert!(values.windows(2).all(|w| w[0] < w[1]), "{mesh}: the values rise");
        let i = (0..25).find(|&i| dofs[i + 1] < dofs[i]).expect("a jump");
        assert!((dofs[i] - 1.0).abs() < 1e-5 && dofs[i + 1].abs() < 1e-5, "{mesh}: {} {}", dofs[i], dofs[i + 1]);
        assert!((values[i] / std::f64::consts::TAU - 0.7).abs() < 1e-5, "{mesh}: {}", values[i]);
    }
    // a motion with no jump keeps its table
    let mut s = aitna_wasm::BuildSession::new(&design("a / tau", "0.1"), "d.aitna", "", "{}");
    s.ir_wire().unwrap();
    while !s.jump_step().is_empty() {}
    assert_eq!(table(&mut s).0.len(), 24);
}

/// A clock that moves a joint AND a mesh needs one compile for each value, and each
/// step runs one of them.
#[test]
fn a_clock_that_moves_a_mesh_takes_one_step_per_value() {
    let src = "x = shape {\n  param p: ratio in 0..1 = 0\n  part base = cube((1, 1, 0.1 + p))\n  \
               part arm = cyl(0.1, 1)\n  \
               joint j = hinge arm to:(segment((0, 0, 0), (0, 0, 1))) -> t = p\n  animate p pingpong period: 1\n}\n";
    same_after_steps("mesh and joint", src, "x.aitna", "{}");
    let mut s = aitna_wasm::BuildSession::new(src, "x.aitna", "", "{}");
    s.ir_wire().unwrap();
    let mut steps = 0;
    loop {
        let reply = s.motion_step();
        if reply.is_empty() {
            break;
        }
        steps += 1;
        // The page can stop between two steps only, so a step has at most one compile.
        let t: Value = serde_json::from_str(&reply).unwrap();
        let evaluate = t["stages"].as_array().unwrap().iter().find(|s| s["stage"] == "evaluate").unwrap();
        let compiles = evaluate["calls"].as_u64().unwrap();
        assert!(compiles <= 1, "step {steps} runs {compiles} compiles");
    }
    // The joint takes a few steps: the shape without the box gives all its values. The box
    // takes one for each key of the clip, one between each two keys, and at most nine for the
    // trial of the shape without the arm.
    assert!((25..=64).contains(&steps), "{steps} steps");
    // the same clock without the mesh takes one step for all of them, and one step for the
    // functions of the joints
    let mut s = aitna_wasm::BuildSession::new(&src.replace("0.1 + p)", "0.1)"), "x.aitna", "", "{}");
    assert!(!s.motion_step().is_empty());
    assert!(!s.motion_step().is_empty());
    assert!(s.motion_step().is_empty());
}

/// A clock that turns a joint and lights a lamp is two channels, and one step makes
/// the rests of both. The other step makes the functions.
#[test]
fn a_clock_that_also_feeds_a_material_takes_two_steps() {
    let src = "x = shape {\n  param p: ratio in 0..1 = 0\n  part arm = cyl(0.1, 1)\n  \
               let glow = material(emission: (1, 0.5, 0), emission_strength: 1 + 2 * p)\n  finish arm with:glow\n  \
               joint j = hinge arm to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> t = p\n  \
               animate p pingpong period: 1\n}\n";
    same_after_steps("joint and lamp", src, "x.aitna", "{}");
    let mut s = aitna_wasm::BuildSession::new(src, "x.aitna", "", "{}");
    assert!(!s.motion_step().is_empty());
    assert!(!s.motion_step().is_empty());
    assert!(s.motion_step().is_empty());
}

fn same_corpus(name: &str, profile: &str) {
    same(name, &corpus(name), name, "", "{}", profile);
}

#[test]
fn a_texture_bake_matches() {
    same_corpus("eval__programs__paint_probe.aitna", "generic");
}

/// The stage count is the number of materials that need a raster, and a
/// stage that does not run, or runs twice, changes no byte.
#[test]
fn a_staged_bake_is_the_one_call_bake() {
    let name = "eval__programs__paint_probe.aitna";
    let src = corpus(name);
    let old = aitna_wasm::realize_glb_with_overlays(&src, name, "", "{}", None, None, Some(r#"{"preview": true}"#.into()), None, None, None, None);

    // Stages in order, one of them twice.
    let mut s = aitna_wasm::BuildSession::new(&src, name, "", "{}");
    let steps = s.bake_begin(None);
    assert!(steps > 1, "the probe has several textured materials");
    for i in 0..steps {
        assert!(!s.bake_step(i).is_empty());
    }
    s.bake_step(0);
    let all = s.bake_finish(None);
    assert_eq!(all.glb(), old.glb(), "all stages, one twice");

    // No stage runs: the finish bakes everything.
    let mut s = aitna_wasm::BuildSession::new(&src, name, "", "{}");
    s.bake_begin(None);
    let none = s.bake_finish(None);
    assert_eq!(none.glb(), old.glb(), "no stage");

    // No begin: the finish is the one-call bake.
    let mut s = aitna_wasm::BuildSession::new(&src, name, "", "{}");
    let bare = s.bake_finish(None);
    assert_eq!(bare.glb(), old.glb(), "no begin");

    // A stage index past the end gives no record, and a plan for another
    // profile is dropped by the finish.
    let mut s = aitna_wasm::BuildSession::new(&src, name, "", "{}");
    s.bake_begin(None);
    assert!(s.bake_step(9999).is_empty());
    let other = aitna_wasm::realize_glb_with_overlays(
        &src,
        name,
        "",
        "{}",
        None,
        Some("three".to_string()), Some(r#"{"preview": true}"#.into()), None, None, None, None);
    let three = s.bake_finish(Some("three".to_string()));
    assert_eq!(three.glb(), other.glb(), "a plan for another profile");
}

/// A refusal comes out of the finish, as the one-call bake reports it.
#[test]
fn a_staged_bake_reports_a_refusal() {
    let mut s = aitna_wasm::BuildSession::new("shape {", "x.aitna", "", "{}");
    assert_eq!(s.bake_begin(None), 0);
    let old = aitna_wasm::realize_glb_with_overlays("shape {", "x.aitna", "", "{}", None, None, Some(r#"{"preview": true}"#.into()), None, None, None, None);
    assert_eq!(s.bake_finish(None).review(), old.review());
}

#[test]
fn a_flow_trace_matches() {
    same_corpus("eval__programs__tex_flow_probe.aitna", "generic");
}

#[test]
fn a_decal_matches() {
    same_corpus("gallery__decal_placard.aitna", "generic");
}

#[test]
fn coupled_channels_match() {
    same_corpus("eval__programs__harbor_crane.aitna", "generic");
    same_corpus("eval__programs__radar_sentry.aitna", "three");
}

#[test]
fn a_material_clip_on_a_pointer_profile_matches() {
    // `hologram_conduit_cube` animates a material; a pointer profile samples
    // the appearance clip, which the session keeps for each profile.
    let name = "eval__programs__hologram_conduit_cube.aitna";
    for profile in profile_names() {
        same_corpus(name, &profile);
    }
}

#[test]
fn an_untextured_asset_is_final_at_the_mesh_stage() {
    let name = "eval__programs__weld_probe.aitna";
    let src = corpus(name);
    let mut s = aitna_wasm::BuildSession::new(&src, name, "", "{}");
    let mesh = s.realize_mesh(None);
    assert!(
        mesh.is_final(),
        "no slot needs a raster, so the mesh stage is the full GLB"
    );
    let old = aitna_wasm::realize_glb_with_overlays(&src, name, "", "{}", None, None, Some(r#"{"preview": true}"#.into()), None, None, None, None);
    assert_eq!(mesh.glb(), old.glb());
}

#[test]
fn a_textured_asset_previews_without_rasters_first() {
    let name = "eval__programs__paint_probe.aitna";
    let src = corpus(name);
    let mut s = aitna_wasm::BuildSession::new(&src, name, "", "{}");
    let mesh = s.realize_mesh(None);
    assert!(!mesh.is_final());
    let doc = glb_json(&mesh.glb());
    assert!(
        doc.get("images").is_none(),
        "the mesh stage bakes no raster"
    );
    let preview = s.realize_preview(None, 256);
    let doc = glb_json(&preview.glb());
    assert!(
        doc["images"].as_array().is_some_and(|a| !a.is_empty()),
        "the preview bakes"
    );
    let bad = s.realize_preview(None, 300);
    let review: Value = serde_json::from_str(&bad.review()).unwrap();
    assert!(review["error"]
        .as_str()
        .unwrap()
        .starts_with("texture-size:"));
}

#[test]
fn a_slider_binding_matches() {
    let src = "sized = shape {\n  param w: distance in 0.05..1 = 0.2\n  part body = cube((w, 0.1, 0.1))\n}\nother = shape {\n  part body = cube(0.05)\n}\n";
    same(
        "binding",
        src,
        "dir/sized.aitna",
        "{\"w\": 0.5}",
        "{}",
        "generic",
    );
    same(
        "exact binding",
        src,
        "dir/sized.aitna",
        "{\"w\": \"1/2\"}",
        "{}",
        "generic",
    );
    same("no binding", src, "dir/sized.aitna", "", "", "generic");
}

#[test]
fn an_import_matches() {
    let lib = "fn wide(x) = x * 2\n";
    let src =
        "import \"parts\" as p\nuser = shape {\n  part body = cube((p.wide(0.1), 0.1, 0.1))\n}\n";
    let overlays = serde_json::json!({ "parts.aitna": lib, "user.aitna": src }).to_string();
    same("import", src, "user.aitna", "", &overlays, "generic");
    same("missing import", src, "user.aitna", "", "{}", "generic");
}

#[test]
fn refusals_match() {
    same(
        "parse refusal",
        "shape oops {",
        "oops.aitna",
        "",
        "{}",
        "generic",
    );
    same(
        "library module",
        "fn f(x) = x\n",
        "lib.aitna",
        "",
        "{}",
        "generic",
    );
    // A bad slider binding: the realize answers an envelope, and the session
    // answers the same one. (The IR entry throws a `JsError`, which a host
    // test cannot make: `JsError::new` calls into JavaScript.)
    let src = "s = shape {\n  part body = cube(0.1)\n}\n";
    let mut s = aitna_wasm::BuildSession::new(src, "s.aitna", "not json", "{}");
    let old = aitna_wasm::realize_glb_with_overlays(src, "s.aitna", "not json", "{}", None, None, Some(r#"{"preview": true}"#.into()), None, None, None, None);
    assert_eq!(s.realize_full(None).review(), old.review());
    // An unknown profile.
    let old =
        aitna_wasm::realize_glb_with_overlays(src, "s.aitna", "", "{}", None, Some("nope".into()), Some(r#"{"preview": true}"#.into()), None, None, None, None);
    let mut s = aitna_wasm::BuildSession::new(src, "s.aitna", "", "{}");
    assert_eq!(s.realize_full(Some("nope".into())).review(), old.review());
}

/// The JSON chunk of a GLB.
fn glb_json(bytes: &[u8]) -> Value {
    assert_eq!(&bytes[0..4], b"glTF");
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).unwrap()
}

fn profile_names() -> Vec<String> {
    aitna_core::profile::names()
        .iter()
        .map(|s| s.to_string())
        .collect()
}

#[test]
#[ignore = "the whole corpus takes minutes; run it in release with --ignored"]
fn every_corpus_program_matches_the_one_call_path() {
    let mut names: Vec<String> = std::fs::read_dir(corpus_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".aitna"))
        .collect();
    names.sort();
    let only = std::env::var("AITNA_SESSION_ONLY").ok();
    for name in &names {
        if only
            .as_deref()
            .is_some_and(|o| !o.split(',').any(|w| name.contains(w)))
        {
            continue;
        }
        let t = std::time::Instant::now();
        same_corpus(name, "generic");
        eprintln!("same  {:>8.3} s  {name}", t.elapsed().as_secs_f64());
    }
}

/// The GLB, the review, the cache counters `(hits, misses)` and the direct snapshot (the
/// manifest and the data) of a first frame.
type Frame = (Vec<u8>, String, (u64, u64), Option<(String, Vec<u8>)>);

fn first_frame(src: &str, name: &str, params: &str) -> Frame {
    let mut session = aitna_wasm::BuildSession::new(src, name, params, "{}");
    let out = session.realize_rest(None);
    // A refusal is a `JsError`, and that type panics outside of a browser.
    let three = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        session.realize_three("rest", 0, "[]", true).ok().map(|o| (o.manifest(), o.data()))
    }));
    let t: Value = serde_json::from_str(&out.timings()).unwrap_or_default();
    let n = |k: &str| t["mesh_cache"][k].as_u64().unwrap_or(0);
    (out.glb().to_vec(), out.review(), (n("hits"), n("misses")), three.ok().flatten())
}

/// [`first_frame`] with an empty mesh cache: the cache is one for each thread.
fn clean_frame(src: &str, name: &str, params: &str) -> Frame {
    let (src, name, params) = (src.to_string(), name.to_string(), params.to_string());
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || first_frame(&src, &name, &params))
        .unwrap()
        .join()
        .unwrap()
}

/// Drive a slider there and back. Each build equals a clean build, and the build
/// that comes back realizes nothing: a key that misses an input fails here. The
/// result is the number of hits, which is 0 when the program makes no mesh.
fn there_and_back(name: &str, src: &str, series: &[String; 2]) -> u64 {
    let mut n = 0;
    let mut parts = 0;
    for (i, params) in [&series[0], &series[1], &series[0], &series[1]].into_iter().enumerate() {
        let (glb, review, (hits, misses), three) = first_frame(src, name, params);
        let clean = clean_frame(src, name, params);
        assert!(glb == clean.0, "{name} {params}, build {i}: the GLB differs");
        assert_eq!(review, clean.1, "{name} {params}, build {i}: the review");
        assert!(three == clean.3, "{name} {params}, build {i}: the snapshot differs");
        assert!(three.is_some() || glb.is_empty(), "{name} {params}: a GLB and no snapshot");
        assert_eq!(hits + misses, clean.2 .0 + clean.2 .1, "{name}: each part counts once");
        if i > 1 {
            assert_eq!(misses, 0, "{name} {params}, build {i}: a value of before is a hit");
        }
        parts += hits + misses;
        n += hits;
    }
    assert!(n > 0 || parts == 0, "{name}: no hit at all");
    n
}

/// The two ends of the domain of each numeric param, from the IR envelope.
fn slider_values(src: &str, name: &str) -> Vec<[String; 2]> {
    let ir = aitna_wasm::ir_wire(src, name, "", "{}").unwrap_or_default();
    let v: Value = serde_json::from_str(&ir).unwrap_or_default();
    let mut out = Vec::new();
    for (id, p) in v["asset"]["params"].as_object().into_iter().flatten() {
        let ends = p["domain"].as_array().and_then(|d| Some((d.first()?, d.last()?)));
        if let Some((lo, hi)) = ends.filter(|(lo, hi)| lo.is_number() && hi.is_number()) {
            out.push([lo, hi].map(|x| serde_json::json!({ id: x }).to_string()));
        }
    }
    out
}

/// One param that reaches one of two parts, a comment that moves each line, and a
/// curve whose exact pieces the wire does not hold.
#[test]
fn the_mesh_cache_changes_no_byte() {
    let src = "x = shape {\n  param w: distance in 0.05..1 = 0.2\n  \
               part post = cyl(0.05, 1) ∖ cube(0.06)\n  part body = cube((w, 0.1, 0.1))\n}\n";
    assert!(there_and_back("x.aitna", src, &["{\"w\": 0.3}".into(), "{\"w\": 0.7}".into()]) > 0);
    let a = first_frame(src, "x.aitna", "{\"w\": 0.3}");
    assert_eq!(a.2, (2, 0));
    assert_eq!(first_frame(src, "x.aitna", "{\"w\": 0.4}").2, (1, 1), "the post is a hit");
    let moved = format!("# a comment\n\n{src}");
    assert_eq!(first_frame(&moved, "x.aitna", "{\"w\": 0.3}").2, (2, 0), "no line in the key");

    for name in ["eval__programs__harbor_crane.aitna", "eval__programs__orbital_dock.aitna"] {
        let src = corpus(name);
        let sliders = slider_values(&src, name);
        assert!(!sliders.is_empty(), "{name}: the fixture has a slider");
        for series in sliders.iter().take(3) {
            assert!(there_and_back(name, &src, series) > 0, "{name}: the fixture builds");
        }
    }
}

/// The mesh carries the copies of an array, which the paint of a material list reads
/// after a hit. A build over the copy limit makes no mesh and leaves none.
#[test]
fn a_cached_array_keeps_the_materials_of_its_copies() {
    let src = "x = shape {\n  param n: count in 1..20000 = 5\n  \
               param w: distance in 0.05..1 = 0.2\n  \
               part bank = linear(count: n, offset: (1, 0, 0)) of { cube(0.2) }\n  \
               part keel = hull([disc(0.2), disc(0.1) |> move((0, 0, w))]) |> move((0, 1, 0))\n  \
               finish bank with:[material(base_colour: (1, 0, 0)), material(base_colour: (0, 0, 1))]\n}\n";
    let first = first_frame(src, "x.aitna", "");
    assert_eq!(first.2, (0, 2));
    let prims = glb_json(&first.0)["meshes"][0]["primitives"].as_array().unwrap().len();
    assert_eq!(prims, 2, "one primitive for each material of the list");
    assert!(there_and_back("x.aitna", src, &["{\"w\": 0.3}".into(), "{\"w\": 0.7}".into()]) > 0);
    assert!(there_and_back("x.aitna", src, &["{\"n\": 3}".into(), "{\"n\": 6}".into()]) > 0);
    first_frame(src, "x.aitna", "{\"n\": 3}");
    let over = first_frame(src, "x.aitna", "{\"n\": 20000}");
    assert_eq!(over.2, (0, 0), "a refused array reaches no realizer");
    assert_eq!(first_frame(src, "x.aitna", "{\"n\": 3}").2, (2, 0));
}

/// The corpus, and the examples of the IDE. A corpus file here is a flat copy and
/// finds no library, so a program that uses one makes no mesh. The copy of it in the
/// examples holds its libraries. The last line counts the series that made a mesh.
#[test]
#[ignore = "each slider of the whole corpus takes minutes; run it in release with --ignored"]
fn every_slider_there_and_back_changes_no_byte() {
    let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ide/src/examples");
    let only = std::env::var("AITNA_SESSION_ONLY").unwrap_or_default();
    let mut paths: Vec<std::path::PathBuf> = [corpus_dir(), examples.into()]
        .into_iter()
        .flat_map(|d: std::path::PathBuf| std::fs::read_dir(d).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "aitna"))
        .filter(|p| only.split(',').any(|w| p.to_string_lossy().contains(w)))
        .collect();
    paths.sort();
    let (mut series, mut built, mut programs) = (0, 0, 0);
    for path in &paths {
        let src = std::fs::read_to_string(path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy();
        let mut all = slider_values(&src, &name);
        if all.is_empty() {
            // no slider: the same source again and again
            all.push(["".into(), "".into()]);
        }
        let hit = all.iter().filter(|s| there_and_back(&name, &src, s) > 0).count();
        series += all.len();
        built += hit;
        programs += usize::from(hit > 0);
    }
    eprintln!(
        "{series} series over {} programs; {built} series over {programs} programs made a mesh",
        paths.len()
    );
    assert!(built > 0);
}

#[test]
fn zz_sliders_with_moving_sizes() {
    let one = "((cube((w, 0.1, 0.1)) ∖ cyl(0.02, 1)) |> bevel(0.004))";
    let row = format!("map(count: n) of {{ k: index -> {one} |> rotz(k * 0.2) |> move((k * 0.4, 0, 0)) }}");
    let full = |src: &str, params: &str| {
        let mut s = aitna_wasm::BuildSession::new(src, "x.aitna", params, "{}");
        s.ir_wire().unwrap();
        s.realize_rest(None);
        while !s.motion_step().is_empty() {}
        let tracks = untimed(&s.channel_tracks(24).unwrap());
        let three = s.realize_three("rest", 0, "[]", true).ok().map(|o| (o.manifest(), o.data()));
        let out = s.realize_full(None);
        (out.glb().to_vec(), out.review(), tracks, three)
    };
    let mut moving = 0;
    for body in [
        format!("part p = {row} |> scale(1 + q)"),
        format!("part p = {row} |> scale((1, 1 + q, 1)) |> rotx(0.3) |> move((h, 0, 0))"),
        format!("part p = {row} |> scale(q + 0.001) |> move((0, h, 0))"),
        format!("part p = {row} |> scale(1 + q)\n  part r = {row} |> move((2 + h, 0, 0))\n  joint j = hinge r to:(axis(segment((2, 0, 0), (2, 0, 1)))) -> a = q"),
    ] {
        let src = format!("x = shape {{\n  param q: ratio in 0..1 = 0\n  param w: distance in 0.1..0.3 = 0.2\n  param h: distance in 0..1 = 0.1\n  param n: count in 2..6 = 3\n  {body}\n  animate q pingpong period: 2\n}}\n");
        for (a, b) in [("{\"w\": 0.1}", "{\"w\": 0.3}"), ("{\"h\": 0}", "{\"h\": 1}"), ("{\"n\": 2}", "{\"n\": 6}")] {
            for params in [a, b, a, b] {
                let warm = full(&src, params);
                let (s, p) = (src.clone(), params.to_string());
                let clean = std::thread::scope(|t| t.spawn(|| full(&s, &p)).join().unwrap());
                assert!(warm == clean, "{params}\n{src}");
                assert!(!warm.0.is_empty());
                moving += usize::from(warm.0.windows(8).any(|w| w == b"__motion"));
            }
        }
    }
    eprintln!("{moving} of 48 builds hold a motion node");
}

/// A session plays the clip that it is asked for. The first clip, and a name that the program does not have,
/// give the tables of a session that nobody asked.
#[test]
fn a_session_plays_the_clip_that_it_is_asked_for() {
    let name = "eval__programs__clip_probe.aitna";
    let src = corpus(name);
    let of = |clip: Option<&str>| -> Value {
        let mut s = aitna_wasm::BuildSession::new(&src, name, "", "");
        if let Some(c) = clip {
            s.show_clip(c.into());
        }
        serde_json::from_str(&untimed(&s.channel_tracks(24).unwrap_or_else(|_| panic!("threw")))).unwrap()
    };
    let first = of(None);
    assert_eq!(of(Some("no_such_clip")), first);
    let clips = ["point", "wave", "back"].map(|c| of(Some(c)));
    assert!(clips.contains(&first));
    // each clip has a time of its own
    let secs = clips.each_ref().map(|t| t["clip"]["duration"].as_f64().unwrap());
    assert!(secs[0] != secs[2] || secs[1] != secs[2], "{secs:?}");
}
