//! The animation keys bind the slider values (RESEARCH, "The animation keys
//! ignored the sliders").
//!
//! A slider binding `{"k": 2}` and the same design with `param k … = 2` in
//! the source describe ONE design. Each output of the IDE for the first must
//! equal, bit for bit, the output for the second:
//!
//! - the tracks envelope (`channel_tracks`), and
//! - the GLB with the baked clip (`realize_glb_with_overlays`).
//!
//! The design couples one joint to the animated param `swivel` through the
//! gain `k`. The gain is a slider and the joint reads it, so a key that
//! compiles with `k` at its default writes a different DOF.

use serde_json::Value;

const PATH: &str = "rig.aitna";

fn design(k_default: &str) -> String {
    format!(
        "rig = shape {{\n\
         \x20 param swivel: angle in 0..tau = 0\n\
         \x20 param k: ratio in 0..2 = {k_default}\n\
         \x20 part top = box((-0.4, -0.3, 0), (0.4, 0.3, 0.04))\n\
         \x20 surface top_face = planar(normal: (0, 0, 1)) on top\n\
         \x20 part head = box((-0.1, -0.1, 0), (0.1, 0.1, 0.2))\n\
         \x20 joint turn = spin head to:(top_face @ center) -> az = swivel * k\n\
         \x20 animate swivel loop period: 2\n\
         }}\n"
    )
}

fn untimed(json: &str) -> Value {
    let mut v: Value = serde_json::from_str(json).expect("an envelope is JSON");
    if let Some(o) = v.as_object_mut() {
        o.remove("timings");
    }
    v
}

fn tracks_session(src: &str, params: &str) -> Value {
    let mut s = aitna_wasm::BuildSession::new(src, PATH, params, "{}");
    untimed(&s.channel_tracks(24).expect("tracks"))
}

fn tracks_one_call(src: &str, params: &str) -> Value {
    untimed(&aitna_wasm::channel_tracks(src, PATH, params, "{}", 24).expect("tracks"))
}

fn glb(src: &str, params: &str) -> Vec<u8> {
    let out = aitna_wasm::realize_glb_with_overlays(src, PATH, params, "{}", None, None, Some(r#"{"count": 24}"#.into()), None, None, None, None);
    assert!(out.is_final(), "{}", out.review());
    out.glb()
}

fn joint_track(t: &Value) -> Vec<f64> {
    t["channels"]["swivel"]["joints"]["turn"]
        .as_array()
        .unwrap_or_else(|| panic!("no track for the coupled joint: {t}"))
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
fn the_default_gain_sets_the_track() {
    let t = joint_track(&tracks_session(&design("1"), ""));
    assert!((t[t.len() - 1] - std::f64::consts::TAU).abs() < 1e-6, "{t:?}");
}

#[test]
fn the_session_tracks_read_the_slider() {
    let by_slider = tracks_session(&design("1"), "{\"k\": 2}");
    let by_source = tracks_session(&design("2"), "");
    let t = joint_track(&by_slider);
    assert!((t[t.len() - 1] - 2.0 * std::f64::consts::TAU).abs() < 1e-6, "{t:?}");
    assert_eq!(by_slider, by_source);
}

#[test]
fn the_one_call_tracks_read_the_slider() {
    let by_slider = tracks_one_call(&design("1"), "{\"k\": 2}");
    assert_eq!(by_slider, tracks_one_call(&design("2"), ""));
    assert_ne!(by_slider, tracks_one_call(&design("1"), ""));
    assert_eq!(by_slider, tracks_session(&design("1"), "{\"k\": 2}"));
}

#[test]
fn a_bad_binding_is_a_refusal_envelope() {
    let t = tracks_one_call(&design("1"), "{\"k\": ");
    assert!(t["error"].as_str().unwrap().starts_with("params:"), "{t}");
    assert_eq!(t, tracks_session(&design("1"), "{\"k\": "));
}

#[test]
fn the_clip_of_an_export_reads_the_slider() {
    let by_slider = glb(&design("1"), "{\"k\": 2}");
    assert_eq!(by_slider, glb(&design("2"), ""), "the clip bakes at the default");
    assert_ne!(by_slider, glb(&design("1"), ""));
}

#[test]
fn the_clip_of_a_session_reads_the_slider() {
    let mut s = aitna_wasm::BuildSession::new(&design("1"), PATH, "{\"k\": 2}", "{}");
    let full = s.realize_full(None);
    assert!(full.is_final(), "{}", full.review());
    assert_eq!(full.glb(), glb(&design("2"), ""));
}

/// The staged full bake reads the slider as `realize_full` does.
#[test]
fn the_clip_of_a_staged_bake_reads_the_slider() {
    let mut s = aitna_wasm::BuildSession::new(&design("1"), PATH, "{\"k\": 2}", "{}");
    let steps = s.bake_begin(None);
    for i in 0..steps {
        s.bake_step(i);
    }
    let staged = s.bake_finish(None);
    assert!(staged.is_final(), "{}", staged.review());
    assert_eq!(staged.glb(), glb(&design("1"), "{\"k\": 2}"));
    assert_eq!(staged.glb(), glb(&design("2"), ""));
    assert_ne!(staged.glb(), glb(&design("1"), ""));
}

#[test]
fn an_empty_binding_changes_nothing() {
    let a = glb(&design("1"), "");
    let b = glb(&design("1"), "{}");
    assert_eq!(a, b);
}
