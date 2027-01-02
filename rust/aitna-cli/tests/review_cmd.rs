//! `aitna review`: a rule that the tier asks for and the core did not complete
//! is announced TWICE — one line on stderr for a person, one row of the
//! `not_run` field for an automation. A command that is silent on both reads as
//! a clean bill.

use std::process::Command;

fn review(name: &str, src: &str, tier: &str) -> (serde_json::Value, String) {
    // the tests share one process, so a name alone is not enough
    static CALL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("aitna-review-cmd-{}-{call}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.aitna");
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", &format!("--tier={tier}")])
        .arg(&file)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(out.status.success());
    (
        serde_json::from_slice(&out.stdout).expect("one JSON envelope"),
        String::from_utf8(out.stderr).unwrap(),
    )
}

/// The joint declares no domain, so the `mechanism` tier cannot sweep its range.
const OPEN_JOINT: &str = "t = shape {
  param turn: angle = 0
  let hip: Frame = pivot((0, 0, 0.3), about: (0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.2, 0.06, 0.06)) |> move((0.1, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a = turn
  animate turn loop
}
";

#[test]
fn an_unmeasured_rule_is_on_stderr_and_in_the_json() {
    let (env, err) = review("open", OPEN_JOINT, "mechanism");
    assert_eq!(env["not_run"][0]["code"], "W-CLASH");
    assert_eq!(env["not_run"][0]["reason"], "no-domain");
    assert!(err.contains("W-CLASH NOT FULLY MEASURED (no-domain)"), "{err}");
}

#[test]
fn a_complete_review_is_silent_on_both() {
    let (env, err) = review("open", OPEN_JOINT, "animation");
    assert_eq!(env["not_run"], serde_json::json!([]));
    assert_eq!(err, "");
}

/// A limb that its geometry channel drives off the body.
#[test]
fn a_limb_that_slides_off_is_reported() {
    let src = "t = shape {
  param gait: ratio in 0..1 = 0
  part body = cube((0.4, 0.4, 0.4))
  part limb = cube((0.5, 0.1, 0.1)) |> move((0.4 + gait * 0.3, 0, 0))
  animate gait pingpong
}
";
    let (env, _) = review("limb", src, "animation");
    let rows = env["advisories"].as_array().unwrap();
    let row = rows.iter().find(|a| a["code"] == "W-DETACH").expect("a W-DETACH row");
    assert_eq!(row["parts"], serde_json::json!(["body", "limb"]));
}

/// The library hinge holds `bend` inside its clear range, so it is clean although
/// `bend` is driven past that range. Without the hold, the tongue swings through the
/// bracket and the bench.
#[test]
fn a_clashing_hinge_is_reported_at_both_motion_tiers() {
    let lib = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/assets/lib/clevis_hinge.aitna");
    let edit = |src: &str, from: &str, to: &str| {
        assert_eq!(src.matches(from).count(), 1, "{from}");
        src.replace(from, to)
    };
    let held = std::fs::read_to_string(lib).unwrap();
    let held = edit(&held, "param bend: angle in -0.2..1.6", "param bend: angle in -1.5..3.0");
    let held = edit(
        &held,
        "attach clevis(bend: 0.65 + sin(sway) * 0.8)",
        "attach clevis(bend: 0.75 + sin(sway) * 2.2)",
    );
    let free = edit(&held, "-> a = held_bend", "-> a = bend");
    let clashes = |env: &serde_json::Value| -> Vec<serde_json::Value> {
        let rows = env["advisories"].as_array().unwrap();
        rows.iter().filter(|a| a["code"] == "W-CLASH").map(|a| a["parts"].clone()).collect()
    };
    for tier in ["animation", "mechanism"] {
        let (env, err) = review("hinge", &free, tier);
        assert_eq!(
            clashes(&env),
            [
                serde_json::json!(["bench", "clevis__tongue"]),
                serde_json::json!(["clevis__bracket", "clevis__tongue"]),
            ],
            "{tier}"
        );
        assert_eq!((&env["not_run"], err.as_str()), (&serde_json::json!([]), ""));
        let (env, err) = review("hinge-held", &held, tier);
        assert_eq!(clashes(&env), [] as [serde_json::Value; 0], "{tier}");
        assert_eq!((&env["not_run"], err.as_str()), (&serde_json::json!([]), ""));
    }
}

