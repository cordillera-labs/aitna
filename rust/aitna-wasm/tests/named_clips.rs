//! `clip NAME = { animate … }`: each clip of the program is one animation of the file. A player
//! starts it together with `loop`, the lines outside the clips.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

struct Glb {
    doc: Value,
    bin: Vec<u8>,
    review: Value,
}

fn export(src: &str, clips: Option<&str>, target: &str) -> Glb {
    let out = aitna_wasm::realize_glb_with_overlays(
        src, "s.aitna", "", "{}", clips.map(String::from), Some(target.into()), None, None, None, None, None,
    );
    let review: Value = serde_json::from_str(&out.review()).expect("a review");
    let b = out.glb();
    assert!(b.len() > 20, "{review}");
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    Glb { doc: serde_json::from_slice(&b[20..20 + n]).unwrap(), bin: b[28 + n..].to_vec(), review }
}

/// The keys of one property: the times, and the values of its first component that moves.
struct Track {
    times: Vec<f64>,
    values: Vec<Vec<f64>>,
}

impl Glb {
    fn floats(&self, i: &Value) -> Vec<Vec<f64>> {
        let a = &self.doc["accessors"][i.as_u64().unwrap() as usize];
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let n = match a["type"].as_str().unwrap() {
            "SCALAR" => 1,
            "VEC3" => 3,
            "VEC4" => 4,
            t => panic!("{t}"),
        };
        let at = v["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0);
        let words = self.bin[at as usize..].as_chunks::<4>().0;
        let all: Vec<f64> = words[..n * a["count"].as_u64().unwrap() as usize]
            .iter()
            .map(|b| f64::from(f32::from_le_bytes(*b)))
            .collect();
        all.chunks(n).map(<[f64]>::to_vec).collect()
    }

    /// `[(name, plays one time)]`, in the order of the file.
    fn clips(&self) -> Vec<(&str, bool)> {
        let all = self.doc["animations"].as_array().unwrap().iter();
        all.map(|a| (a["name"].as_str().unwrap(), a["extras"]["aitna_playback"] == "once")).collect()
    }

    /// The tracks of a clip by `node.property`.
    fn clip(&self, name: &str) -> BTreeMap<String, Track> {
        let all = self.doc["animations"].as_array().unwrap();
        let a = all.iter().find(|a| a["name"] == name).unwrap_or_else(|| panic!("no {name}: {:?}", self.clips()));
        let row = |c: &Value| {
            let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
            let t = &c["target"];
            let key = match t["node"].as_u64() {
                Some(n) => format!("{}.{}", self.doc["nodes"][n as usize]["name"].as_str().unwrap(), t["path"].as_str().unwrap()),
                None => t["extensions"]["KHR_animation_pointer"]["pointer"].as_str().unwrap().to_string(),
            };
            let times = self.floats(&s["input"]).into_iter().map(|t| t[0]).collect();
            (key, Track { times, values: self.floats(&s["output"]) })
        };
        a["channels"].as_array().unwrap().iter().map(row).collect()
    }

    fn notes(&self, code: &str) -> Vec<String> {
        let all = self.review["advisories"].as_array().unwrap().iter();
        all.filter(|a| a["code"] == code).map(|a| a["message"].as_str().unwrap().to_string()).collect()
    }
}

impl Track {
    fn end(&self) -> f64 {
        *self.times.last().unwrap()
    }
    /// The value at `t`, as a player gives it: a line between two keys, and the end after it.
    fn at(&self, t: f64, axis: usize) -> f64 {
        let k = self.times.partition_point(|x| *x <= t);
        if k == 0 || k == self.times.len() {
            return self.values[k.saturating_sub(1)][axis];
        }
        let (a, b) = (self.times[k - 1], self.times[k]);
        let s = (t - a) / (b - a);
        self.values[k - 1][axis] * (1.0 - s) + self.values[k][axis] * s
    }
}

/// Three slides of one metre, and a param that moves a part. The node of a slide is at the middle
/// of its rail, so its translation is 0.5 more than its DOF.
const RIG: &str = "
s = shape {
  param lift: distance in 0..1 = 0
  part base = cube(0.1)
  part left = cube(0.1) |> move((1, 0, 0))
  part right = cube(0.1) |> move((2, 0, 0))
  part top = cube(0.1) |> move((3, 0, 0))
  part free = cube(0.1) |> move((4, 0, lift))
  joint l = slide left to: (segment((0, 0, 0), (1, 0, 0))) -> a: ratio in 0..1 rest: 0
  joint r = slide right to: (segment((0, 0, 0), (1, 0, 0))) -> b: ratio in 0..1 rest: 0.25
  joint t = slide top to: (segment((0, 0, 0), (1, 0, 0))) -> c: ratio in 0..1 rest: 0
  LINES
}
";

fn rig(lines: &str) -> String {
    RIG.replace("LINES", lines)
}

#[test]
fn each_clip_is_one_animation_with_its_name() {
    let g = export(
        &rig("clip out = { animate l once period: 2 }
  animate t pingpong period: 3
  clip back = { animate l over 1..0 once period: 1 }
  clip sway = {
    animate r loop period: 1
    animate l pingpong period: 1.5
  }"),
        None,
        "generic",
    );
    // the order of the program, and then the lines outside
    assert_eq!(g.clips(), [("out", true), ("back", true), ("sway", false), ("loop", false)]);
    assert_eq!(g.notes("I-ANIM-ONCE").len(), 2);
    // one joint has a motion in each clip
    let (out, back) = (&g.clip("out")["l.translation"], &g.clip("back")["l.translation"]);
    assert_eq!((out.end(), back.end()), (2.0, 1.0));
    assert!((out.at(1.0, 0) - 1.0).abs() < 1e-6 && (back.at(0.25, 0) - 1.25).abs() < 1e-6);
    // a clip that repeats has the common period of its lines
    assert_eq!(g.clip("sway")["r.translation"].end(), 3.0);
}

/// After each clip, and after any order of clips, no joint keeps a pose of another one.
#[test]
fn a_clip_holds_what_it_does_not_move_and_leaves_the_loop_alone() {
    let g = export(
        &rig("clip a = { animate l once period: 1 }
  clip b = {
    animate r once period: 1
    animate lift once period: 1
  }
  animate t loop period: 1"),
        None,
        "generic",
    );
    let moved = |clip: &str| -> BTreeSet<String> {
        g.clip(clip).into_keys().map(|k| k.split('.').next().unwrap().to_string()).collect()
    };
    let all: BTreeSet<String> = ["l", "r", "free__motion"].map(String::from).into();
    assert_eq!((moved("a"), moved("b")), (all.clone(), all));
    assert_eq!(moved("loop"), ["t".to_string()].into());
    // the hold of `r` is its rest, which is not 0
    let r = &g.clip("a")["r.translation"];
    assert!(r.times.len() == 1 && (r.values[0][0] - 0.75).abs() < 1e-6);
}

/// One `once` line makes the clip play one time. A line that repeats runs until the clip ends,
/// also in the middle of its cycle, and a shorter `once` line holds its end.
#[test]
fn a_clip_with_a_once_line_plays_one_time() {
    let g = export(
        &rig("clip a = {
    animate l once period: 2
    animate r over 0..1 loop period: 0.8
    animate t once period: 0.5
    animate lift pingpong period: 4
  }"),
        None,
        "generic",
    );
    assert_eq!(g.clips(), [("a", true)]);
    let c = g.clip("a");
    for t in 0..40 {
        let t = f64::from(t) * 0.05 + 0.013;
        let want = [
            ("l.translation", 0, 0.5 + t / 2.0),
            ("r.translation", 0, 0.5 + (t / 0.8).fract()),
            ("t.translation", 0, 0.5 + (t / 0.5).min(1.0)),
            ("free__motion.translation", 1, c["free__motion.translation"].values[0][1] + t / 2.0),
        ];
        for (track, axis, v) in want {
            let got = c[track].at(t, axis);
            assert!((got - v).abs() < 1e-3, "{track} at {t}: {got}, not {v}");
        }
    }
    assert_eq!(c["l.translation"].end(), 2.0);
}

const LEG: &str = "
leg = shape {
  part thigh = cube(0.1)
  joint hip = slide thigh to: (segment((0, 0, 0), (0, 0, 1))) -> a: ratio in 0..1 rest: 0
  clip step = { animate hip pingpong period: 2 }
  clip kick = { animate hip once period: 1 }
}
";

#[test]
fn the_clips_of_an_instance_have_its_name_and_copies_play_together() {
    let g = export(
        &format!("{LEG}
s = shape {{
  part legs = linear(count: 3, offset: (1, 0, 0)) of {{ leg() }}
  part spare = leg() |> move((0, 3, 0))
  part lid = cube(0.1) |> move((0, 5, 0))
  joint j = slide lid to: (segment((0, 0, 0), (1, 0, 0))) -> q: ratio in 0..1 rest: 0
  clip open = {{ animate j once period: 1 }}
}}"),
        None,
        "generic",
    );
    let names: Vec<&str> = g.clips().into_iter().map(|c| c.0).collect();
    assert_eq!(names, ["open", "legs__step", "legs__kick", "spare__step", "spare__kick"]);
    let step = g.clip("legs__step");
    let moving = |t: &&Track| t.times.len() > 1;
    assert_eq!(step.values().filter(moving).count(), 3, "the three copies");
    // the clip of the host does not name the legs, so they rest in it
    assert_eq!(g.clip("open").values().filter(moving).count(), 1);
}

#[test]
fn two_clips_never_have_one_name() {
    let src = format!("{LEG}
s = shape {{
  part legs = leg()
  part lid = cube(0.1) |> move((0, 5, 0))
  joint j = slide lid to: (segment((0, 0, 0), (1, 0, 0))) -> q: ratio in 0..1 rest: 0
  clip legs__step = {{ animate j once period: 1 }}
}}");
    let out = aitna_wasm::realize_glb_with_overlays(&src, "s.aitna", "", "{}", None, None, None, None, None, None, None);
    let review: Value = serde_json::from_str(&out.review()).unwrap();
    let why = review["error"].as_str().unwrap();
    assert!(
        why.starts_with("E-NAME: two clips get the name `legs__step` in the file: the clip `legs__step` of this shape \
         and the clip `step` of the instance `legs`. Rename one of them"),
        "{why}"
    );
    assert!(out.glb().is_empty());
}

/// `--clip` takes the place of the clips of the program.
#[test]
fn the_clips_of_the_command_line_win() {
    let one = rig("clip a = { animate l once period: 1 }\n  clip b = { animate r loop period: 1 }");
    let g = export(&one, Some(r#"[{"name": "both", "channels": ["l", "r"]}]"#), "generic");
    assert_eq!(g.clips(), [("both", false)]);
    assert_eq!(g.notes("W-ANIM-CLIP").len(), 1, "it mixes a line that plays one time");

    let two = rig("clip a = { animate l once period: 1 }\n  clip b = { animate l over 1..0 once period: 1 }");
    let g = export(&two, Some(r#"[{"name": "x", "channels": ["l"]}]"#), "generic");
    let why = g.review["animation_error"].as_str().unwrap_or_default().to_string();
    assert!(why.contains("each of the clips `a`, `b`"), "{}", g.review);
}

/// The lines of one block are one animation, whatever they move.
#[test]
fn a_light_blinks_inside_its_clip() {
    let src = "
s = shape {
  param blink: ratio in 0..1 = 0
  part lamp = cube(0.1)
  part arm = cube(0.1) |> move((1, 0, 0))
  joint j = slide arm to: (segment((0, 0, 0), (1, 0, 0))) -> q: ratio in 0..1 rest: 0
  finish lamp with: material(emission: (1, 0, 0), emission_strength: 1 + 4 * blink)
  clip alarm = {
    animate j once period: 2
    animate blink pingpong period: 0.5
  }
  clip glow = { animate blink loop period: 1 }
}
";
    let g = export(src, None, "babylon");
    assert_eq!(g.clips(), [("alarm", true), ("glow", false)]);
    let alarm = g.clip("alarm");
    let light = alarm.iter().find(|(k, _)| k.contains("emissiveStrength")).unwrap().1;
    assert_eq!((light.end(), alarm["j.translation"].end()), (2.0, 2.0));
    assert!((light.at(0.25, 0) - 5.0).abs() < 1e-3 && (light.at(1.0, 0) - 1.0).abs() < 1e-3);

    // glTF core holds no light, so the file says that a clip is not there
    let g = export(src, None, "generic");
    assert_eq!(g.clips(), [("alarm", true)]);
    assert_eq!(g.notes("W-ANIM-CLIP"), ["the clip `glow` moves no joint and no part, so the file has no animation with this name"]);
}

/// `I-ANIM-ONCE` says what a player shows that repeats the clip. The poses at the two ends count,
/// and not the values of the channels.
#[test]
fn a_clip_that_plays_one_time_says_if_a_repeat_jumps() {
    let note = |lines: &str| {
        let src = format!(
            "s = shape {{
  param q: ratio in 0..1 = 0
  part lid = cube(0.1)
  part cap = cube(0.1) |> move((1, 0, 0.1 * sin(q * 180°)))
  joint lift = slide lid to: (segment((0, 0, 0), (0, 0, 0.3))) -> l: ratio in 0..1 rest: 0
  joint turn = hinge cap to: (axis(segment((1, 0, 0), (1, 0, 1)))) -> t: angle in 0..tau rest: 0
  {lines}
}}
"
        );
        let mut notes = export(&src, None, "generic").notes("I-ANIM-ONCE");
        assert_eq!(notes.len(), 1, "{notes:?}");
        notes.remove(0)
    };
    for (lines, jumps) in [
        ("clip c = { animate lift once period: 1 }", true),
        ("sequence c = [{ animate lift once period: 1 }, { animate lift over 1..0 once period: 1 }]", false),
        ("sequence c = [{ animate lift once period: 1 }]", true),
        ("clip c = { animate turn once period: 1 }", false),
        ("clip c = { animate q once period: 1 }", false),
    ] {
        let note = note(lines);
        assert_eq!(note.contains("a repeat jumps back to the first pose"), jumps, "{note}");
        assert_eq!(note.contains("a repeat shows no jump"), !jumps, "{note}");
    }
}

/// A corner in the motion of a part is a key of the clip that has it. Another clip, and the
/// lines outside, keep their own keys, also where they move the same part (AF-471).
#[test]
fn a_corner_in_one_clip_puts_no_key_into_another() {
    let src = |knock: &str| {
        format!(
            "s = shape {{
  param q: ratio in 0..1 = 0
  param r: ratio in 0..1 = 0
  param w: ratio in 0..1 = 0
  part base = cube(0.1)
  part latch = cube(0.1) |> move((min(1, max(0, (q - 0.31) / 0.04)), 1 + r, 0))
  part fan = cube(0.1) |> move((3, 0, w))
  {knock}
  clip push = {{ animate r pingpong period: 2 }}
  animate w pingpong period: 2
}}
"
        )
    };
    let g = export(&src("clip knock = { animate q pingpong period: 2 }"), None, "generic");
    let alone = export(&src(""), None, "generic");
    let keys = |g: &Glb, clip: &str| -> BTreeSet<usize> { g.clip(clip).values().map(|t| t.times.len()).collect() };
    // four corners: two on the way up, and two on the way back
    assert_eq!(keys(&g, "knock"), [49 + 4].into());
    for clip in ["push", "loop"] {
        assert_eq!(keys(&g, clip), [49].into(), "{clip}");
        let with = g.clip(clip);
        for (name, t) in alone.clip(clip) {
            assert!(with[&name].times == t.times && with[&name].values == t.values, "{clip}: {name}");
        }
    }
}
