//! `aitna measure` answers "where did that land?" (AF-8): the box of each part in the world, what
//! moves it, and the place of each seat, also at a pose. Each expected number is worked out by hand.

use std::process::Command;

const MODEL: &str = "arm = shape {
  part post = cyl(0.05, 0.4)
  part tip = box((-0.05, -0.05, 0), (0.05, 0.05, 0.1))
  joint nod = hinge tip to:axis(segment((0, 0, 0), (1, 0, 0))) -> n: ratio in 0..1 rest: 0
  anchor foot = frame(origin: (0, 0, -0.2), normal: (0, 0, -1), up: (0, 1, 0))
}
rig = shape {
  param lift: ratio in 0..1 = 0.5
  part host = box((-1, -0.5, 0), (1, 0.5, 0.5))
  part sled = box((-0.1, -0.1, 0), (0.1, 0.1, 0.1))
  part flag = box((-0.01, -0.01, 0), (0.01, 0.01, 0.3))
  part a = arm()
  part cart = cube((0.1, 0.1, 0.1))
  part legs = grid(1, 2, 1.0) of { arm() }
  part wire = segment((0, 0, 0), (0, 0, 1))
  joint run = slide sled to:segment((0, 0, 0), (1, 0, 0)) -> s = lift
  joint ride = travel cart to:circle(0.5) -> u: ratio in 0..1 rest: 0
  attach flag to:((planar(normal: (0, 0, 1)) on sled) @ center)
  attach a to:((planar(normal: (0, 0, 1)) on flag) @ center) by:foot
  attach legs to:((planar(normal: (0, 0, -1)) on host) @ center) by:foot
}
";

/// The exit code, stdout and stderr of `aitna measure` on `src`.
fn run(src: &str, args: &[&str]) -> (i32, String, String) {
    static CALL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("aitna-measure-cmd-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rig.aitna");
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna")).arg("measure").args(args).arg(&file).output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (out.status.code().unwrap(), text(out.stdout), text(out.stderr))
}

fn json(params: &str) -> serde_json::Value {
    let (code, out, err) = run(MODEL, &["--json", "--params", params]);
    assert_eq!(code, 0, "{err}");
    serde_json::from_str(&out).unwrap()
}

fn row<'v>(v: &'v serde_json::Value, list: &str, part: &str) -> &'v serde_json::Value {
    v[list].as_array().unwrap().iter().find(|r| r["part"] == part).unwrap_or_else(|| panic!("no {part} in {v}"))
}

#[track_caller]
fn near(v: &serde_json::Value, want: [f64; 3]) {
    let got: Vec<f64> = v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert!(got.len() == 3 && (0..3).all(|k| (got[k] - want[k]).abs() < 1e-9), "{got:?}, not {want:?}");
}