/// The `mechanism` tier samples, so it says how much it read and which params it held.
#[test]
fn the_review_says_what_it_read() {
    let src = "two = shape {
  param width: distance in 0.1..0.3 = 0.2
  part a = box((0, 0, 0), (width, 0.1, 0.1))
  part b = box((0, 0, 1), (0.1, 0.1, 1.1))
  joint j = hinge a to: (axis(segment((0, 0, 0), (0, 0, 1)))) -> p: angle in 0..1 rest: 0
  joint k = hinge b to: (axis(segment((0, 0, 0), (0, 0, 1)))) -> q: angle in 0..1 rest: 0
}";
    let (env, err) = review("read", src, "mechanism");
    assert_eq!((&env["mixed_poses"], &env["not_moved"]), (&68.into(), &serde_json::json!(["width"])));
    assert!(err.contains("68 mixed poses of the joints, and a search for each two parts. A thin contact can stay"), "{err}");
    assert!(err.contains("not moved: width (no joint follows them"), "{err}");
    let (env, err) = review("read-less", src, "animation");
    assert!(env["mixed_poses"].is_null() && env["not_moved"].is_null() && !err.contains("mixed"), "{err}");
}

/// One sample holds no motion, so the command refuses it.
#[test]
fn a_bad_knob_is_a_usage_error() {
    for bad in ["--clash-samples=1", "--clash-samples=x", "--clash-ceiling=-1"] {
        let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["review", "--json", bad, "t.aitna"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{bad}");
    }
}

/// AF-58: Blender emits an object with no vertices for a boolean that left
/// nothing, and none for a bare path. Each row is the verdict of the reference.
#[test]
fn a_fully_subtracted_part_is_empty() {
    const SRC: &str = "gone = shape {
  part keep = cube(0.2)
  part p = cube(1) ∖ cube(2)
  part posed = (cube(1) ∩ (cube(1) |> move((5, 0, 0)))) |> bevel(0.02) |> move((0, 0, 1))
  part flat = (disc(1) ∖ disc(2)) |> extrude(0.2)
  part rail = polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)]) |> move((0, 0, 3))
  part rails = mirror(axis: x) of { polyline([(1, 0, 0), (2, 0, 0)]) }
}
";
    let (env, _) = review("empty", SRC, "standard");
    assert_eq!(env["parts"], serde_json::json!(["keep", "p", "posed", "flat"]));
    let empty: Vec<&serde_json::Value> = env["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["code"] == "W-EMPTY")
        .map(|a| &a["parts"][0])
        .collect();
    assert_eq!(empty, ["flat", "p", "posed"]);
    assert_eq!(env["part_errors"], serde_json::json!({}));
}

/// AF-65: the parity walk restarts its ray after each hit, so a ray through a roof
/// thinner than that step counts one hit of two. The crate stands in the air.
#[test]
fn a_part_under_a_thin_roof_is_not_inside_it() {
    let src = |x: &str| {
        format!(
            "t = shape {{
  part canopy = weld(box((0, 0, 0), (0.1, 1, 1)), box((0, 0, 1), (1, 1, 1.00005)))
  part crate = cube(0.3) |> move(({x}, 0.5, 0.4))
}}
"
        )
    };
    let codes = |env: &serde_json::Value| -> Vec<String> {
        let rows = env["advisories"].as_array().unwrap();
        rows.iter().map(|a| a["code"].as_str().unwrap().to_string()).collect()
    };
    let (env, _) = review("roof", &src("0.6"), "animation");
    // The canopy stands on the ground of the scene; only the crate floats.
    assert_eq!(codes(&env), ["W-FLOAT"], "in the air");
    assert_eq!(env["advisories"][0]["parts"], serde_json::json!(["crate"]));
    assert_eq!(env["advisories"][0]["stage"], "review");
    let (env, _) = review("roof", &src("0.2"), "animation");
    assert!(codes(&env).contains(&"W-OVERLAP".to_string()), "through the wall");
    let depth = env["overlap_pairs"][0][2].as_f64().unwrap();
    // the union rounds each vertex to a float32
    assert!((depth - 0.05).abs() < 1e-8, "{depth}");
}

/// `finish (… on bank.body)` is one region for each copy on the wire. "It painted nothing" is a
/// verdict on the authored finish: silent when one copy has the face, and said once when none
/// has. The twin is in `aitna/bpy/test_geo.py`, FINISH_COPIES_SOME and FINISH_COPIES_NONE.
#[test]
fn a_finish_on_a_part_of_an_array_has_one_verdict() {
    let empty = |name: &str, normal: &str, on: &str| {
        let src = format!(
            "unit = shape {{\n  part body = cube(0.4)\n  part cap = cyl(0.1, 0.2) |> move((0, 0, 0.4))\n}}\n\
             t = shape {{\n  part bank = map(count: 3) of {{ i: index -> unit() |> rotz(i * 0.35) |> \
             move((i, 0, 0)) }}\n  finish (planar(normal: {normal}) on {on}) with: \
             material(base_colour: (0, 1, 0))\n}}\n"
        );
        let (env, _) = review(name, &src, "standard");
        let rows = env["advisories"].as_array().unwrap().iter();
        rows.filter(|a| a["code"] == "W-FINISH-EMPTY").cloned().collect::<Vec<_>>()
    };
    assert_eq!(empty("some", "(1, 0, 0)", "bank.body"), Vec::<serde_json::Value>::new());
    let none = empty("none", "(1, 0, 1)", "bank.body");
    assert_eq!(none.len(), 1, "{none:?}");
    assert_eq!(
        none[0]["parts"],
        serde_json::json!(["bank__0__body", "bank__1__body", "bank__2__body"])
    );
    assert!(none[0]["msg"].as_str().unwrap().contains("region of 'bank__body'"), "{none:?}");
    // a selector on the whole array is one finish for each part of each copy
    let all = empty("all", "(1, 0, 1)", "bank");
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["parts"].as_array().unwrap().len(), 6, "{all:?}");
    assert!(all[0]["msg"].as_str().unwrap().contains("region of 'bank'"), "{all:?}");
}

