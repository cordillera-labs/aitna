//! An exported clip has two keys at a jump, and its last key is the END of the loop
//! (AF-112). A continuous motion, however fast, gets no such key.

use aitna_core::anim::{bake_clip, GltfClip, KeyRate};
use aitna_core::ast::StmtKind;
use aitna_core::compile::{compile_static_with_params, Params};
use aitna_core::modules::Resolver;

/// The clip of a shape with the params `a` and `b` (angles, 0 to tau).
fn clip(rest: &str, keys: KeyRate) -> GltfClip {
    let src = format!(
        "d = shape {{\n  param a: angle in 0..tau = 0\n  param b: angle in 0..tau = 0\n  \
         part belt = cube(0.1)\n  part arm = cube(0.1) |> move((3, 0, 0))\n  \
         let rail: Path = segment((0, 0, 0), (0, 1, 0))\n{rest}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the fixture parses");
    let StmtKind::Shape { name, body } = &prog[0].kind else { panic!("a shape") };
    let (none, r) = (Params::new(), Resolver::default());
    let ir = compile_static_with_params(name, body, &src, None, &none, &prog, None, &r).expect("compiles");
    bake_clip(name, body, &src, None, &none, &prog, None, &r, &ir, keys).expect("bakes")
}

const RATE: KeyRate = KeyRate::PerSecond(24.0);

/// How far the slide `s` is along its rail at each key.
fn travel(c: &GltfClip) -> Vec<f64> {
    let t = c.tracks.iter().find(|t| t.joint == "s").expect("the slide");
    let t = t.translation.as_ref().expect("a slide translates");
    t.iter().map(|p| p[1] - t[0][1]).collect()
}

/// The keys `i` whose next key is one f32 step later.
fn pairs(c: &GltfClip) -> Vec<usize> {
    let t: Vec<f32> = c.times.iter().map(|t| *t as f32).collect();
    assert!(t.windows(2).all(|w| w[0] < w[1]), "the times rise: {t:?}");
    (0..t.len() - 1).filter(|&i| t[i].next_up() == t[i + 1]).collect()
}

#[test]
fn a_slide_ends_its_loop_at_the_end_of_its_travel() {
    let c = clip("  joint s = slide belt to:rail -> x = a / tau\n  animate a loop period: 4", RATE);
    let y = travel(&c);
    assert_eq!((c.times.len(), pairs(&c)), (97, vec![]));
    assert!((y[96] - 1.0).abs() < 1e-12, "{}", y[96]);
    assert!(y.windows(2).all(|w| w[1] > w[0]), "it never runs back");
}

#[test]
fn a_full_turn_closes_on_its_first_key() {
    let hinge = "  joint h = hinge arm to:axis(line(1)) -> x = ";
    for dof in ["a", "mod(a + 1, tau)", "3 * a"] {
        let c = clip(&format!("{hinge}{dof}\n  animate a loop period: 4"), RATE);
        let q = c.tracks[0].rotation.as_ref().expect("a hinge turns");
        assert_eq!((c.times.len(), pairs(&c)), (97, vec![]), "{dof}");
        let dot: f64 = (0..4).map(|i| q[0][i] * q[96][i]).sum();
        assert!(dot.abs() > 1.0 - 1e-12, "{dof}: {:?} {:?}", q[0], q[96]);
        // no key is on the far side of the next one, so a player takes the short way
        assert!(q.windows(2).all(|w| (0..4).map(|i| w[0][i] * w[1][i]).sum::<f64>() > 0.0));
    }
}

#[test]
fn a_mod_that_starts_again_gets_two_keys() {
    let c = clip("  joint s = slide belt to:rail -> x = mod(a / tau + 0.3, 1)\n  animate a loop period: 4", RATE);
    let (y, at) = (travel(&c), pairs(&c));
    assert_eq!((c.times.len(), at.len()), (99, 1));
    let i = at[0];
    assert!((c.times[i] - 2.8).abs() < 1e-6, "{}", c.times[i]);
    assert!((y[i] - 0.7).abs() < 1e-9 && (y[i + 1] + 0.3).abs() < 1e-9, "{} {}", y[i], y[i + 1]);
    assert!((y[98]).abs() < 1e-12, "the loop closes with no jump");
}