#[test]
fn the_box_and_the_seat_follow_the_param_that_drives_the_joint() {
    for (params, x) in [("{}", 0.5), (r#"{"lift": 0}"#, 0.0), (r#"{"lift": 1}"#, 1.0)] {
        let v = json(params);
        let flag = row(&v, "parts", "flag");
        near(&flag["min"], [x - 0.01, -0.01, 0.1]);
        near(&flag["max"], [x + 0.01, 0.01, 0.4]);
        near(&flag["size"], [0.02, 0.02, 0.3]);
        assert_eq!((&flag["joint"], &flag["on"]), (&"run".into(), &"sled".into()));
        near(&row(&v, "seats", "flag")["at"], [x, 0.0, 0.1]);
        // the instance stands on the flag, and its own joint does not move its foot
        near(&row(&v, "seats", "a")["at"], [x, 0.0, 0.4]);
        near(&row(&v, "seats", "a")["normal"], [0.0, 0.0, 1.0]);
        near(&row(&v, "parts", "a.post")["min"], [x - 0.05, -0.05, 0.4]);
    }
    assert_eq!(json("{}")["from"], "mesh");
}

#[test]
fn a_value_of_a_joint_is_a_pose_too() {
    // A `ratio` hinge takes a part of a full turn. A quarter puts the box from +z to -y in the arm,
    // and the mate at the foot turned the arm by half a turn: +y in the world.
    let v = json(r#"{"a.n": 0.25, "u": 0.5}"#);
    near(&row(&v, "parts", "a.tip")["min"], [0.45, 0.0, 0.55]);
    near(&row(&v, "parts", "a.tip")["max"], [0.55, 0.1, 0.65]);
    // half a circle
    near(&row(&v, "parts", "cart")["min"], [-0.55, -0.05, -0.05]);
    // the copies stay at rest
    near(&row(&v, "parts", "legs.0.tip")["size"], [0.1, 0.1, 0.1]);
}

#[test]
fn each_copy_of_an_array_has_its_own_seat() {
    let v = json("{}");
    let at: Vec<_> = v["seats"].as_array().unwrap().iter().filter(|s| s["part"] == "legs").collect();
    assert_eq!(at.len(), 2);
    near(&at[0]["at"], [-0.5, 0.0, 0.0]);
    near(&at[1]["at"], [0.5, 0.0, 0.0]);
    near(&at[1]["normal"], [0.0, 0.0, -1.0]);
    near(&row(&v, "parts", "legs.1.post")["max"], [0.55, 0.05, 0.0]);
}

#[test]
fn part_selects_and_a_wrong_name_lists_the_parts() {
    let (code, out, _) = run(MODEL, &["--part", "a", "--part", "legs.1.tip"]);
    assert_eq!(code, 0);
    assert!(out.contains("from the mesh at the standard detail"), "{out}");
    let names: Vec<&str> = out.lines().skip(4).take(4).map(|l| l.split(' ').next().unwrap()).collect();
    assert_eq!(names, ["a.post", "a.tip", "legs.1.tip", "(all)"], "{out}");

    let (code, out, err) = run(MODEL, &["--part", "flg"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("no part has the name `flg`; did you mean `flag`?"), "{err}");
    assert!(err.contains("the parts are host, sled, flag, a.post, a.tip, cart, legs.0.post"), "{err}");
}

#[test]
fn a_wrong_value_is_an_error_and_never_the_answer_for_the_defaults() {
    for (params, why) in [
        (r#"{"lfit": 1}"#, "no param or joint value has the name `lfit`; there are lift, u, a.n"),
        (r#"{"s": 1}"#, "the joint `run` takes `s` from `lift`: set that param"),
        (r#"{"u": 1.5}"#, "`u` = 1.5 is outside its range 0..1"),
        (r#"{"u": "far"}"#, "`u` takes a number, not \"far\""),
        (r#"{"lift": 2}"#, "E-CONSTR"),
    ] {
        let (code, out, err) = run(MODEL, &["--params", params]);
        assert_eq!((code, out.as_str()), (1, ""), "{params}");
        assert!(err.contains(why), "{params}: {err}");
    }
    let (code, _, err) = run("rig = shape { part a = cub(1) }", &[]);
    assert!(code == 1 && err.contains("(line 1)"), "{err}");
}

#[test]
fn a_part_with_no_mesh_has_a_row_that_says_so() {
    let v = json("{}");
    assert_eq!(row(&v, "parts", "wire")["error"], "no mesh");
}

#[test]
fn the_help_is_its_own_and_names_each_option() {
    let (code, out, err) = run(MODEL, &["--help"]);
    assert_eq!((code, err.as_str()), (0, ""));
    for word in ["--part", "--from", "--params", "--json", "examples:", "metres"] {
        assert!(out.contains(word), "{word}: {out}");
    }
    assert!(!out.contains("aitna review"), "{out}");
}

/// Each distance follows from the boxes of the model and from Pythagoras.
#[test]
fn two_parts_have_a_distance_a_touch_or_a_depth() {
    const TWO: &str = "two = shape {
  param x: distance in 0..9 = 4
  part host = box((0, 0, 0), (1, 1, 1))
  part peg = box((x, 4, 0.2), (x + 1, 5, 0.4))
  part lid = box((0, 0, 1), (1, 1, 1.5))
  part core = box((0.3, 0.3, 0.3), (0.5, 0.5, 0.5))
  part pin = box((0.4, 0.4, 0.97), (0.6, 0.6, 3))
  part ball = sphere(1) |> move((0, 0, -3))
  part line = segment((0, 0, 0), (0, 0, 1))
}
";
    let ask = |from: &str, to: &str| run(TWO, &["--from", from, "--to", to]);
    let last = |from: &str, to: &str| ask(from, to).1.lines().last().unwrap().to_string();
    assert!(last("host", "peg").starts_with("`host` and `peg` are 4.2426 apart, from 1.0000 1.0000 "), "{}", last("host", "peg"));
    assert!(last("host", "lid").starts_with("`host` and `lid` touch at "), "{}", last("host", "lid"));
    // the whole of `core` is inside: its deepest point is its corner, 0.3 from three walls, and then its wall at 0.5
    assert!(last("core", "host").starts_with("`core` and `host` pass through each other, 0.50"), "{}", last("core", "host"));
    assert_eq!(last("pin", "host"), "`pin` and `host` pass through each other, 0.0300 deep");
    let (_, out, _) = run(TWO, &["--json", "--from", "host", "--to", "peg", "--params", r#"{"x": 1}"#]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!((v["between"]["gap"].as_f64().unwrap() - 3.0).abs() < 1e-12 && v["between"]["depth"].is_null(), "{out}");
    assert_eq!(v["parts"].as_array().unwrap().len(), 2, "{out}");
    let (_, out, _) = run(TWO, &["--json", "--from", "ball", "--to", "host"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!((v["between"]["gap"].as_f64().unwrap() - 2.0).abs() < 1e-9, "{out}");

    for (from, to, why) in [
        ("hst", "peg", "no part has the name `hst`; did you mean `host`?"),
        ("host", "host", "both name the part `host`"),
        ("host", "line", "`line` has no mesh, so it has no distance to a part"),
    ] {
        let (code, out, err) = ask(from, to);
        assert!(code == 1 && out.is_empty() && err.contains(why), "{from} {to}: {err}{out}");
    }
    let (code, _, err) = run(TWO, &["--from", "host"]);
    assert!(code == 2 && err.contains("--from needs --to"), "{err}");
}