/// A decal on a tube names the mesh below it, so the review reads its faces as the export does.
#[test]
fn a_decal_on_a_tube_is_a_finish_that_the_review_reads() {
    let src = "t = shape {
  part pipe = sweep(disc(0.05)) along arc((0, 0, 0), 0.3, 0, 1.6)
  surface wall = tubular on pipe
  surface tag = quad(0.04, 0.02) on wall @ (40%, 50%)
  finish tag with: material(base_colour: (0.8, 0.1, 0.1))
}
";
    let (env, _) = review("tube-decal", src, "standard");
    assert_eq!(env["finish_errors"], serde_json::json!({}));
}

/// The facets of a ball lie below the face in two directions. A raised mark reaches below the
/// lowest one, or a slot stays open between the two. `V − E + F = 2` for a ball with no slot.
#[test]
fn a_raised_mark_on_a_ball_leaves_no_slot_below_it() {
    let src = "t = shape {
  part ball = sphere(0.2)
  surface skin = spherical on ball
  surface isle = quad(0.04) on skin @ (35%, 45%)
  emboss isle depth: 0.008
}
";
    assert_eq!(euler("ball", src), Ok(2));
}

/// The cells of a relief are flat. A sharp edge of a tube stands off them, so a cut mark left a
/// shard or a tunnel at the edge.
#[test]
fn a_relief_goes_round_the_edge_of_a_tube() {
    let bar = "(quad(0.06, 0.04) |> round(0.002))";
    for (section, op, v) in [
        (bar, "engrave", 50),
        (bar, "emboss", 50),
        (bar, "engrave", 47),
        (bar, "engrave", 30),
        ("ngon(3, 0.04)", "emboss", 33),
        ("ngon(8, 0.03)", "engrave", 50),
        ("quad(0.05)", "engrave", 50),
    ] {
        let mark = |depth: &str| {
            format!(
                "t = shape {{
  part bar = sweep({section}) along arc((0, 0, 0), 0.12, 0, 1.6)
  surface skin = tubular on bar
  surface m = quad(0.012) on skin @ ({v}%, 40%)
  {op} m depth: {depth}
}}
"
            )
        };
        assert_eq!(euler("edge", &mark("0.003")), Ok(2), "{section} {op} {v}");
        // a sharp edge needs some depth, and a round one can take less
        let thin = euler("thin", &mark("0.00002"));
        let refused = thin.as_ref().is_err_and(|e| e.contains("sharp edge of this body"));
        assert!(refused || section == bar && thin == Ok(2), "{section} {op} {v}: {thin:?}");
    }
}