#[test]
fn two_jumps_between_two_keys_are_both_found() {
    // 60 returns in one second, and 25 keys
    let c = clip("  joint s = slide belt to:rail -> x = mod(60 * a / tau + 0.3, 1)\n  animate a loop period: 1", RATE);
    assert_eq!(pairs(&c).len(), 60);
}

#[test]
fn a_loop_that_starts_again_inside_the_clip_gets_two_keys() {
    let c = clip(
        "  joint s = slide belt to:rail -> x = a / tau\n  joint h = hinge arm to:axis(line(1)) -> y = b\n  \
         animate a loop period: 2\n  animate b loop period: 3",
        RATE,
    );
    let (y, at) = (travel(&c), pairs(&c));
    assert_eq!(at.iter().map(|&i| c.times[i + 1]).collect::<Vec<_>>(), [2.0, 4.0]);
    for i in at {
        assert!((y[i] - 1.0).abs() < 1e-12 && y[i + 1].abs() < 1e-12, "{} {}", y[i], y[i + 1]);
    }
}

#[test]
fn a_step_of_an_ease_gets_two_keys() {
    let c = clip(
        "  joint s = slide belt to:rail -> x = a / tau\n  animate a once period: 4 ease: steps(3)",
        RATE,
    );
    assert_eq!(pairs(&c).len(), 2);
}

/// A branch that changes with no jump, and a motion that is only fast.
#[test]
fn a_continuous_motion_gets_no_pair() {
    for dof in [
        "floor(a) + mod(a, 1)",
        "atan2(2 + sin(a), cos(a))",
        "abs(sin(40 * a))",
        "tanh_like(a)",
    ] {
        let c = clip(
            &format!(
                "  fn tanh_like(v: angle): Scalar = atan(100000 * (v - 3))\n  \
                 joint s = slide belt to:rail -> x = {dof}\n  animate a pingpong period: 4"
            ),
            RATE,
        );
        assert_eq!((c.times.len(), pairs(&c)), (97, vec![]), "{dof}");
    }
}

#[test]
fn a_fast_turn_gets_a_key_for_each_30_degrees() {
    let spin = "  joint h = hinge arm to:axis(line(1)) -> x = 20 * a\n  animate a loop period: 1";
    // 7200 degrees in 24 keys is 300 for each key, so ten times the keys
    assert_eq!(clip(spin, RATE).times.len(), 241);
    // the author's own count stays
    assert_eq!(clip(spin, KeyRate::Count(24)).times.len(), 25);
}

/// The frame of a rail turns at a corner. A facet of a curve is no corner.
#[test]
fn a_corner_of_a_rail_gets_two_keys() {
    let ride = |rail: &str| {
        let c = clip(
            &format!("  joint t = travel belt to:{rail} -> x = a / tau\n  animate a loop period: 4"),
            RATE,
        );
        (c.times.len(), pairs(&c).len())
    };
    // The fourth corner is at the seam: the clip ends on the pose of its start. The
    // rail turns exactly at a key, so each corner costs one key more.
    assert_eq!(ride("rect(1, 0.6)"), (101, 4));
    assert_eq!(ride("circle(0.4)"), (97, 0));
}

/// Each round of the search compiles the whole shape once, so the count of the compiles
/// is what a large asset pays for. It is small, and it does not follow the count of keys.
#[test]
fn the_search_compiles_a_few_times() {
    for (dof, keys, most) in [
        ("a / tau", 97, 1),
        ("mod(a / tau + 0.3, 1)", 99, 10),
        // the branch changes and the motion does not jump
        ("min(a, 2) + max(a, 3)", 97, 10),
    ] {
        let src = format!("  joint s = slide belt to:rail -> x = {dof}\n  animate a loop period: 4");
        let (c, t) = aitna_core::timings::collect(aitna_core::timings::native_clock, || clip(&src, RATE));
        assert_eq!(c.times.len(), keys, "{dof}");
        let t = t.to_json();
        let of = |s: &&serde_json::Value| s["stage"] == "evaluate";
        let n = t["stages"].as_array().unwrap().iter().find(of).unwrap()["calls"].as_u64().unwrap();
        // the compile that `clip` makes is not of the search
        assert!(n <= most + 1, "{dof}: {n} compiles");
    }
}