/// `V − E + F` of the first part, whose corners join by position: 2 for one closed solid with
/// no tunnel. Or the message of the build.
fn euler(name: &str, src: &str) -> Result<i64, String> {
    let dir = std::env::temp_dir().join(format!("aitna-euler-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.aitna");
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["realize", "--json"])
        .arg(&file)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let env: serde_json::Value = serde_json::from_slice(&out.stdout).expect("one JSON envelope");
    let part = &env["parts"][0];
    if part["positions"].is_null() {
        return Err(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let flat = |v: &serde_json::Value| -> Vec<serde_json::Value> {
        let rows = v.as_array().unwrap();
        rows.iter().flat_map(|r| r.as_array().cloned().unwrap_or_else(|| vec![r.clone()])).collect()
    };
    let pos = flat(&part["positions"]);
    let point = |i: &serde_json::Value| {
        let i = 3 * i.as_u64().unwrap() as usize;
        format!("{:?}", &pos[i..i + 3])
    };
    let corners: Vec<String> = flat(&part["triangles"]).iter().map(point).collect();
    let points: std::collections::BTreeSet<&String> = corners.iter().collect();
    let edges: std::collections::BTreeSet<_> = corners
        .chunks(3)
        .flat_map(|t| [(&t[0], &t[1]), (&t[1], &t[2]), (&t[2], &t[0])])
        .map(|(a, b)| (a.min(b), a.max(b)))
        .collect();
    Ok((points.len() + corners.len() / 3) as i64 - edges.len() as i64)
}

/// The material on the solid gives the weight, and a coat on its faces gives none.
#[test]
fn the_review_weighs_each_part() {
    let mats = "  let pine = material(density: 510)\n  let steel = material(metallic: 1, density: 7850)\n  \
                let paint = material(base_colour: (0, 1, 0), density: 1300)\n";
    let mass = |name: &str, rest: &str| {
        let (env, _) = review(name, &format!("t = shape {{\n{mats}{rest}}}\n"), "standard");
        env.get("mass").cloned()
    };
    let near = |v: &serde_json::Value, want: f64| {
        let got = v["mass"].as_f64().unwrap_or(f64::NAN);
        assert!((got - want).abs() < 1e-9, "{v} is not {want} kg");
    };
    let plank = "  part plank = cube((2, 0.2, 0.05))\n  finish plank with: pine\n  finish (faces(plank)) with: paint\n";
    let m = mass("painted", plank).unwrap();
    near(&m["parts"]["plank"], 10.2);
    near(&m["total"], 10.2);
    // `inside:` as a clause, as a key, and for each copy of an array
    let one = "  part a = cube(0.1)\n";
    for (name, line, want) in [
        ("clause", "  finish a with: paint inside: steel\n", 7.85),
        ("key", "  let skin = material(metallic: 1, inside: pine)\n  finish a with: skin\n", 0.51),
        ("clause_wins", "  let skin = material(metallic: 1, inside: pine)\n  finish a with: skin inside: steel\n", 7.85),
        ("all", "  finish all with: paint inside: steel\n", 7.85),
    ] {
        near(&mass(name, &format!("{one}{line}")).unwrap()["parts"]["a"], want);
    }
    let feet = "  part feet = linear(count: 3, offset: (1, 0, 0)) of { cube(0.1) }\n";
    for (name, line, want) in [
        ("list_over_one", "  finish feet with: [paint, steel] inside: pine\n", 3.0 * 0.51),
        ("one_over_list", "  finish feet with: paint inside: [steel, pine]\n", 7.85 + 0.51 + 7.85),
    ] {
        near(&mass(name, &format!("{feet}{line}")).unwrap()["parts"]["feet"], want);
    }
    // a list of parts: each entry takes its own filling, and a list of fillings starts again
    let parts = "  part a = cube(0.1)\n  part b = cube(0.1) |> move((1, 0, 0))\n  part c = cube(0.1) |> move((2, 0, 0))\n  \
                 let skin = material(metallic: 1, inside: pine)\n";
    for (name, line, want) in [
        ("parts_one", "  finish [a, b, c] with: paint inside: steel\n", [7.85, 7.85, 7.85]),
        ("parts_list", "  finish [a, b, c] with: paint inside: [steel, pine]\n", [7.85, 0.51, 7.85]),
        ("parts_looks", "  finish [a, b, c] with: [paint, steel] inside: pine\n", [0.51, 0.51, 0.51]),
        ("parts_key", "  finish [a, b, c] with: [skin, steel]\n", [0.51, 7.85, 0.51]),
    ] {
        let m = mass(name, &format!("{parts}{line}")).unwrap();
        ["a", "b", "c"].iter().zip(want).for_each(|(p, want)| near(&m["parts"][p], want));
    }
    // an array is ONE entry of a list
    let m = mass("array_in_a_list", &format!("{parts}{feet}  finish [a, feet, b, c] with: paint inside: [steel, pine]\n")).unwrap();
    near(&m["parts"]["feet"], 3.0 * 0.51);
    let m = mass("list", "  part feet = linear(count: 3, offset: (1, 0, 0)) of { cube(0.1) }\n  finish feet with: [steel, pine]\n").unwrap();
    near(&m["parts"]["feet"], 7.85 + 0.51 + 7.85);
    let m = mass("missing", &format!("{plank}  part peg = cube(0.1) |> move((0, 0, 0.075))\n")).unwrap();
    assert!(m["parts"]["peg"]["why"].as_str().unwrap().contains("no `density:`"), "{m}");
    assert_eq!(m["total"], serde_json::json!({ "why": "the weight of these parts is not known: peg" }));
    let m = mass("overlap", "  part row = linear(count: 2, offset: (0.5, 0, 0)) of { cube(1) }\n  finish row with: pine\n").unwrap();
    assert!(m["parts"]["row"]["why"].as_str().unwrap().starts_with("copies overlap by 5.000e-1 m³"), "{m}");
    assert!(m["total"]["why"].is_string());
    assert_eq!(mass("none", "  part a = cube(1)\n"), None);
}
